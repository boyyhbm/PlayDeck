//! Достижения и друзья из локальных файлов Steam
//! (разрезано из steam.rs).

use super::kv::{parse_binary_kv, parse_keyvalues, BinKv, Kv, MAX_KV_DEPTH};
use super::scan::find_steam_dir;
use std::path::Path;

// ---------------------------------------------------------------------------
// Достижения и друзья из локальных файлов Steam — осторожно.
//
// Форматы недокументированы, поэтому парсеры защитные: данные
// показываются, только если структура файла совпала с ожидаемой
// (узел achievements с флагами achieved / друзья с PersonaState и
// gameid). Не совпала — честный `None`, а не выдуманные цифры.
// Новости Steam локально в читаемом виде не хранятся, поэтому
// `extra.news_title` пока всегда `None` (см. model::GameExtra).
// ---------------------------------------------------------------------------

/// Найти узел с именем `name` в бинарном KeyValues (рекурсивно).
fn find_bin_node<'a>(node: &'a BinKv, name: &str) -> Option<&'a BinKv> {
    find_bin_node_depth(node, name, 0)
}

fn find_bin_node_depth<'a>(node: &'a BinKv, name: &str, depth: usize) -> Option<&'a BinKv> {
    if depth > MAX_KV_DEPTH {
        return None;
    }
    if let BinKv::Obj(entries) = node {
        for (key, value) in entries {
            if key.eq_ignore_ascii_case(name) {
                return Some(value);
            }
            if let Some(found) = find_bin_node_depth(value, name, depth + 1) {
                return Some(found);
            }
        }
    }
    None
}

/// Достижения из `UserGameStats_*.bin`: (открыто, всего) по узлу
/// achievements, где у каждого достижения есть achieved/unlock_time.
pub fn parse_user_game_stats(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut pos = 0;
    let root = BinKv::Obj(parse_binary_kv(bytes, &mut pos)?);
    let achievements = find_bin_node(&root, "achievements")?;
    let BinKv::Obj(entries) = achievements else {
        return None;
    };
    if entries.is_empty() {
        return None;
    }
    let mut unlocked = 0u32;
    let mut recognized = 0u32;
    for (_, entry) in entries {
        let achieved = entry.get("achieved").and_then(BinKv::as_int);
        let unlock_time = entry.get("unlock_time").and_then(BinKv::as_int);
        if achieved.is_none() && unlock_time.is_none() {
            continue;
        }
        recognized += 1;
        if achieved.map(|v| v != 0).unwrap_or(false) || unlock_time.map(|v| v > 0).unwrap_or(false)
        {
            unlocked += 1;
        }
    }
    // Структура не похожа на достижения — не показываем ничего.
    if recognized == 0 {
        return None;
    }
    Some((unlocked, entries.len() as u32))
}

/// Всего достижений из схемы `UserGameStatsSchema_<appid>.bin`:
/// закрытые достижения могут отсутствовать в файле статистики,
/// поэтому общее число берём максимумом из обоих файлов.
pub fn parse_achievement_schema_total(bytes: &[u8]) -> Option<u32> {
    let mut pos = 0;
    let root = BinKv::Obj(parse_binary_kv(bytes, &mut pos)?);
    let achievements = find_bin_node(&root, "achievements")?;
    let BinKv::Obj(entries) = achievements else {
        return None;
    };
    if entries.is_empty() {
        None
    } else {
        Some(entries.len() as u32)
    }
}

/// Достижения по всем аккаунтам: appid -> (открыто, всего).
pub(super) fn scan_achievements(steam_dir: &Path) -> std::collections::HashMap<u32, (u32, u32)> {
    let mut out: std::collections::HashMap<u32, (u32, u32)> = Default::default();
    let userdata = steam_dir.join("userdata");
    if let Ok(entries) = std::fs::read_dir(&userdata) {
        for entry in entries.flatten() {
            let stats_dir = entry.path().join("stats");
            let Ok(files) = std::fs::read_dir(&stats_dir) else {
                continue;
            };
            for file in files.flatten() {
                let name = file.file_name().to_string_lossy().into_owned();
                // UserGameStats_<steamid>_<appid>.bin
                let Some(appid) = name
                    .strip_prefix("UserGameStats_")
                    .and_then(|rest| rest.strip_suffix(".bin"))
                    .and_then(|rest| rest.rsplit('_').next())
                    .and_then(|id| id.parse::<u32>().ok())
                else {
                    continue;
                };
                if let Ok(bytes) = std::fs::read(file.path()) {
                    if let Some((unlocked, total)) = parse_user_game_stats(&bytes) {
                        let slot = out.entry(appid).or_insert((0, 0));
                        slot.0 = slot.0.max(unlocked);
                        slot.1 = slot.1.max(total);
                    }
                }
            }
        }
    }
    // Общее число уточняем схемой из appcache.
    let schema_dir = steam_dir.join("appcache").join("stats");
    if let Ok(files) = std::fs::read_dir(&schema_dir) {
        for file in files.flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            let Some(appid) = name
                .strip_prefix("UserGameStatsSchema_")
                .and_then(|rest| rest.strip_suffix(".bin"))
                .and_then(|id| id.parse::<u32>().ok())
            else {
                continue;
            };
            if let Some(slot) = out.get_mut(&appid) {
                if let Ok(bytes) = std::fs::read(file.path()) {
                    if let Some(total) = parse_achievement_schema_total(&bytes) {
                        slot.1 = slot.1.max(total);
                    }
                }
            }
        }
    }
    out.retain(|_, (unlocked, total)| *total > 0 && unlocked <= total);
    out
}

/// Одно достижение с названием и датой открытия — насколько
/// локальные файлы Steam это отдают. Название берётся из схемы
/// (`UserGameStatsSchema_<appid>.bin`, displayName), дата — из
/// `unlock_time` файла статистики. Нет схемы — честно показываем
/// техническое имя достижения, а не выдумываем человеческое.
#[derive(Clone, Debug, PartialEq)]
pub struct AchievementDetail {
    /// Техническое имя (ключ в файле статистики).
    pub api_name: String,
    /// Человеческое название из схемы, если схема нашлась.
    pub display_name: Option<String>,
    pub unlocked: bool,
    pub unlock_unix: Option<i64>,
}

impl AchievementDetail {
    pub fn title(&self) -> &str {
        self.display_name.as_deref().unwrap_or(&self.api_name)
    }
}

fn localized_name(node: &BinKv) -> Option<String> {
    match node {
        BinKv::Str(text) if !text.is_empty() => Some(text.clone()),
        BinKv::Obj(_) => ["russian", "english"]
            .iter()
            .find_map(|lang| node.get(lang).and_then(BinKv::as_str))
            .filter(|text| !text.is_empty())
            .map(str::to_string),
        _ => None,
    }
}

/// Названия достижений из схемы: api-имя -> displayName.
/// Записи схемы могут быть ключом-номером с полем name внутри
/// или ключом-именем — поддерживаем оба вида защитно.
pub fn parse_achievement_schema_names(bytes: &[u8]) -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    let mut pos = 0;
    let Some(root) = parse_binary_kv(bytes, &mut pos) else {
        return out;
    };
    let root = BinKv::Obj(root);
    let Some(achievements) = find_bin_node(&root, "achievements") else {
        return out;
    };
    let BinKv::Obj(entries) = achievements else {
        return out;
    };
    for (key, entry) in entries {
        let api_name = entry
            .get("name")
            .and_then(BinKv::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| key.clone());
        if let Some(display) = entry.get("displayName").and_then(localized_name) {
            out.insert(api_name, display);
        }
    }
    out
}

/// Детали достижений из файла статистики + необязательной схемы.
/// Открытые первыми (свежие сверху), затем закрытые по имени.
pub fn parse_achievement_details(
    stats_bytes: &[u8],
    schema_bytes: Option<&[u8]>,
) -> Vec<AchievementDetail> {
    let names = schema_bytes
        .map(parse_achievement_schema_names)
        .unwrap_or_default();
    let mut pos = 0;
    let Some(root) = parse_binary_kv(stats_bytes, &mut pos) else {
        return Vec::new();
    };
    let root = BinKv::Obj(root);
    let Some(achievements) = find_bin_node(&root, "achievements") else {
        return Vec::new();
    };
    let BinKv::Obj(entries) = achievements else {
        return Vec::new();
    };
    let mut out: Vec<AchievementDetail> = Vec::new();
    for (api_name, entry) in entries {
        let achieved = entry.get("achieved").and_then(BinKv::as_int);
        let unlock_time = entry.get("unlock_time").and_then(BinKv::as_int);
        if achieved.is_none() && unlock_time.is_none() {
            continue;
        }
        let unlocked = achieved.map(|v| v != 0).unwrap_or(false)
            || unlock_time.map(|v| v > 0).unwrap_or(false);
        out.push(AchievementDetail {
            display_name: names.get(api_name).cloned(),
            api_name: api_name.clone(),
            unlocked,
            unlock_unix: unlock_time.filter(|&t| t > 0),
        });
    }
    out.sort_by(|a, b| {
        b.unlocked
            .cmp(&a.unlocked)
            .then_with(|| b.unlock_unix.cmp(&a.unlock_unix))
            .then_with(|| a.title().cmp(b.title()))
    });
    out
}

/// Детали достижений игры со всех аккаунтов Steam на машине:
/// объединяем по api-имени (открытое побеждает). Пустой вектор —
/// локальных данных нет, UI честно так и говорит.
pub fn scan_achievement_details(appid: u32) -> Vec<AchievementDetail> {
    let Some(steam_dir) = find_steam_dir() else {
        return Vec::new();
    };
    let schema = std::fs::read(
        steam_dir
            .join("appcache")
            .join("stats")
            .join(format!("UserGameStatsSchema_{appid}.bin")),
    )
    .ok();
    let mut merged: std::collections::HashMap<String, AchievementDetail> =
        std::collections::HashMap::new();
    let userdata = steam_dir.join("userdata");
    if let Ok(entries) = std::fs::read_dir(&userdata) {
        for entry in entries.flatten() {
            let stats_dir = entry.path().join("stats");
            let Ok(files) = std::fs::read_dir(&stats_dir) else {
                continue;
            };
            for file in files.flatten() {
                let name = file.file_name().to_string_lossy().into_owned();
                let matches = name
                    .strip_prefix("UserGameStats_")
                    .and_then(|rest| rest.strip_suffix(".bin"))
                    .and_then(|rest| rest.rsplit('_').next())
                    .and_then(|id| id.parse::<u32>().ok())
                    == Some(appid);
                if !matches {
                    continue;
                }
                if let Ok(bytes) = std::fs::read(file.path()) {
                    for detail in parse_achievement_details(&bytes, schema.as_deref()) {
                        let slot = merged
                            .entry(detail.api_name.clone())
                            .or_insert_with(|| detail.clone());
                        if detail.unlocked && !slot.unlocked {
                            *slot = detail;
                        }
                    }
                }
            }
        }
    }
    let mut out: Vec<AchievementDetail> = merged.into_values().collect();
    out.sort_by(|a, b| {
        b.unlocked
            .cmp(&a.unlocked)
            .then_with(|| b.unlock_unix.cmp(&a.unlock_unix))
            .then_with(|| a.title().cmp(b.title()))
    });
    out
}

/// Новые достижения между двумя снимками (после выхода из игры):
/// открыты сейчас и не были открыты до запуска.
pub fn newly_unlocked(
    before: &[AchievementDetail],
    after: &[AchievementDetail],
) -> Vec<AchievementDetail> {
    let was_unlocked: std::collections::HashSet<&str> = before
        .iter()
        .filter(|a| a.unlocked)
        .map(|a| a.api_name.as_str())
        .collect();
    after
        .iter()
        .filter(|a| a.unlocked && !was_unlocked.contains(a.api_name.as_str()))
        .cloned()
        .collect()
}

/// Друзья в играх из localconfig: appid -> сколько друзей сейчас
/// в этой игре. Только если в файле реально есть узел friends с
/// PersonaState/gameid; обычно Steam держит это на сервере, и
/// тогда результат пуст — честно, без выдуманных цифр.
pub fn parse_friends_in_game(text: &str) -> std::collections::HashMap<u32, u32> {
    let root = parse_keyvalues(text);
    let mut out: std::collections::HashMap<u32, u32> = Default::default();
    fn find_friends(node: &Kv) -> Option<&Kv> {
        find_friends_depth(node, 0)
    }
    fn find_friends_depth(node: &Kv, depth: usize) -> Option<&Kv> {
        if depth > MAX_KV_DEPTH {
            return None;
        }
        if let Kv::Obj(map) = node {
            for (key, value) in map {
                if key.eq_ignore_ascii_case("friends") {
                    if let Kv::Obj(children) = value {
                        // Похоже на список друзей: у детей есть
                        // PersonaState или gameid.
                        let looks_like_friends = children.values().any(|child| {
                            child.get("PersonaState").is_some()
                                || child.get("gameid").is_some()
                                || child.get("GameID").is_some()
                        });
                        if looks_like_friends {
                            return Some(value);
                        }
                    }
                }
                if let Some(found) = find_friends_depth(value, depth + 1) {
                    return Some(found);
                }
            }
        }
        None
    }
    if let Some(Kv::Obj(friends)) = find_friends(&root) {
        for friend in friends.values() {
            let online = friend
                .get_str("PersonaState")
                .and_then(|s| s.parse::<i64>().ok())
                .map(|state| state > 0)
                .unwrap_or(false);
            let gameid = friend
                .get_str("gameid")
                .or_else(|| friend.get_str("GameID"))
                .and_then(|s| s.parse::<u32>().ok())
                .filter(|&id| id > 0);
            if online {
                if let Some(appid) = gameid {
                    *out.entry(appid).or_insert(0) += 1;
                }
            }
        }
    }
    out
}

pub(super) fn scan_friends_in_game(steam_dir: &Path) -> std::collections::HashMap<u32, u32> {
    let mut merged: std::collections::HashMap<u32, u32> = Default::default();
    let userdata = steam_dir.join("userdata");
    if let Ok(entries) = std::fs::read_dir(&userdata) {
        for entry in entries.flatten() {
            let path = entry.path().join("config").join("localconfig.vdf");
            if let Ok(text) = std::fs::read_to_string(&path) {
                for (appid, count) in parse_friends_in_game(&text) {
                    let slot = merged.entry(appid).or_insert(0);
                    *slot = (*slot).max(count);
                }
            }
        }
    }
    merged
}
