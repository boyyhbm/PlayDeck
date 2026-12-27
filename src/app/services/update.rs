//! Сервис обновлений: проверка новой версии PlayDeck на GitHub
//! в фоне через пул задач. Недоступность сети — не авария:
//! автоматическая проверка молчит в UI, но факт пишется в лог
//! через единый учёт ошибок пула.

use crate::self_update::{perform_self_update, SelfUpdateOutcome};
use crate::tasks::{Priority, TaskKind, TaskPool};
use crate::updates::{check_for_update, UpdateInfo};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

/// Состояние самообновления для UI (кнопка в настройках).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SelfUpdateState {
    Idle,
    Downloading {
        done: u64,
        total: Option<u64>,
    },
    /// Новая версия уже на диске, ждёт перезапуска.
    Installed {
        version: String,
        hash_verified: bool,
    },
    Failed(String),
}

pub(crate) struct UpdateService {
    info: Option<UpdateInfo>,
    checking: bool,
    tx: Sender<(Option<UpdateInfo>, bool)>,
    rx: Receiver<(Option<UpdateInfo>, bool)>,
    self_update: Arc<Mutex<SelfUpdateState>>,
    self_tx: Sender<Result<SelfUpdateOutcome, String>>,
    self_rx: Receiver<Result<SelfUpdateOutcome, String>>,
}

impl UpdateService {
    pub(crate) fn new() -> Self {
        let (tx, rx) = channel();
        let (self_tx, self_rx) = channel();
        Self {
            info: None,
            checking: false,
            tx,
            rx,
            self_update: Arc::new(Mutex::new(SelfUpdateState::Idle)),
            self_tx,
            self_rx,
        }
    }

    pub(crate) fn self_update_state(&self) -> SelfUpdateState {
        self.self_update
            .lock()
            .map(|state| state.clone())
            .unwrap_or(SelfUpdateState::Idle)
    }

    /// Запустить самообновление до известной новой версии.
    /// `false`, если уже качается/установлено или новой версии нет.
    pub(crate) fn queue_self_update(&mut self, tasks: &TaskPool) -> bool {
        let Some(info) = self.info.clone().filter(|info| info.is_newer) else {
            return false;
        };
        if matches!(
            self.self_update_state(),
            SelfUpdateState::Downloading { .. } | SelfUpdateState::Installed { .. }
        ) {
            return false;
        }
        let state = self.self_update.clone();
        let tx = self.self_tx.clone();
        if let Ok(mut slot) = state.lock() {
            *slot = SelfUpdateState::Downloading {
                done: 0,
                total: info.exe_asset().map(|a| a.size).filter(|&s| s > 0),
            };
        }
        tasks.submit(
            TaskKind::SelfUpdate,
            Priority::High,
            Some("self-update".to_string()),
            move |_token| {
                let progress_state = state.clone();
                let result = perform_self_update(&info, &move |done, total| {
                    if let Ok(mut slot) = progress_state.lock() {
                        *slot = SelfUpdateState::Downloading { done, total };
                    }
                });
                let task_result = match &result {
                    Ok(_) => Ok(()),
                    Err(e) => Err(crate::tasks::TaskFailure::Error(e.clone())),
                };
                let _ = tx.send(result);
                task_result
            },
        )
    }

    /// Забрать итог самообновления, если завершилось.
    pub(crate) fn poll_self_update(&mut self) -> Option<Result<SelfUpdateOutcome, String>> {
        let result = self.self_rx.try_recv().ok()?;
        if let Ok(mut slot) = self.self_update.lock() {
            *slot = match &result {
                Ok(outcome) => SelfUpdateState::Installed {
                    version: outcome.version.clone(),
                    hash_verified: outcome.hash_verified,
                },
                Err(e) => SelfUpdateState::Failed(e.clone()),
            };
        }
        Some(result)
    }

    pub(crate) fn info(&self) -> Option<&UpdateInfo> {
        self.info.as_ref()
    }

    pub(crate) fn is_checking(&self) -> bool {
        self.checking
    }

    /// Поставить проверку в пул. `false`, если проверка уже идёт.
    pub(crate) fn queue(&mut self, manual: bool, tasks: &TaskPool) -> bool {
        if self.checking {
            return false;
        }
        let tx = self.tx.clone();
        let submitted = tasks.submit(
            TaskKind::UpdateCheck,
            if manual {
                Priority::Normal
            } else {
                Priority::Low
            },
            Some("update-check".to_string()),
            move |_token| {
                let info = check_for_update();
                let failed = info.is_none();
                let _ = tx.send((info, manual));
                if failed {
                    Err("проверка обновлений недоступна (сеть или GitHub)".into())
                } else {
                    Ok(())
                }
            },
        );
        if submitted {
            self.checking = true;
        }
        submitted
    }

    /// Забрать готовые результаты: (информация или None, ручная ли).
    /// Состояние сервиса (info/checking) обновляется здесь.
    pub(crate) fn poll(&mut self) -> Vec<(Option<UpdateInfo>, bool)> {
        let mut results = Vec::new();
        while let Ok((info, manual)) = self.rx.try_recv() {
            self.checking = false;
            if let Some(info) = &info {
                self.info = Some(info.clone());
            }
            results.push((info, manual));
        }
        results
    }
}
