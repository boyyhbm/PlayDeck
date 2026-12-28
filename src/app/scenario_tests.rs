//! Сценарные тесты навигации: целые пользовательские сценарии
//! через `handle_nav` на приложении в памяти (без файлов и окна).
//! Покрывают библиотеку, ряды, верхнюю панель, настройки, меню
//! игры, поиск, диалоги и полную клавиатурную навигацию.

use super::update::{keyboard_held_direction, keyboard_navs};
use super::*;
use std::collections::HashSet;

fn test_app() -> PlayDeck {
    let mut games = vec![
        Game::steam(570, "Dota 2".into()),
        Game::steam(730, "Counter-Strike 2".into()),
        Game::steam(440, "Team Fortress 2".into()),
        Game::browser("https://krunker.io".into(), Some("Krunker".into())),
    ];
    games[0].favorite = true;
    // Все Steam-игры в ряду «Продолжить» — навигация вправо
    // реально меняет игру внутри одного ряда.
    games[0].last_played = Some(1_700_000_300);
    games[1].last_played = Some(1_700_000_200);
    games[2].last_played = Some(1_700_000_100);
    PlayDeck::for_test(games)
}

fn selected_title(app: &PlayDeck) -> String {
    app.lib.library().games[app.selected].title.clone()
}

#[test]
fn scenario_browse_rows_and_topbar() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    assert!(!app.rows.is_empty());
    let first = selected_title(&app);
    // Вправо по ряду меняет игру, влево возвращает.
    app.handle_nav(Nav::Right, &ctx);
    assert_ne!(selected_title(&app), first);
    app.handle_nav(Nav::Left, &ctx);
    assert_eq!(selected_title(&app), first);
    // End — последняя карточка ряда, Home — первая.
    app.handle_nav(Nav::Last, &ctx);
    let last = selected_title(&app);
    app.handle_nav(Nav::First, &ctx);
    assert_eq!(selected_title(&app), first);
    assert_ne!(last, first);
    // Вверх из первого ряда — верхняя панель, вниз — обратно.
    app.row_focus = 0;
    app.sync_row_to_selected();
    app.handle_nav(Nav::Up, &ctx);
    assert!(matches!(app.focus_zone, FocusZone::TopBar));
    // ↑ из первого ряда — на поиск, НЕ на питание (индекс 4).
    assert_eq!(app.top_focus, 0);
    app.handle_nav(Nav::Right, &ctx);
    assert_eq!(app.top_focus, 1);
    app.handle_nav(Nav::Down, &ctx);
    assert!(matches!(app.focus_zone, FocusZone::Library));
    // Вниз из последнего ряда — зона действий (+ Игра с геймпада).
    app.row_focus = app.rows.len() - 1;
    app.handle_nav(Nav::Down, &ctx);
    assert!(matches!(
        app.focus_zone,
        FocusZone::Actions | FocusZone::Banner
    ));
    app.handle_nav(Nav::Up, &ctx);
    assert!(matches!(app.focus_zone, FocusZone::Library));
    // X — избранное toggle прямо из библиотеки.
    let was_fav = app.lib.library().games[app.selected].favorite;
    app.handle_nav(Nav::Alt, &ctx);
    assert_ne!(app.lib.library().games[app.selected].favorite, was_fav);
    app.handle_nav(Nav::Alt, &ctx);
    assert_eq!(app.lib.library().games[app.selected].favorite, was_fav);
    // B/○ открывает настоящее меню питания ПК, а не закрывает
    // приложение; Back отменяет. Выход из PlayDeck — отдельным
    // пунктом с подтверждением «Нет» по умолчанию.
    app.handle_nav(Nav::Back, &ctx);
    assert!(app.power_menu.is_some());
    app.handle_nav(Nav::Back, &ctx);
    assert!(app.power_menu.is_none());
}

#[test]
fn scenario_settings_open_navigate_close() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    // Menu открывает настройки разделами: сначала «Общие».
    app.handle_nav(Nav::Menu, &ctx);
    assert!(app.show_settings);
    assert_eq!(app.settings_section, SettingsSection::General);
    let general = app.settings_rows();
    assert!(general.contains(&SettingsRow::Profile));
    assert!(general.contains(&SettingsRow::Onboarding));
    // Триггеры/страницы листают разделы.
    app.handle_nav(Nav::PageRight, &ctx);
    assert_eq!(app.settings_section, SettingsSection::Gamepad);
    let gamepad = app.settings_rows();
    assert!(gamepad.contains(&SettingsRow::RepeatSpeed));
    assert!(gamepad.contains(&SettingsRow::InvertStickX));
    // Вниз/вверх, End/Home по списку раздела.
    app.handle_nav(Nav::Down, &ctx);
    assert_eq!(app.settings_focus, 1);
    app.handle_nav(Nav::Last, &ctx);
    assert_eq!(app.settings_focus, gamepad.len() - 1);
    app.handle_nav(Nav::First, &ctx);
    assert_eq!(app.settings_focus, 0);
    // Скорость повтора переключается влево/вправо.
    let repeat_row = gamepad
        .iter()
        .position(|row| *row == SettingsRow::RepeatSpeed)
        .unwrap();
    app.settings_focus = repeat_row;
    let before = app.lib.settings().repeat_delay_ms;
    app.handle_nav(Nav::Right, &ctx);
    assert_ne!(app.lib.settings().repeat_delay_ms, before);
    app.handle_nav(Nav::Left, &ctx);
    assert_eq!(app.lib.settings().repeat_delay_ms, before);
    // Инверсия стика переключается Confirm.
    let invert_row = gamepad
        .iter()
        .position(|row| *row == SettingsRow::InvertStickY)
        .unwrap();
    app.settings_focus = invert_row;
    app.handle_nav(Nav::Confirm, &ctx);
    assert!(app.lib.settings().invert_stick_y);
    // Следующие разделы: внешний вид, библиотеки, диагностика, о программе.
    app.handle_nav(Nav::PageRight, &ctx);
    assert_eq!(app.settings_section, SettingsSection::Appearance);
    let appearance = app.settings_rows();
    assert!(appearance.contains(&SettingsRow::HighContrast));
    assert!(appearance.contains(&SettingsRow::HoldMode));
    assert!(appearance.contains(&SettingsRow::Theme));
    assert!(appearance.contains(&SettingsRow::Accent));
    assert!(appearance.contains(&SettingsRow::Volume));
    assert!(appearance.contains(&SettingsRow::Ambient));
    app.handle_nav(Nav::PageRight, &ctx);
    assert!(app.settings_rows().contains(&SettingsRow::ClearCache));
    app.handle_nav(Nav::PageRight, &ctx);
    assert!(app.settings_rows().contains(&SettingsRow::SelfUpdate));
    app.handle_nav(Nav::PageRight, &ctx);
    assert_eq!(app.settings_section, SettingsSection::About);
    assert!(app.settings_rows().contains(&SettingsRow::Uninstall));
    // PageLeft назад, Back закрывает настройки.
    app.handle_nav(Nav::PageLeft, &ctx);
    assert_eq!(app.settings_section, SettingsSection::Diagnostics);
    // B из списка — сначала в разделы, повторный B закрывает.
    app.handle_nav(Nav::Back, &ctx);
    assert!(app.show_settings);
    assert!(app.settings_focus_sections);
    app.handle_nav(Nav::Back, &ctx);
    assert!(!app.show_settings);
}

#[test]
fn scenario_library_rows_settings_toggle_and_order() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    // По умолчанию только «Все игры» и «Избранное».
    let row_ids: Vec<&str> = app.rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(row_ids, vec!["all", "favorites"]);
    // Настройки → Библиотеки → Ряды библиотеки.
    app.handle_nav(Nav::Menu, &ctx);
    app.settings_section = SettingsSection::Libraries;
    let rows = app.settings_rows();
    app.settings_focus = rows
        .iter()
        .position(|row| *row == SettingsRow::LibraryRows)
        .unwrap();
    app.handle_nav(Nav::Confirm, &ctx);
    assert!(matches!(app.settings_mode, SettingsMode::Rows));
    // Включаем Steam: ряд добавляется в конец и появляется в библиотеке.
    let candidates = app.library_row_candidates();
    app.rows_focus = candidates.iter().position(|c| c.id == "steam").unwrap();
    app.handle_nav(Nav::Confirm, &ctx);
    assert_eq!(
        app.lib.settings().library_rows,
        vec!["all", "favorites", "steam"]
    );
    let row_ids: Vec<&str> = app.rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(row_ids, vec!["all", "favorites", "steam"]);
    // LT двигает включённый ряд вверх, фокус следует за ним.
    app.handle_nav(Nav::PageLeft, &ctx);
    assert_eq!(
        app.lib.settings().library_rows,
        vec!["all", "steam", "favorites"]
    );
    let candidates = app.library_row_candidates();
    assert_eq!(candidates[app.rows_focus].id, "steam");
    // Выключаем «Все игры» и «Избранное» — остаётся только Steam,
    // последний ряд выключить нельзя.
    for id in ["all", "favorites"] {
        let candidates = app.library_row_candidates();
        app.rows_focus = candidates.iter().position(|c| c.id == id).unwrap();
        app.handle_nav(Nav::Left, &ctx);
    }
    assert_eq!(app.lib.settings().library_rows, vec!["steam"]);
    let candidates = app.library_row_candidates();
    app.rows_focus = candidates.iter().position(|c| c.id == "steam").unwrap();
    app.handle_nav(Nav::Confirm, &ctx);
    assert_eq!(app.lib.settings().library_rows, vec!["steam"]);
    // Библиотека не пуста и фокус валиден.
    assert_eq!(app.rows.len(), 1);
    assert_eq!(app.rows[0].id, "steam");
    assert!(app.row_focus < app.rows.len());
    // Back возвращает в список настроек.
    app.handle_nav(Nav::Back, &ctx);
    assert!(matches!(app.settings_mode, SettingsMode::List));
}

#[test]
fn scenario_settings_search_filters_across_sections() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.handle_nav(Nav::Menu, &ctx);
    // Search открывает поиск по настройкам.
    app.handle_nav(Nav::Search, &ctx);
    assert!(matches!(
        app.keyboard.as_ref().map(|kb| &kb.mode),
        Some(KbMode::SettingsSearch)
    ));
    // Вводим запрос напрямую и завершаем клавиатуру.
    app.keyboard.as_mut().unwrap().buffer = "тема".to_string();
    app.finish_keyboard();
    assert!(app.keyboard.is_none());
    let rows = app.settings_rows();
    assert!(
        rows.contains(&SettingsRow::Theme),
        "поиск нашёл тему: {rows:?}"
    );
    assert!(!rows.contains(&SettingsRow::RepeatSpeed));
    // Back сначала сбрасывает запрос, потом закрывает.
    app.handle_nav(Nav::Back, &ctx);
    assert!(app.show_settings);
    assert!(app.settings_query.is_empty());
    app.handle_nav(Nav::Back, &ctx);
    assert!(app.show_settings && app.settings_focus_sections);
    app.handle_nav(Nav::Back, &ctx);
    assert!(!app.show_settings);
}

#[test]
fn scenario_theme_and_accent_cycle() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.handle_nav(Nav::Menu, &ctx);
    app.handle_nav(Nav::PageRight, &ctx);
    app.handle_nav(Nav::PageRight, &ctx); // Appearance
    let rows = app.settings_rows();
    let theme_row = rows.iter().position(|r| *r == SettingsRow::Theme).unwrap();
    app.settings_focus = theme_row;
    let before = app.lib.settings().theme_mode.clone();
    app.handle_nav(Nav::Right, &ctx);
    assert_ne!(app.lib.settings().theme_mode, before);
    let accent_row = rows.iter().position(|r| *r == SettingsRow::Accent).unwrap();
    app.settings_focus = accent_row;
    let accent_before = app.lib.settings().accent.clone();
    app.handle_nav(Nav::Right, &ctx);
    assert_ne!(app.lib.settings().accent, accent_before);
    // Громкость регулируется и ограничена 0..=1.
    let volume_row = rows.iter().position(|r| *r == SettingsRow::Volume).unwrap();
    app.settings_focus = volume_row;
    for _ in 0..20 {
        app.handle_nav(Nav::Right, &ctx);
    }
    assert!(app.lib.settings().sound_volume <= 1.0);
}

#[test]
fn scenario_onboarding_flow_and_skip() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.open_onboarding();
    assert!(app.onboarding.is_some());
    // Листаем шаги Confirm до внешнего вида и меняем тему.
    for _ in 0..3 {
        app.handle_nav(Nav::Confirm, &ctx);
    }
    assert_eq!(app.onboarding.as_ref().unwrap().step, 3);
    app.handle_nav(Nav::Right, &ctx);
    // Вниз к кнопкам (тема, акцент, назад, далее), «Далее» —
    // последний шаг, Confirm завершает и ставит onboarded.
    for _ in 0..3 {
        app.handle_nav(Nav::Down, &ctx);
    }
    app.handle_nav(Nav::Confirm, &ctx);
    assert_eq!(app.onboarding.as_ref().unwrap().step, 4);
    app.handle_nav(Nav::Confirm, &ctx);
    assert!(app.onboarding.is_none());
    assert!(app.lib.settings().onboarded);
    // Повторный показ и пропуск Back.
    app.open_onboarding();
    app.handle_nav(Nav::Back, &ctx);
    assert!(app.onboarding.is_none());
}

#[test]
fn scenario_game_screen_actions() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    // Экран игры — детали (Y/I), а не Confirm: A играет сразу.
    app.open_game_screen();
    assert!(app.game_screen.is_some());
    assert_eq!(app.lib.library().games[app.selected].launch_count, 0);
    // Вправо по действиям, избранное переключается.
    app.handle_nav(Nav::Right, &ctx);
    let was = app.lib.library().games[app.selected].favorite;
    app.handle_nav(Nav::Confirm, &ctx);
    assert_ne!(app.lib.library().games[app.selected].favorite, was);
    assert!(app.game_screen.is_some());
    // Back возвращает в библиотеку.
    app.handle_nav(Nav::Back, &ctx);
    assert!(app.game_screen.is_none());
}

#[test]
fn scenario_profiles_delete_protection() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.open_profile_picker();
    app.profile_picker.as_mut().unwrap().focus = 0;
    // Единственный/активный профиль удалить нельзя.
    app.handle_nav(Nav::Delete, &ctx);
    assert!(app.dialog.is_none());
    assert_eq!(app.lib.profiles().len(), 1);
    // Создаём второй через сервис и удаляем неактивный с диалогом.
    let second = app.lib.create_profile("Гость").expect("второй профиль");
    app.profile_picker.as_mut().unwrap().focus = 1;
    app.handle_nav(Nav::Delete, &ctx);
    assert!(matches!(app.dialog, Some(Dialog::ProfileDelete(_))));
    assert!(!app.dialog_yes, "по умолчанию Отмена");
    app.handle_nav(Nav::Right, &ctx);
    app.handle_nav(Nav::Confirm, &ctx);
    assert!(app.dialog.is_none());
    assert_eq!(app.lib.profiles().len(), 1);
    assert!(app.lib.profiles().iter().all(|p| p.id != second));
}

#[test]
fn scenario_uninstall_dialog_defaults_to_cancel() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.dialog = Some(Dialog::Uninstall);
    app.dialog_yes = false;
    app.uninstall_plan = crate::uninstall::build_plan(crate::uninstall::UninstallPaths {
        data_dir: std::path::PathBuf::from("/tmp/playdeck-test/PlayDeck"),
        install_dir: None,
        installer_dir: None,
        shortcuts: Vec::new(),
        autostart_file: None,
        current_exe: std::path::PathBuf::from("/opt/playdeck/playdeck"),
        temp_dir: std::path::PathBuf::from("/tmp"),
    })
    .ok();
    // Confirm на «Отмена» закрывает без удаления.
    app.handle_nav(Nav::Confirm, &ctx);
    assert!(app.dialog.is_none());
    assert!(!app.uninstalling);
    // Одиночный Confirm на «Удалить всё» не удаляет: нужно удержание.
    app.dialog = Some(Dialog::Uninstall);
    app.dialog_yes = true;
    app.handle_nav(Nav::Confirm, &ctx);
    assert!(app.dialog.is_some(), "одно нажатие не должно удалять");
    assert!(!app.uninstalling);
}

#[test]
fn scenario_context_menu_and_favorite() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    // Меню игры открывается, навигация внутри, избранное переключается.
    app.handle_nav(Nav::Context, &ctx);
    assert!(app.context_menu.is_some());
    app.handle_nav(Nav::Down, &ctx);
    assert_eq!(app.context_menu.as_ref().unwrap().focus, 1);
    let was_favorite = app.lib.library().games[app.selected].favorite;
    app.handle_nav(Nav::Confirm, &ctx); // «В избранное» / «Убрать»
    assert!(app.context_menu.is_none());
    let now_favorite = app
        .lib
        .library()
        .games
        .iter()
        .find(|g| g.title == "Dota 2")
        .map(|g| g.favorite)
        .unwrap();
    assert_ne!(now_favorite, was_favorite);
    // Back закрывает меню без действий.
    app.handle_nav(Nav::Context, &ctx);
    app.handle_nav(Nav::Back, &ctx);
    assert!(app.context_menu.is_none());
}

#[test]
fn scenario_search_keyboard() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.handle_nav(Nav::Search, &ctx);
    assert!(app.keyboard.is_some());
    // Печатаем через экранную клавиатуру: фокус на первой клавише
    // ряда цифр; двигаемся и подтверждаем ввод символа.
    app.handle_nav(Nav::Down, &ctx);
    app.handle_nav(Nav::Confirm, &ctx);
    assert!(!app.keyboard.as_ref().unwrap().buffer.is_empty());
    // X/□ стирает символ.
    app.handle_nav(Nav::Alt, &ctx);
    assert!(app.keyboard.as_ref().unwrap().buffer.is_empty());
    // Back закрывает поиск.
    app.handle_nav(Nav::Back, &ctx);
    assert!(app.keyboard.is_none());
}

#[test]
fn scenario_first_launch_confirmation() {
    let ctx = egui::Context::default();
    // Вручную добавленная игра: первый запуск требует подтверждения.
    let mut local = Game::local(PathBuf::from("/games/cool.exe"));
    local.last_played = Some(1_700_000_100);
    let mut app = PlayDeck::for_test(vec![local]);
    // A в библиотеке играет сразу: первый запуск ручной игры
    // открывает диалог подтверждения, а не экран игры.
    app.handle_nav(Nav::Confirm, &ctx);
    assert!(app.game_screen.is_none());
    assert!(matches!(
        app.dialog,
        Some(Dialog::LaunchConfirm {
            reason: LaunchConfirmReason::FirstLaunch,
            ..
        })
    ));
    // «Нет» — игра не запускалась и не стала доверенной.
    app.handle_nav(Nav::Confirm, &ctx);
    assert!(app.dialog.is_none());
    assert!(!app.lib.library().games[0].trusted);
    assert_eq!(app.lib.library().games[0].launch_count, 0);
}

#[test]
fn scenario_full_keyboard_navigation() {
    // Маппинг клавиш: все действия достижимы с клавиатуры.
    let keys = |list: &[egui::Key]| list.iter().copied().collect::<HashSet<_>>();
    assert_eq!(
        keyboard_navs(&keys(&[egui::Key::Enter]), false, false),
        vec![Nav::Confirm]
    );
    assert_eq!(
        keyboard_navs(&keys(&[egui::Key::Escape]), false, false),
        vec![Nav::Back]
    );
    assert_eq!(
        keyboard_navs(&keys(&[egui::Key::M]), false, false),
        vec![Nav::Context]
    );
    assert_eq!(
        keyboard_navs(&keys(&[egui::Key::Slash]), false, false),
        vec![Nav::Search]
    );
    assert_eq!(
        keyboard_navs(&keys(&[egui::Key::Home]), false, false),
        vec![Nav::First]
    );
    assert_eq!(
        keyboard_navs(&keys(&[egui::Key::End]), false, false),
        vec![Nav::Last]
    );
    assert_eq!(
        keyboard_navs(&keys(&[egui::Key::PageDown]), false, false),
        vec![Nav::PageRight]
    );
    // В поиске M печатает, а не открывает меню; Backspace стирает.
    assert!(keyboard_navs(&keys(&[egui::Key::M]), true, false).is_empty());
    assert_eq!(
        keyboard_navs(&keys(&[egui::Key::Backspace]), true, false),
        vec![Nav::Alt]
    );
    // Направления: стрелки всегда, WASD только вне поиска.
    assert_eq!(
        keyboard_held_direction(&keys(&[egui::Key::ArrowRight]), false),
        Some(Nav::Right)
    );
    assert_eq!(
        keyboard_held_direction(&keys(&[egui::Key::D]), false),
        Some(Nav::Right)
    );
    assert_eq!(keyboard_held_direction(&keys(&[egui::Key::D]), true), None);
    assert_eq!(
        keyboard_held_direction(&keys(&[egui::Key::W]), false),
        Some(Nav::Up)
    );
    // Все стрелки и WASD — строго по своим осям, без обмена:
    // влево — влево, вниз — вниз.
    for (key, nav) in [
        (egui::Key::ArrowLeft, Nav::Left),
        (egui::Key::ArrowRight, Nav::Right),
        (egui::Key::ArrowUp, Nav::Up),
        (egui::Key::ArrowDown, Nav::Down),
        (egui::Key::A, Nav::Left),
        (egui::Key::D, Nav::Right),
        (egui::Key::W, Nav::Up),
        (egui::Key::S, Nav::Down),
    ] {
        assert_eq!(keyboard_held_direction(&keys(&[key]), false), Some(nav));
    }

    // Сценарий целиком только клавиатурой: вправо, End, Home,
    // меню игры, назад, настройки (F2 обрабатывается в update,
    // здесь — Nav::Menu), вниз по настройкам, Esc.
    let ctx = egui::Context::default();
    let mut app = test_app();
    let first = selected_title(&app);
    for nav in keyboard_navs(&keys(&[egui::Key::End]), false, false) {
        app.handle_nav(nav, &ctx);
    }
    assert_ne!(selected_title(&app), first);
    for nav in keyboard_navs(&keys(&[egui::Key::Home]), false, false) {
        app.handle_nav(nav, &ctx);
    }
    assert_eq!(selected_title(&app), first);
    for nav in keyboard_navs(&keys(&[egui::Key::M]), false, false) {
        app.handle_nav(nav, &ctx);
    }
    assert!(app.context_menu.is_some());
    for nav in keyboard_navs(&keys(&[egui::Key::Escape]), false, false) {
        app.handle_nav(nav, &ctx);
    }
    assert!(app.context_menu.is_none());
    app.handle_nav(Nav::Menu, &ctx);
    assert!(app.show_settings);
    app.handle_nav(Nav::Down, &ctx);
    // Esc из списка настроек — в разделы, повторный закрывает.
    for nav in keyboard_navs(&keys(&[egui::Key::Escape]), false, false) {
        app.handle_nav(nav, &ctx);
    }
    assert!(app.show_settings && app.settings_focus_sections);
    for nav in keyboard_navs(&keys(&[egui::Key::Escape]), false, false) {
        app.handle_nav(nav, &ctx);
    }
    assert!(!app.show_settings);
}

#[test]
fn scenario_all_games_sort_filter_nav() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.open_all_games();
    let screen = app.all_games.as_ref().unwrap();
    assert_eq!(screen.indices.len(), 4);
    assert_eq!(screen.sort, crate::rows::AllSort::Alpha);
    // X листает сортировку, меню-действие — фильтр источника.
    app.handle_nav(Nav::Alt, &ctx);
    assert_eq!(
        app.all_games.as_ref().unwrap().sort,
        crate::rows::AllSort::Playtime
    );
    app.cycle_all_games_filter();
    assert!(app.all_games.as_ref().unwrap().source.is_some());
    assert!(app.all_games.as_ref().unwrap().indices.len() < 4);
    // Стрелки двигают фокус внутри сетки, Back закрывает.
    app.cycle_all_games_filter();
    app.handle_nav(Nav::Right, &ctx);
    app.handle_nav(Nav::Back, &ctx);
    assert!(app.all_games.is_none());
}

#[test]
fn scenario_search_translit_and_layout() {
    let mut app = test_app();
    // Транслит и чужая раскладка находят Dota 2.
    assert!(!app.search_results("ljnf").is_empty());
    assert!(!app.search_results("вщеф").is_empty());
    assert!(!app.search_results("dota").is_empty());
    // Раскладка поиска — по названиям библиотеки (латиница).
    assert!(!app.preferred_search_layout_ru());
}

#[test]
fn scenario_hub_collections_power_and_parental() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    // Хаб открывается, разделы листаются, пункты не пусты.
    app.open_hub(HubSection::Collections);
    assert!(app.hub.is_some());
    assert!(!app.hub_items(HubSection::Collections).is_empty());
    assert!(!app.hub_items(HubSection::Stats).is_empty());
    assert!(!app.hub_items(HubSection::System).is_empty());
    app.handle_nav(Nav::Left, &ctx);
    assert!(app.hub.as_ref().unwrap().focus_sections);
    app.handle_nav(Nav::Down, &ctx);
    assert_eq!(app.hub.as_ref().unwrap().section, HubSection::Apps);
    app.handle_nav(Nav::Back, &ctx);
    assert!(app.hub.is_none());
    // Коллекция из контекста: picker toggles игру в ряд.
    let id = crate::product::create_collection(app.lib.library_mut(), "Вечером").unwrap();
    let game_id = app.lib.library().games[app.selected].id.clone();
    app.collection_picker = Some(CollectionPicker {
        game_id: game_id.clone(),
        focus: 1,
    });
    app.handle_nav(Nav::Confirm, &ctx);
    assert!(crate::product::game_in_collection(
        app.lib.library(),
        &id,
        &game_id
    ));
    app.handle_nav(Nav::Back, &ctx);
    assert!(app.collection_picker.is_none());
    // Родительский PIN закрывает настройки до ввода.
    app.lib.settings_mut().parental_pin_hash = Some(crate::product::pin_hash("1234"));
    app.open_settings();
    assert!(!app.show_settings);
    assert!(app.keyboard.is_some());
    app.keyboard = None;
    app.parental_unlocked = true;
    app.open_settings();
    assert!(app.show_settings);
    app.close_settings();
}

#[test]
fn scenario_hover_gate_follows_last_input() {
    // Медленное движение мыши (1 px/кадр) накапливается и
    // открывает ховер-выбор; неподвижная мышь — нет; геймпад
    // забирает фокус, и миллиметр мыши после него не крадёт.
    let mut app = test_app();
    let at = |x: f32| Some(Pos2::new(x, 100.0));
    assert!(!app.mouse_tracker.update(at(100.0)));
    for step in 1..=4 {
        assert!(!app.mouse_tracker.update(at(100.0 + step as f32)));
        assert!(!app.hover_select());
    }
    assert!(app.mouse_tracker.update(at(105.0)));
    app.last_input_kind = InputKind::Mouse;
    assert!(app.hover_select(), "мышь реально двигалась");
    assert!(app.hover_highlight());
    // Остановилась: следующий кадр ховер закрыт, подсветка
    // остаётся, пока последний ввод — мышь.
    assert!(!app.mouse_tracker.update(at(105.0)));
    assert!(!app.hover_select());
    assert!(app.hover_highlight());
    // Геймпад: опора переставлена, подсветка гаснет, 1 px
    // мыши фокус не возвращает, настоящее движение — да.
    app.last_input_kind = InputKind::Pad;
    app.mouse_tracker.reanchor(at(105.0));
    assert!(!app.hover_select());
    assert!(!app.hover_highlight());
    assert!(!app.mouse_tracker.update(at(106.0)));
    assert!(app.mouse_tracker.update(at(111.0)));
    app.last_input_kind = InputKind::Mouse;
    assert!(app.hover_select());
}

#[test]
fn scenario_hover_then_pad_continues_from_selection() {
    // Баг «О программе»: ховер выбрал пункт, геймпад/клавиатура
    // продолжают с него, а не с прежнего выбора.
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.handle_nav(Nav::Menu, &ctx);
    assert!(app.show_settings);
    // Ховер по разделу: раздел переключился, фокус на колонке.
    app.settings_section = SettingsSection::Gamepad;
    app.settings_focus = 0;
    app.settings_focus_sections = true;
    app.handle_nav(Nav::Down, &ctx);
    assert_eq!(app.settings_section, SettingsSection::Appearance);
    app.handle_nav(Nav::Right, &ctx);
    assert!(!app.settings_focus_sections);
    // Ховер по последнему пункту «О программе» («Удалить…»):
    // вверх с геймпада идёт от него.
    app.settings_section = SettingsSection::About;
    let rows = app.settings_rows();
    assert!(rows.len() > 1);
    app.settings_focus = rows.len() - 1;
    app.settings_focus_sections = false;
    app.handle_nav(Nav::Up, &ctx);
    assert_eq!(app.settings_focus, rows.len() - 2);
    app.handle_nav(Nav::Down, &ctx);
    assert_eq!(app.settings_focus, rows.len() - 1);
}

#[test]
fn scenario_all_games_chips_focus_and_hover() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.open_all_games();
    assert_eq!(app.all_games.as_ref().unwrap().chip_focus, None);
    // Вверх из первого ряда сетки — на чипы, вправо — по чипам.
    app.handle_nav(Nav::Up, &ctx);
    assert_eq!(app.all_games.as_ref().unwrap().chip_focus, Some(0));
    app.handle_nav(Nav::Right, &ctx);
    assert_eq!(app.all_games.as_ref().unwrap().chip_focus, Some(1));
    // Confirm на чипе фильтра листает источник, как клик.
    app.handle_nav(Nav::Confirm, &ctx);
    assert!(app.all_games.as_ref().unwrap().source.is_some());
    assert_eq!(app.all_games.as_ref().unwrap().chip_focus, Some(1));
    // Вниз — обратно в сетку.
    app.handle_nav(Nav::Down, &ctx);
    assert_eq!(app.all_games.as_ref().unwrap().chip_focus, None);
    // Ховер по чипу (draw ставит chip_focus): геймпад
    // продолжает с него и упирается в край.
    if let Some(screen) = &mut app.all_games {
        screen.chip_focus = Some(3);
    }
    app.handle_nav(Nav::Right, &ctx);
    assert_eq!(app.all_games.as_ref().unwrap().chip_focus, Some(3));
    app.handle_nav(Nav::Left, &ctx);
    assert_eq!(app.all_games.as_ref().unwrap().chip_focus, Some(2));
    // Ховер по карточке сетки: фокус и выбор синхронизированы,
    // геймпад продолжает со следующей карточки.
    while app.all_games.as_ref().unwrap().source.is_some() {
        app.cycle_all_games_filter();
    }
    if let Some(screen) = &mut app.all_games {
        screen.chip_focus = None;
        screen.focus = 1;
    }
    app.sync_all_games_selection();
    let hovered_game = app.all_games.as_ref().unwrap().indices[1];
    assert_eq!(app.selected, hovered_game);
    app.handle_nav(Nav::Right, &ctx);
    assert_eq!(app.all_games.as_ref().unwrap().focus, 2);
    app.handle_nav(Nav::Back, &ctx);
    assert!(app.all_games.is_none());
}

#[test]
fn repaint_active_is_vsync_paced_not_timer_capped() {
    let mut app = test_app();
    app.boot_done = true;
    // Активный интерфейс: перерисовка сразу, темп задаёт vsync
    // дисплея (144/240 Гц не режутся таймером 16 мс).
    app.last_input = Instant::now();
    assert_eq!(app.repaint_mode(true).interval(), None);
    // Без фокуса, но со свежим вводом (пользователь вернулся
    // после игры, ОС фокус не отдала) — активный режим, не
    // троттлинг 500 мс (регрессия «3 fps после FC 27»).
    assert_eq!(app.repaint_mode(false).interval(), None);
    // Без фокуса и без ввода — редкий троттлинг.
    app.last_input = Instant::now() - Duration::from_secs(30);
    assert_eq!(
        app.repaint_mode(false).interval(),
        Some(Duration::from_millis(500))
    );
    // Долгий покой без видимого фона — 120 мс, не busy-loop.
    app.last_input = Instant::now() - Duration::from_secs(30);
    assert_eq!(
        app.repaint_mode(true).interval(),
        Some(Duration::from_millis(120))
    );
    // Скринсейверный простой — 250 мс.
    app.last_input = Instant::now() - Duration::from_secs(300);
    assert_eq!(
        app.repaint_mode(true).interval(),
        Some(Duration::from_millis(250))
    );
}

/// Headless-бенч кадра библиотеки: update-отрисовка и
/// тесселяция egui без GPU/растра (в VM llvmpipe рендер шумит
/// сильнее самого кадра). Запуск:
/// cargo test --release bench_library_frame -- --ignored --nocapture
#[test]
#[ignore]
fn bench_library_frame() {
    let games: Vec<Game> = (0..350)
        .map(|i| {
            let mut game = Game::steam(100_000 + i * 10, format!("Perf Game {i:03} Adventure"));
            game.favorite = i % 7 == 0;
            game.last_played = Some(1_700_000_000 - i as i64 * 3600);
            game
        })
        .collect();
    let mut app = PlayDeck::for_test(games);
    app.boot_done = true;
    let ctx = egui::Context::default();
    crate::install_fonts(&ctx);
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::Vec2::new(1600.0, 900.0),
        )),
        ..Default::default()
    };
    let run_frame = |app: &mut PlayDeck| {
        let output = ctx.run(input.clone(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                app.draw(ui, ctx, 1.0 / 60.0);
            });
        });
        output.shapes
    };
    for _ in 0..100 {
        let _ = run_frame(&mut app);
    }
    // Покой: одна игра, установившиеся кэши.
    let start = Instant::now();
    let mut shapes = Vec::new();
    for _ in 0..2000 {
        shapes = run_frame(&mut app);
    }
    let idle_draw = start.elapsed().as_secs_f32() * 1000.0 / 2000.0;
    let start = Instant::now();
    for _ in 0..2000 {
        let _ = ctx.tessellate(shapes.clone(), 1.0);
    }
    let idle_tess = start.elapsed().as_secs_f32() * 1000.0 / 2000.0;
    // Листание: новая игра каждый кадр (hero/заглушки/текст).
    let start = Instant::now();
    for i in 0..2000 {
        app.selected = i % 350;
        let _ = run_frame(&mut app);
    }
    let scroll_draw = start.elapsed().as_secs_f32() * 1000.0 / 2000.0;
    println!(
        "bench library 350: покой draw {idle_draw:.3} мс, тесселяция {idle_tess:.3} мс, \
         листание draw {scroll_draw:.3} мс, форм {}",
        shapes.len()
    );
    let mut kinds: std::collections::HashMap<&str, usize> = Default::default();
    for clipped in &shapes {
        let kind = match &clipped.shape {
            egui::Shape::Circle(_) => "circle",
            egui::Shape::Rect(_) => "rect",
            egui::Shape::Text(_) => "text",
            egui::Shape::Mesh(_) => "mesh",
            egui::Shape::LineSegment { .. } => "line",
            egui::Shape::Path(_) => "path",
            egui::Shape::QuadraticBezier(_) => "quad",
            egui::Shape::CubicBezier(_) => "cubic",
            egui::Shape::Ellipse(_) => "ellipse",
            egui::Shape::Callback(_) => "callback",
            egui::Shape::Noop => "noop",
            egui::Shape::Vec(_) => "vec",
        };
        *kinds.entry(kind).or_default() += 1;
    }
    println!("bench shapes by kind: {kinds:?}");
}
