//! Модель данных PlayDeck: игра, библиотека, настройки,
//! надёжное хранение JSON. Разрезано на подмодули чистым
//! перемещением; публичный API прежний (`crate::model::...`).

mod game;
mod library;
mod settings;
mod storage;

#[allow(unused_imports)]
pub use game::{Game, GameExtra, Source};
#[allow(unused_imports)]
pub use library::{
    month_start_unix, now_unix, AppNotification, Collection, Counts, EpicFreeGame, Library,
    ReconcileReport, SaveBackupConfig, ScanOutcome, WishlistItem, LIBRARY_VERSION,
};
#[cfg(test)]
use settings::default_deadzone;
#[allow(unused_imports)]
pub use settings::{Settings, SETTINGS_VERSION};
#[cfg(test)]
use storage::backup_path;
#[allow(unused_imports)]
pub use storage::{load_json, save_json_atomic};

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn upsert_preserves_stats() {
        let mut lib = Library::default();
        let mut g = Game::steam(570, "Dota 2".into());
        g.last_played = Some(100);
        g.playtime_secs = 3600;
        assert!(lib.upsert(g));
        let fresh = Game::steam(570, "Dota 2".into());
        assert!(!lib.upsert(fresh));
        assert_eq!(lib.games.len(), 1);
        assert_eq!(lib.games[0].last_played, Some(100));
        assert_eq!(lib.games[0].playtime_secs, 3600);
    }

    #[test]
    fn console_sort_recent_first() {
        let mut lib = Library::default();
        let mut a = Game::steam(1, "Alpha".into());
        a.last_played = Some(10);
        let mut b = Game::steam(2, "Beta".into());
        b.last_played = Some(99);
        lib.upsert(a);
        lib.upsert(b);
        lib.sort_console();
        assert_eq!(lib.games[0].title, "Beta");
    }

    #[test]
    fn browser_title_from_host() {
        let g = Game::browser("https://krunker.io/".into(), None);
        assert_eq!(g.title, "krunker.io");
    }

    #[test]
    fn hidden_steam_game_does_not_resurrect_and_removed_is_pruned() {
        let mut lib = Library::default();
        lib.reconcile_steam(vec![
            Game::steam(570, "Dota 2".into()),
            Game::steam(730, "CS2".into()),
        ]);
        assert_eq!(lib.games.len(), 2);
        // Пользователь скрыл Dota 2 — обновление Steam её не возвращает.
        lib.hide("steam:570");
        let report = lib.reconcile_steam(vec![
            Game::steam(570, "Dota 2".into()),
            Game::steam(730, "CS2".into()),
            Game::steam(440, "TF2".into()),
        ]);
        assert_eq!(report.added, 1);
        assert!(lib.games.iter().all(|g| g.id != "steam:570"));
        assert_eq!(lib.games.len(), 2);
        // CS2 удалили из Steam — она уходит из PlayDeck, локальные остаются.
        lib.upsert(Game::local(PathBuf::from("/games/local.exe")));
        let report = lib.reconcile_steam(vec![Game::steam(570, "Dota 2".into())]);
        assert_eq!(report.removed, 2); // CS2 и TF2
        assert_eq!(lib.games.len(), 1);
        assert_eq!(lib.games[0].source, Source::Local);
        // Dota всё ещё установлена и скрыта; после удаления из Steam
        // скрытие забывается, переустановка покажет игру.
        assert!(lib.is_hidden("steam:570"));
        lib.reconcile_steam(vec![]);
        assert!(!lib.is_hidden("steam:570"));
        lib.reconcile_steam(vec![Game::steam(570, "Dota 2".into())]);
        assert!(lib.games.iter().any(|g| g.id == "steam:570"));
    }

    #[test]
    fn atomic_save_and_backup_recovery() {
        let dir = std::env::temp_dir().join(format!("playdeck-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("library.json");

        let mut lib = Library::default();
        lib.upsert(Game::steam(570, "Dota 2".into()));
        save_json_atomic(&path, &lib).unwrap();
        lib.upsert(Game::steam(730, "CS2".into()));
        save_json_atomic(&path, &lib).unwrap();
        // Резервная копия содержит предыдущую версию (1 игра).
        assert!(backup_path(&path).exists());

        // Портим основной файл — восстанавливаемся из бэкапа с предупреждением.
        std::fs::write(&path, "{битый json").unwrap();
        let (loaded, warning) = load_json::<Library>(&path);
        let loaded = loaded.expect("восстановление из бэкапа");
        assert_eq!(loaded.games.len(), 1);
        assert!(warning.is_some());
        // Основной файл снова валиден.
        let (again, warning2) = load_json::<Library>(&path);
        assert_eq!(again.unwrap().games.len(), 1);
        assert!(warning2.is_none());

        // Битые и основной, и бэкап: данные не стираются молча,
        // битый файл откладывается, предупреждение возвращается.
        std::fs::write(&path, "мусор").unwrap();
        std::fs::write(backup_path(&path), "мусор").unwrap();
        let (loaded, warning) = load_json::<Library>(&path);
        assert!(loaded.is_none());
        assert!(warning.is_some());
        assert!(!path.exists());
        let corrupt_exists = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains("corrupt"));
        assert!(corrupt_exists);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn upsert_preserves_favorite_rename_and_custom_cover() {
        let mut lib = Library::default();
        let mut g = Game::steam(570, "Dota 2".into());
        g.favorite = true;
        g.title = "Моя Дота".into();
        g.renamed = true;
        g.cover = Some(PathBuf::from("/cfg/covers/custom_x.png"));
        g.custom_cover = true;
        lib.upsert(g);
        // Перескан Steam приносит исходное название и свой арт —
        // пользовательские правки обязаны пережить его.
        let mut fresh = Game::steam(570, "Dota 2".into());
        fresh.playtime_secs = 7200;
        lib.upsert(fresh);
        let g = &lib.games[0];
        assert!(g.favorite);
        assert_eq!(g.title, "Моя Дота");
        assert_eq!(
            g.cover.as_deref(),
            Some(std::path::Path::new("/cfg/covers/custom_x.png"))
        );
        // Время в игре из localconfig подхватывается (максимум).
        assert_eq!(g.playtime_secs, 7200);
    }

    #[test]
    fn reconcile_imported_scopes_to_source() {
        let mut lib = Library::default();
        lib.reconcile_imported(
            &[Source::Epic],
            vec![Game::imported(Source::Epic, "fortnite", "Fortnite".into())],
        );
        lib.upsert(Game::steam(570, "Dota 2".into()));
        lib.hide("epic:fortnite");
        // Перескан Epic: скрытая не воскресает, Steam не тронут.
        let report = lib.reconcile_imported(
            &[Source::Epic],
            vec![Game::imported(Source::Epic, "fortnite", "Fortnite".into())],
        );
        assert_eq!(report.added, 0);
        assert_eq!(lib.games.len(), 1);
        assert!(lib.is_hidden("epic:fortnite"));
        // Epic удалён — скрытие забыто.
        lib.reconcile_imported(&[Source::Epic], vec![]);
        assert!(!lib.is_hidden("epic:fortnite"));
        assert_eq!(lib.games.len(), 1);
    }

    #[test]
    fn settings_default_deadzone_is_reasonable() {
        assert!(Settings::default().deadzone < 0.25);
    }

    #[test]
    fn settings_from_empty_json_get_console_defaults() {
        // Первый запуск / старый файл без новых полей: всё по
        // умолчанию, как у приставки.
        let mut settings: Settings = serde_json::from_str("{}").unwrap();
        settings.migrate_and_sanitize();
        assert!(settings.fullscreen && settings.boot_animation);
        assert!(settings.sound && settings.vibration);
        assert!(!settings.reduce_motion && !settings.kiosk && !settings.autostart);
        assert_eq!(settings.language, "ru");
        assert_eq!(settings.ui_scale, 1.0);
        assert_eq!(settings.version, SETTINGS_VERSION);
    }

    #[test]
    fn settings_migration_replaces_only_untouched_old_deadzone() {
        // v0 с дефолтной мёртвой зоной 0.35 — заменяем.
        let mut old: Settings = serde_json::from_str(r#"{"version":0,"deadzone":0.35}"#).unwrap();
        old.migrate_and_sanitize();
        assert_eq!(old.deadzone, default_deadzone());
        assert_eq!(old.version, SETTINGS_VERSION);
        // Пользователь сам выставил 0.35 уже на новой схеме — не трогаем.
        let mut custom = Settings {
            deadzone: 0.35,
            ..Settings::default()
        };
        custom.migrate_and_sanitize();
        assert_eq!(custom.deadzone, 0.35);
        // И на старой схеме своё значение (не 0.35) сохраняется.
        let mut old_custom: Settings =
            serde_json::from_str(r#"{"version":0,"deadzone":0.5}"#).unwrap();
        old_custom.migrate_and_sanitize();
        assert_eq!(old_custom.deadzone, 0.5);
    }

    #[test]
    fn settings_migration_speeds_up_untouched_old_repeat() {
        // v2 с нетронутым старым дефолтом повтора 450/160 — новый темп.
        let mut old: Settings =
            serde_json::from_str(r#"{"version":2,"repeat_delay_ms":450,"repeat_interval_ms":160}"#)
                .unwrap();
        old.migrate_and_sanitize();
        assert_eq!(old.repeat_delay_ms, 350);
        assert_eq!(old.repeat_interval_ms, 120);
        // Своя пара на старой схеме сохраняется.
        let mut custom: Settings =
            serde_json::from_str(r#"{"version":2,"repeat_delay_ms":450,"repeat_interval_ms":200}"#)
                .unwrap();
        custom.migrate_and_sanitize();
        assert_eq!(custom.repeat_delay_ms, 450);
        assert_eq!(custom.repeat_interval_ms, 200);
    }

    #[test]
    fn settings_sanitize_clamps_ranges_and_language() {
        let mut settings = Settings {
            deadzone: 5.0,
            ui_scale: 0.1,
            language: "de".into(),
            ..Settings::default()
        };
        settings.migrate_and_sanitize();
        assert_eq!(settings.deadzone, 0.90);
        assert_eq!(settings.ui_scale, 0.8);
        assert_eq!(settings.language, "ru");
        let mut en = Settings {
            language: "en".into(),
            ui_scale: 9.0,
            ..Settings::default()
        };
        en.migrate_and_sanitize();
        assert_eq!(en.language, "en");
        assert_eq!(en.ui_scale, 1.5);
    }

    #[test]
    fn settings_round_trip_through_json() {
        let settings = Settings {
            fullscreen: false,
            reduce_motion: true,
            language: "en".into(),
            monitor_index: 2,
            selected_row: Some("steam".into()),
            ..Settings::default()
        };
        let text = serde_json::to_string(&settings).unwrap();
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert!(!back.fullscreen && back.reduce_motion);
        assert_eq!(back.language, "en");
        assert_eq!(back.monitor_index, 2);
        assert_eq!(back.selected_row.as_deref(), Some("steam"));
    }

    #[test]
    fn settings_library_rows_default_migration_and_sanitize() {
        // Старый профиль без поля: ровно «Все игры» + «Избранное».
        let mut old: Settings = serde_json::from_str(r#"{"version":3,"fullscreen":true}"#).unwrap();
        old.migrate_and_sanitize();
        assert_eq!(old.library_rows, vec!["all", "favorites"]);
        // Свой набор и порядок сохраняются как есть.
        let mut custom: Settings =
            serde_json::from_str(r#"{"version":3,"library_rows":["steam","collection:c1","all"]}"#)
                .unwrap();
        custom.migrate_and_sanitize();
        assert_eq!(custom.library_rows, vec!["steam", "collection:c1", "all"]);
        // Дубли/мусор вычищаются, пустой список — fallback «all».
        let mut garbage: Settings =
            serde_json::from_str(r#"{"version":3,"library_rows":["all","all","нет"]}"#).unwrap();
        garbage.migrate_and_sanitize();
        assert_eq!(garbage.library_rows, vec!["all"]);
        let mut empty: Settings =
            serde_json::from_str(r#"{"version":3,"library_rows":[]}"#).unwrap();
        empty.migrate_and_sanitize();
        assert_eq!(empty.library_rows, vec!["all"]);
        // Round-trip через JSON не теряет ряды.
        let text = serde_json::to_string(&custom).unwrap();
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(back.library_rows, custom.library_rows);
    }

    #[test]
    fn game_extra_merge_keeps_known_and_clears_update() {
        let mut extra = GameExtra {
            achievements_unlocked: Some(12),
            achievements_total: Some(40),
            update_bytes: Some(1_000),
            cloud_last_sync: Some(100),
            ..Default::default()
        };
        assert_eq!(extra.achievements_percent(), Some(30));
        // Новый скан без достижений/облака, но обновление завершено.
        extra.merge_from(GameExtra::default());
        assert_eq!(extra.achievements_unlocked, Some(12));
        assert_eq!(extra.cloud_last_sync, Some(100));
        assert_eq!(extra.update_bytes, None);
        // Свежие значения побеждают.
        extra.merge_from(GameExtra {
            achievements_unlocked: Some(13),
            ..Default::default()
        });
        assert_eq!(extra.achievements_unlocked, Some(13));
        assert_eq!(GameExtra::default().achievements_percent(), None);
    }

    #[test]
    fn settings_accessibility_defaults_and_clamps() {
        let mut settings: Settings = serde_json::from_str("{}").unwrap();
        settings.migrate_and_sanitize();
        assert_eq!(settings.repeat_delay_ms, 350);
        assert_eq!(settings.repeat_interval_ms, 120);
        assert!(!settings.invert_stick_x && !settings.invert_stick_y);
        assert_eq!(settings.art_cache_limit_mb, 1024);
        settings.repeat_delay_ms = 5;
        settings.repeat_interval_ms = 99_999;
        settings.migrate_and_sanitize();
        assert_eq!(settings.repeat_delay_ms, 120);
        assert_eq!(settings.repeat_interval_ms, 600);
    }
    #[test]
    fn play_history_weekly_is_honest_without_data() {
        let mut game = Game::steam(570, "Dota 2".into());
        // Истории нет — честное None, а не 0.
        assert_eq!(game.playtime_last_week(1_700_000_000), None);
        let now = 1_700_000_000;
        game.record_session(now, 3600);
        game.record_session(now + 60, 1800); // тот же день суммируется
        game.record_session(now - 3 * 86_400, 7200);
        game.record_session(now - 30 * 86_400, 99_999); // вне недели
        assert_eq!(game.playtime_last_week(now), Some(3600 + 1800 + 7200));
        // Нулевая сессия не создаёт историю.
        let mut fresh = Game::steam(1, "X".into());
        fresh.record_session(now, 0);
        assert_eq!(fresh.playtime_last_week(now), None);
    }

    #[test]
    fn partial_scan_never_removes_games_or_forgets_hidden() {
        let mut lib = Library::default();
        lib.reconcile_steam(vec![
            Game::steam(570, "Dota 2".into()),
            Game::steam(730, "CS2".into()),
        ]);
        lib.hide("steam:730");
        // Диск с Dota отключён: скан частичный и видит только новую игру.
        let report = lib.reconcile_scan(
            &[Source::Steam],
            ScanOutcome::Partial {
                games: vec![Game::steam(440, "TF2".into())],
                missing: vec!["D:\\SteamLibrary недоступна".into()],
            },
        );
        assert!(report.partial);
        assert_eq!(report.removed, 0);
        assert_eq!(report.added, 1);
        // Dota не удалена, скрытие CS2 не забыто.
        assert!(lib.games.iter().any(|g| g.id == "steam:570"));
        assert!(lib.is_hidden("steam:730"));
        // Скрытая игра в частичном скане не воскресает.
        let report = lib.reconcile_scan(
            &[Source::Steam],
            ScanOutcome::Partial {
                games: vec![Game::steam(730, "CS2".into())],
                missing: vec!["частично".into()],
            },
        );
        assert_eq!(report.added, 0);
        assert!(lib.games.iter().all(|g| g.id != "steam:730"));
        // NotFound вообще ничего не трогает.
        let before = lib.games.len();
        let report = lib.reconcile_scan(&[Source::Steam], ScanOutcome::NotFound);
        assert_eq!(report.removed, 0);
        assert_eq!(lib.games.len(), before);
        // Полный скан по-прежнему удаляет отсутствующие.
        let report = lib.reconcile_scan(
            &[Source::Steam],
            ScanOutcome::Complete(vec![Game::steam(570, "Dota 2".into())]),
        );
        assert!(!report.partial);
        assert!(report.removed >= 1);
        assert!(!lib.is_hidden("steam:730"));
    }

    #[test]
    fn load_json_restores_from_backup_when_main_missing() {
        let dir =
            std::env::temp_dir().join(format!("playdeck-test-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("library.json");
        let mut lib = Library::default();
        lib.upsert(Game::steam(570, "Dota 2".into()));
        save_json_atomic(&path, &lib).unwrap();
        lib.upsert(Game::steam(730, "CS2".into()));
        save_json_atomic(&path, &lib).unwrap();
        // Основной файл пропал, .bak жив (предыдущая версия, 1 игра):
        // восстанавливаемся из него, а не получаем пустой дефолт.
        std::fs::remove_file(&path).unwrap();
        let (loaded, warning) = load_json::<Library>(&path);
        let loaded = loaded.expect("восстановление из .bak при отсутствующем main");
        assert_eq!(loaded.games.len(), 1);
        assert!(warning.is_some());
        assert!(path.exists(), "основной файл пересоздан из бэкапа");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unknown_source_does_not_lose_file_and_round_trips() {
        // Файл от более нового PlayDeck с неизвестным источником.
        let text = r#"{"games":[
            {"id":"steam:570","title":"Dota 2","source":"steam","appid":570},
            {"id":"future:1","title":"Future Game","source":"future-store"}
        ],"hidden_ids":[]}"#;
        let lib: Library = serde_json::from_str(text).expect("весь файл не теряется");
        assert_eq!(lib.games.len(), 2);
        let future = &lib.games[1];
        assert_eq!(future.source, Source::Local);
        assert_eq!(future.unknown_source.as_deref(), Some("future-store"));
        assert!(!future.source.is_imported());
        // Обратно в файл пишется исходная строка.
        let out = serde_json::to_string(&lib).unwrap();
        assert!(out.contains(r#""source":"future-store""#), "{out}");
        let back: Library = serde_json::from_str(&out).unwrap();
        assert_eq!(
            back.games[1].unknown_source.as_deref(),
            Some("future-store")
        );
    }

    #[test]
    fn history_keeps_more_than_90_days_with_monthly_aggregates() {
        let mut game = Game::steam(570, "Dota 2".into());
        let now = 1_735_689_600; // 2025-01-01
        game.record_session(now - 400 * 86_400, 3600); // > года назад
        game.record_session(now - 100 * 86_400, 1800); // > 90 дней
        game.record_session(now, 900);
        // Ничего не обрезано.
        assert_eq!(game.play_history.len(), 3);
        assert_eq!(game.total_history_secs(), 3600 + 1800 + 900);
        // Месячные агрегаты сходятся с дневными.
        let monthly_total: u64 = game.play_history_monthly.iter().map(|(_, s)| *s).sum();
        assert_eq!(monthly_total, game.total_history_secs());
        assert_eq!(game.play_history_monthly.len(), 3);
        // playtime_between по окну.
        assert_eq!(
            game.playtime_between(now - 200 * 86_400, now + 86_400),
            2700
        );
        // Пересборка агрегатов из дней (данные до v0.6).
        game.play_history_monthly.clear();
        assert!(game.rebuild_history_aggregates());
        assert!(!game.rebuild_history_aggregates());
        // month_start_unix на известных датах.
        assert_eq!(month_start_unix(1_705_276_800), 1_704_067_200); // 2024-01-15 -> 01-01
        assert_eq!(month_start_unix(1_703_980_800), 1_701_388_800); // 2023-12-31 -> 12-01
        assert_eq!(month_start_unix(1_709_164_800), 1_706_745_600); // 2024-02-29 -> 02-01
    }

    #[test]
    fn settings_theme_volume_sanitize() {
        let mut settings: Settings =
            serde_json::from_str(r#"{"theme_mode":"neon","accent":"plaid","sound_volume":7}"#)
                .unwrap();
        settings.migrate_and_sanitize();
        assert_eq!(settings.theme_mode, "dark");
        assert_eq!(settings.accent, "blue");
        assert_eq!(settings.sound_volume, 1.0);
        assert!(!settings.onboarded && !settings.ambient);
        let mut light: Settings =
            serde_json::from_str(r#"{"theme_mode":"light","accent":"pink"}"#).unwrap();
        light.migrate_and_sanitize();
        assert_eq!(light.theme_mode, "light");
        assert_eq!(light.accent, "pink");
    }
}
