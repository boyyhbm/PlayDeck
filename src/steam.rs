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
pub fn scan_installed_games() -> Vec<Game> {
    let Some(steam_dir) = find_steam_dir() else {
        return Vec::new();
    };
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
    games.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
    games.dedup_by(|a, b| a.id == b.id);
    games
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

    const APPMANIFEST: &str = r#"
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
        assert_eq!(
            paths[0],
            PathBuf::from(r"C:\Program Files (x86)\Steam")
        );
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
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(ureq::Proxy::try_from_env())
        .user_agent("PlayDeck/0.2")
        .build()
        .into();
    let url = format!(
        "https://api.steampowered.com/IStoreBrowseService/GetItems/v1/?input_json={}",
        url_encode(&input.to_string())
    );
    let mut resp = match agent.get(&url).call() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("[playdeck] asset_urls({appid}): {e}");
            return None;
        }
    };
    let text = resp.body_mut().read_to_string().ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    let parsed = parse_asset_urls(&json, appid);
    if parsed.is_none() {
        eprintln!("[playdeck] asset_urls({appid}): нет арта в ответе API");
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
