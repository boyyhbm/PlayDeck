//! Поиск Steam и скан установленных игр (разрезано из steam.rs).

use super::achievements::{scan_achievements, scan_friends_in_game};
use super::covers::validate_local_cache_path;
use super::kv::{parse_keyvalues, Kv};
use super::localconfig::scan_localconfig_playtime;
use crate::model::{Game, ScanOutcome};
use std::path::{Path, PathBuf};

/// Library folder paths from `libraryfolders.vdf` content.
pub fn library_paths_from_vdf(text: &str) -> Vec<PathBuf> {
    let root = parse_keyvalues(text);
    let mut paths = Vec::new();
    let Some(folders) = root.get("libraryfolders") else {
        return paths;
    };
    if let Kv::Obj(map) = folders {
        for entry in map.values() {
            if let Some(path) = entry.get_str("path") {
                paths.push(PathBuf::from(path.replace("\\\\", "\\")));
            }
        }
    }
    paths
}

/// One installed game from an `appmanifest_*.acf` file.
pub fn game_from_acf(text: &str) -> Option<Game> {
    let root = parse_keyvalues(text);
    let state = root.get("AppState")?;
    let appid: u32 = state.get_str("appid")?.parse().ok()?;
    let name = state.get_str("name")?.to_string();
    // Skip Steamworks redistributables / tools that are not games.
    if appid == 228980 || name.contains("Steamworks Common") {
        return None;
    }
    let mut game = Game::steam(appid, name);
    game.size_on_disk = state.get_str("SizeOnDisk").and_then(|s| s.parse().ok());
    game.last_played = state
        .get_str("LastPlayed")
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|&t| t > 0);
    // Обновление игры из того же манифеста: сколько осталось
    // скачать и идёт ли установка/обновление (StateFlags: биты
    // update required/running/paused/started/downloading/staging).
    let to_download: u64 = state
        .get_str("BytesToDownload")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let downloaded: u64 = state
        .get_str("BytesDownloaded")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    if to_download > downloaded {
        game.extra.update_bytes = Some(to_download - downloaded);
        game.extra.install_incomplete = true;
    } else {
        let flags: u64 = state
            .get_str("StateFlags")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        const UPDATING: u64 = 2 | 256 | 512 | 1024 | 131072 | 262144 | 524288;
        if flags & UPDATING != 0 {
            game.extra.install_incomplete = true;
        }
    }
    // Относительная папка установки; скан сделает её абсолютной.
    game.install_dir = state.get_str("installdir").map(PathBuf::from);
    Some(game)
}

/// Locate the Steam installation directory.
pub fn find_steam_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Ok(key) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .open_subkey(r"Software\Valve\Steam")
        {
            if let Ok(path) = key.get_value::<String, _>("SteamPath") {
                let p = PathBuf::from(path.replace('/', "\\"));
                if p.exists() {
                    return Some(p);
                }
            }
        }
        for candidate in [
            r"C:\Program Files (x86)\Steam",
            r"C:\Program Files\Steam",
            r"D:\Steam",
            r"E:\Steam",
        ] {
            let p = PathBuf::from(candidate);
            if p.join("steam.exe").exists() {
                return Some(p);
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        let home = dirs::home_dir()?;
        for candidate in [
            home.join(".steam/steam"),
            home.join(".local/share/Steam"),
            home.join("Library/Application Support/Steam"),
        ] {
            if candidate.exists() {
                return Some(candidate);
            }
        }
        None
    }
}

/// All library folders (the main install plus extra drives).
pub fn library_folders(steam_dir: &Path) -> Vec<PathBuf> {
    let vdf = steam_dir.join("steamapps").join("libraryfolders.vdf");
    let mut folders = Vec::new();
    if let Ok(text) = std::fs::read_to_string(&vdf) {
        folders.extend(library_paths_from_vdf(&text));
    }
    if folders.is_empty() {
        folders.push(steam_dir.to_path_buf());
    }
    folders
}

/// Scan every library folder for installed games, с контрактом
/// частичности (B1): папка библиотеки из libraryfolders.vdf,
/// которая недоступна (диск отключён), или нечитаемый манифест —
/// это `Partial`, а не «игр там больше нет»: сверка при частичном
/// скане ничего не удаляет. `NotFound` — Steam не найден.
/// Блокирующая файловая операция: вызывать из фонового потока.
pub fn scan_installed_games_outcome() -> ScanOutcome {
    let Some(steam_dir) = find_steam_dir() else {
        return ScanOutcome::NotFound;
    };
    scan_installed_in(&steam_dir)
}

pub(super) fn scan_installed_in(steam_dir: &Path) -> ScanOutcome {
    let mut missing: Vec<String> = Vec::new();
    // libraryfolders.vdf есть, но не читается/пуст при живом Steam —
    // список папок неполон, доверять удалениям нельзя.
    let vdf = steam_dir.join("steamapps").join("libraryfolders.vdf");
    if vdf.exists() {
        match std::fs::read_to_string(&vdf) {
            Ok(text) if !library_paths_from_vdf(&text).is_empty() => {}
            Ok(_) => missing.push(format!("{} пуст или не разобран", vdf.display())),
            Err(e) => missing.push(format!("{} не читается: {e}", vdf.display())),
        }
    }
    let mut games = Vec::new();
    for folder in library_folders(steam_dir) {
        let steamapps = folder.join("steamapps");
        let entries = match std::fs::read_dir(&steamapps) {
            Ok(entries) => entries,
            Err(e) => {
                missing.push(format!(
                    "папка библиотеки {} недоступна: {e}",
                    steamapps.display()
                ));
                continue;
            }
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(e) => {
                    missing.push(format!("запись в {} не читается: {e}", steamapps.display()));
                    continue;
                }
            };
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("appmanifest_") && name.ends_with(".acf") {
                match std::fs::read_to_string(entry.path()) {
                    Ok(text) => {
                        if let Some(mut game) = game_from_acf(&text) {
                            if let Some(rel) = game.install_dir.take() {
                                game.install_dir = Some(steamapps.join("common").join(rel));
                            }
                            if let Some(appid) = game.appid {
                                let local = steam_dir
                                    .join("appcache")
                                    .join("librarycache")
                                    .join(appid.to_string())
                                    .join("library_600x900.jpg");
                                if local.exists() && validate_local_cache_path(&local, appid) {
                                    game.cover = Some(local);
                                }
                            }
                            games.push(game);
                        }
                    }
                    Err(e) => missing.push(format!(
                        "манифест {} не читается: {e}",
                        entry.path().display()
                    )),
                }
            }
        }
    }
    let playtime = scan_localconfig_playtime(steam_dir);
    let achievements = scan_achievements(steam_dir);
    let friends_in_game = scan_friends_in_game(steam_dir);
    for game in &mut games {
        if let Some(appid) = game.appid {
            if let Some(stats) = playtime.get(&appid) {
                game.playtime_secs = stats.minutes.saturating_mul(60);
                game.last_played = game.last_played.max(stats.last_played);
                game.extra.cloud_last_sync = stats.cloud_last_sync;
                game.extra.launch_options = stats.launch_options.clone();
            }
            if let Some(&(unlocked, total)) = achievements.get(&appid) {
                game.extra.achievements_unlocked = Some(unlocked);
                game.extra.achievements_total = Some(total);
            }
            if let Some(&count) = friends_in_game.get(&appid) {
                game.extra.friends_online = Some(count);
            }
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

/// Совместимость: `None` — Steam не найден ИЛИ скан частичный
/// (старая сверка с удалениями в обоих случаях не должна трогать
/// библиотеку). Новые вызывающие — `scan_installed_games_outcome`.
#[allow(dead_code)] // legacy-обёртка этапа 1, app ходит в *_outcome/fetch_cancellable
pub fn scan_installed_games() -> Option<Vec<Game>> {
    scan_installed_games_outcome().into_legacy_option()
}
