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

/// Жив ли процесс с этим pid в свежем списке.
pub fn process_alive(processes: &[ProcInfo], pid: u32) -> bool {
    processes.iter().any(|p| p.pid == pid)
}

/// Список процессов ОС. Windows — Toolhelp32 snapshot (+ путь через
/// QueryFullProcessImageNameW, где разрешено), Linux — /proc.
pub fn list_processes() -> Vec<ProcInfo> {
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
            out.push(ProcInfo {
                pid,
                exe_name,
                exe_path,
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

    #[cfg(target_os = "linux")]
    #[test]
    fn lists_own_process_on_linux() {
        let processes = list_processes();
        assert!(process_alive(&processes, std::process::id()));
    }
}
