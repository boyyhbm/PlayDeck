//! Не-Steam ярлыки из shortcuts.vdf (разрезано из steam.rs).

use super::kv::{parse_binary_kv, BinKv};
use super::scan::find_steam_dir;
use crate::model::{Game, ScanOutcome};
use std::path::{Path, PathBuf};

fn strip_quotes(s: &str) -> String {
    s.trim().trim_matches('"').to_string()
}

/// Не-Steam игры из shortcuts.vdf одного аккаунта.
pub fn parse_shortcuts_vdf(bytes: &[u8]) -> Vec<Game> {
    let mut pos = 0;
    let Some(root) = parse_binary_kv(bytes, &mut pos) else {
        return Vec::new();
    };
    let root = BinKv::Obj(root);
    let Some(shortcuts) = root.get("shortcuts") else {
        return Vec::new();
    };
    let BinKv::Obj(entries) = shortcuts else {
        return Vec::new();
    };
    let mut games = Vec::new();
    for (_, entry) in entries {
        let Some(name) = entry.get("AppName").and_then(BinKv::as_str) else {
            continue;
        };
        if name.trim().is_empty() {
            continue;
        }
        // appid ярлыка хранится как знаковый int32, а в steam:// URI
        // нужен беззнаковый вид того же числа.
        let appid = entry
            .get("appid")
            .and_then(BinKv::as_int)
            .map(|i| i as i32 as u32)
            .filter(|&a| a != 0);
        let exe = entry
            .get("Exe")
            .and_then(BinKv::as_str)
            .map(strip_quotes)
            .filter(|s| !s.is_empty());
        let start_dir = entry
            .get("StartDir")
            .and_then(BinKv::as_str)
            .map(strip_quotes)
            .filter(|s| !s.is_empty());
        let key = appid
            .map(|a| a.to_string())
            .unwrap_or_else(|| name.to_lowercase());
        let mut game = Game::imported(crate::model::Source::SteamShortcut, &key, name.to_string());
        game.target = exe.clone();
        game.install_dir = start_dir.map(PathBuf::from).or_else(|| {
            exe.as_deref()
                .and_then(|e| Path::new(e).parent().map(Path::to_path_buf))
        });
        if let Some(appid) = appid {
            game.launch_uri = Some(format!("steam://rungameid/{appid}"));
        }
        if let Some(options) = entry
            .get("LaunchOptions")
            .and_then(BinKv::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            game.extra.launch_options = Some(options.to_string());
        }
        game.last_played = entry
            .get("LastPlayTime")
            .and_then(BinKv::as_int)
            .filter(|&t| t > 0);
        // Иконка ярлыка из Steam, если файл на месте.
        if let Some(icon) = entry
            .get("icon")
            .and_then(BinKv::as_str)
            .map(strip_quotes)
            .filter(|s| !s.is_empty())
        {
            let icon_path = PathBuf::from(icon);
            if icon_path.exists() {
                game.cover = Some(icon_path);
            }
        }
        games.push(game);
    }
    games
}

/// Все не-Steam ярлыки по аккаунтам, с контрактом частичности:
/// нечитаемый/битый shortcuts.vdf одного аккаунта — `Partial`
/// (ярлыки остальных добавляются, удаления не делаются).
pub fn scan_shortcuts_outcome() -> ScanOutcome {
    let Some(steam_dir) = find_steam_dir() else {
        return ScanOutcome::NotFound;
    };
    let userdata = steam_dir.join("userdata");
    let Ok(entries) = std::fs::read_dir(&userdata) else {
        return ScanOutcome::NotFound;
    };
    let mut games = Vec::new();
    let mut missing = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                missing.push(format!("userdata не читается полностью: {e}"));
                continue;
            }
        };
        let path = entry.path().join("config").join("shortcuts.vdf");
        if !path.exists() {
            continue;
        }
        match std::fs::read(&path) {
            Ok(bytes) => {
                if bytes.is_empty() || parse_binary_kv(&bytes, &mut 0).is_some() {
                    games.extend(parse_shortcuts_vdf(&bytes));
                } else {
                    missing.push(format!("{} повреждён", path.display()));
                }
            }
            Err(e) => missing.push(format!("{} не читается: {e}", path.display())),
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

/// Совместимость со старым контрактом (см. scan_installed_games).
#[allow(dead_code)] // legacy-обёртка этапа 1, app ходит в *_outcome/fetch_cancellable
pub fn scan_shortcuts() -> Option<Vec<Game>> {
    scan_shortcuts_outcome().into_legacy_option()
}
