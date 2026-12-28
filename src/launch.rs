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
    /// Момент последнего запуска ЛЮБОЙ игры: защита глобальная,
    /// а не только от той же игры. Залипший/повторный Confirm при
    /// листании открывал игры подряд — каждая следующая была
    /// «другой» и per-game кулдаун её не останавливал.
    last_any_launch_ms: Option<u64>,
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
            return Err("err_already_running".into());
        }
        // Пока какая-то игра запущена, другую не запускаем:
        // приставка играет в одну игру, а повторный Confirm при
        // листании не должен открывать библиотеку подряд.
        if !self.running.is_empty() {
            return Err("err_already_running".into());
        }
        if let Some(&last) = self.last_launch_ms.get(game_id) {
            if now_ms.saturating_sub(last) < RELAUNCH_COOLDOWN_MS {
                return Err("err_already_launching".into());
            }
        }
        // Глобальный кулдаун: detached-игра (Steam/браузер) ещё
        // не помечена running, а Confirm уже может повториться.
        if let Some(last) = self.last_any_launch_ms {
            if now_ms.saturating_sub(last) < RELAUNCH_COOLDOWN_MS {
                return Err("err_already_launching".into());
            }
        }
        self.last_launch_ms.insert(game_id.to_string(), now_ms);
        self.last_any_launch_ms = Some(now_ms);
        Ok(())
    }

    pub fn mark_running(&mut self, game_id: &str) {
        self.running.insert(game_id.to_string());
    }

    pub fn mark_finished(&mut self, game_id: &str) {
        self.running.remove(game_id);
        // Кулдауны НЕ сбрасываем: detached-наблюдатель может
        // принять сплэш/лаунчер игры за саму игру, тот выйдет
        // через секунду, и сброс кулдауна открывал окно, в
        // которое остаточный Confirm запускал вторую игру во
        // время анимации запуска первой. Кулдаун истекает сам
        // через RELAUNCH_COOLDOWN_MS от запуска; честно
        // поигравший дольше него ничего не заметит.
    }

    /// Идёт ли запуск/игра прямо сейчас (для защёлки ввода).
    pub fn is_busy(&self, now_ms: u64) -> bool {
        !self.running.is_empty()
            || self
                .last_any_launch_ms
                .map(|last| now_ms.saturating_sub(last) < RELAUNCH_COOLDOWN_MS)
                .unwrap_or(false)
    }
}

/// Допустимые схемы для браузерных игр и внешних ссылок.
pub fn validate_web_url(url: &str) -> Result<(), String> {
    let lower = url.trim().to_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        Ok(())
    } else {
        Err("err_url_scheme".into())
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
                open_path_str(&target)?;
                Ok(Launched::Detached)
            } else if lower.ends_with(".html") || lower.ends_with(".htm") {
                open_browser_app(&file_url(&target))?;
                Ok(Launched::Detached)
            } else {
                let child = Command::new(&target)
                    .args(&game.extra.launch_args)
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

/// Разобрать строку параметров запуска в аргументы, уважая
/// кавычки: `-windowed -name "My Game"` -> три аргумента.
pub fn split_args(text: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut has_current = false;
    for ch in text.chars() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                has_current = true;
            }
            c if c.is_whitespace() && !in_quotes => {
                if has_current {
                    args.push(std::mem::take(&mut current));
                    has_current = false;
                }
            }
            c => {
                current.push(c);
                has_current = true;
            }
        }
    }
    if has_current {
        args.push(current);
    }
    args
}

// ---------------------------------------------------------------------------
// Безопасность запуска: подтверждение первого запуска вручную
// добавленной игры и вопрос при запуске из временных папок.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchConfirmReason {
    /// Игра добавлена вручную и ещё ни разу не запускалась:
    /// покажем полный путь/URL и спросим один раз.
    FirstLaunch,
    /// Файл лежит во временной папке: спрашиваем при каждом
    /// запуске — оттуда часто запускается случайно скачанное.
    TempFolder,
}

/// Лежит ли путь во временной папке: компонент temp/tmp в пути
/// или префикс одной из системных временных папок.
pub fn is_temp_path(path: &str, temp_dirs: &[String]) -> bool {
    let normalized = path.replace('\\', "/").to_lowercase();
    for dir in temp_dirs {
        let dir = dir.replace('\\', "/").to_lowercase();
        let dir = dir.trim_end_matches('/');
        if !dir.is_empty() && (normalized == dir || normalized.starts_with(&format!("{dir}/"))) {
            return true;
        }
    }
    normalized
        .split('/')
        .any(|part| part == "temp" || part == "tmp")
}

/// Системные временные папки текущей машины.
pub fn system_temp_dirs() -> Vec<String> {
    let mut dirs = vec![std::env::temp_dir().display().to_string()];
    for var in ["TEMP", "TMP", "TMPDIR"] {
        if let Ok(value) = std::env::var(var) {
            if !value.trim().is_empty() {
                dirs.push(value);
            }
        }
    }
    dirs
}

/// Нужно ли подтверждение перед запуском этой игры.
pub fn launch_confirmation(game: &Game, temp_dirs: &[String]) -> Option<LaunchConfirmReason> {
    // Временная папка — вопрос всегда, даже для импортированных
    // игр и уже подтверждённых: файл мог подмениться.
    if let Some(target) = &game.target {
        let is_url = target.starts_with("http://") || target.starts_with("https://");
        if !is_url && is_temp_path(target, temp_dirs) {
            return Some(LaunchConfirmReason::TempFolder);
        }
    }
    // Первый запуск вручную добавленной игры. Уже запускавшиеся
    // (launch_count > 0, в том числе до появления этой защиты)
    // повторно не спрашиваем.
    let manual = matches!(game.source, Source::Local | Source::Browser);
    if manual && !game.trusted && game.launch_count == 0 {
        return Some(LaunchConfirmReason::FirstLaunch);
    }
    None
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

/// Открыть папку/файл в файловом менеджере ОС.
pub fn open_path(path: &std::path::Path) -> Result<(), String> {
    open_path_str(&path.display().to_string())
}

fn open_path_str(path: &str) -> Result<(), String> {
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
        // Другая игра сразу следом — тоже отказ: защита
        // глобальная, залипший Confirm не открывает игры подряд.
        assert!(guard.try_acquire("steam:730", 1_500).is_err());
        // После кулдауна снова можно.
        assert!(guard
            .try_acquire("steam:570", 1_000 + RELAUNCH_COOLDOWN_MS)
            .is_ok());
        // Живой процесс блокирует запуск до завершения.
        guard.mark_running("local:/games/a.exe");
        assert!(guard.try_acquire("local:/games/a.exe", 999_999).is_err());
        // Пока игра запущена, другая тоже не запустится.
        assert!(guard.try_acquire("steam:730", 999_999).is_err());
        guard.mark_finished("local:/games/a.exe");
        assert!(guard.try_acquire("local:/games/a.exe", 999_999).is_ok());
        // Сплэш/лаунчер detached-игры вышел через секунду после
        // запуска: завершение НЕ сбрасывает кулдаун, вторая игра
        // во время анимации запуска не стартует.
        let mut guard = LaunchGuard::new();
        assert!(guard.try_acquire("steam:570", 1_000).is_ok());
        guard.mark_running("steam:570");
        guard.mark_finished("steam:570");
        assert!(guard.try_acquire("steam:730", 2_000).is_err());
        assert!(guard.is_busy(2_000));
        assert!(!guard.is_busy(1_000 + RELAUNCH_COOLDOWN_MS));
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

    #[test]
    fn split_args_respects_quotes() {
        assert_eq!(
            split_args(r#"-windowed -name "My Game" +map de_dust2"#),
            vec!["-windowed", "-name", "My Game", "+map", "de_dust2"]
        );
        assert!(split_args("").is_empty());
        assert_eq!(split_args("  -a   -b "), vec!["-a", "-b"]);
    }

    #[test]
    fn launch_confirmation_rules() {
        let temp_dirs = vec![r"C:\Users\Bo\AppData\Local\Temp".to_string()];
        // Вручную добавленная, ещё не запускалась — спросить один раз.
        let mut game = Game::local(std::path::PathBuf::from(r"C:\Games\cool.exe"));
        assert_eq!(
            launch_confirmation(&game, &temp_dirs),
            Some(LaunchConfirmReason::FirstLaunch)
        );
        game.trusted = true;
        assert_eq!(launch_confirmation(&game, &temp_dirs), None);
        // Уже запускавшаяся до появления защиты — не спрашиваем.
        let mut old = Game::local(std::path::PathBuf::from(r"C:\Games\old.exe"));
        old.launch_count = 3;
        assert_eq!(launch_confirmation(&old, &temp_dirs), None);
        // Временная папка — спрашиваем всегда, даже доверенную.
        let mut temp_game = Game::local(std::path::PathBuf::from(
            r"C:\Users\Bo\AppData\Local\Temp\x.exe",
        ));
        temp_game.trusted = true;
        temp_game.launch_count = 5;
        assert_eq!(
            launch_confirmation(&temp_game, &temp_dirs),
            Some(LaunchConfirmReason::TempFolder)
        );
        assert!(is_temp_path("/tmp/game/run.sh", &[]));
        assert!(!is_temp_path(r"C:\Games\Temperature\game.exe", &temp_dirs));
        // Импортированная Steam-игра подтверждения не требует.
        let steam = Game::steam(570, "Dota 2".into());
        assert_eq!(launch_confirmation(&steam, &temp_dirs), None);
        // Браузерная вручную — первый запуск подтверждаем по URL.
        let browser = Game::browser("https://example.com".into(), None);
        assert_eq!(
            launch_confirmation(&browser, &temp_dirs),
            Some(LaunchConfirmReason::FirstLaunch)
        );
    }
}
