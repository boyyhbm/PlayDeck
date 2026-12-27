use super::*;

/// Ключ перевода подписи действия геймпада.
pub(super) fn action_label_key(action: &str) -> &'static str {
    match action {
        "confirm" => "action_confirm",
        "back" => "action_back",
        "alt" => "action_alt",
        "context" => "action_context",
        "search" => "action_search",
        "menu" => "action_menu",
        _ => "action_select",
    }
}

pub(super) fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(max - 1).collect::<String>())
    }
}

pub(super) fn format_playtime(lang: Lang, secs: u64) -> String {
    let hours = secs / 3600;
    let minutes = (secs % 3600) / 60;
    if hours > 0 {
        format!(
            "{hours} {} {minutes} {}",
            tr(lang, "hours_short"),
            tr(lang, "minutes_short")
        )
    } else {
        format!("{minutes} {}", tr(lang, "minutes_short"))
    }
}

pub(super) fn format_last_played(lang: Lang, last: i64) -> String {
    format_last_played_at(lang, last, now_unix())
}

/// «Последний раз играли» по-человечески: только что, минуты,
/// часы, сегодня/вчера, дни с правильным склонением, недели, месяцы.
pub(super) fn format_last_played_at(lang: Lang, last: i64, now: i64) -> String {
    let secs = (now - last).max(0);
    let minutes = secs / 60;
    let hours = secs / 3600;
    let days = secs / 86_400;
    match (minutes, hours, days) {
        (0, _, _) => tr(lang, "just_now").into(),
        (m, 0, _) => trf(lang, "minutes_ago", &[("n", &m.to_string())]),
        (_, h, 0) if h < 12 => trf(lang, "hours_ago", &[("n", &h.to_string())]),
        (_, _, 0) => tr(lang, "today").into(),
        (_, _, 1) => tr(lang, "yesterday").into(),
        (_, _, d) if d < 7 => {
            // Склонение: 2 дня, 5 дней (RU), days (EN).
            if lang == Lang::Ru {
                let word = match d {
                    2..=4 => "дня назад",
                    _ => "дней назад",
                };
                format!("{d} {word}")
            } else {
                format!("{d} {}", tr(lang, "days_ago"))
            }
        }
        (_, _, d) if d < 30 => trf(lang, "weeks_ago", &[("n", &(d / 7).to_string())]),
        (_, _, d) => format!("{} {}", d / 30, tr(lang, "months_ago")),
    }
}

/// Подпись источника на языке интерфейса.
pub(super) fn source_label(lang: Lang, source: &Source) -> &'static str {
    match (lang, source) {
        (Lang::En, Source::Local) => "On this PC",
        (Lang::En, Source::Browser) => "Browser",
        (Lang::En, Source::SteamShortcut) => "Steam · shortcut",
        _ => source.label(),
    }
}

/// Круг-визуализатор стика: кольцо мёртвой зоны и точка положения.
pub(super) fn stick_visualizer(
    ui: &mut egui::Ui,
    title: &str,
    value: (f32, f32),
    deadzone: f32,
    theme: Theme,
) {
    ui.vertical(|ui| {
        ui.label(egui::RichText::new(title).size(15.5).color(theme.muted));
        let size = 190.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
        let painter = ui.painter();
        let center = rect.center();
        let radius = size / 2.0 - 6.0;
        painter.circle_filled(center, radius, alpha(theme.ink, 16));
        painter.circle_stroke(center, radius, Stroke::new(1.2_f32, alpha(theme.ink, 70)));
        painter.circle_stroke(
            center,
            radius * deadzone.clamp(0.0, 1.0),
            Stroke::new(1.5_f32, alpha(theme.accent, 210)),
        );
        painter.line_segment(
            [
                Pos2::new(center.x - 7.0, center.y),
                Pos2::new(center.x + 7.0, center.y),
            ],
            Stroke::new(1.0_f32, alpha(theme.ink, 90)),
        );
        painter.line_segment(
            [
                Pos2::new(center.x, center.y - 7.0),
                Pos2::new(center.x, center.y + 7.0),
            ],
            Stroke::new(1.0_f32, alpha(theme.ink, 90)),
        );
        let dot = Pos2::new(
            center.x + value.0.clamp(-1.0, 1.0) * radius,
            center.y - value.1.clamp(-1.0, 1.0) * radius,
        );
        let outside = (value.0 * value.0 + value.1 * value.1).sqrt() > deadzone;
        painter.circle_filled(
            dot,
            11.0,
            if outside {
                theme.accent
            } else {
                alpha(theme.ink, 200)
            },
        );
        ui.label(
            egui::RichText::new(format!("X {:+.2} · Y {:+.2}", value.0, value.1))
                .color(theme.muted)
                .size(14.5),
        );
    });
}

// --- Масштаб интерфейса ----------------------------------------------------

/// Авто-масштаб от высоты экрана: логическая высота приводится к
/// ~1080 точкам дизайн-холста. 1366×768 → ~0.71, 1920×1080 → 1.0,
/// 4K → 2.0, ultrawide 3440×1440 → ~1.33 (ширина при этом шире
/// холста, раскладка тянется по краям). Поверх — настройка пользователя.
pub(super) fn auto_ui_scale(logical_height: f32, user_scale: f32) -> f32 {
    if logical_height <= 0.0 {
        return user_scale.clamp(0.8, 1.3);
    }
    ((logical_height / 1080.0).clamp(0.62, 2.0) * user_scale.clamp(0.8, 1.3)).clamp(0.5, 2.6)
}
