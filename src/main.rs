//! PlayDeck — премиальная консольная оболочка для библиотеки игр на ПК.
//! Полный экран, управление с геймпада, импорт Steam + локальные +
//! браузерные игры, живой анимированный фон выбранной игры.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod backdrop;
mod cache;
mod discord;
mod exe_icon;
mod foreground;
mod gallery;
mod game_close;
mod gamepad;
mod i18n;
mod icon;
mod images;
mod importers;
mod install;
mod launch;
mod log;
mod model;
mod net;
mod perf;
mod proc_watch;
mod product;
mod profiles;
mod remote;
mod rows;
mod save_backup;
mod self_update;
mod sha256;
mod single_instance;
mod sound;
mod steam;
mod store_net;
mod system_ctl;
mod tasks;
mod theme;
mod uninstall;
mod updates;
mod window_guard;

use eframe::egui;
use std::time::Instant;

/// Момент старта процесса: замер быстрого старта до первого кадра.
pub static PROCESS_START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

pub fn process_elapsed_ms() -> u128 {
    PROCESS_START
        .get()
        .map(|start| start.elapsed().as_millis())
        .unwrap_or(0)
}

/// Лог падений: panic hook пишет время, сообщение, место и бэктрейс
/// в `crash.log` в конфиг-папке, затем работает стандартный вывод.
fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let dir = model::Library::config_dir();
        let _ = std::fs::create_dir_all(&dir);
        let payload = if let Some(text) = info.payload().downcast_ref::<&str>() {
            text.to_string()
        } else if let Some(text) = info.payload().downcast_ref::<String>() {
            text.clone()
        } else {
            "неизвестная паника".into()
        };
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "неизвестно".into());
        let entry = format!(
            "\n=== PlayDeck {} · unix {} ===\n{payload}\nместо: {location}\n{}\n",
            env!("CARGO_PKG_VERSION"),
            model::now_unix(),
            std::backtrace::Backtrace::force_capture()
        );
        log::error(format!("паника: {payload} (место: {location})"));
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("crash.log"))
        {
            let _ = file.write_all(entry.as_bytes());
        }
        default_hook(info);
    }));
}

fn main() -> eframe::Result<()> {
    let _ = PROCESS_START.set(Instant::now());
    log::init(&model::Library::config_dir());
    log::info(format!(
        "PlayDeck {} запущен (git {})",
        updates::current_build().display(true),
        updates::current_build().git_sha
    ));
    install_panic_hook();
    // Один экземпляр: второй запуск передаёт фокус существующему
    // окну и завершается, не открывая второе.
    let instance_guard = match single_instance::acquire(&model::Library::config_dir()) {
        single_instance::Acquire::Primary(guard) => Some(guard),
        single_instance::Acquire::Secondary => {
            log::info("PlayDeck уже запущен: фокус передан существующему окну, второй экземпляр завершается");
            return Ok(());
        }
    };
    // Самообновление: если новая версия не подтвердила успешный
    // старт в прошлый раз — откат на предыдущий exe и его запуск.
    // Если мы первая попытка новой версии — через SUCCESS_DELAY
    // подтверждаем успех (процесс дожил и работает).
    if let Ok(exe) = std::env::current_exe() {
        let config_dir = model::Library::config_dir();
        match self_update::check_pending_update(&config_dir, &exe, &updates::current_build().id()) {
            self_update::StartupUpdateAction::RolledBack(restored) => {
                log::error("самообновление: запускаем восстановленную предыдущую версию");
                let _ = std::process::Command::new(&restored).spawn();
                return Ok(());
            }
            self_update::StartupUpdateAction::FirstLaunchOfNew => {
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(
                        self_update::SUCCESS_DELAY_SECS,
                    ));
                    self_update::mark_update_success(&config_dir, &exe);
                });
            }
            _ => {}
        }
    }
    // Остатки самообновления прошлого запуска (маркер отката уважается).
    self_update::cleanup_old_exe();
    // Настройки активного профиля читаем до создания окна:
    // fullscreen по умолчанию, как у приставки; в оконном режиме
    // возвращаем рамку окна. Миграцию данных v0.3 делает приложение.
    let settings = profiles::ProfilesFile::peek_active_settings();
    let icon = egui::IconData {
        rgba: icon::render(256),
        width: 256,
        height: 256,
    };
    // Отладка/скриншоты: PLAYDECK_WINDOW=3440x1440 — окно заданного
    // размера без fullscreen (проверка масштаба на разных экранах).
    // Env-хук только в debug / с фичей dev-hooks (снапшоты).
    #[cfg(any(debug_assertions, feature = "dev-hooks"))]
    let debug_window = std::env::var("PLAYDECK_WINDOW").ok().and_then(|text| {
        let (w, h) = text.split_once('x')?;
        Some([w.parse::<f32>().ok()?, h.parse::<f32>().ok()?])
    });
    #[cfg(not(any(debug_assertions, feature = "dev-hooks")))]
    let debug_window: Option<[f32; 2]> = None;
    let fullscreen = debug_window.is_none() && (settings.fullscreen || settings.kiosk);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PlayDeck")
            .with_icon(icon)
            .with_fullscreen(fullscreen)
            .with_maximized(fullscreen)
            .with_inner_size(debug_window.unwrap_or(if settings.fullscreen {
                [1920.0, 1080.0]
            } else {
                [1600.0, 900.0]
            }))
            .with_min_inner_size([900.0, 560.0])
            .with_decorations(!fullscreen),
        ..Default::default()
    };
    let mut instance_guard = instance_guard;
    let result = eframe::run_native(
        "PlayDeck",
        options,
        Box::new(move |cc| {
            install_fonts(&cc.egui_ctx);
            cc.egui_ctx.set_visuals(dark_visuals());
            let app_started = Instant::now();
            let app = app::PlayDeck::new(instance_guard.take());
            log::info(format!(
                "старт: приложение собрано за {} мс ({} мс от запуска процесса), ряды из кэша готовы",
                app_started.elapsed().as_millis(),
                process_elapsed_ms()
            ));
            Ok(Box::new(app))
        }),
    );
    // Дебаунс-сохранение профилей: дожидаемся фоновой записи,
    // чтобы последние изменения не потерялись при выходе.
    if !profiles::flush_saves() {
        log::error("выход: отложенное сохранение профилей не завершилось за 10 с");
    }
    result
}

/// Пара шрифтов уровня консольного UI (оба SIL OFL 1.1, см.
/// assets/fonts/InterTight-OFL.txt и assets/fonts/Unbounded-OFL.txt):
/// Inter Tight — нейтральный интерфейсный шрифт с полной кириллицей
/// (обычное начертание Proportional, полужирное и экстражирное для
/// заголовков), Unbounded Bold — дисплейный только для hero-заголовка,
/// названия на экране игры и логотипа PLAYDECK. Встроенные шрифты
/// egui остаются запасными для символов ▶ ✕ ○ □ △.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (name, bytes) in [
        (
            "InterTight",
            include_bytes!(concat!(env!("OUT_DIR"), "/InterTight-Regular.ttf")).as_slice(),
        ),
        (
            "InterTight-SemiBold",
            include_bytes!(concat!(env!("OUT_DIR"), "/InterTight-SemiBold.ttf")).as_slice(),
        ),
        (
            "InterTight-ExtraBold",
            include_bytes!(concat!(env!("OUT_DIR"), "/InterTight-ExtraBold.ttf")).as_slice(),
        ),
        (
            "Unbounded-Bold",
            include_bytes!(concat!(env!("OUT_DIR"), "/Unbounded-Bold.ttf")).as_slice(),
        ),
    ] {
        fonts
            .font_data
            .insert(name.to_owned(), egui::FontData::from_static(bytes).into());
    }
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, "InterTight".to_owned());
    }
    fonts.families.insert(
        egui::FontFamily::Name("semibold".into()),
        vec![
            "InterTight-SemiBold".to_owned(),
            "InterTight".to_owned(),
            "Ubuntu-Light".to_owned(),
            "NotoEmoji-Regular".to_owned(),
            "emoji-icon-font".to_owned(),
        ],
    );
    fonts.families.insert(
        egui::FontFamily::Name("extrabold".into()),
        vec![
            "InterTight-ExtraBold".to_owned(),
            "InterTight-SemiBold".to_owned(),
            "Ubuntu-Light".to_owned(),
            "NotoEmoji-Regular".to_owned(),
            "emoji-icon-font".to_owned(),
        ],
    );
    fonts.families.insert(
        egui::FontFamily::Name("display".into()),
        vec![
            "Unbounded-Bold".to_owned(),
            "InterTight-ExtraBold".to_owned(),
            "Ubuntu-Light".to_owned(),
            "NotoEmoji-Regular".to_owned(),
            "emoji-icon-font".to_owned(),
        ],
    );
    ctx.set_fonts(fonts);

    // Базовые стили для виджетов (форма добавления игры и т.п.).
    ctx.style_mut(|style| {
        use egui::{FontFamily, FontId, TextStyle};
        style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(22.0, FontFamily::Name("extrabold".into())),
        );
        style
            .text_styles
            .insert(TextStyle::Body, FontId::new(16.0, FontFamily::Proportional));
        style.text_styles.insert(
            TextStyle::Button,
            FontId::new(16.0, FontFamily::Name("semibold".into())),
        );
        style.spacing.button_padding = egui::vec2(16.0, 9.0);
        style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    });
}

fn dark_visuals() -> egui::Visuals {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = egui::Color32::from_rgb(13, 17, 28);
    visuals.panel_fill = egui::Color32::from_rgb(7, 9, 15);
    visuals.override_text_color = Some(egui::Color32::from_rgb(244, 246, 252));
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(12);
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(12);
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(12);
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(12);
    visuals
}

#[cfg(test)]
mod snapshot_tests {
    /// Снапшоты экранов под Xvfb: локальный скрипт, в CI без
    /// изменения workflow не запускается (см. tools/snapshot.sh
    /// и README). Запуск вручную:
    /// `cargo test --release -- --ignored snapshot_screens`
    #[test]
    #[ignore = "нужен Xvfb и собранный release; см. tools/snapshot.sh"]
    fn snapshot_screens() {
        let status = std::process::Command::new("bash")
            .arg("tools/snapshot.sh")
            .status()
            .expect("tools/snapshot.sh");
        assert!(status.success(), "снапшоты экранов не прошли");
    }
}
