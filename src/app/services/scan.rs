//! Сервис скана: фоновый поиск установленных игр во всех источниках
//! (Steam, ярлыки Steam, Epic, GOG, Xbox) через пул задач.
//!
//! `None` по источнику означает «источник не найден» — его игры
//! в библиотеке не трогаем (см. Library::reconcile_imported).

use crate::importers;
use crate::model::Game;
use crate::steam;
use crate::tasks::{Priority, TaskKind, TaskPool};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Instant;

/// Итог фонового скана всех источников.
#[derive(Default)]
pub(crate) struct ScanBundle {
    pub steam: Option<Vec<Game>>,
    pub shortcuts: Option<Vec<Game>>,
    pub epic: Option<Vec<Game>>,
    pub gog: Option<Vec<Game>>,
    pub xbox: Option<Vec<Game>>,
}

pub(crate) struct ScanService {
    pending: bool,
    last_scan: Instant,
    tx: Sender<(ScanBundle, bool)>,
    rx: Receiver<(ScanBundle, bool)>,
}

impl ScanService {
    pub(crate) fn new() -> Self {
        let (tx, rx) = channel();
        Self {
            pending: false,
            last_scan: Instant::now(),
            tx,
            rx,
        }
    }

    pub(crate) fn is_pending(&self) -> bool {
        self.pending
    }

    pub(crate) fn last_scan(&self) -> Instant {
        self.last_scan
    }

    /// Поставить скан в пул. `false`, если скан уже идёт.
    /// Ручной скан — высокий приоритет, фоновый — низкий:
    /// он не должен отнимать воркеры у арта выбранной игры.
    pub(crate) fn queue(&mut self, manual: bool, tasks: &TaskPool) -> bool {
        if self.pending {
            return false;
        }
        let tx = self.tx.clone();
        let submitted = tasks.submit(
            TaskKind::Scan,
            if manual {
                Priority::High
            } else {
                Priority::Low
            },
            Some("scan".to_string()),
            move |_token| {
                let bundle = ScanBundle {
                    steam: steam::scan_installed_games(),
                    shortcuts: steam::scan_shortcuts(),
                    epic: importers::scan_epic(),
                    gog: importers::scan_gog(),
                    xbox: importers::scan_xbox(),
                };
                log_scan_summary(&bundle, manual);
                let _ = tx.send((bundle, manual));
                Ok(())
            },
        );
        if submitted {
            self.pending = true;
        }
        submitted
    }

    /// Забрать готовые результаты скана: (bundle, был ли ручным).
    pub(crate) fn poll(&mut self) -> Vec<(ScanBundle, bool)> {
        let mut results = Vec::new();
        while let Ok(result) = self.rx.try_recv() {
            self.pending = false;
            self.last_scan = Instant::now();
            results.push(result);
        }
        results
    }
}

/// Сводка скана в лог: сколько игр дал каждый источник.
/// Отсутствие источника при ручном скане — предупреждение
/// (пользователь явно ждал результат), при фоновом — обычная запись.
fn log_scan_summary(bundle: &ScanBundle, manual: bool) {
    let describe = |name: &str, found: &Option<Vec<Game>>| match found {
        Some(games) => format!("{name}={}", games.len()),
        None => format!("{name}=не найден"),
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
    let any_source = bundle.steam.is_some()
        || bundle.shortcuts.is_some()
        || bundle.epic.is_some()
        || bundle.gog.is_some()
        || bundle.xbox.is_some();
    if manual && !any_source {
        crate::log::warn(format!("{summary}; ни одного источника игр не найдено"));
    } else {
        crate::log::info(summary);
    }
}
