//! PlayDeck — a premium console-style shell for your PC game library.
//! Fullscreen, gamepad-first, imports Steam + local + browser games.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod gamepad;
mod launch;
mod model;
mod steam;

use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PlayDeck")
            .with_fullscreen(true)
            .with_inner_size([1600.0, 900.0])
            .with_min_inner_size([1100.0, 640.0])
            .with_decorations(false),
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

/// Inter (SIL OFL 1.1, see assets/fonts/OFL.txt) for a clean console feel.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "Inter".to_owned(),
        egui::FontData::from_static(include_bytes!(concat!(env!("OUT_DIR"), "/Inter.ttf"))).into(),
    );
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, "Inter".to_owned());
    }
    ctx.set_fonts(fonts);
}

fn dark_visuals() -> egui::Visuals {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = egui::Color32::from_rgb(13, 17, 28);
    visuals.panel_fill = egui::Color32::from_rgb(7, 9, 15);
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(12);
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(12);
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(12);
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(12);
    visuals
}
