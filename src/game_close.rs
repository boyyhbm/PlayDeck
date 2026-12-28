//! Закрытие запущенной игры по «кнопке PS» (удержание Guide).
//!
//! Сначала мягко: WM_CLOSE главным окнам дерева процессов игры
//! (игра успевает сохранить прогресс и спросить про выход сама),
//! ожидание до 3 с. Если процесс жив — TerminateProcess дерева,
//! дети раньше родителя. Для Steam-игр root — процесс самой игры,
//! не Steam: предки в дерево не попадают, лаунчер не трогаем.
//! Работа идёт в фоновом потоке, UI не блокируется.

use crate::proc_watch::{list_processes_fresh, process_alive, processes_in_install_dir, ProcInfo};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

/// Сколько ждём мягкого закрытия после WM_CLOSE.
pub const GRACEFUL_TIMEOUT: Duration = Duration::from_secs(3);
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

/// Все pid, которые надо закрыть: дерево root плюс процессы
/// из папки установки (Steam: дочерние процессы игры могли
/// оторваться от root, а root мог быть лаунчер-стабом).
/// Steam по имени исключён в processes_in_install_dir.
pub fn close_pids(processes: &[ProcInfo], root_pid: u32, install_dir: Option<&str>) -> Vec<u32> {
    let mut pids = tree_pids(processes, root_pid);
    if let Some(dir) = install_dir {
        for proc in processes_in_install_dir(processes, dir, &[]) {
            if !pids.contains(&proc.pid) {
                pids.push(proc.pid);
            }
        }
    }
    pids
}

/// Закрыть игру в фоне. `wake` будит UI по завершении:
/// окно PlayDeck перекрыто игрой, update() сам может не
/// вызываться, и исход закрытия иначе никто не заберёт.
pub fn close_game_async(
    root_pid: u32,
    title: String,
    install_dir: Option<String>,
    wake: std::sync::Arc<dyn Fn() + Send + Sync>,
) -> Receiver<CloseOutcome> {
    let (tx, rx) = channel();
    let spawned = std::thread::Builder::new()
        .name("playdeck-close-game".into())
        .spawn(move || {
            let outcome = close_game(root_pid, &title, install_dir.as_deref());
            let _ = tx.send(outcome);
            wake();
        });
    if spawned.is_err() {
        let (tx2, rx2) = channel();
        let _ = tx2.send(CloseOutcome::Failed);
        return rx2;
    }
    rx
}

fn close_game(root_pid: u32, title: &str, install_dir: Option<&str>) -> CloseOutcome {
    let processes = list_processes_fresh();
    let pids = close_pids(&processes, root_pid, install_dir);
    if pids.is_empty() {
        crate::log::info(format!(
            "кнопка PS: процесс игры «{title}» (pid {root_pid}) уже не существует"
        ));
        return CloseOutcome::AlreadyGone;
    }
    crate::log::info(format!(
        "кнопка PS: закрываем «{title}» (root pid {root_pid}, процессов {}, папка {:?})",
        pids.len(),
        install_dir
    ));
    let posted = graceful_close(&pids);
    crate::log::info(format!(
        "кнопка PS: WM_CLOSE/SIGTERM отправлен ({posted} окнам/процессам), ждём {} с",
        GRACEFUL_TIMEOUT.as_secs()
    ));
    if wait_until_all_gone(&pids, install_dir, GRACEFUL_TIMEOUT) {
        crate::log::info(format!("кнопка PS: «{title}» закрылась мягко"));
        return CloseOutcome::Graceful;
    }
    // Игра не закрылась сама (игнорирует WM_CLOSE, ждёт
    // подтверждения внутри себя, зависла) — завершаем дерево
    // гарантированно, двумя проходами по свежему списку:
    // за время ожидания могли появиться новые процессы, а
    // первый проход мог не взять часть pid (права/гонки).
    for pass in 1..=2 {
        let processes = list_processes_fresh();
        let mut survivors = close_pids(&processes, root_pid, install_dir);
        // Дети раньше родителя: root дерева был первым.
        survivors.reverse();
        if survivors.is_empty() {
            return CloseOutcome::Graceful;
        }
        crate::log::warn(format!(
            "кнопка PS: «{title}» не закрылась мягко, TerminateProcess проход {pass}: {:?}",
            survivors
        ));
        for pid in &survivors {
            terminate_process(*pid);
        }
        if wait_until_all_gone(&survivors, install_dir, TERMINATE_TIMEOUT) {
            crate::log::info(format!(
                "кнопка PS: «{title}» завершена принудительно (проход {pass})"
            ));
            return CloseOutcome::Terminated;
        }
    }
    let processes = list_processes_fresh();
    let survivors = close_pids(&processes, root_pid, install_dir);
    crate::log::error(format!(
        "кнопка PS: «{title}» не удалось закрыть, живы pid {survivors:?}          (античит/повышенные права игры?)"
    ));
    CloseOutcome::Failed
}

fn wait_until_all_gone(pids: &[u32], install_dir: Option<&str>, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        let processes = list_processes_fresh();
        let root = pids.first().copied().unwrap_or(0);
        if close_pids(&processes, root, install_dir).is_empty()
            && pids.iter().all(|pid| !process_alive(&processes, *pid))
        {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

/// Мягкое закрытие: Windows — WM_CLOSE всем окнам дерева
/// (не только видимым: главное окно части игр скрыто за
/// лаунчером), Linux — SIGTERM процессам дерева.
/// Возвращает, скольким окнам/процессам сигнал реально ушёл.
fn graceful_close(tree: &[u32]) -> usize {
    #[cfg(windows)]
    {
        windows::post_close_to_tree(tree)
    }
    #[cfg(target_os = "linux")]
    {
        let mut sent = 0;
        for pid in tree {
            if std::process::Command::new("kill")
                .args(["-TERM", &pid.to_string()])
                .status()
                .map(|status| status.success())
                .unwrap_or(false)
            {
                sent += 1;
            }
        }
        sent
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = tree;
        0
    }
}

fn terminate_process(pid: u32) {
    #[cfg(windows)]
    windows::terminate(pid);
    #[cfg(target_os = "linux")]
    {
        let ok = std::process::Command::new("kill")
            .args(["-KILL", &pid.to_string()])
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        crate::log::info(format!(
            "кнопка PS: SIGKILL pid {pid}: {}",
            if ok {
                "отправлен"
            } else {
                "не удался"
            }
        ));
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = pid;
}

#[cfg(windows)]
mod windows {
    use std::cell::RefCell;

    const WM_CLOSE: u32 = 0x0010;
    const PROCESS_TERMINATE: u32 = 0x0001;
    const SYNCHRONIZE: u32 = 0x0010_0000;

    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(callback: extern "system" fn(isize, isize) -> i32, param: isize) -> i32;
        fn GetWindowThreadProcessId(window: isize, process_id: *mut u32) -> u32;
        fn PostMessageW(window: isize, msg: u32, wparam: usize, lparam: isize) -> i32;
        fn GetLastError() -> u32;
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
        static POSTED: RefCell<usize> = const { RefCell::new(0) };
    }

    extern "system" fn enum_callback(window: isize, _param: isize) -> i32 {
        unsafe {
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(window, &mut pid);
            let in_tree = TREE.with(|tree| tree.borrow().contains(&pid));
            if in_tree && PostMessageW(window, WM_CLOSE, 0, 0) != 0 {
                POSTED.with(|posted| *posted.borrow_mut() += 1);
            }
        }
        1 // продолжать перечисление
    }

    /// WM_CLOSE всем top-level окнам дерева процессов игры,
    /// включая скрытые: главное окно части игр не видимо, а
    /// видимое — сплэш лаунчера, закрытие которого игру не
    /// останавливает.
    pub fn post_close_to_tree(tree: &[u32]) -> usize {
        TREE.with(|cell| *cell.borrow_mut() = tree.to_vec());
        POSTED.with(|cell| *cell.borrow_mut() = 0);
        unsafe {
            EnumWindows(enum_callback, 0);
        }
        TREE.with(|cell| cell.borrow_mut().clear());
        POSTED.with(|cell| *cell.borrow())
    }

    pub fn terminate(pid: u32) {
        unsafe {
            let process = OpenProcess(PROCESS_TERMINATE | SYNCHRONIZE, 0, pid);
            if process == 0 {
                crate::log::warn(format!(
                    "кнопка PS: OpenProcess(pid {pid}) не удался, ошибка {}                      (игра с повышенными правами/античит?)",
                    GetLastError()
                ));
                return;
            }
            if TerminateProcess(process, 1) == 0 {
                crate::log::warn(format!(
                    "кнопка PS: TerminateProcess(pid {pid}) не удался, ошибка {}",
                    GetLastError()
                ));
            } else {
                crate::log::info(format!("кнопка PS: TerminateProcess(pid {pid}) отправлен"));
            }
            CloseHandle(process);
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
    fn close_pids_unions_tree_and_install_dir_not_steam() {
        // Root — стаб лаунчера, настоящая игра оторвалась от
        // дерева, но лежит в папке установки: закрываем обоих,
        // Steam не трогаем.
        let mut stub = proc(200, 100);
        stub.exe_path = Some(r"D:\Steam\steamapps\common\My Game\stub.exe".into());
        let mut game = proc(300, 999);
        game.exe_path = Some(r"D:\Steam\steamapps\common\My Game\game.exe".into());
        let mut steam = proc(100, 1);
        steam.exe_name = "steam.exe".into();
        steam.exe_path = Some(r"D:\Steam\steam.exe".into());
        let processes = vec![steam, stub, game];
        let pids = close_pids(&processes, 200, Some(r"D:\Steam\steamapps\common\My Game"));
        assert!(pids.contains(&200) && pids.contains(&300));
        assert!(!pids.contains(&100));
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
