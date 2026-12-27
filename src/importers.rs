//! Импорт игр из Epic Games, GOG и Xbox app из локальных
//! манифестов/реестра, без аккаунтов и сети.
//!
//! Ограничения (честно):
//! - Epic: читаются манифесты `*.item` из
//!   `%ProgramData%\Epic\EpicGamesLauncher\Data\Manifests`.
//!   DLC без исполняемого файла пропускаются. Запуск — через
//!   `com.epicgames.launcher://apps/<AppName>?action=launch`.
//! - GOG: реестр `HKLM\SOFTWARE\WOW6432Node\GOG.com\Games`
//!   (и 64-битная ветка). Игры, установленные без GOG Galaxy и без
//!   записи в реестре, не найдутся — их можно добавить вручную.
//! - Xbox: сканируются папки `XboxGames` на дисках C:–F: (место
//!   установки Xbox app по умолчанию). Игры из Microsoft Store в
//!   `WindowsApps` недоступны без прав и не импортируются.
//! - На Linux/macOS этих источников нет: скан возвращает `None`,
//!   и библиотека не трогается.

use crate::model::{Game, Source};
use std::path::{Path, PathBuf};

// --- Epic Games -----------------------------------------------------------

/// Одна игра из манифеста Epic (`*.item`, JSON).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn game_from_epic_manifest(text: &str) -> Option<Game> {
    let json: serde_json::Value = serde_json::from_str(text).ok()?;
    let display_name = json["DisplayName"].as_str()?.trim().to_string();
    let app_name = json["AppName"].as_str()?.trim().to_string();
    if display_name.is_empty() || app_name.is_empty() {
        return None;
    }
    // DLC и дополнения не имеют собственного исполняемого файла.
    let launch_exe = json["LaunchExecutable"].as_str().unwrap_or("").trim();
    if launch_exe.is_empty() {
        return None;
    }
    let install_location = json["InstallLocation"].as_str().unwrap_or("").trim();
    let catalog_id = json["CatalogItemId"].as_str().unwrap_or(&app_name);
    let mut game = Game::imported(Source::Epic, catalog_id, display_name);
    if !install_location.is_empty() {
        game.install_dir = Some(PathBuf::from(install_location));
        game.target = Some(
            PathBuf::from(install_location)
                .join(launch_exe)
                .display()
                .to_string(),
        );
    }
    game.launch_uri = Some(format!(
        "com.epicgames.launcher://apps/{}?action=launch&silent=true",
        url_encode_segment(&app_name)
    ));
    game.size_on_disk = json["InstallSize"].as_u64().filter(|&s| s > 0);
    // Параметры запуска из манифеста: при запуске через Epic
    // лаунчер применит их сам, PlayDeck показывает их в меню игры
    // и не дублирует. Незавершённая установка честно помечается.
    // Время в игре и статус облака Epic локально в манифесте не
    // хранит — они остаются None, а не выдумываются; время в игре
    // PlayDeck считает сам по процессу (см. proc_watch).
    if let Some(command) = json["LaunchCommand"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        game.extra.launch_options = Some(command.to_string());
        game.extra.launch_args = crate::launch::split_args(command);
    }
    if json["bIsIncompleteInstall"].as_bool().unwrap_or(false) {
        game.extra.install_incomplete = true;
    }
    Some(game)
}

/// `None` — папки манифестов нет (Epic не установлен), библиотеку
/// трогать нельзя. `Some(vec![])` — Epic есть, игр нет.
pub fn scan_epic() -> Option<Vec<Game>> {
    #[cfg(windows)]
    {
        let program_data = std::env::var_os("ProgramData")?;
        let manifests = PathBuf::from(program_data)
            .join("Epic")
            .join("EpicGamesLauncher")
            .join("Data")
            .join("Manifests");
        scan_epic_dir(&manifests)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn scan_epic_dir(manifests: &Path) -> Option<Vec<Game>> {
    let entries = std::fs::read_dir(manifests).ok()?;
    let mut games = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().map(|e| e == "item").unwrap_or(false) {
            if let Ok(text) = std::fs::read_to_string(&path) {
                if let Some(game) = game_from_epic_manifest(&text) {
                    games.push(game);
                }
            }
        }
    }
    games.sort_by_key(|a| a.title.to_lowercase());
    games.dedup_by(|a, b| a.id == b.id);
    Some(games)
}

/// Percent-encoding одного сегмента URI (AppName может содержать пробелы).
fn url_encode_segment(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

// --- GOG ------------------------------------------------------------------

/// Игра GOG из значений реестра одной ветки
/// `HKLM\SOFTWARE\WOW6432Node\GOG.com\Games\<gameID>`.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn game_from_gog_values(
    game_id: &str,
    name: Option<&str>,
    exe: Option<&str>,
    path: Option<&str>,
) -> Option<Game> {
    let name = name?.trim();
    if name.is_empty() || game_id.trim().is_empty() {
        return None;
    }
    let mut game = Game::imported(Source::Gog, game_id.trim(), name.to_string());
    game.target = exe
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            path.map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        });
    game.install_dir = path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            game.target
                .as_deref()
                .and_then(|t| Path::new(t).parent().map(Path::to_path_buf))
        });
    Some(game)
}

/// `None` — ветки реестра GOG нет, библиотеку трогать нельзя.
pub fn scan_gog() -> Option<Vec<Game>> {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        use winreg::RegKey;
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let mut found_any_key = false;
        let mut games = Vec::new();
        for branch in [
            r"SOFTWARE\WOW6432Node\GOG.com\Games",
            r"SOFTWARE\GOG.com\Games",
        ] {
            let Ok(key) = hklm.open_subkey(branch) else {
                continue;
            };
            found_any_key = true;
            for sub_name in key.enum_keys().flatten() {
                let Ok(sub) = key.open_subkey(&sub_name) else {
                    continue;
                };
                let name: Option<String> = sub.get_value("gameName").ok();
                let exe: Option<String> = sub.get_value("exe").ok();
                let path: Option<String> = sub.get_value("path").ok();
                let game_id: Option<String> = sub.get_value("gameID").ok();
                if let Some(game) = game_from_gog_values(
                    game_id.as_deref().unwrap_or(&sub_name),
                    name.as_deref(),
                    exe.as_deref(),
                    path.as_deref(),
                ) {
                    games.push(game);
                }
            }
        }
        if !found_any_key {
            return None;
        }
        games.sort_by_key(|a| a.title.to_lowercase());
        games.dedup_by(|a, b| a.id == b.id);
        Some(games)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

// --- Xbox app -------------------------------------------------------------

/// Выбрать исполняемый файл игры Xbox из списка exe в папке Content:
/// самый крупный, но не служебные (GamingServices, crashpad и т.п.).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn pick_xbox_exe(candidates: &[(PathBuf, u64)]) -> Option<PathBuf> {
    const SKIP: [&str; 6] = [
        "gamingservices",
        "crashpad",
        "vcredist",
        "dxsetup",
        "unins",
        "setup",
    ];
    candidates
        .iter()
        .filter(|(path, _)| {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            !SKIP.iter().any(|s| name.contains(s))
        })
        .max_by_key(|(_, size)| *size)
        .map(|(path, _)| path.clone())
}

/// Игра Xbox из папки вида `<диск>:\XboxGames\<Название>\Content`.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn game_from_xbox_folder(folder_name: &str, content_dir: &Path) -> Option<Game> {
    let title = folder_name.trim();
    if title.is_empty() {
        return None;
    }
    let mut candidates: Vec<(PathBuf, u64)> = Vec::new();
    collect_exes(content_dir, 0, &mut candidates);
    let exe = pick_xbox_exe(&candidates)?;
    let mut game = Game::imported(Source::Xbox, &title.to_lowercase(), title.to_string());
    game.target = Some(exe.display().to_string());
    game.install_dir = Some(content_dir.to_path_buf());
    Some(game)
}

#[cfg_attr(not(windows), allow(dead_code))]
fn collect_exes(dir: &Path, depth: usize, out: &mut Vec<(PathBuf, u64)>) {
    if depth > 2 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_exes(&path, depth + 1, out);
        } else if path
            .extension()
            .map(|e| e.to_string_lossy().eq_ignore_ascii_case("exe"))
            .unwrap_or(false)
        {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            out.push((path, size));
        }
    }
}

/// `None` — ни одной папки XboxGames нет, библиотеку трогать нельзя.
pub fn scan_xbox() -> Option<Vec<Game>> {
    #[cfg(windows)]
    {
        let mut found_root = false;
        let mut games = Vec::new();
        for drive in ["C", "D", "E", "F"] {
            let root = PathBuf::from(format!(r"{drive}:\XboxGames"));
            let Ok(entries) = std::fs::read_dir(&root) else {
                continue;
            };
            found_root = true;
            for entry in entries.flatten() {
                let dir = entry.path();
                if !dir.is_dir() {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().into_owned();
                let content = dir.join("Content");
                let scan_dir = if content.is_dir() { content } else { dir };
                if let Some(game) = game_from_xbox_folder(&name, &scan_dir) {
                    games.push(game);
                }
            }
        }
        if !found_root {
            return None;
        }
        games.sort_by_key(|a| a.title.to_lowercase());
        games.dedup_by(|a, b| a.id == b.id);
        Some(games)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPIC_MANIFEST: &str = r#"{
        "FormatVersion": 0,
        "bIsIncompleteInstall": false,
        "LaunchExecutable": "FortniteGame/Binaries/Win64/FortniteClient-Win64-Shipping.exe",
        "DisplayName": "Fortnite",
        "InstallLocation": "C:\\Program Files\\Epic Games\\Fortnite",
        "InstallSize": 45000000000,
        "AppName": "Fortnite",
        "CatalogItemId": "4fe75bbc5a674f4f9b356b5c90567da5",
        "LaunchCommand": "-windowed -name \"My Hero\"",
        "bIsIncompleteInstall": false
    }"#;

    #[test]
    fn parses_epic_manifest_and_skips_dlc() {
        let game = game_from_epic_manifest(EPIC_MANIFEST).expect("game");
        assert_eq!(game.title, "Fortnite");
        assert_eq!(game.source, Source::Epic);
        assert_eq!(game.id, "epic:4fe75bbc5a674f4f9b356b5c90567da5");
        assert_eq!(
            game.launch_uri.as_deref(),
            Some("com.epicgames.launcher://apps/Fortnite?action=launch&silent=true")
        );
        assert!(game
            .target
            .unwrap()
            .ends_with("FortniteClient-Win64-Shipping.exe"));
        assert_eq!(game.size_on_disk, Some(45000000000));
        assert_eq!(
            game.extra.launch_args,
            vec!["-windowed", "-name", "My Hero"]
        );
        assert!(!game.extra.install_incomplete);
        // Незавершённая установка помечается.
        let incomplete = EPIC_MANIFEST.replace(
            "\"bIsIncompleteInstall\": false",
            "\"bIsIncompleteInstall\": true",
        );
        assert!(
            game_from_epic_manifest(&incomplete)
                .unwrap()
                .extra
                .install_incomplete
        );
        // DLC без LaunchExecutable пропускается.
        let dlc = EPIC_MANIFEST.replace(
            "FortniteGame/Binaries/Win64/FortniteClient-Win64-Shipping.exe",
            "",
        );
        assert!(game_from_epic_manifest(&dlc).is_none());
        assert!(game_from_epic_manifest("не json").is_none());
    }

    #[test]
    fn parses_gog_registry_values() {
        let game = game_from_gog_values(
            "1207658930",
            Some("The Witcher 3: Wild Hunt"),
            Some(r"C:\GOG Games\The Witcher 3\bin\x64\witcher3.exe"),
            Some(r"C:\GOG Games\The Witcher 3"),
        )
        .expect("game");
        assert_eq!(game.id, "gog:1207658930");
        assert_eq!(game.source, Source::Gog);
        assert_eq!(
            game.install_dir.as_deref(),
            Some(Path::new(r"C:\GOG Games\The Witcher 3"))
        );
        assert!(game_from_gog_values("1", None, Some("x.exe"), None).is_none());
        assert!(game_from_gog_values("", Some("Game"), None, None).is_none());
    }

    #[test]
    fn picks_largest_non_service_xbox_exe() {
        let candidates = vec![
            (
                PathBuf::from(r"C:\XboxGames\Halo\Content\GamingServices.exe"),
                900_000_000,
            ),
            (
                PathBuf::from(r"C:\XboxGames\Halo\Content\crashpad_handler.exe"),
                5_000_000,
            ),
            (
                PathBuf::from(r"C:\XboxGames\Halo\Content\HaloInfinite.exe"),
                80_000_000,
            ),
            (
                PathBuf::from(r"C:\XboxGames\Halo\Content\launcher.exe"),
                1_000_000,
            ),
        ];
        assert_eq!(
            pick_xbox_exe(&candidates),
            Some(PathBuf::from(r"C:\XboxGames\Halo\Content\HaloInfinite.exe"))
        );
        assert!(pick_xbox_exe(&[]).is_none());
    }
}
