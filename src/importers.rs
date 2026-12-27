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

use crate::model::{Game, ScanOutcome, Source};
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

/// Скан Epic с контрактом частичности (B1): нечитаемый или битый
/// манифест — `Partial` (найденное добавляем, удаления не делаем),
/// папки манифестов нет — `NotFound`. DLC без exe — не частичность,
/// а нормальный пропуск. Игра на отключённом диске остаётся в
/// манифестах, поэтому сама по себе частичности не создаёт.
pub fn scan_epic_outcome() -> ScanOutcome {
    #[cfg(windows)]
    {
        let Some(program_data) = std::env::var_os("ProgramData") else {
            return ScanOutcome::NotFound;
        };
        let manifests = PathBuf::from(program_data)
            .join("Epic")
            .join("EpicGamesLauncher")
            .join("Data")
            .join("Manifests");
        scan_epic_dir(&manifests)
    }
    #[cfg(not(windows))]
    {
        ScanOutcome::NotFound
    }
}

/// Совместимость со старым контрактом `Option<Vec<Game>>`.
#[allow(dead_code)] // legacy-обёртка этапа 1, app ходит в *_outcome/fetch_cancellable
pub fn scan_epic() -> Option<Vec<Game>> {
    scan_epic_outcome().into_legacy_option()
}

#[cfg_attr(not(windows), allow(dead_code))]
fn scan_epic_dir(manifests: &Path) -> ScanOutcome {
    let Ok(entries) = std::fs::read_dir(manifests) else {
        return ScanOutcome::NotFound;
    };
    let mut games = Vec::new();
    let mut missing = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                missing.push(format!("манифесты Epic не читаются полностью: {e}"));
                continue;
            }
        };
        let path = entry.path();
        if !path.extension().map(|e| e == "item").unwrap_or(false) {
            continue;
        }
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                if serde_json::from_str::<serde_json::Value>(&text).is_err() {
                    missing.push(format!("манифест {} повреждён", path.display()));
                } else if let Some(game) = game_from_epic_manifest(&text) {
                    games.push(game);
                }
                // Валидный JSON без LaunchExecutable — DLC, пропуск.
            }
            Err(e) => missing.push(format!("манифест {} не читается: {e}", path.display())),
        }
    }
    games.sort_by_key(|a| a.title.to_lowercase());
    games.dedup_by(|a, b| a.id == b.id);
    if missing.is_empty() {
        ScanOutcome::Complete(games)
    } else {
        ScanOutcome::Partial { games, missing }
    }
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

/// Скан GOG с контрактом частичности: ветки реестра нет —
/// `NotFound`; подветка игры не открылась/не перечислилась —
/// `Partial` (удаления по такому скану запрещены).
pub fn scan_gog_outcome() -> ScanOutcome {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        use winreg::RegKey;
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let mut found_any_key = false;
        let mut games = Vec::new();
        let mut missing: Vec<String> = Vec::new();
        for branch in [
            r"SOFTWARE\WOW6432Node\GOG.com\Games",
            r"SOFTWARE\GOG.com\Games",
        ] {
            let Ok(key) = hklm.open_subkey(branch) else {
                continue;
            };
            found_any_key = true;
            for sub_name in key.enum_keys() {
                let sub_name = match sub_name {
                    Ok(name) => name,
                    Err(e) => {
                        missing.push(format!("реестр GOG {branch} не перечислился: {e}"));
                        continue;
                    }
                };
                let sub = match key.open_subkey(&sub_name) {
                    Ok(sub) => sub,
                    Err(e) => {
                        missing.push(format!("реестр GOG {branch}\\{sub_name}: {e}"));
                        continue;
                    }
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
            return ScanOutcome::NotFound;
        }
        games.sort_by_key(|a| a.title.to_lowercase());
        games.dedup_by(|a, b| a.id == b.id);
        if missing.is_empty() {
            ScanOutcome::Complete(games)
        } else {
            ScanOutcome::Partial { games, missing }
        }
    }
    #[cfg(not(windows))]
    {
        ScanOutcome::NotFound
    }
}

/// Совместимость со старым контрактом `Option<Vec<Game>>`.
#[allow(dead_code)] // legacy-обёртка этапа 1, app ходит в *_outcome/fetch_cancellable
pub fn scan_gog() -> Option<Vec<Game>> {
    scan_gog_outcome().into_legacy_option()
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

/// Скан Xbox с контрактом частичности. Честное ограничение: по
/// одному отсутствующему диску нельзя понять, отключили его или
/// его никогда не было, поэтому вызывающий может передать папки
/// уже известных Xbox-игр (`known_game_dirs`): если диск известной
/// игры недоступен — скан частичный и удаления запрещены. Папка
/// игры без exe (контент не докачан/диск сыплется) — тоже
/// частичность, а не «игра удалена».
#[allow(dead_code)] // legacy-обёртка этапа 1, app ходит в *_outcome/fetch_cancellable
pub fn scan_xbox_outcome() -> ScanOutcome {
    scan_xbox_outcome_known(&[])
}

#[allow(dead_code)] // потребитель — UX-этап (известные папки из библиотеки)
pub fn scan_xbox_outcome_known(known_game_dirs: &[PathBuf]) -> ScanOutcome {
    #[cfg(windows)]
    {
        let roots: Vec<PathBuf> = ["C", "D", "E", "F"]
            .iter()
            .map(|drive| PathBuf::from(format!(r"{drive}:\XboxGames")))
            .collect();
        scan_xbox_roots(&roots, known_game_dirs)
    }
    #[cfg(not(windows))]
    {
        let _ = known_game_dirs;
        ScanOutcome::NotFound
    }
}

/// Совместимость со старым контрактом `Option<Vec<Game>>`.
#[allow(dead_code)] // legacy-обёртка этапа 1, app ходит в *_outcome/fetch_cancellable
pub fn scan_xbox() -> Option<Vec<Game>> {
    scan_xbox_outcome().into_legacy_option()
}

#[cfg_attr(not(windows), allow(dead_code))]
fn scan_xbox_roots(roots: &[PathBuf], known_game_dirs: &[PathBuf]) -> ScanOutcome {
    let mut found_root = false;
    let mut games = Vec::new();
    let mut missing = Vec::new();
    // Диск известной игры недоступен — частичный скан.
    for dir in known_game_dirs {
        if !dir.exists() {
            missing.push(format!(
                "папка известной Xbox-игры {} недоступна",
                dir.display()
            ));
        }
    }
    for root in roots {
        let entries = match std::fs::read_dir(root) {
            Ok(entries) => entries,
            Err(_) => continue, // папки XboxGames на этом диске нет
        };
        found_root = true;
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(e) => {
                    missing.push(format!("{} не читается полностью: {e}", root.display()));
                    continue;
                }
            };
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let content = dir.join("Content");
            let scan_dir = if content.is_dir() {
                content
            } else {
                dir.clone()
            };
            match game_from_xbox_folder(&name, &scan_dir) {
                Some(game) => games.push(game),
                None => missing.push(format!(
                    "папка Xbox-игры {} без исполняемого файла",
                    dir.display()
                )),
            }
        }
    }
    if !found_root {
        return if missing.is_empty() {
            ScanOutcome::NotFound
        } else {
            ScanOutcome::Partial { games, missing }
        };
    }
    games.sort_by_key(|a| a.title.to_lowercase());
    games.dedup_by(|a, b| a.id == b.id);
    if missing.is_empty() {
        ScanOutcome::Complete(games)
    } else {
        ScanOutcome::Partial { games, missing }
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
    fn epic_broken_manifest_is_partial_not_empty() {
        let dir = std::env::temp_dir().join(format!("playdeck-epic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("good.item"), EPIC_MANIFEST).unwrap();
        std::fs::write(dir.join("broken.item"), "{не json").unwrap();
        match scan_epic_dir(&dir) {
            ScanOutcome::Partial { games, missing } => {
                assert_eq!(games.len(), 1);
                assert_eq!(missing.len(), 1);
            }
            other => panic!("ожидался Partial, получен {other:?}"),
        }
        // DLC (валидный JSON без exe) частичности не создаёт.
        std::fs::remove_file(dir.join("broken.item")).unwrap();
        let dlc = EPIC_MANIFEST.replace(
            "FortniteGame/Binaries/Win64/FortniteClient-Win64-Shipping.exe",
            "",
        );
        std::fs::write(dir.join("dlc.item"), dlc).unwrap();
        assert!(matches!(scan_epic_dir(&dir), ScanOutcome::Complete(g) if g.len() == 1));
        assert!(matches!(
            scan_epic_dir(&dir.join("нет-такой")),
            ScanOutcome::NotFound
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn xbox_missing_known_dir_and_exeless_folder_are_partial() {
        let root = std::env::temp_dir().join(format!("playdeck-xbox-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let games_root = root.join("XboxGames");
        let halo = games_root.join("Halo").join("Content");
        std::fs::create_dir_all(&halo).unwrap();
        std::fs::write(halo.join("HaloInfinite.exe"), vec![0u8; 1024]).unwrap();
        // Полный скан.
        assert!(matches!(
            scan_xbox_roots(std::slice::from_ref(&games_root), &[]),
            ScanOutcome::Complete(g) if g.len() == 1
        ));
        // Известная игра на отключённом диске — частичный.
        let known = vec![root.join("gone-drive").join("XboxGames").join("Forza")];
        assert!(matches!(
            scan_xbox_roots(std::slice::from_ref(&games_root), &known),
            ScanOutcome::Partial { .. }
        ));
        // Папка игры без exe — частичный, а не удаление.
        std::fs::create_dir_all(games_root.join("EmptyGame").join("Content")).unwrap();
        assert!(matches!(
            scan_xbox_roots(std::slice::from_ref(&games_root), &[]),
            ScanOutcome::Partial { games, .. } if games.len() == 1
        ));
        let _ = std::fs::remove_dir_all(&root);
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
