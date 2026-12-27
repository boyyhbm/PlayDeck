//! Steam discovery: find the installation, enumerate library folders
//! (`libraryfolders.vdf`) and installed games (`appmanifest_*.acf`).
//! The VDF/ACF format is Valve's KeyValues text format; the parser here is
//! deliberately small and covered by fixture tests.

use crate::model::Game;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A parsed KeyValues node: either a leaf string or a nested object.
#[derive(Clone, Debug, PartialEq)]
pub enum Kv {
    Str(String),
    Obj(BTreeMap<String, Kv>),
}

impl Kv {
    pub fn get(&self, key: &str) -> Option<&Kv> {
        match self {
            Kv::Obj(map) => map
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v),
            Kv::Str(_) => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Kv::Str(s) => Some(s),
            Kv::Obj(_) => None,
        }
    }

    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(Kv::as_str)
    }
}

/// Parse Valve KeyValues text: `"key" "value"` pairs and `"key" { ... }` blocks.
pub fn parse_keyvalues(text: &str) -> Kv {
    let tokens = tokenize(text);
    let mut pos = 0;
    parse_block(&tokens, &mut pos, false)
}

fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {}
            '/' if chars.peek() == Some(&'/') => {
                // line comment
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            '{' | '}' => tokens.push(c.to_string()),
            '"' => {
                let mut s = String::new();
                let mut escaped = false;
                for c in chars.by_ref() {
                    if escaped {
                        s.push(match c {
                            'n' => '\n',
                            't' => '\t',
                            other => other,
                        });
                        escaped = false;
                    } else if c == '\\' {
                        escaped = true;
                    } else if c == '"' {
                        break;
                    } else {
                        s.push(c);
                    }
                }
                tokens.push(s);
            }
            _ => {
                // bare token
                let mut s = String::new();
                s.push(c);
                while let Some(&next) = chars.peek() {
                    if next.is_whitespace() || next == '{' || next == '}' {
                        break;
                    }
                    s.push(chars.next().unwrap());
                }
                tokens.push(s);
            }
        }
    }
    tokens
}

fn parse_block(tokens: &[String], pos: &mut usize, nested: bool) -> Kv {
    let mut map = BTreeMap::new();
    while *pos < tokens.len() {
        let key = tokens[*pos].clone();
        if key == "}" {
            *pos += 1;
            if nested {
                break;
            }
            continue;
        }
        *pos += 1;
        if *pos >= tokens.len() {
            break;
        }
        if tokens[*pos] == "{" {
            *pos += 1;
            let value = parse_block(tokens, pos, true);
            map.insert(key, value);
        } else {
            let value = tokens[*pos].clone();
            *pos += 1;
            map.insert(key, Kv::Str(value));
        }
    }
    Kv::Obj(map)
}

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

/// Scan every library folder for installed games.
/// `None` — Steam не найден (библиотеку трогать нельзя);
/// `Some(vec![])` — Steam есть, но игр не установлено.
/// Блокирующая файловая операция: вызывать из фонового потока.
pub fn scan_installed_games() -> Option<Vec<Game>> {
    let steam_dir = find_steam_dir()?;
    let mut games = Vec::new();
    for folder in library_folders(&steam_dir) {
        let steamapps = folder.join("steamapps");
        let Ok(entries) = std::fs::read_dir(&steamapps) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("appmanifest_") && name.ends_with(".acf") {
                if let Ok(text) = std::fs::read_to_string(entry.path()) {
                    if let Some(mut game) = game_from_acf(&text) {
                        if let Some(rel) = game.install_dir.take() {
                            game.install_dir = Some(steamapps.join("common").join(rel));
                        }
                        // Prefer the local cover cache when Steam already has it.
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
            }
        }
    }
    // Время в игре и последний запуск — из localconfig всех аккаунтов:
    // Steam знает суммарное время, PlayDeck — только свои запуски.
    let playtime = scan_localconfig_playtime(&steam_dir);
    let achievements = scan_achievements(&steam_dir);
    let friends_in_game = scan_friends_in_game(&steam_dir);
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
    Some(games)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIBRARYFOLDERS: &str = r#"
"libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"label"		""
		"apps"
		{
			"228980"		"12345"
		}
	}
	"1"
	{
		"path"		"D:\\SteamLibrary"
		"label"		"Games"
	}
}
"#;

    pub(super) const APPMANIFEST: &str = r#"
"AppState"
{
	"appid"		"1091500"
	"universe"		"1"
	"name"		"Cyberpunk 2077"
	"StateFlags"		"4"
	"installdir"		"Cyberpunk 2077"
	"LastPlayed"		"1735689600"
	"SizeOnDisk"		"63417827328"
}
"#;

    #[test]
    fn parses_library_folders() {
        let paths = library_paths_from_vdf(LIBRARYFOLDERS);
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[0], PathBuf::from(r"C:\Program Files (x86)\Steam"));
        assert_eq!(paths[1], PathBuf::from(r"D:\SteamLibrary"));
    }

    #[test]
    fn parses_appmanifest() {
        let game = game_from_acf(APPMANIFEST).expect("game");
        assert_eq!(game.appid, Some(1091500));
        assert_eq!(game.title, "Cyberpunk 2077");
        assert_eq!(game.last_played, Some(1735689600));
        assert_eq!(game.size_on_disk, Some(63417827328));
        assert!(game.cover_url.unwrap().contains("1091500"));
    }

    #[test]
    fn skips_steamworks_redistributables() {
        let acf = APPMANIFEST
            .replace("1091500", "228980")
            .replace("Cyberpunk 2077", "Steamworks Common Redistributables");
        assert!(game_from_acf(&acf).is_none());
    }

    #[test]
    fn parser_tolerates_comments_and_bare_tokens() {
        let kv = parse_keyvalues("// comment\n\"a\" { \"b\" c }");
        assert_eq!(kv.get("a").and_then(|a| a.get_str("b")), Some("c"));
    }
}

/// Современные URL арта игры из Steam Store API.
///
/// ВАЖНО: legacy-CDN `cdn.../steam/apps/<appid>/library_600x900.jpg`
/// для части игр отдаёт УСТАРЕВШИЙ арт (например, appid 299970
/// Project Motor Racing отдавал обложку Farming Simulator 22).
/// Правильный арт лежит по hashed-путям `store_item_assets`, которые
/// возвращает IStoreBrowseService/GetItems.
pub fn parse_asset_urls(json: &serde_json::Value, appid: u32) -> Option<(String, String)> {
    let item = json["response"]["store_items"]
        .as_array()?
        .iter()
        .find(|i| i["appid"].as_u64() == Some(appid as u64))?;
    let assets = &item["assets"];
    let format = assets["asset_url_format"].as_str()?;
    let build = |key: &str| -> Option<String> {
        let file = assets[key].as_str()?;
        Some(format!(
            "https://shared.akamai.steamstatic.com/store_item_assets/{}",
            format.replace("${FILENAME}", file)
        ))
    };
    Some((build("library_capsule")?, build("library_hero")?))
}

/// (обложка 600x900, hero-арт) для appid; блокирующий запрос,
/// вызывать из фонового потока.
pub fn asset_urls(appid: u32) -> Option<(String, String)> {
    let input = serde_json::json!({
        "ids": [{"appid": appid}],
        "context": {"language": "russian", "country_code": "DE"},
        "data_request": {"include_assets": true}
    });
    let agent = crate::net::agent();
    let url = format!(
        "https://api.steampowered.com/IStoreBrowseService/GetItems/v1/?input_json={}",
        url_encode(&input.to_string())
    );
    let mut resp = match agent.get(&url).call() {
        Ok(r) => r,
        Err(e) => {
            crate::log::warn(format!("Steam asset_urls({appid}): {e}"));
            return None;
        }
    };
    let text = resp.body_mut().read_to_string().ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    let parsed = parse_asset_urls(&json, appid);
    if parsed.is_none() {
        crate::log::warn(format!("Steam asset_urls({appid}): нет арта в ответе API"));
    }
    parsed
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Системная гарантия соответствия арта игре: URL арта обязан
/// содержать сегмент `/steam/apps/<appid>/` именно этой игры.
/// Чужие/устаревшие картинки отбрасываются, а не показываются.
pub fn validate_art_url(url: &str, appid: u32) -> bool {
    url.contains(&format!("/steam/apps/{appid}/"))
}

/// Локальный кэш Steam валиден, только если файл лежит в папке
/// с именем ровно этого appid: `librarycache/<appid>/library_600x900.jpg`.
pub fn validate_local_cache_path(path: &Path, appid: u32) -> bool {
    // Нормализуем разделители: путь может быть Windows-стиля.
    let normalized = path.display().to_string().replace('\\', "/");
    let mut parts = normalized.rsplit('/');
    let file_ok = parts.next() == Some("library_600x900.jpg");
    let dir_ok = parts.next() == Some(appid.to_string().as_str());
    file_ok && dir_ok
}

/// Имя файла обложки в собственном кэше PlayDeck. Суффикс `_v2`
/// инвалидирует старый кэш, куда мог попасть устаревший legacy-арт.
pub fn cover_cache_name(appid: u32) -> String {
    format!("steam_{appid}_v2.jpg")
}

/// Собственный кэш валиден, только если имя файла строго по appid.
pub fn validate_own_cache_path(path: &Path, appid: u32) -> bool {
    let normalized = path.display().to_string().replace('\\', "/");
    normalized.rsplit('/').next() == Some(cover_cache_name(appid).as_str())
}

/// Обложка Steam-игры допустима, только если путь проходит одну из
/// проверок по appid. Всё остальное — перекачать, а не показывать.
pub fn validate_cover_path(path: &Path, appid: u32) -> bool {
    validate_local_cache_path(path, appid) || validate_own_cache_path(path, appid)
}

#[cfg(test)]
mod art_tests {
    use super::*;

    #[test]
    fn asset_urls_use_hashed_paths_for_exact_appid() {
        // Реальный ответ для Project Motor Racing (appid 299970), у
        // которого legacy-CDN отдаёт чужую обложку Farming Simulator.
        let json: serde_json::Value = serde_json::json!({
            "response": {"store_items": [
                {"appid": 2300320, "assets": {
                    "asset_url_format": "steam/apps/2300320/${FILENAME}?t=1",
                    "library_capsule": "aaaa/library_600x900.jpg",
                    "library_hero": "bbbb/library_hero.jpg"}},
                {"appid": 299970, "assets": {
                    "asset_url_format": "steam/apps/299970/${FILENAME}?t=1796126178",
                    "library_capsule": "a526fec71ce77f9fc5c1bede7c1b9ee760a85347/library_600x900.jpg",
                    "library_hero": "7b13dd39c702f90745ebbc4ec1d8309b117203b4/library_hero.jpg"}}
            ]}
        });
        let (cover, hero) = parse_asset_urls(&json, 299970).unwrap();
        assert!(cover.contains("/steam/apps/299970/a526fec7"));
        assert!(cover.contains("library_600x900.jpg"));
        assert!(hero.contains("/steam/apps/299970/7b13dd39"));
        assert!(parse_asset_urls(&json, 999999).is_none());
    }
    #[test]
    fn art_validation_is_strictly_by_appid() {
        // URL: только сегмент ровно этой игры.
        assert!(validate_art_url(
            "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/299970/abc/library_600x900.jpg",
            299970
        ));
        assert!(!validate_art_url(
            "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/2300320/abc/library_600x900.jpg",
            299970
        ));
        // Префикс appid не должен проходить: 299970 != 2999701.
        assert!(!validate_art_url(
            "https://cdn/steam/apps/2999701/library_600x900.jpg",
            299970
        ));
        // Локальный кэш Steam: папка строго appid.
        assert!(validate_local_cache_path(
            Path::new(r"C:\Steam\appcache\librarycache\299970\library_600x900.jpg"),
            299970
        ));
        assert!(!validate_local_cache_path(
            Path::new(r"C:\Steam\appcache\librarycache\2300320\library_600x900.jpg"),
            299970
        ));
        // Собственный кэш: только актуальное имя с _v2, старый отравленный
        // кэш (steam_299970.jpg с чужим артом) отбрасывается.
        assert!(validate_own_cache_path(
            Path::new("/cfg/covers/steam_299970_v2.jpg"),
            299970
        ));
        assert!(!validate_own_cache_path(
            Path::new("/cfg/covers/steam_299970.jpg"),
            299970
        ));
        assert!(!validate_cover_path(
            Path::new("/cfg/covers/steam_2300320_v2.jpg"),
            299970
        ));
    }
}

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
            if let Some(found) = find_apps_node(value) {
                return Some(found);
            }
        }
    }
    None
}

/// Суммарная статистика по всем аккаунтам Steam на машине.
fn scan_localconfig_playtime(steam_dir: &Path) -> std::collections::HashMap<u32, SteamPlaytime> {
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

// --- shortcuts.vdf: бинарный KeyValues -----------------------------------

#[derive(Clone, Debug, PartialEq)]
enum BinKv {
    Str(String),
    Int(i64),
    Obj(Vec<(String, BinKv)>),
}

impl BinKv {
    fn get(&self, key: &str) -> Option<&BinKv> {
        match self {
            BinKv::Obj(entries) => entries
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            BinKv::Str(s) => Some(s),
            _ => None,
        }
    }
    fn as_int(&self) -> Option<i64> {
        match self {
            BinKv::Int(i) => Some(*i),
            BinKv::Str(s) => s.parse().ok(),
            _ => None,
        }
    }
}

fn read_cstring(bytes: &[u8], pos: &mut usize) -> Option<String> {
    let start = *pos;
    while *pos < bytes.len() && bytes[*pos] != 0 {
        *pos += 1;
    }
    if *pos >= bytes.len() {
        return None;
    }
    let text = String::from_utf8_lossy(&bytes[start..*pos]).into_owned();
    *pos += 1; // нуль-терминатор
    Some(text)
}

/// Бинарный KeyValues: тип-байт + имя + значение; 0x08 — конец объекта.
/// Поддерживаются типы, которые реально пишет Steam в shortcuts.vdf
/// (объект, строка, int32, float32, uint64, int64).
fn parse_binary_kv(bytes: &[u8], pos: &mut usize) -> Option<Vec<(String, BinKv)>> {
    let mut entries = Vec::new();
    loop {
        let kind = *bytes.get(*pos)?;
        *pos += 1;
        if kind == 0x08 {
            return Some(entries);
        }
        let name = read_cstring(bytes, pos)?;
        let value = match kind {
            0x00 => BinKv::Obj(parse_binary_kv(bytes, pos)?),
            0x01 => BinKv::Str(read_cstring(bytes, pos)?),
            0x02 => {
                let raw: [u8; 4] = bytes.get(*pos..*pos + 4)?.try_into().ok()?;
                *pos += 4;
                BinKv::Int(i32::from_le_bytes(raw) as i64)
            }
            0x03 => {
                // float32 — для ярлыков не нужен, пропускаем.
                *pos += 4;
                BinKv::Int(0)
            }
            0x07 | 0x0A => {
                let raw: [u8; 8] = bytes.get(*pos..*pos + 8)?.try_into().ok()?;
                *pos += 8;
                BinKv::Int(i64::from_le_bytes(raw))
            }
            _ => return None,
        };
        entries.push((name, value));
    }
}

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

/// Все не-Steam ярлыки по аккаунтам. `None` — Steam/userdata нет,
/// библиотеку трогать нельзя; `Some(vec![])` — ярлыков нет.
pub fn scan_shortcuts() -> Option<Vec<Game>> {
    let steam_dir = find_steam_dir()?;
    let userdata = steam_dir.join("userdata");
    let entries = std::fs::read_dir(&userdata).ok()?;
    let mut games = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path().join("config").join("shortcuts.vdf");
        if let Ok(bytes) = std::fs::read(&path) {
            games.extend(parse_shortcuts_vdf(&bytes));
        }
    }
    games.sort_by_key(|a| a.title.to_lowercase());
    games.dedup_by(|a, b| a.id == b.id);
    Some(games)
}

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
    if let BinKv::Obj(entries) = node {
        for (key, value) in entries {
            if key.eq_ignore_ascii_case(name) {
                return Some(value);
            }
            if let Some(found) = find_bin_node(value, name) {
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
fn scan_achievements(steam_dir: &Path) -> std::collections::HashMap<u32, (u32, u32)> {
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

/// Друзья в играх из localconfig: appid -> сколько друзей сейчас
/// в этой игре. Только если в файле реально есть узел friends с
/// PersonaState/gameid; обычно Steam держит это на сервере, и
/// тогда результат пуст — честно, без выдуманных цифр.
pub fn parse_friends_in_game(text: &str) -> std::collections::HashMap<u32, u32> {
    let root = parse_keyvalues(text);
    let mut out: std::collections::HashMap<u32, u32> = Default::default();
    fn find_friends(node: &Kv) -> Option<&Kv> {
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
                if let Some(found) = find_friends(value) {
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

fn scan_friends_in_game(steam_dir: &Path) -> std::collections::HashMap<u32, u32> {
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

#[cfg(test)]
mod playtime_tests {
    use super::*;

    const LOCALCONFIG: &str = r#"
"UserLocalConfigStore"
{
	"Software"
	{
		"Valve"
		{
			"Steam"
			{
				"apps"
				{
					"570"
					{
						"LastPlayed"		"1735689600"
						"Playtime"		"12345"
						"playtime2wks"		"120"
					}
					"730"
					{
						"playtime"		"60"
					}
					"440"
					{
						"CloudLastSyncTime"		"1735689600"
					}
				}
			}
		}
	}
}
"#;

    #[test]
    fn parses_localconfig_playtime() {
        let stats = parse_localconfig(LOCALCONFIG);
        // 440 без времени, но с облаком — тоже попадает.
        assert_eq!(stats.len(), 3);
        assert_eq!(stats[&440].cloud_last_sync, Some(1735689600));
        assert_eq!(stats[&570].minutes, 12345);
        assert_eq!(stats[&570].last_played, Some(1735689600));
        // Регистр ключа Playtime не важен.
        assert_eq!(stats[&730].minutes, 60);
        assert!(parse_localconfig("мусор").is_empty());
    }

    fn bin_obj(name: &str, body: &[u8], out: &mut Vec<u8>) {
        out.push(0x00);
        out.extend_from_slice(name.as_bytes());
        out.push(0);
        out.extend_from_slice(body);
        out.push(0x08);
    }
    fn bin_str(name: &str, value: &str, out: &mut Vec<u8>) {
        out.push(0x01);
        out.extend_from_slice(name.as_bytes());
        out.push(0);
        out.extend_from_slice(value.as_bytes());
        out.push(0);
    }
    fn bin_int(name: &str, value: i32, out: &mut Vec<u8>) {
        out.push(0x02);
        out.extend_from_slice(name.as_bytes());
        out.push(0);
        out.extend_from_slice(&value.to_le_bytes());
    }

    #[test]
    fn parses_binary_shortcuts() {
        let mut entry = Vec::new();
        bin_int("appid", -123456789, &mut entry);
        bin_str("AppName", "My Emulator Game", &mut entry);
        bin_str("Exe", "\"C:\\Games\\emu.exe\"", &mut entry);
        bin_str("StartDir", "\"C:\\Games\"", &mut entry);
        let mut numbered = Vec::new();
        bin_obj("0", &entry, &mut numbered);
        let mut shortcuts = Vec::new();
        bin_obj("shortcuts", &numbered, &mut shortcuts);
        shortcuts.push(0x08);

        let games = parse_shortcuts_vdf(&shortcuts);
        assert_eq!(games.len(), 1);
        let game = &games[0];
        assert_eq!(game.title, "My Emulator Game");
        assert_eq!(game.source, crate::model::Source::SteamShortcut);
        // Знаковый appid превращается в беззнаковый для URI.
        let unsigned = (-123456789i32) as u32;
        assert_eq!(game.id, format!("shortcut:{unsigned}"));
        assert_eq!(
            game.launch_uri.as_deref(),
            Some(format!("steam://rungameid/{unsigned}").as_str())
        );
        assert_eq!(game.target.as_deref(), Some(r"C:\Games\emu.exe"));
        assert!(parse_shortcuts_vdf(b"garbage").is_empty());
    }

    #[test]
    fn parses_achievements_and_friends_defensively() {
        // UserGameStats: узел achievements с флагами.
        let mut ach = Vec::new();
        for (name, achieved) in [("ACH_ONE", 1), ("ACH_TWO", 0), ("ACH_THREE", 1)] {
            let mut entry = Vec::new();
            bin_int("achieved", achieved, &mut entry);
            bin_obj(name, &entry, &mut ach);
        }
        let mut root = Vec::new();
        bin_obj("achievements", &ach, &mut root);
        root.push(0x08);
        assert_eq!(parse_user_game_stats(&root), Some((2, 3)));
        assert_eq!(parse_achievement_schema_total(&root), Some(3));
        // Мусор и чужая структура — честный None.
        assert_eq!(parse_user_game_stats(b"garbage"), None);
        let mut other = Vec::new();
        bin_str("name", "x", &mut other);
        other.push(0x08);
        assert_eq!(parse_user_game_stats(&other), None);

        // Друзья: онлайн и в игре считается, офлайн — нет.
        let text = r#"
"UserLocalConfigStore" { "friends" {
    "111" { "PersonaState" "1" "gameid" "570" }
    "222" { "PersonaState" "0" "gameid" "570" }
    "333" { "PersonaState" "3" "gameid" "730" }
    "444" { "PersonaState" "1" }
} }"#;
        let friends = parse_friends_in_game(text);
        assert_eq!(friends.get(&570), Some(&1));
        assert_eq!(friends.get(&730), Some(&1));
        assert!(parse_friends_in_game("мусор").is_empty());
    }

    #[test]
    fn appmanifest_update_bytes_and_flags() {
        let acf = super::tests::APPMANIFEST.replace(
            "\n}\n",
            "\n\t\"BytesToDownload\"\t\t\"2000000000\"\n\t\"BytesDownloaded\"\t\t\"500000000\"\n}\n",
        );
        let game = game_from_acf(&acf).unwrap();
        assert_eq!(game.extra.update_bytes, Some(1_500_000_000));
        assert!(game.extra.install_incomplete);
        // Полностью установленная игра обновления не показывает.
        let game = game_from_acf(super::tests::APPMANIFEST).unwrap();
        assert_eq!(game.extra.update_bytes, None);
        assert!(!game.extra.install_incomplete);
    }
}
