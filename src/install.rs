//! Установка ярлыков на Windows.
//!
//! Готовый exe из GitHub Actions — это один файл без установщика,
//! поэтому при первом запуске PlayDeck сам копирует себя в
//! `%LOCALAPPDATA%\Programs\PlayDeck` и создаёт ярлыки на рабочем
//! столе и в меню «Пуск» (через COM WScript.Shell из PowerShell).
//! Повторно — кнопкой «Создать ярлыки» в настройках.
//! Для классической установки есть `installer/playdeck.iss` (Inno Setup).

use crate::model::Library;

/// Первый запуск: тихо установиться и вернуть текст тоста, если получилось.
pub fn first_run_install() -> Option<String> {
    let marker = Library::config_dir().join("installed.marker");
    if marker.exists() {
        return None;
    }
    let result = install();
    if result.is_ok() {
        let _ = std::fs::create_dir_all(Library::config_dir());
        let _ = std::fs::write(&marker, "ok");
        Some("PlayDeck установлен: ярлыки на рабочем столе и в меню «Пуск»".into())
    } else {
        None
    }
}

/// Принудительная установка/обновление ярлыков из настроек.
pub fn install_now() -> Result<String, String> {
    install().map(|_| "Ярлыки созданы: рабочий стол и меню «Пуск»".into())
}

#[cfg(windows)]
fn install() -> Result<(), String> {
    use std::path::PathBuf;
    use std::process::Command;

    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let install_dir = dirs::data_local_dir()
        .ok_or("нет папки LocalAppData")?
        .join("Programs")
        .join("PlayDeck");
    std::fs::create_dir_all(&install_dir).map_err(|e| e.to_string())?;
    let target = install_dir.join("playdeck.exe");
    if exe != target {
        // Если старая копия запущена, перезапись может не удасться —
        // тогда ярлык всё равно укажет на существующий exe.
        let _ = std::fs::copy(&exe, &target);
    }
    let target = if target.exists() { target } else { exe };

    let mut shortcut_dirs: Vec<PathBuf> = Vec::new();
    if let Some(desktop) = dirs::desktop_dir() {
        shortcut_dirs.push(desktop);
    }
    if let Some(appdata) = dirs::config_dir() {
        shortcut_dirs.push(
            appdata
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }

    let esc = |p: &PathBuf| p.display().to_string().replace('\'', "''");
    for dir in shortcut_dirs {
        let _ = std::fs::create_dir_all(&dir);
        let link = dir.join("PlayDeck.lnk");
        let script = format!(
            "$s = (New-Object -ComObject WScript.Shell).CreateShortcut('{link}'); \
             $s.TargetPath = '{target}'; \
             $s.WorkingDirectory = '{workdir}'; \
             $s.IconLocation = '{target},0'; \
             $s.Description = 'PlayDeck — твоя приставка'; \
             $s.Save()",
            link = esc(&link),
            target = esc(&target),
            workdir = esc(&install_dir),
        );
        let status = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err("не удалось создать ярлык".into());
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn install() -> Result<(), String> {
    Err("ярлыки создаются только на Windows".into())
}
