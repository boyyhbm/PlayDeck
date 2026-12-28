//! Сервис обновлений: проверка новой версии PlayDeck на GitHub
//! в фоне через пул задач. Недоступность сети — не авария:
//! автоматическая проверка молчит в UI, но факт пишется в лог
//! через единый учёт ошибок пула.

use crate::self_update::{perform_self_update, SelfUpdateOutcome};
use crate::tasks::{Priority, TaskKind, TaskOutcome, TaskPool};
use crate::updates::{check_for_update, UpdateError, UpdateInfo};
use std::sync::atomic::{AtomicBool, Ordering};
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
    /// Причина последней неудачной проверки (для строки настроек:
    /// «не удалось проверить» с конкретной причиной, а не молчание).
    last_error: Option<UpdateError>,
    checking: Arc<AtomicBool>,
    tx: Sender<(Result<UpdateInfo, UpdateError>, bool)>,
    rx: Receiver<(Result<UpdateInfo, UpdateError>, bool)>,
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
            last_error: None,
            checking: Arc::new(AtomicBool::new(false)),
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
        let done_state = self.self_update.clone();
        let tx = self.self_tx.clone();
        let done_tx = self.self_tx.clone();
        let sent = Arc::new(AtomicBool::new(false));
        let sent_in_job = sent.clone();
        if let Ok(mut slot) = state.lock() {
            *slot = SelfUpdateState::Downloading {
                done: 0,
                total: info.exe_asset().map(|a| a.size).filter(|&s| s > 0),
            };
        }
        tasks.submit_with_completion(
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
                sent_in_job.store(true, Ordering::Relaxed);
                let _ = tx.send(result);
                task_result
            },
            move |outcome| {
                // Паника/отмена: кнопка обновления не должна
                // навсегда остаться в «скачивается».
                if outcome != TaskOutcome::Completed && !sent.load(Ordering::Relaxed) {
                    if let Ok(mut slot) = done_state.lock() {
                        *slot = SelfUpdateState::Failed("задача обновления прервана".to_string());
                    }
                    let _ = done_tx.send(Err("задача обновления прервана".to_string()));
                }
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

    pub(crate) fn last_error(&self) -> Option<&UpdateError> {
        self.last_error.as_ref()
    }

    pub(crate) fn is_checking(&self) -> bool {
        self.checking.load(Ordering::Relaxed)
    }

    /// Поставить проверку в пул. `false`, если проверка уже идёт.
    pub(crate) fn queue(&mut self, manual: bool, tasks: &TaskPool) -> bool {
        if self.is_checking() {
            return false;
        }
        let tx = self.tx.clone();
        let done_tx = self.tx.clone();
        let checking = self.checking.clone();
        let sent = Arc::new(AtomicBool::new(false));
        let sent_in_job = sent.clone();
        let submitted = tasks.submit_with_completion(
            TaskKind::UpdateCheck,
            if manual {
                Priority::Normal
            } else {
                Priority::Low
            },
            Some("update-check".to_string()),
            move |_token| {
                let result = check_for_update();
                // Точная причина — в лог пула задач и в UI;
                // «обновлений нет» ошибкой не считается.
                let task_result = match &result {
                    Ok(_) => Ok(()),
                    Err(error) => Err(error.log_detail().into()),
                };
                sent_in_job.store(true, Ordering::Relaxed);
                let _ = tx.send((result, manual));
                task_result
            },
            move |outcome| {
                checking.store(false, Ordering::Relaxed);
                if outcome != TaskOutcome::Completed && !sent.load(Ordering::Relaxed) {
                    let _ = done_tx.send((
                        Err(UpdateError::Network("задача проверки прервана".into())),
                        manual,
                    ));
                }
            },
        );
        if submitted {
            self.checking.store(true, Ordering::Relaxed);
        }
        submitted
    }

    /// Забрать готовые результаты: (ответ или причина отказа,
    /// ручная ли проверка). Состояние сервиса обновляется здесь.
    pub(crate) fn poll(&mut self) -> Vec<(Result<UpdateInfo, UpdateError>, bool)> {
        let mut results = Vec::new();
        while let Ok((result, manual)) = self.rx.try_recv() {
            match &result {
                Ok(info) => {
                    self.info = Some(info.clone());
                    self.last_error = None;
                }
                Err(error) => self.last_error = Some(error.clone()),
            }
            results.push((result, manual));
        }
        results
    }
}
