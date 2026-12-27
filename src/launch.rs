//! Launching games: Steam protocol, local executables/shortcuts,
//! browser games in an app-mode window when possible.

use crate::model::{Game, Source};
use std::process::{Child, Command};

pub enum Launched {
    /// A child process we can watch (local exe) for playtime tracking.
    Process(Child),
    /// Handed off to Steam / the browser; no process to watch.
    Detached,
}

pub fn launch(game: &Game) -> Result<Launched, String> {
    match game.source {
        Source::Steam => {
            let appid = game.appid.ok_or("У игры нет Steam appid")?;
            open_url(&format!("steam://rungameid/{appid}"))?;
            Ok(Launched::Detached)
        }
        Source::Local => {
            let target = game.target.clone().ok_or("У игры нет пути")?;
            let lower = target.to_lowercase();
            if lower.ends_with(".lnk") || lower.ends_with(".url") {
                open_path(&target)?;
                Ok(Launched::Detached)
            } else if lower.ends_with(".html") || lower.ends_with(".htm") {
                open_browser_app(&format!("file:///{target}"))?;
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
            open_browser_app(&url)?;
            Ok(Launched::Detached)
        }
    }
}

/// Open a URL with the OS handler (steam://, https://, ...).
pub fn open_url(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(url)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn open_path(path: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        Command::new("cmd")
            .args(["/C", "start", "", path])
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        open_url(path)
    }
}

/// Browser games feel like console games in a chromeless app window.
/// Edge ships with Windows; Chrome is the fallback; otherwise the
/// default browser. (v0.1 limitation: not an embedded webview.)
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
