//! Сервис скана: фоновый поиск установленных игр во всех источниках
//! (Steam, ярлыки Steam, Epic, GOG, Xbox) через пул задач.
//!
//! Каждый источник отдаёт `ScanOutcome`: `NotFound` — источника
//! нет, библиотеку не трогаем; `Partial` — часть недоступна
//! (диск/папка), найденное добавляем, удаления не делаем;
//! `Complete` — полная сверка. Применение —
//! `Library::reconcile_scan` в LibraryService.
//!
//! Pending сбрасывается в completion-колбэке пула: паника,
//! отмена или shutdown задачи не оставляют скан «вечно идущим»,
//! а приложение получает `None` вместо бандла.

use crate::importers;
use crate::model::ScanOutcome;
use crate::steam;
use crate::tasks::{Priority, TaskKind, TaskOutcome, TaskPool};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Instant;

/// Итог фонового скана всех источников.
pub(crate) struct ScanBundle {
    pub steam: ScanOutcome,
    pub shortcuts: ScanOutcome,
    pub epic: ScanOutcome,
    pub gog: ScanOutcome,
    pub xbox: ScanOutcome,
}

impl ScanBundle {
    fn outcomes(&self) -> [&ScanOutcome; 5] {
        [
            &self.steam,
            &self.shortcuts,
            &self.epic,
            &self.gog,
            &self.xbox,
        ]
    }

    /// Хотя бы один источник частично недоступен.
    pub(crate) fn any_partial(&self) -> bool {
        self.outcomes().iter().any(|o| o.is_partial())
    }

    /// Нашёлся хотя бы один источник (полностью или частично).
    pub(crate) fn any_found(&self) -> bool {
        self.outcomes().iter().any(|o| o.found())
    }
}

pub(crate) struct ScanService {
    pending: Arc<AtomicBool>,
    last_scan: Instant,
    tx: Sender<(Option<ScanBundle>, bool)>,
    rx: Receiver<(Option<ScanBundle>, bool)>,
}

impl ScanService {
    pub(crate) fn new() -> Self {
        let (tx, rx) = channel();
        Self {
            pending: Arc::new(AtomicBool::new(false)),
            last_scan: Instant::now(),
            tx,
            rx,
        }
    }

    pub(crate) fn is_pending(&self) -> bool {
        self.pending.load(Ordering::Relaxed)
    }

    pub(crate) fn last_scan(&self) -> Instant {
        self.last_scan
    }

    /// Поставить скан в пул. `false`, если скан уже идёт.
    /// `known_xbox_dirs` — папки установки известных Xbox-игр из
    /// библиотеки: скан проверяет их диски и честно помечает
    /// недоступные как частичный результат, а не «игр нет».
    /// Ручной скан — высокий приоритет, фоновый — низкий.
    pub(crate) fn queue(
        &mut self,
        manual: bool,
        known_xbox_dirs: Vec<PathBuf>,
        tasks: &TaskPool,
    ) -> bool {
        if self.is_pending() {
            return false;
        }
        let tx = self.tx.clone();
        let done_tx = self.tx.clone();
        let pending = self.pending.clone();
        let sent = Arc::new(AtomicBool::new(false));
        let sent_in_job = sent.clone();
        let submitted = tasks.submit_with_completion(
            TaskKind::Scan,
            if manual {
                Priority::High
            } else {
                Priority::Low
            },
            Some("scan".to_string()),
            move |_token| {
                let bundle = ScanBundle {
                    steam: steam::scan_installed_games_outcome(),
                    shortcuts: steam::scan_shortcuts_outcome(),
                    epic: importers::scan_epic_outcome(),
                    gog: importers::scan_gog_outcome(),
                    xbox: importers::scan_xbox_outcome_known(&known_xbox_dirs),
                };
                log_scan_summary(&bundle, manual);
                sent_in_job.store(true, Ordering::Relaxed);
                let _ = tx.send((Some(bundle), manual));
                Ok(())
            },
            move |outcome| {
                pending.store(false, Ordering::Relaxed);
                if outcome != TaskOutcome::Completed && !sent.load(Ordering::Relaxed) {
                    let _ = done_tx.send((None, manual));
                }
            },
        );
        if submitted {
            self.pending.store(true, Ordering::Relaxed);
        }
        submitted
    }

    /// Забрать готовые результаты: (бандл или None при сбое
    /// задачи, был ли скан ручным).
    pub(crate) fn poll(&mut self) -> Vec<(Option<ScanBundle>, bool)> {
        let mut results = Vec::new();
        while let Ok(result) = self.rx.try_recv() {
            self.last_scan = Instant::now();
            results.push(result);
        }
        results
    }
}

fn log_scan_summary(bundle: &ScanBundle, manual: bool) {
    let describe = |name: &str, outcome: &ScanOutcome| match outcome {
        ScanOutcome::NotFound => format!("{name}=не найден"),
        ScanOutcome::Partial { games, missing } => {
            format!(
                "{name}={} (частично, недоступно: {})",
                games.len(),
                missing.len()
            )
        }
        ScanOutcome::Complete(games) => format!("{name}={}", games.len()),
    };
    let summary = format!(
        "скан библиотек{}: {}, {}, {}, {}, {}",
        if manual { " (ручной)" } else { "" },
        describe("Steam", &bundle.steam),
        describe("ярлыки Steam", &bundle.shortcuts),
        describe("Epic", &bundle.epic),
        describe("GOG", &bundle.gog),
        describe("Xbox", &bundle.xbox),
    );
    if manual && !bundle.any_found() {
        crate::log::warn(format!("{summary}; ни одного источника игр не найдено"));
    } else {
        crate::log::info(summary);
    }
}
