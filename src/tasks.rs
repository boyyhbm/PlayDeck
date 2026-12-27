//! Единая система фоновых задач PlayDeck.
//!
//! Раньше каждая подсистема держала свою очередь, свой счётчик
//! активных потоков и свои каналы: обложки, декодирование, фоны,
//! иконки, скан и обновления спавнили потоки без общего учёта.
//! Теперь всё идёт через один пул:
//!
//! - фиксированное число воркеров, приоритеты (выбранная игра
//!   важнее соседей, соседи важнее иконок);
//! - лимиты параллелизма по виду задачи (сеть не забивает CPU,
//!   декодирование не забивает сеть);
//! - дедупликация по ключу: одна и та же обложка не качается дважды;
//! - отмена устаревших задач по ключу/виду (смена профиля, уход
//!   фокуса далеко): ещё не стартовавшие убираются из очереди,
//!   уже работающие получают токен отмены и могут остановиться
//!   между шагами;
//! - единый учёт ошибок: задача возвращает `Result`, паника
//!   перехватывается; ошибки копятся в пуле, UI забирает их
//!   каждый кадр и пишет в лог (экран диагностики видит те же данные).
//!
//! Результат задачи по-прежнему доставляется вызывающему через его
//! канал, захваченный замыканием: пул отвечает за исполнение,
//! а не за типы результатов каждой подсистемы.
//!
//! Гарантия завершения (B4): `submit_with_completion` принимает
//! колбэк, который пул вызывает ровно один раз при любом исходе —
//! успех, ошибка, паника задачи, отмена в очереди, shutdown пула.
//! Pending-флаги UI сбрасываются в этом колбэке и не могут зависнуть
//! навсегда из-за паники или отмены ещё не стартовавшей задачи
//! (раньше замыкание просто дропалось вместе с каналом результата).

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
#[cfg(test)]
use std::time::{Duration, Instant};

/// Приоритет задачи в очереди. `High` — то, что пользователь видит
/// прямо сейчас (фон выбранной игры, её обложка).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    Low = 0,
    Normal = 1,
    High = 2,
}

/// Вид задачи: по нему действуют лимиты параллелизма и отмена.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TaskKind {
    CoverDownload,
    CoverDecode,
    Backdrop,
    // На не-Windows иконки из exe не извлекаются.
    #[cfg_attr(not(windows), allow(dead_code))]
    Icon,
    Scan,
    UpdateCheck,
    /// Скачивание и установка самообновления (одна за раз).
    SelfUpdate,
    /// Обслуживание: чистка кэша арта по лимиту.
    Maintenance,
}

impl TaskKind {
    pub fn label(self) -> &'static str {
        match self {
            TaskKind::CoverDownload => "скачивание обложки",
            TaskKind::CoverDecode => "декодирование обложки",
            TaskKind::Backdrop => "фон игры",
            TaskKind::Icon => "иконка из exe",
            TaskKind::Scan => "скан библиотек",
            TaskKind::UpdateCheck => "проверка обновлений",
            TaskKind::SelfUpdate => "самообновление",
            TaskKind::Maintenance => "обслуживание кэша",
        }
    }

    /// Сколько задач этого вида может работать одновременно.
    /// Значения повторяют лимиты v0.3 (обложки 3, фоны 2,
    /// декодирование 4), скан и обновления — по одной.
    fn concurrency_limit(self) -> usize {
        match self {
            TaskKind::CoverDownload => 3,
            TaskKind::CoverDecode => 4,
            TaskKind::Backdrop => 2,
            TaskKind::Icon => 2,
            TaskKind::Scan => 1,
            TaskKind::UpdateCheck => 1,
            TaskKind::SelfUpdate => 1,
            TaskKind::Maintenance => 1,
        }
    }
}

/// Токен отмены, передаваемый задаче. Долгие задачи проверяют его
/// между шагами (перед сетью, перед записью файла) и завершаются
/// с `TaskFailure::Cancelled`, если работа больше не нужна.
#[derive(Clone, Debug)]
pub struct CancellationToken(Arc<AtomicBool>);

impl CancellationToken {
    fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Чем задача может завершиться неудачно. Отмена — не ошибка и
/// в учёт ошибок не попадает.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskFailure {
    Cancelled,
    Error(String),
}

impl From<String> for TaskFailure {
    fn from(message: String) -> Self {
        TaskFailure::Error(message)
    }
}

impl From<&str> for TaskFailure {
    fn from(message: &str) -> Self {
        TaskFailure::Error(message.to_string())
    }
}

pub type TaskResult = Result<(), TaskFailure>;

/// Итог задачи для гарантированного колбэка завершения.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskOutcome {
    Completed,
    Cancelled,
    Failed(String),
}

type Completion = Box<dyn FnOnce(TaskOutcome) + Send>;

/// Одна зафиксированная ошибка задачи — для лога и диагностики.
#[derive(Clone, Debug)]
pub struct TaskError {
    pub kind: TaskKind,
    pub key: Option<String>,
    pub message: String,
    /// Время ошибки (для диагностики; в лог пишется своя метка).
    #[allow(dead_code)]
    pub unix: i64,
}

/// Снимок состояния пула для экрана диагностики.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TaskStats {
    pub queued: usize,
    pub running: usize,
    pub completed: u64,
    pub failed: u64,
    pub cancelled: u64,
}

struct QueuedTask {
    seq: u64,
    priority: Priority,
    kind: TaskKind,
    key: Option<String>,
    token: CancellationToken,
    job: Box<dyn FnOnce(&CancellationToken) -> TaskResult + Send>,
    on_done: Option<Completion>,
}

#[derive(Default)]
struct PoolState {
    queue: VecDeque<QueuedTask>,
    /// Ключи задач в очереди и в работе — для дедупликации.
    active_keys: HashSet<String>,
    /// Токены работающих задач по ключу — для отмены.
    running_tokens: HashMap<String, CancellationToken>,
    running_by_kind: HashMap<TaskKind, usize>,
    running: usize,
    next_seq: u64,
    completed: u64,
    failed: u64,
    cancelled: u64,
    errors: VecDeque<TaskError>,
    shutdown: bool,
}

struct Shared {
    state: Mutex<PoolState>,
    wake: Condvar,
}

/// Пул фоновых задач. Клонирование не нужно: один пул живёт в
/// приложении, сервисы получают `&TaskPool`.
pub struct TaskPool {
    shared: Arc<Shared>,
}

const MAX_STORED_ERRORS: usize = 50;

impl TaskPool {
    /// Пул с заданным числом воркеров. Воркеры — обычные потоки,
    /// живут до завершения процесса; при дропе пула очередь
    /// отменяется, работающие задачи получают токен отмены.
    pub fn new(workers: usize) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(PoolState::default()),
            wake: Condvar::new(),
        });
        for index in 0..workers.max(1) {
            let shared = Arc::clone(&shared);
            let _ = std::thread::Builder::new()
                .name(format!("playdeck-task-{index}"))
                .spawn(move || worker_loop(shared));
        }
        Self { shared }
    }

    /// Поставить задачу в очередь. Если задача с таким ключом уже
    /// в очереди или работает — возвращает `false` и ничего не ставит
    /// (дедупликация). Ключ вида `cover-dl:<game_id>`.
    pub fn submit<F>(&self, kind: TaskKind, priority: Priority, key: Option<String>, job: F) -> bool
    where
        F: FnOnce(&CancellationToken) -> TaskResult + Send + 'static,
    {
        self.submit_inner(kind, priority, key, job, None)
    }

    /// Как `submit`, но с гарантированным колбэком завершения:
    /// если задача принята (`true`), `on_done` вызовется ровно один
    /// раз при любом исходе, включая панику, отмену в очереди и
    /// shutdown пула. Сюда вешается сброс pending-флагов UI.
    /// Если задача отклонена дедупликацией/shutdown (`false`),
    /// колбэк не вызывается — pending выставлять не надо.
    #[allow(dead_code)] // потребитель — UX-этап (pending-флаги арта/скана)
    pub fn submit_with_completion<F, C>(
        &self,
        kind: TaskKind,
        priority: Priority,
        key: Option<String>,
        job: F,
        on_done: C,
    ) -> bool
    where
        F: FnOnce(&CancellationToken) -> TaskResult + Send + 'static,
        C: FnOnce(TaskOutcome) + Send + 'static,
    {
        self.submit_inner(kind, priority, key, job, Some(Box::new(on_done)))
    }

    fn submit_inner<F>(
        &self,
        kind: TaskKind,
        priority: Priority,
        key: Option<String>,
        job: F,
        on_done: Option<Completion>,
    ) -> bool
    where
        F: FnOnce(&CancellationToken) -> TaskResult + Send + 'static,
    {
        let mut state = self.shared.state.lock().expect("task pool poisoned");
        if state.shutdown {
            return false;
        }
        if let Some(key) = &key {
            if !state.active_keys.insert(key.clone()) {
                return false;
            }
        }
        let seq = state.next_seq;
        state.next_seq += 1;
        state.queue.push_back(QueuedTask {
            seq,
            priority,
            kind,
            key,
            token: CancellationToken::new(),
            job: Box::new(job),
            on_done,
        });
        drop(state);
        self.shared.wake.notify_all();
        true
    }

    /// Отменить задачи, чей ключ удовлетворяет предикату: из очереди
    /// убираются сразу, работающим выставляется токен. Возвращает,
    /// сколько задач затронуто. Используется при смене профиля и
    /// для устаревшего арта далёких от фокуса игр.
    pub fn cancel_where(&self, mut predicate: impl FnMut(&str) -> bool) -> usize {
        let mut completions: Vec<Completion> = Vec::new();
        let affected = {
            let mut state = self.shared.state.lock().expect("task pool poisoned");
            let mut affected = 0;
            let mut kept = VecDeque::with_capacity(state.queue.len());
            while let Some(mut task) = state.queue.pop_front() {
                if task.key.as_deref().map(&mut predicate).unwrap_or(false) {
                    if let Some(key) = &task.key {
                        state.active_keys.remove(key);
                    }
                    state.cancelled += 1;
                    affected += 1;
                    // Гарантия B4: отменённая в очереди задача всё
                    // равно завершается колбэком, pending не зависнет.
                    if let Some(on_done) = task.on_done.take() {
                        completions.push(on_done);
                    }
                } else {
                    kept.push_back(task);
                }
            }
            state.queue = kept;
            for (key, token) in &state.running_tokens {
                if predicate(key) && !token.is_cancelled() {
                    token.cancel();
                    affected += 1;
                }
            }
            affected
        };
        // Колбэки — вне лока пула: они могут ставить новые задачи.
        for on_done in completions {
            on_done(TaskOutcome::Cancelled);
        }
        affected
    }

    /// Отменить все задачи с префиксом ключа (например `backdrop:`).
    #[cfg(test)]
    pub fn cancel_prefix(&self, prefix: &str) -> usize {
        self.cancel_where(|key| key.starts_with(prefix))
    }

    pub fn stats(&self) -> TaskStats {
        let state = self.shared.state.lock().expect("task pool poisoned");
        TaskStats {
            queued: state.queue.len(),
            running: state.running,
            completed: state.completed,
            failed: state.failed,
            cancelled: state.cancelled,
        }
    }

    /// Забрать накопленные ошибки (единый учёт): вызывающий пишет
    /// их в лог. Ошибки не копятся бесконечно — хранятся последние.
    pub fn take_errors(&self) -> Vec<TaskError> {
        let mut state = self.shared.state.lock().expect("task pool poisoned");
        state.errors.drain(..).collect()
    }

    /// Дождаться пустой очереди и отсутствия работающих задач.
    /// Для тестов; в UI не используется.
    #[cfg(test)]
    pub fn wait_idle(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            {
                let state = self.shared.state.lock().expect("task pool poisoned");
                if state.queue.is_empty() && state.running == 0 {
                    return true;
                }
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

impl Drop for TaskPool {
    fn drop(&mut self) {
        let mut completions: Vec<Completion> = Vec::new();
        if let Ok(mut state) = self.shared.state.lock() {
            state.shutdown = true;
            state.cancelled += state.queue.len() as u64;
            for mut task in state.queue.drain(..) {
                if let Some(on_done) = task.on_done.take() {
                    completions.push(on_done);
                }
            }
            state.active_keys.clear();
            for token in state.running_tokens.values() {
                token.cancel();
            }
        }
        self.shared.wake.notify_all();
        for on_done in completions {
            on_done(TaskOutcome::Cancelled);
        }
    }
}

fn worker_loop(shared: Arc<Shared>) {
    loop {
        let task = {
            let mut state = shared.state.lock().expect("task pool poisoned");
            loop {
                if state.shutdown {
                    return;
                }
                // Выбираем задачу с наивысшим приоритетом (при равенстве —
                // самую раннюю) среди тех, чей вид не упёрся в лимит.
                // Заблокированный лимитом вид не тормозит остальные.
                let best = state
                    .queue
                    .iter()
                    .enumerate()
                    .filter(|(_, task)| {
                        state.running_by_kind.get(&task.kind).copied().unwrap_or(0)
                            < task.kind.concurrency_limit()
                    })
                    .max_by(|(_, a), (_, b)| {
                        a.priority.cmp(&b.priority).then_with(|| b.seq.cmp(&a.seq))
                    })
                    .map(|(index, _)| index);
                if let Some(index) = best {
                    let task = state.queue.remove(index).expect("queue index");
                    state.running += 1;
                    *state.running_by_kind.entry(task.kind).or_insert(0) += 1;
                    if let Some(key) = &task.key {
                        state.running_tokens.insert(key.clone(), task.token.clone());
                    }
                    break task;
                }
                state = shared.wake.wait(state).expect("task pool poisoned");
            }
        };

        let kind = task.kind;
        let key = task.key.clone();
        let token = task.token.clone();
        let mut task = task;
        let on_done = task.on_done.take();
        // Паника задачи не должна убивать воркер и теряться молча:
        // она становится обычной ошибкой в учёте.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (task.job)(&token)));
        let outcome = match result {
            Ok(outcome) => outcome,
            Err(_) => Err(TaskFailure::Error("задача упала с паникой".to_string())),
        };

        let mut state = shared.state.lock().expect("task pool poisoned");
        state.running = state.running.saturating_sub(1);
        if let Some(count) = state.running_by_kind.get_mut(&kind) {
            *count = count.saturating_sub(1);
        }
        if let Some(key) = &key {
            state.active_keys.remove(key);
            state.running_tokens.remove(key);
        }
        let completion_outcome = match &outcome {
            Ok(()) => TaskOutcome::Completed,
            Err(TaskFailure::Cancelled) => TaskOutcome::Cancelled,
            Err(TaskFailure::Error(message)) => TaskOutcome::Failed(message.clone()),
        };
        match outcome {
            Ok(()) => state.completed += 1,
            Err(TaskFailure::Cancelled) => state.cancelled += 1,
            Err(TaskFailure::Error(message)) => {
                state.failed += 1;
                state.errors.push_back(TaskError {
                    kind,
                    key,
                    message,
                    unix: crate::model::now_unix(),
                });
                while state.errors.len() > MAX_STORED_ERRORS {
                    state.errors.pop_front();
                }
            }
        }
        drop(state);
        // Гарантированный колбэк завершения (в т.ч. после паники):
        // pending-флаги вызывающего сбрасываются всегда.
        if let Some(on_done) = on_done {
            on_done(completion_outcome);
        }
        // Освободился слот лимита — будим остальных воркеров.
        shared.wake.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn priority_order_and_dedup() {
        // Один воркер занят «защёлкой», остальные задачи ждут в очереди
        // и должны выполниться по приоритету, а не по порядку подачи.
        let pool = TaskPool::new(1);
        let (release_tx, release_rx) = channel::<()>();
        let (order_tx, order_rx) = channel::<&'static str>();
        assert!(pool.submit(TaskKind::Scan, Priority::High, None, move |_| {
            let _ = release_rx.recv();
            Ok(())
        }));
        for (name, priority) in [
            ("low", Priority::Low),
            ("high", Priority::High),
            ("normal", Priority::Normal),
        ] {
            let tx = order_tx.clone();
            assert!(pool.submit(
                TaskKind::CoverDecode,
                priority,
                Some(format!("k:{name}")),
                move |_| {
                    let _ = tx.send(name);
                    Ok(())
                }
            ));
        }
        // Дубликат ключа не ставится второй раз.
        assert!(!pool.submit(
            TaskKind::CoverDecode,
            Priority::High,
            Some("k:high".to_string()),
            |_| Ok(())
        ));
        let _ = release_tx.send(());
        assert!(pool.wait_idle(Duration::from_secs(5)));
        let order: Vec<_> = order_rx.try_iter().collect();
        assert_eq!(order, vec!["high", "normal", "low"]);
        let stats = pool.stats();
        assert_eq!(stats.completed, 4);
        assert_eq!(stats.failed, 0);
    }

    #[test]
    fn cancel_queued_and_running() {
        let pool = TaskPool::new(1);
        let (started_tx, started_rx) = channel::<()>();
        let (release_tx, release_rx) = channel::<()>();
        // Работающая задача: после отмены токена завершается Cancelled.
        assert!(pool.submit(
            TaskKind::Backdrop,
            Priority::High,
            Some("backdrop:a".to_string()),
            move |token| {
                let _ = started_tx.send(());
                let _ = release_rx.recv();
                if token.is_cancelled() {
                    Err(TaskFailure::Cancelled)
                } else {
                    Ok(())
                }
            }
        ));
        started_rx.recv().unwrap();
        // Задача в очереди отменяется и никогда не запускается.
        let (ran_tx, ran_rx) = channel::<()>();
        assert!(pool.submit(
            TaskKind::Backdrop,
            Priority::Normal,
            Some("backdrop:b".to_string()),
            move |_| {
                let _ = ran_tx.send(());
                Ok(())
            }
        ));
        let affected = pool.cancel_prefix("backdrop:");
        assert_eq!(affected, 2);
        let _ = release_tx.send(());
        assert!(pool.wait_idle(Duration::from_secs(5)));
        assert!(ran_rx.try_recv().is_err());
        let stats = pool.stats();
        assert_eq!(stats.cancelled, 2);
        assert_eq!(stats.failed, 0);
        assert!(pool.take_errors().is_empty());
    }

    #[test]
    fn errors_and_panics_are_accounted() {
        let pool = TaskPool::new(2);
        assert!(pool.submit(
            TaskKind::CoverDownload,
            Priority::Normal,
            Some("cover-dl:steam:1".to_string()),
            |_| Err("сеть недоступна".into())
        ));
        assert!(pool.submit(TaskKind::Icon, Priority::Low, None, |_| {
            panic!("бум");
        }));
        assert!(pool.wait_idle(Duration::from_secs(5)));
        let stats = pool.stats();
        assert_eq!(stats.failed, 2);
        let errors = pool.take_errors();
        assert_eq!(errors.len(), 2);
        assert!(errors
            .iter()
            .any(|e| e.kind == TaskKind::CoverDownload && e.message.contains("сеть")));
        assert!(errors.iter().any(|e| e.message.contains("паникой")));
        // Ошибки забираются один раз.
        assert!(pool.take_errors().is_empty());
    }

    #[test]
    fn completion_fires_on_panic_cancel_and_shutdown() {
        // Паника задачи: колбэк всё равно приходит (pending не висит).
        let pool = TaskPool::new(1);
        let (done_tx, done_rx) = channel::<TaskOutcome>();
        assert!(pool.submit_with_completion(
            TaskKind::Backdrop,
            Priority::High,
            Some("backdrop:panic".into()),
            |_| panic!("бум"),
            move |outcome| {
                let _ = done_tx.send(outcome);
            },
        ));
        let outcome = done_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(matches!(outcome, TaskOutcome::Failed(_)), "{outcome:?}");

        // Отмена ещё в очереди: колбэк Cancelled, задача не запускается.
        let (release_tx, release_rx) = channel::<()>();
        assert!(pool.submit(TaskKind::Scan, Priority::High, None, move |_| {
            let _ = release_rx.recv();
            Ok(())
        }));
        let (done_tx, done_rx) = channel::<TaskOutcome>();
        assert!(pool.submit_with_completion(
            TaskKind::Backdrop,
            Priority::Normal,
            Some("backdrop:queued".into()),
            |_| Ok(()),
            move |outcome| {
                let _ = done_tx.send(outcome);
            },
        ));
        assert_eq!(pool.cancel_prefix("backdrop:"), 1);
        assert_eq!(
            done_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            TaskOutcome::Cancelled
        );
        let _ = release_tx.send(());
        assert!(pool.wait_idle(Duration::from_secs(5)));

        // Shutdown пула с задачей в очереди: колбэк тоже приходит.
        let pool = TaskPool::new(1);
        let (release_tx, release_rx) = channel::<()>();
        let (started_tx, started_rx) = channel::<()>();
        assert!(pool.submit(TaskKind::Scan, Priority::High, None, move |_| {
            let _ = started_tx.send(());
            let _ = release_rx.recv();
            Ok(())
        }));
        started_rx.recv().unwrap();
        let (done_tx, done_rx) = channel::<TaskOutcome>();
        assert!(pool.submit_with_completion(
            TaskKind::Icon,
            Priority::Low,
            Some("icon:queued".into()),
            |_| Ok(()),
            move |outcome| {
                let _ = done_tx.send(outcome);
            },
        ));
        drop(pool);
        assert_eq!(
            done_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            TaskOutcome::Cancelled
        );
        let _ = release_tx.send(());
    }

    #[test]
    fn kind_limit_does_not_block_other_kinds() {
        // Лимит Backdrop = 2: третья фоновая задача ждёт, но задача
        // другого вида при свободных воркерах выполняется сразу.
        let pool = TaskPool::new(4);
        let (done_tx, done_rx) = channel::<&'static str>();
        // Держим два слота Backdrop занятыми.
        let (hold_tx, hold_rx) = channel::<()>();
        let hold_rx = Arc::new(Mutex::new(hold_rx));
        for name in ["bg1", "bg2"] {
            let rx = Arc::clone(&hold_rx);
            let tx = done_tx.clone();
            assert!(pool.submit(
                TaskKind::Backdrop,
                Priority::High,
                Some(format!("backdrop:{name}")),
                move |_| {
                    let _ = rx.lock().unwrap().recv();
                    let _ = tx.send(name);
                    Ok(())
                }
            ));
        }
        // Третий фон упирается в лимит, иконка — нет.
        let tx = done_tx.clone();
        assert!(pool.submit(
            TaskKind::Backdrop,
            Priority::High,
            Some("backdrop:bg3".to_string()),
            move |_| {
                let _ = tx.send("bg3");
                Ok(())
            }
        ));
        let tx = done_tx.clone();
        assert!(pool.submit(TaskKind::Icon, Priority::Low, None, move |_| {
            let _ = tx.send("icon");
            Ok(())
        }));
        // Иконка завершается, пока фоны ещё держат слоты.
        let first = done_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(first, "icon");
        let _ = hold_tx.send(());
        let _ = hold_tx.send(());
        assert!(pool.wait_idle(Duration::from_secs(5)));
    }
}
