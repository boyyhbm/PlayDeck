//! Единое отслеживание завершения игр всех источников.
//!
//! Локальный exe PlayDeck запускает сам и ждёт дочерний процесс.
//! Но Epic/Steam/ярлыки запускаются через лаунчер (`Detached`):
//! дочернего процесса нет, а время в игре считать хочется всем.
//! Для таких запусков с известным путём exe наблюдатель ищет
//! процесс игры по имени/пути файла после запуска и фиксирует его
//! завершение — так время в игре и защита от двойного запуска
//! работают одинаково для Epic, GOG, Xbox и ярлыков.
//!
//! Честные ограничения: если игра запускается через промежуточный
//! лаунчер с другим exe (античит-лоадер и т.п.), процесс не
//! найдётся за отведённое время и время просто не засчитается —
//! выдуманных цифр не будет. Совпадение только по имени файла
//! возможно, если на машине две игры с одинаковым exe; полный
//! путь предпочитается, когда ОС его отдаёт.

#[cfg(target_os = "linux")]
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcInfo {
    pub pid: u32,
    /// Имя исполняемого файла, как отдаёт ОС.
    pub exe_name: String,
    /// Полный путь, если удалось получить.
    pub exe_path: Option<String>,
    /// Родительский pid (0 — неизвестен): дерево процессов игры
    /// для мягкого/жёсткого закрытия (game_close.rs).
    pub parent_pid: u32,
}

/// Найти процесс игры по целевому пути exe. Сначала точное
/// совпадение полного пути, затем — имени файла (без регистра).
/// Свой pid и уже известные pid исключаются вызывающим.
pub fn find_game_process<'a>(
    processes: &'a [ProcInfo],
    target_path: &str,
    exclude_pids: &[u32],
) -> Option<&'a ProcInfo> {
    let normalize = |s: &str| s.replace('\\', "/").to_lowercase();
    let target = normalize(target_path);
    let target_name = target.rsplit('/').next().unwrap_or(&target).to_string();
    if target_name.is_empty() {
        return None;
    }
    let candidates: Vec<&ProcInfo> = processes
        .iter()
        .filter(|p| !exclude_pids.contains(&p.pid))
        .collect();
    // Точный путь важнее имени.
    if let Some(found) = candidates.iter().find(|p| {
        p.exe_path
            .as_deref()
            .map(|path| normalize(path) == target)
            .unwrap_or(false)
    }) {
        return Some(found);
    }
    candidates
        .into_iter()
        .find(|p| p.exe_name.to_lowercase() == target_name)
}

fn normalize_path(s: &str) -> String {
    s.replace('\\', "/").trim_end_matches('/').to_lowercase()
}

/// Процессы, чей exe лежит внутри папки установки игры.
/// Steam-игры не отдают target exe (запуск через steam://),
/// поэтому процесс игры ищется по install_dir: это и есть
/// корень дерева закрытия. Steam и его webhelper исключаются
/// по имени, собственный процесс — по pid.
pub fn processes_in_install_dir<'a>(
    processes: &'a [ProcInfo],
    install_dir: &str,
    exclude_pids: &[u32],
) -> Vec<&'a ProcInfo> {
    let dir = normalize_path(install_dir);
    if dir.is_empty() {
        return Vec::new();
    }
    let prefix = format!("{dir}/");
    let own = std::process::id();
    processes
        .iter()
        .filter(|p| {
            p.pid != own
                && !exclude_pids.contains(&p.pid)
                && !matches!(
                    p.exe_name.to_lowercase().as_str(),
                    "steam.exe" | "steamwebhelper.exe" | "steamservice.exe"
                )
                && p.exe_path
                    .as_deref()
                    .map(|path| normalize_path(path).starts_with(&prefix))
                    .unwrap_or(false)
        })
        .collect()
}

/// Главный процесс игры в папке установки: тот, чей родитель
/// не из той же папки (корень дерева), при равенстве — самый
/// неглубокий exe. Дочерние рендеры/краш-хендлеры корнем не
/// становятся, пока жив их родитель из папки игры.
pub fn find_game_process_in_dir<'a>(
    processes: &'a [ProcInfo],
    install_dir: &str,
    exclude_pids: &[u32],
) -> Option<&'a ProcInfo> {
    let in_dir = processes_in_install_dir(processes, install_dir, exclude_pids);
    let in_dir_pids: std::collections::HashSet<u32> = in_dir.iter().map(|p| p.pid).collect();
    in_dir.into_iter().min_by_key(|p| {
        let depth = p
            .exe_path
            .as_deref()
            .map(|path| normalize_path(path).matches('/').count())
            .unwrap_or(usize::MAX);
        (in_dir_pids.contains(&p.parent_pid), depth, p.pid)
    })
}

/// Найти процесс игры по target любого вида: путь exe —
/// точное совпадение/имя, папка установки (Steam) — процесс
/// внутри папки. Единая точка для наблюдателя и кнопки PS.
pub fn find_game_process_any<'a>(
    processes: &'a [ProcInfo],
    target: &str,
    exclude_pids: &[u32],
) -> Option<&'a ProcInfo> {
    if target.to_lowercase().ends_with(".exe") {
        find_game_process(processes, target, exclude_pids)
    } else {
        find_game_process_in_dir(processes, target, exclude_pids)
    }
}

/// Жив ли процесс с этим pid в свежем списке.
pub fn process_alive(processes: &[ProcInfo], pid: u32) -> bool {
    processes.iter().any(|p| p.pid == pid)
}

/// Тот ли это процесс, что мы нашли для игры: pid мог быть
/// переиспользован ОС под чужую программу, и тогда наблюдение
/// висело бы вечно («игра запущена» после её закрытия, троттлинг
/// repaint и блокировка запусков). Сверяем идентичность с target.
pub fn process_matches_target(processes: &[ProcInfo], pid: u32, target: &str) -> bool {
    let Some(proc) = processes.iter().find(|p| p.pid == pid) else {
        return false;
    };
    if target.to_lowercase().ends_with(".exe") {
        let target_norm = normalize_path(target);
        let target_name = target_norm.rsplit('/').next().unwrap_or("");
        proc.exe_name.to_lowercase() == target_name
            || proc
                .exe_path
                .as_deref()
                .is_some_and(|path| normalize_path(path) == target_norm)
    } else {
        let dir = normalize_path(target);
        proc.exe_path
            .as_deref()
            .is_some_and(|path| normalize_path(path).starts_with(&format!("{dir}/")))
    }
}

// --- Несколько игр одновременно (B10) -------------------------------------
//
// Раньше приложение держало один detached_watch и один child:
// запуск второй игры прерывал наблюдение за первой, а время
// засчитывалось активному профилю на момент завершения, а не
// запустившему. Реестры ниже держат любое число наблюдений, каждое
// со своим profile_id; UI-этап переезжает на них, время пишется
// через ProfilesFile::add_playtime_to_profile.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Сколько ждём появления процесса detached-игры после запуска.
#[allow(dead_code)] // потребитель — UX-этап (наблюдатель)
pub const DETACHED_FIND_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(dead_code)] // потребитель — UX-этап
pub enum WatchEvent {
    Found {
        profile_id: String,
        game_id: String,
        title: String,
        pid: u32,
    },
    Finished {
        profile_id: String,
        game_id: String,
        title: String,
        secs: u64,
    },
    /// Процесс так и не появился: время честно не засчитывается.
    NotFound {
        profile_id: String,
        game_id: String,
        title: String,
    },
}

#[allow(dead_code)] // потребитель — UX-этап
struct DetachedWatch {
    profile_id: String,
    game_id: String,
    title: String,
    target: String,
    launched_at: Instant,
    pid: Option<u32>,
    found_at: Option<Instant>,
    preexisting_pids: Vec<u32>,
}

/// Наблюдатель за detached-играми (Steam/Epic/ярлыки): несколько
/// одновременно, каждая со своим профилем запустившего.
#[derive(Default)]
#[allow(dead_code)] // потребитель — UX-этап
pub struct DetachedWatcher {
    watches: HashMap<String, DetachedWatch>,
}

#[allow(dead_code)] // потребитель — UX-этап
impl DetachedWatcher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_watching(&self, game_id: &str) -> bool {
        self.watches.contains_key(game_id)
    }

    pub fn len(&self) -> usize {
        self.watches.len()
    }

    pub fn is_empty(&self) -> bool {
        self.watches.is_empty()
    }

    /// Начать наблюдение. Повторный запуск той же игры не создаёт
    /// второе наблюдение (guard запуска и так его запрещает).
    pub fn add(
        &mut self,
        profile_id: String,
        game_id: String,
        title: String,
        target: String,
        preexisting_pids: Vec<u32>,
        now: Instant,
    ) -> bool {
        if self.watches.contains_key(&game_id) {
            return false;
        }
        self.watches.insert(
            game_id.clone(),
            DetachedWatch {
                profile_id,
                game_id,
                title,
                target,
                launched_at: now,
                pid: None,
                found_at: None,
                preexisting_pids,
            },
        );
        true
    }

    pub fn remove(&mut self, game_id: &str) -> bool {
        self.watches.remove(game_id).is_some()
    }

    /// Запущенные игры с известным pid: (game_id, title, pid,
    /// момент запуска). Процесс ещё не найден — pid None.
    pub fn running(&self) -> Vec<(String, String, Option<u32>, Instant)> {
        self.watches
            .values()
            .map(|w| (w.game_id.clone(), w.title.clone(), w.pid, w.launched_at))
            .collect()
    }

    /// Один опрос по свежему списку процессов. Завершённые и
    /// ненайденные наблюдения убираются, события возвращаются
    /// вызывающему (засчитать время профилю, снять guard).
    pub fn poll(&mut self, processes: &[ProcInfo], now: Instant) -> Vec<WatchEvent> {
        let mut events = Vec::new();
        let mut finished = Vec::new();
        for watch in self.watches.values_mut() {
            match watch.pid {
                None => {
                    if now.duration_since(watch.launched_at) > DETACHED_FIND_TIMEOUT {
                        events.push(WatchEvent::NotFound {
                            profile_id: watch.profile_id.clone(),
                            game_id: watch.game_id.clone(),
                            title: watch.title.clone(),
                        });
                        finished.push(watch.game_id.clone());
                    } else if let Some(found) =
                        find_game_process_any(processes, &watch.target, &watch.preexisting_pids)
                    {
                        watch.pid = Some(found.pid);
                        watch.found_at = Some(now);
                        events.push(WatchEvent::Found {
                            profile_id: watch.profile_id.clone(),
                            game_id: watch.game_id.clone(),
                            title: watch.title.clone(),
                            pid: found.pid,
                        });
                    }
                }
                Some(pid) => {
                    if !process_matches_target(processes, pid, &watch.target) {
                        let secs = watch
                            .found_at
                            .map(|at| now.duration_since(at).as_secs())
                            .unwrap_or(0);
                        events.push(WatchEvent::Finished {
                            profile_id: watch.profile_id.clone(),
                            game_id: watch.game_id.clone(),
                            title: watch.title.clone(),
                            secs,
                        });
                        finished.push(watch.game_id.clone());
                    }
                }
            }
        }
        for game_id in finished {
            self.watches.remove(&game_id);
        }
        events
    }
}

#[allow(dead_code)] // потребитель — UX-этап
struct ChildWatch {
    profile_id: String,
    game_id: String,
    title: String,
    child: std::process::Child,
    started_at: Instant,
}

/// Наблюдатель за локальными играми (дочерние процессы): тоже
/// несколько одновременно, время — профилю запустившего.
#[derive(Default)]
#[allow(dead_code)] // потребитель — UX-этап
pub struct ChildWatcher {
    watches: HashMap<String, ChildWatch>,
}

#[allow(dead_code)] // потребитель — UX-этап
impl ChildWatcher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_watching(&self, game_id: &str) -> bool {
        self.watches.contains_key(game_id)
    }

    pub fn len(&self) -> usize {
        self.watches.len()
    }

    pub fn is_empty(&self) -> bool {
        self.watches.is_empty()
    }

    pub fn add(
        &mut self,
        profile_id: String,
        game_id: String,
        title: String,
        child: std::process::Child,
        now: Instant,
    ) -> bool {
        if self.watches.contains_key(&game_id) {
            return false;
        }
        self.watches.insert(
            game_id.clone(),
            ChildWatch {
                profile_id,
                game_id,
                title,
                child,
                started_at: now,
            },
        );
        true
    }

    /// Запущенные локальные игры: (game_id, title, pid, старт).
    pub fn running(&self) -> Vec<(String, String, Option<u32>, Instant)> {
        self.watches
            .values()
            .map(|w| {
                (
                    w.game_id.clone(),
                    w.title.clone(),
                    Some(w.child.id()),
                    w.started_at,
                )
            })
            .collect()
    }

    /// Опрос завершений (try_wait, без блокировки UI).
    pub fn poll(&mut self, now: Instant) -> Vec<WatchEvent> {
        let mut events = Vec::new();
        let mut finished = Vec::new();
        for watch in self.watches.values_mut() {
            match watch.child.try_wait() {
                Ok(Some(_status)) => {
                    events.push(WatchEvent::Finished {
                        profile_id: watch.profile_id.clone(),
                        game_id: watch.game_id.clone(),
                        title: watch.title.clone(),
                        secs: now.duration_since(watch.started_at).as_secs(),
                    });
                    finished.push(watch.game_id.clone());
                }
                Ok(None) => {}
                Err(e) => {
                    crate::log::warn(format!(
                        "наблюдение за игрой {}: try_wait не удался: {e}",
                        watch.title
                    ));
                    events.push(WatchEvent::Finished {
                        profile_id: watch.profile_id.clone(),
                        game_id: watch.game_id.clone(),
                        title: watch.title.clone(),
                        secs: now.duration_since(watch.started_at).as_secs(),
                    });
                    finished.push(watch.game_id.clone());
                }
            }
        }
        for game_id in finished {
            self.watches.remove(&game_id);
        }
        events
    }
}

/// Список процессов ОС из кэша с фоновым обновлением: опрос
/// наблюдателя из UI не должен обходить /proc / Toolhelp каждый
/// раз синхронно. Значение может отставать на один цикл опроса
/// (обновление стартует при возрасте >750 мс); для момента запуска
/// игры, где нужны точные preexisting pid, — `list_processes_fresh`.
pub fn list_processes() -> std::sync::Arc<Vec<ProcInfo>> {
    struct ProcCache {
        value: std::sync::Arc<Vec<ProcInfo>>,
        updated: Option<Instant>,
        refreshing: bool,
    }
    static CACHE: std::sync::OnceLock<std::sync::Mutex<ProcCache>> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| {
        std::sync::Mutex::new(ProcCache {
            value: std::sync::Arc::new(Vec::new()),
            updated: None,
            refreshing: false,
        })
    });
    let mut guard = cache.lock().expect("proc cache poisoned");
    let stale = guard
        .updated
        .map(|at| at.elapsed() > Duration::from_millis(750))
        .unwrap_or(true);
    if stale && !guard.refreshing {
        if guard.updated.is_none() {
            // Первый вызов: заполняем синхронно, иначе наблюдатель
            // решит, что игра уже завершилась.
            guard.value = std::sync::Arc::new(list_processes_fresh());
            guard.updated = Some(Instant::now());
        } else {
            guard.refreshing = true;
            let _ = std::thread::Builder::new()
                .name("playdeck-procs".into())
                .spawn(move || {
                    let fresh = list_processes_fresh();
                    if let Ok(mut guard) = cache.lock() {
                        guard.value = std::sync::Arc::new(fresh);
                        guard.updated = Some(Instant::now());
                        guard.refreshing = false;
                    }
                });
        }
    }
    guard.value.clone()
}

/// Точный список процессов прямо сейчас (обход ОС). Блокирующая:
/// момент запуска игры и фоновое обновление кэша.
pub fn list_processes_fresh() -> Vec<ProcInfo> {
    #[cfg(windows)]
    {
        list_processes_windows()
    }
    #[cfg(target_os = "linux")]
    {
        list_processes_linux()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        Vec::new()
    }
}

#[cfg(target_os = "linux")]
fn list_processes_linux() -> Vec<ProcInfo> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return out;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(pid) = name.parse::<u32>() else {
            continue;
        };
        let exe_link = entry.path().join("exe");
        let exe_path = std::fs::read_link(&exe_link)
            .ok()
            .map(|p| p.display().to_string());
        let exe_name = exe_path
            .as_deref()
            .and_then(|p| Path::new(p).file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .or_else(|| {
                std::fs::read_to_string(entry.path().join("comm"))
                    .ok()
                    .map(|s| s.trim().to_string())
            })
            .unwrap_or_default();
        if !exe_name.is_empty() {
            // ppid — 4-е поле /proc/<pid>/stat; comm в скобках
            // может содержать пробелы, поэтому режем после ')'.
            let parent_pid = std::fs::read_to_string(entry.path().join("stat"))
                .ok()
                .and_then(|stat| {
                    stat.rsplit_once(')')
                        .and_then(|(_, rest)| rest.split_whitespace().nth(1))
                        .and_then(|ppid| ppid.parse::<u32>().ok())
                })
                .unwrap_or(0);
            out.push(ProcInfo {
                pid,
                exe_name,
                exe_path,
                parent_pid,
            });
        }
    }
    out
}

#[cfg(windows)]
fn list_processes_windows() -> Vec<ProcInfo> {
    #[repr(C)]
    struct ProcessEntry32W {
        size: u32,
        usage: u32,
        process_id: u32,
        default_heap_id: usize,
        module_id: u32,
        threads: u32,
        parent_process_id: u32,
        priority_class_base: i32,
        flags: u32,
        exe_file: [u16; 260],
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, process_id: u32) -> isize;
        fn Process32FirstW(snapshot: isize, entry: *mut ProcessEntry32W) -> i32;
        fn Process32NextW(snapshot: isize, entry: *mut ProcessEntry32W) -> i32;
        fn OpenProcess(access: u32, inherit: i32, process_id: u32) -> isize;
        fn QueryFullProcessImageNameW(
            process: isize,
            flags: u32,
            name: *mut u16,
            size: *mut u32,
        ) -> i32;
        fn CloseHandle(handle: isize) -> i32;
    }
    const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == -1 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut entry = ProcessEntry32W {
        size: std::mem::size_of::<ProcessEntry32W>() as u32,
        usage: 0,
        process_id: 0,
        default_heap_id: 0,
        module_id: 0,
        threads: 0,
        parent_process_id: 0,
        priority_class_base: 0,
        flags: 0,
        exe_file: [0; 260],
    };
    let mut ok = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
    while ok {
        let end = entry
            .exe_file
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.exe_file.len());
        let exe_name = String::from_utf16_lossy(&entry.exe_file[..end]);
        if entry.process_id != 0 && !exe_name.is_empty() {
            // Полный путь — где ОС разрешит (свои процессы и игры
            // того же пользователя обычно разрешает).
            let exe_path = unsafe {
                let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, entry.process_id);
                if process == 0 {
                    None
                } else {
                    let mut buffer = [0u16; 1024];
                    let mut size = buffer.len() as u32;
                    let got =
                        QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut size) != 0;
                    CloseHandle(process);
                    if got {
                        Some(String::from_utf16_lossy(&buffer[..size as usize]))
                    } else {
                        None
                    }
                }
            };
            out.push(ProcInfo {
                pid: entry.process_id,
                exe_name,
                exe_path,
                parent_pid: entry.parent_process_id,
            });
        }
        entry.size = std::mem::size_of::<ProcessEntry32W>() as u32;
        ok = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
    }
    unsafe {
        CloseHandle(snapshot);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc(pid: u32, name: &str, path: Option<&str>) -> ProcInfo {
        ProcInfo {
            pid,
            exe_name: name.into(),
            exe_path: path.map(str::to_string),
            parent_pid: 0,
        }
    }

    #[test]
    fn finds_by_full_path_before_name() {
        let processes = vec![
            proc(10, "game.exe", Some(r"C:\Other\game.exe")),
            proc(11, "game.exe", Some(r"D:\Games\My Game\game.exe")),
            proc(12, "launcher.exe", None),
        ];
        let found = find_game_process(&processes, r"D:\Games\My Game\game.exe", &[]).unwrap();
        assert_eq!(found.pid, 11);
        // Без полного пути совпадение по имени, регистр не важен.
        let processes = vec![proc(10, "GAME.EXE", None)];
        assert_eq!(
            find_game_process(&processes, r"C:\Games\game.exe", &[])
                .unwrap()
                .pid,
            10
        );
        // Исключённые pid (уже работавшая копия) не подходят.
        assert!(find_game_process(&processes, r"C:\Games\game.exe", &[10]).is_none());
        assert!(find_game_process(&processes, "", &[]).is_none());
        assert!(process_alive(&processes, 10));
        assert!(!process_alive(&processes, 99));
    }

    #[test]
    fn finds_steam_game_by_install_dir_root_process() {
        // Steam target exe не отдаёт: ищем по папке установки.
        // Корень — игра, а не её дочерний рендер и не Steam.
        let mut game = proc(
            200,
            "game.exe",
            Some(r"D:\Steam\steamapps\common\My Game\game.exe"),
        );
        game.parent_pid = 100;
        let mut render = proc(
            201,
            "render.exe",
            Some(r"D:\Steam\steamapps\common\My Game\bin\render.exe"),
        );
        render.parent_pid = 200;
        let processes = vec![
            proc(100, "steam.exe", Some(r"D:\Steam\steam.exe")),
            render,
            game,
            proc(
                300,
                "other.exe",
                Some(r"D:\Steam\steamapps\common\Other\other.exe"),
            ),
        ];
        let dir = r"D:\Steam\steamapps\common\My Game";
        assert_eq!(
            find_game_process_in_dir(&processes, dir, &[]).unwrap().pid,
            200
        );
        assert_eq!(
            find_game_process_any(&processes, dir, &[]).unwrap().pid,
            200
        );
        let in_dir: Vec<u32> = processes_in_install_dir(&processes, dir, &[])
            .iter()
            .map(|p| p.pid)
            .collect();
        assert_eq!(in_dir, vec![201, 200]);
        // Чужая папка и исключённые pid не подходят.
        assert!(find_game_process_in_dir(&processes, r"D:\Nope", &[]).is_none());
        assert_eq!(
            find_game_process_in_dir(&processes, dir, &[200])
                .unwrap()
                .pid,
            201
        );
    }

    #[test]
    fn detached_watcher_tracks_multiple_games_with_profiles() {
        let t0 = Instant::now();
        let mut watcher = DetachedWatcher::new();
        assert!(watcher.add(
            "profile-a".into(),
            "steam:570".into(),
            "Dota 2".into(),
            r"D:\Games\dota2.exe".into(),
            vec![],
            t0,
        ));
        assert!(watcher.add(
            "profile-b".into(),
            "epic:fortnite".into(),
            "Fortnite".into(),
            r"D:\Games\FortniteClient.exe".into(),
            vec![42], // уже работавшая копия не наша
            t0,
        ));
        // Дубль той же игры не создаёт второе наблюдение.
        assert!(!watcher.add(
            "profile-a".into(),
            "steam:570".into(),
            "Dota 2".into(),
            r"D:\Games\dota2.exe".into(),
            vec![],
            t0,
        ));
        assert_eq!(watcher.len(), 2);

        let procs = vec![
            proc(10, "dota2.exe", Some(r"D:\Games\dota2.exe")),
            proc(
                42,
                "FortniteClient.exe",
                Some(r"D:\Games\FortniteClient.exe"),
            ),
        ];
        let events = watcher.poll(&procs, t0 + Duration::from_secs(5));
        // Dota найдена; Fortnite — только чужая копия 42, ещё ищем.
        assert_eq!(events.len(), 1);
        assert!(
            matches!(&events[0], WatchEvent::Found { profile_id, game_id, pid: 10, .. }
            if profile_id == "profile-a" && game_id == "steam:570")
        );

        // Наша копия Fortnite появилась через минуту.
        let procs = vec![
            proc(10, "dota2.exe", Some(r"D:\Games\dota2.exe")),
            proc(
                43,
                "FortniteClient.exe",
                Some(r"D:\Games\FortniteClient.exe"),
            ),
        ];
        let events = watcher.poll(&procs, t0 + Duration::from_secs(60));
        assert_eq!(events.len(), 1);
        assert!(
            matches!(&events[0], WatchEvent::Found { profile_id, pid: 43, .. }
            if profile_id == "profile-b")
        );

        // Dota завершилась через час после обнаружения.
        let procs = vec![proc(
            43,
            "FortniteClient.exe",
            Some(r"D:\Games\FortniteClient.exe"),
        )];
        let events = watcher.poll(&procs, t0 + Duration::from_secs(3605));
        assert_eq!(events.len(), 1);
        let finished = events.iter().find_map(|e| match e {
            WatchEvent::Finished {
                profile_id,
                game_id,
                secs,
                ..
            } => Some((profile_id.clone(), game_id.clone(), *secs)),
            _ => None,
        });
        assert_eq!(
            finished,
            Some(("profile-a".into(), "steam:570".into(), 3600))
        );
        // Fortnite всё ещё наблюдается своим профилем.
        assert_eq!(watcher.len(), 1);
        assert!(watcher.is_watching("epic:fortnite"));

        // Fortnite завершилась — время профилю B.
        let events = watcher.poll(&[], t0 + Duration::from_secs(3660));
        assert!(
            matches!(&events[0], WatchEvent::Finished { profile_id, secs, .. }
            if profile_id == "profile-b" && *secs == 3600)
        );
        assert!(watcher.is_empty());

        // Не появившийся процесс — NotFound после таймаута.
        assert!(watcher.add(
            "profile-a".into(),
            "steam:730".into(),
            "CS2".into(),
            r"D:\Games\cs2.exe".into(),
            vec![],
            t0,
        ));
        let events = watcher.poll(&[], t0 + DETACHED_FIND_TIMEOUT + Duration::from_secs(1));
        assert!(
            matches!(&events[0], WatchEvent::NotFound { game_id, .. } if game_id == "steam:730")
        );
        assert!(watcher.is_empty());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn lists_own_process_on_linux() {
        let processes = list_processes();
        assert!(process_alive(&processes, std::process::id()));
    }
}
