//! Steam discovery: find the installation, enumerate library folders
//! (`libraryfolders.vdf`) and installed games (`appmanifest_*.acf`).
//! The VDF/ACF format is Valve's KeyValues text format; the parser here is
//! deliberately small and covered by fixture tests.

//! Разрезано на подмодули чистым перемещением; публичный API
//! прежний (`crate::steam::...`).

mod achievements;
mod covers;
mod kv;
mod localconfig;
mod scan;
mod shortcuts;

#[cfg(test)]
use crate::model::ScanOutcome;
#[allow(unused_imports)]
pub use achievements::{
    newly_unlocked, parse_achievement_details, parse_achievement_schema_names,
    parse_achievement_schema_total, parse_friends_in_game, parse_user_game_stats,
    scan_achievement_details, AchievementDetail,
};
#[allow(unused_imports)]
pub use covers::{
    asset_urls, cover_cache_name, download_cover, parse_asset_urls, validate_art_url,
    validate_cover_path, validate_local_cache_path, validate_own_cache_path,
};
#[allow(unused_imports)]
pub use kv::{parse_keyvalues, Kv, MAX_KV_DEPTH};
#[allow(unused_imports)]
pub use localconfig::{parse_localconfig, SteamPlaytime};
#[cfg(test)]
use scan::scan_installed_in;
#[allow(unused_imports)]
pub use scan::{
    find_steam_dir, game_from_acf, library_folders, library_paths_from_vdf, scan_installed_games,
    scan_installed_games_outcome,
};
#[allow(unused_imports)]
pub use shortcuts::{parse_shortcuts_vdf, scan_shortcuts, scan_shortcuts_outcome};
#[cfg(test)]
use std::path::{Path, PathBuf};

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
    fn keyvalues_depth_is_limited() {
        // Тысяча вложенных блоков не переполняет стек и не вешает парсер.
        let mut text = String::new();
        for i in 0..1000 {
            text.push_str(&format!("\"k{i}\" {{ "));
        }
        text.push_str("\"leaf\" \"x\" ");
        for _ in 0..1000 {
            text.push_str("} ");
        }
        let root = parse_keyvalues(&text);
        assert!(root.get("k0").is_some());
        // Бинарный KV с глубокой вложенностью честно отклоняется.
        let mut bytes = Vec::new();
        for _ in 0..1000 {
            bytes.push(0x00);
            bytes.extend_from_slice(b"n\0");
        }
        bytes.push(0x08);
        assert!(parse_shortcuts_vdf(&bytes).is_empty());
        assert!(parse_user_game_stats(&bytes).is_none());
    }

    #[test]
    fn scan_with_missing_library_folder_is_partial() {
        let root = std::env::temp_dir().join(format!("playdeck-steam-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let steamapps = root.join("steamapps");
        std::fs::create_dir_all(&steamapps).unwrap();
        // Одна игра в главной папке, вторая папка библиотеки на
        // отключённом диске.
        std::fs::write(
            steamapps.join("appmanifest_570.acf"),
            APPMANIFEST.replace("1091500", "570"),
        )
        .unwrap();
        let missing_dir = root.join("disconnected-drive").join("SteamLibrary");
        let vdf = format!(
            "\"libraryfolders\" {{ \"0\" {{ \"path\" \"{}\" }} \"1\" {{ \"path\" \"{}\" }} }}",
            root.display().to_string().replace('\\', "\\\\"),
            missing_dir.display().to_string().replace('\\', "\\\\")
        );
        std::fs::write(steamapps.join("libraryfolders.vdf"), vdf).unwrap();
        match scan_installed_in(&root) {
            ScanOutcome::Partial { games, missing } => {
                assert_eq!(games.len(), 1);
                assert!(!missing.is_empty());
            }
            other => panic!("ожидался Partial, получен {other:?}"),
        }
        // Все папки на месте — полный скан.
        std::fs::create_dir_all(missing_dir.join("steamapps")).unwrap();
        assert!(matches!(
            scan_installed_in(&root),
            ScanOutcome::Complete(games) if games.len() == 1
        ));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parser_tolerates_comments_and_bare_tokens() {
        let kv = parse_keyvalues("// comment\n\"a\" { \"b\" c }");
        assert_eq!(kv.get("a").and_then(|a| a.get_str("b")), Some("c"));
    }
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

    #[test]
    fn achievement_details_names_dates_and_newly_unlocked() {
        // Статистика: одно открыто с датой, одно закрыто.
        let mut ach = Vec::new();
        let mut one = Vec::new();
        bin_int("achieved", 1, &mut one);
        bin_int("unlock_time", 1_700_000_000, &mut one);
        bin_obj("ACH_ONE", &one, &mut ach);
        let mut two = Vec::new();
        bin_int("achieved", 0, &mut two);
        bin_obj("ACH_TWO", &two, &mut ach);
        let mut stats = Vec::new();
        bin_obj("achievements", &ach, &mut stats);
        stats.push(0x08);
        // Схема: displayName локализованным объектом.
        let mut schema_ach = Vec::new();
        let mut entry = Vec::new();
        bin_str("name", "ACH_ONE", &mut entry);
        let mut display = Vec::new();
        bin_str("english", "First Steps", &mut display);
        bin_str("russian", "Первые шаги", &mut display);
        bin_obj("displayName", &display, &mut entry);
        bin_obj("0", &entry, &mut schema_ach);
        let mut schema = Vec::new();
        bin_obj("achievements", &schema_ach, &mut schema);
        schema.push(0x08);

        let details = parse_achievement_details(&stats, Some(&schema));
        assert_eq!(details.len(), 2);
        assert_eq!(details[0].title(), "Первые шаги");
        assert!(details[0].unlocked);
        assert_eq!(details[0].unlock_unix, Some(1_700_000_000));
        // Без схемы — техническое имя, честно.
        let bare = parse_achievement_details(&stats, None);
        assert_eq!(bare[0].title(), "ACH_ONE");
        assert!(parse_achievement_details(b"garbage", None).is_empty());

        let before = vec![AchievementDetail {
            api_name: "ACH_ONE".into(),
            display_name: None,
            unlocked: false,
            unlock_unix: None,
        }];
        let new = newly_unlocked(&before, &details);
        assert_eq!(new.len(), 1);
        assert_eq!(new[0].api_name, "ACH_ONE");
        assert!(newly_unlocked(&details, &details).is_empty());
    }
}
