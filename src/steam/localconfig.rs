//! Время в игре и облако из localconfig.vdf (разрезано из steam.rs).

use super::kv::{parse_keyvalues, Kv, MAX_KV_DEPTH};
use std::path::Path;

// ---------------------------------------------------------------------------
// Время в игре из localconfig.vdf и не-Steam ярлыки из shortcuts.vdf.
// ---------------------------------------------------------------------------

/// Статистика Steam по одной игре из localconfig.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SteamPlaytime {
    pub minutes: u64,
    pub last_played: Option<i64>,
    /// Последняя синхронизация облачных сохранений (unix).
    pub cloud_last_sync: Option<i64>,
    /// Параметры запуска, заданные в Steam (строкой, для показа).
    pub launch_options: Option<String>,
}

/// Разобрать `userdata/<id>/config/localconfig.vdf`:
/// UserLocalConfigStore → Software → Valve → Steam → apps → <appid> →
/// Playtime (минуты) / LastPlayed (unix). Регистр ключей в файле
/// гуляет между версиями Steam, поэтому поиск нечувствителен к нему,
/// а если точный путь не нашёлся — ищем узел apps рекурсивно.
pub fn parse_localconfig(text: &str) -> std::collections::HashMap<u32, SteamPlaytime> {
    let root = parse_keyvalues(text);
    let apps = root
        .get("UserLocalConfigStore")
        .and_then(|n| n.get("Software"))
        .and_then(|n| n.get("Valve"))
        .and_then(|n| n.get("Steam"))
        .and_then(|n| n.get("apps"))
        .or_else(|| find_apps_node(&root));
    let mut out = std::collections::HashMap::new();
    if let Some(Kv::Obj(map)) = apps {
        for (key, entry) in map {
            let Ok(appid) = key.parse::<u32>() else {
                continue;
            };
            let minutes = entry
                .get_str("Playtime")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            let last_played = entry
                .get_str("LastPlayed")
                .and_then(|s| s.parse::<i64>().ok())
                .filter(|&t| t > 0);
            let cloud_last_sync = entry
                .get_str("CloudLastSyncTime")
                .and_then(|s| s.parse::<i64>().ok())
                .filter(|&t| t > 0);
            let launch_options = entry
                .get_str("LaunchOptions")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            if minutes > 0
                || last_played.is_some()
                || cloud_last_sync.is_some()
                || launch_options.is_some()
            {
                out.insert(
                    appid,
                    SteamPlaytime {
                        minutes,
                        last_played,
                        cloud_last_sync,
                        launch_options,
                    },
                );
            }
        }
    }
    out
}

fn find_apps_node(node: &Kv) -> Option<&Kv> {
    find_apps_node_depth(node, 0)
}

fn find_apps_node_depth(node: &Kv, depth: usize) -> Option<&Kv> {
    if depth > MAX_KV_DEPTH {
        return None;
    }
    if let Kv::Obj(map) = node {
        for (key, value) in map {
            if key.eq_ignore_ascii_case("apps") {
                if let Kv::Obj(children) = value {
                    // Узел apps: дети — числовые appid.
                    if children.keys().any(|k| k.parse::<u32>().is_ok()) {
                        return Some(value);
                    }
                }
            }
            if let Some(found) = find_apps_node_depth(value, depth + 1) {
                return Some(found);
            }
        }
    }
    None
}

/// Суммарная статистика по всем аккаунтам Steam на машине.
pub(super) fn scan_localconfig_playtime(
    steam_dir: &Path,
) -> std::collections::HashMap<u32, SteamPlaytime> {
    let mut merged: std::collections::HashMap<u32, SteamPlaytime> = Default::default();
    let userdata = steam_dir.join("userdata");
    let Ok(entries) = std::fs::read_dir(&userdata) else {
        return merged;
    };
    for entry in entries.flatten() {
        let path = entry.path().join("config").join("localconfig.vdf");
        if let Ok(text) = std::fs::read_to_string(&path) {
            for (appid, stats) in parse_localconfig(&text) {
                let slot = merged.entry(appid).or_default();
                slot.minutes = slot.minutes.max(stats.minutes);
                slot.last_played = slot.last_played.max(stats.last_played);
                slot.cloud_last_sync = slot.cloud_last_sync.max(stats.cloud_last_sync);
                if slot.launch_options.is_none() {
                    slot.launch_options = stats.launch_options;
                }
            }
        }
    }
    merged
}
