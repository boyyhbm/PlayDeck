//! Закрытие запущенной игры по «кнопке PS» (удержание Guide).
//!
//! Сначала мягко: WM_CLOSE главным окнам дерева процессов игры
//! (игра успевает сохранить прогресс и спросить про выход сама),
//! ожидание до 5 с. Если процесс жив — TerminateProcess дерева,
//! дети раньше родителя. Для Steam-игр root — процесс самой игры,
//! не Steam: предки в дерево не попадают, лаунчер не трогаем.
//! Работа идёт в фоновом потоке, UI не блокируется.

use crate::proc_watch::{list_processes_fresh, process_alive, ProcInfo};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

/// Сколько ждём мягкого закрытия после WM_CLOSE.
pub const GRACEFUL_TIMEOUT: Duration = Duration::from_secs(5);
/// Сколько ждём после TerminateProcess.
const TERMINATE_TIMEOUT: Duration = Duration::from_secs(2);

/// Дерево процессов от root вниз (BFS): root первым, глубокие
/// потомки последними. Предки (Steam/лаунчер) не включаются,
/// свой процесс PlayDeck не включается никогда, циклы ppid
/// (переиспользованные pid) не зацикливают обход.
pub fn tree_pids(processes: &[ProcInfo], root: u32) -> Vec<u32> {
    let own = std::process::id();
    if root == 0 || root == own || !process_alive(processes, root) {
        return Vec::new();
    }
    let mut order = vec![root];
    let mut seen = std::collections::HashSet::from([root]);
    let mut index = 0;
    while index < order.len() {
        let parent = order[index];
        index += 1;
        for proc in processes {
            if proc.parent_pid == parent && proc.pid != own && seen.insert(proc.pid) {
                order.push(proc.pid);
            }
        }
    }
    order
}

/// Результат закрытия для тоста: игра закрылась мягко, пришлось
/// убивать дерево или процесс уже не существовал.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseOutcome {
    Graceful,
    Terminated,
    AlreadyGone,
    Failed,
}

/// Закрыть игру в фоне. Возвращает канал с исходом; вызывающий
/// опрашивает его из UI и показывает тост.
pub fn close_game_async(root_pid: u32, title: String) -> Receiver<CloseOutcome> {
    let (tx, rx) = channel();
    let spawned = std::thread::Builder::new()
        .name("playdeck-close-game".into())
        .spawn(move || {
            let outcome = close_game(root_pid, &title);
            let _ = tx.send(outcome);
        });
    if spawned.is_err() {
        let (tx2, rx2) = channel();
        let _ = tx2.send(CloseOutcome::Failed);
        return rx2;
    }
    rx
}

fn close_game(root_pid: u32, title: &str) -> CloseOutcome {
    let processes = list_processes_fresh();
    let tree = tree_pids(&processes, root_pid);
    if tree.is_empty() {
        crate::log::info(format!(
            "кнопка PS: процесс игры «{title}» (pid {root_pid}) уже не существует"
        ));
        return CloseOutcome::AlreadyGone;
    }
    crate::log::info(format!(
        "кнопка PS: мягко закрываем «{title}» (pid {root_pid}, дерево {} процессов)",
        tree.len()
    ));
    graceful_close(&tree);
    if wait_until_gone(root_pid, GRACEFUL_TIMEOUT) {
        return CloseOutcome::Graceful;
    }
    // Игра не закрылась сама (зависла или ждёт подтверждения
    // внутри себя) — убиваем дерево, дети раньше родителя.
    // Дерево пересобираем: за время ожидания могли появиться
    // новые дочерние процессы.
    let processes = list_processes_fresh();
    let mut tree = tree_pids(&processes, root_pid);
    if tree.is_empty() {
        return CloseOutcome::Graceful;
    }
    tree.reverse();
    crate::log::warn(format!(
        "кнопка PS: «{title}» не закрылась мягко за {} с, завершаем дерево ({} процессов)",
        GRACEFUL_TIMEOUT.as_secs(),
        tree.len()
    ));
    for pid in &tree {
        terminate_process(*pid);
    }
    if wait_until_gone(root_pid, TERMINATE_TIMEOUT) {
        CloseOutcome::Terminated
    } else {
        crate::log::error(format!(
            "кнопка PS: процесс «{title}» (pid {root_pid}) не удалось завершить"
        ));
        CloseOutcome::Failed
    }
}

fn wait_until_gone(root_pid: u32, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if !process_alive(&list_processes_fresh(), root_pid) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Мягкое закрытие: Windows — WM_CLOSE окнам дерева, Linux —
/// SIGTERM процессам дерева.
fn graceful_close(tree: &[u32]) {
    #[cfg(windows)]
    windows::post_close_to_tree(tree);
    #[cfg(target_os = "linux")]
    for pid in tree {
        let _ = std::process::Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .status();
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = tree;
}

fn terminate_process(pid: u32) {
    #[cfg(windows)]
    windows::terminate(pid);
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("kill")
            .args(["-KILL", &pid.to_string()])
            .status();
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = pid;
}

#[cfg(windows)]
mod windows {
    use std::cell::RefCell;

    const WM_CLOSE: u32 = 0x0010;
    const PROCESS_TERMINATE: u32 = 0x0001;

    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(callback: extern "system" fn(isize, isize) -> i32, param: isize) -> i32;
        fn GetWindowThreadProcessId(window: isize, process_id: *mut u32) -> u32;
        fn IsWindowVisible(window: isize) -> i32;
        fn PostMessageW(window: isize, msg: u32, wparam: usize, lparam: isize) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, process_id: u32) -> isize;
        fn TerminateProcess(process: isize, exit_code: u32) -> i32;
        fn CloseHandle(handle: isize) -> i32;
    }

    thread_local! {
        /// Pid дерева на время EnumWindows: callback без замыканий.
        static TREE: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
    }

    extern "system" fn enum_callback(window: isize, _param: isize) -> i32 {
        unsafe {
            if IsWindowVisible(window) == 0 {
                return 1;
            }
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(window, &mut pid);
            let in_tree = TREE.with(|tree| tree.borrow().contains(&pid));
            if in_tree {
                PostMessageW(window, WM_CLOSE, 0, 0);
            }
        }
        1 // продолжать перечисление
    }

    /// WM_CLOSE всем видимым окнам дерева процессов игры.
    pub fn post_close_to_tree(tree: &[u32]) {
        TREE.with(|cell| *cell.borrow_mut() = tree.to_vec());
        unsafe {
            EnumWindows(enum_callback, 0);
        }
        TREE.with(|cell| cell.borrow_mut().clear());
    }

    pub fn terminate(pid: u32) {
        unsafe {
            let process = OpenProcess(PROCESS_TERMINATE, 0, pid);
            if process != 0 {
                TerminateProcess(process, 1);
                CloseHandle(process);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc(pid: u32, parent_pid: u32) -> ProcInfo {
        ProcInfo {
            pid,
            exe_name: format!("p{pid}.exe"),
            exe_path: None,
            parent_pid,
        }
    }

    #[test]
    fn tree_includes_descendants_not_ancestors() {
        // Steam (100) -> игра (200) -> crash handler (300), рендер (301) -> (400).
        let processes = vec![
            proc(100, 1),
            proc(200, 100),
            proc(300, 200),
            proc(301, 200),
            proc(400, 301),
            proc(500, 100), // другая игра Steam — не наша
        ];
        let tree = tree_pids(&processes, 200);
        assert_eq!(tree[0], 200);
        assert_eq!(tree.len(), 4);
        assert!(tree.contains(&300) && tree.contains(&301) && tree.contains(&400));
        assert!(!tree.contains(&100), "Steam трогать нельзя");
        assert!(!tree.contains(&500));
        // Дети позже родителя: reverse даёт порядок убийства.
        let mut kill_order = tree.clone();
        kill_order.reverse();
        assert_eq!(*kill_order.last().unwrap(), 200);
    }

    #[test]
    fn tree_rejects_missing_self_and_cycles() {
        let processes = vec![proc(10, 11), proc(11, 10), proc(12, 10)];
        assert!(tree_pids(&processes, 999).is_empty());
        assert!(tree_pids(&processes, 0).is_empty());
        assert!(tree_pids(&processes, std::process::id()).is_empty());
        // Цикл ppid не зацикливает и не дублирует.
        let tree = tree_pids(&processes, 10);
        assert_eq!(tree.len(), 3);
    }
}
