//! PlayDeck — премиальная консольная оболочка для библиотеки игр на ПК.
//! Полный экран, управление с геймпада, импорт Steam + локальные +
//! браузерные игры, живой анимированный фон выбранной игры.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod backdrop;
mod icon;
mod install;
mod gamepad;
mod launch;
mod model;
mod steam;

use eframe::egui;

fn main() -> eframe::Result<()> {
    // Настройки читаем до создания окна: fullscreen по умолчанию,
    // как у приставки; в оконном режиме возвращаем рамку окна.
    let settings = model::Settings::load();
    let icon = egui::IconData {
        rgba: icon::render(256),
        width: 256,
        height: 256,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PlayDeck")
            .with_icon(icon)
            .with_fullscreen(settings.fullscreen)
            .with_maximized(settings.fullscreen)
            .with_inner_size(if settings.fullscreen {
                [1920.0, 1080.0]
            } else {
                [1600.0, 900.0]
            })
            .with_min_inner_size([1100.0, 640.0])
            .with_decorations(!settings.fullscreen),
        ..Default::default()
    };
    eframe::run_native(
        "PlayDeck",
        options,
        Box::new(|cc| {
            install_fonts(&cc.egui_ctx);
            cc.egui_ctx.set_visuals(dark_visuals());
            Ok(Box::new(app::PlayDeck::new()))
        }),
    )
}

/// Onest (SIL OFL 1.1, см. assets/fonts/OFL.txt) — шрифт, спроектированный
/// под кириллицу: весь русский интерфейс на нём. Три начертания:
/// обычное (Proportional), полужирное и экстражирное для заголовков.
/// Встроенные шрифты egui остаются запасными для символов ▶ ✕ ○ □ △.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (name, bytes) in [
        (
            "Onest",
            include_bytes!(concat!(env!("OUT_DIR"), "/Onest-Regular.ttf")).as_slice(),
        ),
        (
            "Onest-SemiBold",
            include_bytes!(concat!(env!("OUT_DIR"), "/Onest-SemiBold.ttf")).as_slice(),
        ),
        (
            "Onest-ExtraBold",
            include_bytes!(concat!(env!("OUT_DIR"), "/Onest-ExtraBold.ttf")).as_slice(),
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
            .insert(0, "Onest".to_owned());
    }
    fonts.families.insert(
        egui::FontFamily::Name("semibold".into()),
        vec!["Onest-SemiBold".to_owned(), "Onest".to_owned(), "Ubuntu-Light".to_owned(), "NotoEmoji-Regular".to_owned(), "emoji-icon-font".to_owned()],
    );
    fonts.families.insert(
        egui::FontFamily::Name("extrabold".into()),
        vec!["Onest-ExtraBold".to_owned(), "Onest-SemiBold".to_owned(), "Ubuntu-Light".to_owned(), "NotoEmoji-Regular".to_owned(), "emoji-icon-font".to_owned()],
    );
    ctx.set_fonts(fonts);

    // Базовые стили для виджетов (форма добавления игры и т.п.).
    ctx.style_mut(|style| {
        use egui::{FontFamily, FontId, TextStyle};
        style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(22.0, FontFamily::Name("extrabold".into())),
        );
        style.text_styles.insert(
            TextStyle::Body,
            FontId::new(16.0, FontFamily::Proportional),
        );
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
