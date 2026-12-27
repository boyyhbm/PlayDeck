//! Launching games: Steam protocol, local executables/shortcuts,
//! browser games in an app-mode window when possible.
//!
//! URL и пути открываются через ShellExecuteW (Windows), а не через
//! `cmd /C start`: адреса с `&`, пробелами и прочими спецсимволами
//! не ломаются и не превращаются в команды оболочки.

use crate::model::{Game, Source};
use std::collections::HashMap;
use std::process::{Child, Command};

pub enum Launched {
    /// A child process we can watch (local exe) for playtime tracking.
    Process(Child),
    /// Handed off to Steam / the browser; no process to watch.
    Detached,
}

/// Защита от двойного запуска: повторный Confirm/Enter/клик по той же
/// игре, пока она запускается или уже запущена, игнорируется.
#[derive(Default)]
pub struct LaunchGuard {
    /// id игры -> момент последнего запуска (мс, монотонные часы вызывающего).
    last_launch_ms: HashMap<String, u64>,
    /// Игры с живым дочерним процессом.
    running: std::collections::HashSet<String>,
}

/// Сколько миллисекунд после запуска той же игры повторный запуск
/// считается случайным дублем (Steam/браузеру нужно время открыться).
pub const RELAUNCH_COOLDOWN_MS: u64 = 10_000;

impl LaunchGuard {
    pub fn new() -> Self {
        Self::default()
    }

    /// Можно ли запускать игру сейчас; если да — помечает запуск.
    pub fn try_acquire(&mut self, game_id: &str, now_ms: u64) -> Result<(), String> {
        if self.running.contains(game_id) {
            return Err("Игра уже запущена".into());
        }
        if let Some(&last) = self.last_launch_ms.get(game_id) {
            if now_ms.saturating_sub(last) < RELAUNCH_COOLDOWN_MS {
                return Err("Игра уже запускается".into());
            }
        }
        self.last_launch_ms.insert(game_id.to_string(), now_ms);
        Ok(())
    }

    pub fn mark_running(&mut self, game_id: &str) {
        self.running.insert(game_id.to_string());
    }

    pub fn mark_finished(&mut self, game_id: &str) {
        self.running.remove(game_id);
        // После честного завершения кулдаун не нужен.
        self.last_launch_ms.remove(game_id);
    }
}

/// Допустимые схемы для браузерных игр и внешних ссылок.
pub fn validate_web_url(url: &str) -> Result<(), String> {
    let lower = url.trim().to_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        Ok(())
    } else {
        Err("Ссылка должна начинаться с https:// или http://".into())
    }
}

/// Локальный путь -> корректный file:// URL (пробелы, #, & и кириллица
/// в пути экранируются, иначе браузер откроет не тот файл).
pub fn file_url(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    let mut out = String::from("file:///");
    for (i, segment) in normalized.trim_start_matches('/').split('/').enumerate() {
        if i > 0 {
            out.push('/');
        }
        for b in segment.bytes() {
            match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b':' => {
                    out.push(b as char)
                }
                _ => out.push_str(&format!("%{b:02X}")),
            }
        }
    }
    out
}

pub fn launch(game: &Game) -> Result<Launched, String> {
    // URI запуска (Epic launcher, не-Steam ярлык Steam) имеет приоритет:
    // лаунчер сам разберётся с обновлениями и DRM.
    if let Some(uri) = &game.launch_uri {
        open_url(uri)?;
        return Ok(Launched::Detached);
    }
    match game.source {
        Source::Steam | Source::SteamShortcut => {
            let appid = game.appid.ok_or("У игры нет Steam appid")?;
            open_url(&format!("steam://rungameid/{appid}"))?;
            Ok(Launched::Detached)
        }
        Source::Local | Source::Epic | Source::Gog | Source::Xbox => {
            let target = game.target.clone().ok_or("У игры нет пути")?;
            let lower = target.to_lowercase();
            if lower.ends_with(".lnk") || lower.ends_with(".url") || lower.ends_with(".bat") {
                open_path(&target)?;
                Ok(Launched::Detached)
            } else if lower.ends_with(".html") || lower.ends_with(".htm") {
                open_browser_app(&file_url(&target))?;
                Ok(Launched::Detached)
            } else {
                let child = Command::new(&target)
                    .current_dir(
                        std::path::Path::new(&target)
                            .parent()
                            .unwrap_or(std::path::Path::new(".")),
                    )
                    .spawn()
                    .map_err(|e| format!("Не удалось запустить {target}: {e}"))?;
                Ok(Launched::Process(child))
            }
        }
        Source::Browser => {
            let url = game.target.clone().ok_or("У игры нет URL")?;
            validate_web_url(&url)?;
            open_browser_app(url.trim())?;
            Ok(Launched::Detached)
        }
    }
}

/// Открыть папку игры в файловом менеджере. На Windows — Explorer
/// с выделением exe, если он известен.
pub fn open_folder(game: &Game) -> Result<(), String> {
    let dir = game
        .install_dir
        .clone()
        .or_else(|| {
            game.target
                .as_deref()
                .and_then(|t| std::path::Path::new(t).parent().map(|p| p.to_path_buf()))
        })
        .ok_or("У игры нет папки на диске")?;
    #[cfg(windows)]
    {
        if let Some(target) = &game.target {
            if std::path::Path::new(target).exists() {
                return Command::new("explorer")
                    .arg(format!("/select,{target}"))
                    .spawn()
                    .map(|_| ())
                    .map_err(|e| e.to_string());
            }
        }
        shell_execute(&dir.display().to_string())
    }
    #[cfg(not(windows))]
    {
        open_url(&dir.display().to_string())
    }
}

/// Open a URL with the OS handler (steam://, https://, ...).
/// На Windows — ShellExecuteW: URL передаётся одним аргументом,
/// `&` и прочие спецсимволы не интерпретируются оболочкой.
pub fn open_url(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        shell_execute(url)
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

fn open_path(path: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        shell_execute(path)
    }
    #[cfg(not(windows))]
    {
        open_url(path)
    }
}

#[cfg(windows)]
fn shell_execute(target: &str) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: *mut std::ffi::c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show_cmd: i32,
        ) -> isize;
    }
    let wide = |s: &str| {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect::<Vec<u16>>()
    };
    let operation = wide("open");
    let file = wide(target);
    // SW_SHOWNORMAL = 1. Возврат > 32 — успех (документация ShellExecute).
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    };
    if result > 32 {
        Ok(())
    } else {
        Err(format!("Не удалось открыть {target} (код {result})"))
    }
}

/// Browser games feel like console games in a chromeless app window.
/// Edge ships with Windows; Chrome is the fallback; otherwise the
/// default browser. URL передаётся одним аргументом --app=<url>,
/// поэтому `&` в адресе безопасен.
fn open_browser_app(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        let candidates = [
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
        ];
        for exe in candidates {
            if std::path::Path::new(exe).exists() {
                Command::new(exe)
                    .args([format!("--app={url}"), "--start-maximized".into()])
                    .spawn()
                    .map_err(|e| e.to_string())?;
                return Ok(());
            }
        }
    }
    open_url(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_guard_blocks_double_launch() {
        let mut guard = LaunchGuard::new();
        assert!(guard.try_acquire("steam:570", 1_000).is_ok());
        // Повторный запуск в кулдауне — отказ.
        assert!(guard.try_acquire("steam:570", 1_500).is_err());
        // Другая игра запускается свободно.
        assert!(guard.try_acquire("steam:730", 1_500).is_ok());
        // После кулдауна снова можно.
        assert!(guard
            .try_acquire("steam:570", 1_000 + RELAUNCH_COOLDOWN_MS)
            .is_ok());
        // Живой процесс блокирует запуск до завершения.
        guard.mark_running("local:/games/a.exe");
        assert!(guard.try_acquire("local:/games/a.exe", 999_999).is_err());
        guard.mark_finished("local:/games/a.exe");
        assert!(guard.try_acquire("local:/games/a.exe", 999_999).is_ok());
    }

    #[test]
    fn web_url_validation_and_file_url_escaping() {
        assert!(validate_web_url("https://example.com/play?a=1&b=2").is_ok());
        assert!(validate_web_url("http://example.com").is_ok());
        assert!(validate_web_url("file:///etc/passwd").is_err());
        assert!(validate_web_url("javascript:alert(1)").is_err());
        assert_eq!(
            file_url(r"C:\Games\My Game & Co\index #1.html"),
            "file:///C:/Games/My%20Game%20%26%20Co/index%20%231.html"
        );
        assert_eq!(
            file_url("/home/user/game.html"),
            "file:///home/user/game.html"
        );
    }
}
