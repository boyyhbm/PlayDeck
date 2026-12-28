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

// --- Человеческие числа -----------------------------------------------------
//
// Склонения живут здесь, а не в i18n-таблице: у русского три формы,
// одной строкой-шаблоном их не выразить. Английские формы рядом.

/// Русская форма слова при числе: 1 час, 3 часа, 5 часов, 21 час.
pub(super) fn plural_ru(n: u64, one: &str, few: &str, many: &str) -> String {
    let word = match (n % 10, n % 100) {
        (1, 11) => many,
        (1, _) => one,
        (2..=4, 12..=14) => many,
        (2..=4, _) => few,
        _ => many,
    };
    format!("{n} {word}")
}

fn plural_en(n: u64, one: &str, many: &str) -> String {
    if n == 1 {
        format!("{n} {one}")
    } else {
        format!("{n} {many}")
    }
}

/// «722 часа», «1 час», EN "722 hours" / "1 hour" — без десятичных.
pub(super) fn format_hours_count(lang: Lang, hours: u64) -> String {
    match lang {
        Lang::Ru => plural_ru(hours, "час", "часа", "часов"),
        Lang::En => plural_en(hours, "hour", "hours"),
    }
}

/// Часы из f64 (статистика профиля): округляем до целых, без «722.2».
pub(super) fn format_hours_value(lang: Lang, hours: f64) -> String {
    format_hours_count(lang, hours.max(0.0).round() as u64)
}

/// Время в игре: «100 часов», «2 часа 15 мин», «45 мин».
/// Минуты при сотнях часов не показываем — это шум.
pub(super) fn format_playtime(lang: Lang, secs: u64) -> String {
    let hours = secs / 3600;
    let minutes = (secs % 3600) / 60;
    if hours == 0 {
        return match lang {
            Lang::Ru => format!("{minutes} мин"),
            Lang::En => format!("{minutes} min"),
        };
    }
    if minutes == 0 || hours >= 100 {
        return format_hours_count(lang, hours);
    }
    match lang {
        Lang::Ru => format!("{} {minutes} мин", format_hours_count(lang, hours)),
        Lang::En => format!("{} {minutes} min", format_hours_count(lang, hours)),
    }
}

pub(super) fn format_last_played(lang: Lang, last: i64) -> String {
    format_last_played_at(lang, last, now_unix())
}

/// «Последний раз играли» по-человечески: только что, минуты и
/// часы со склонением, сегодня/вчера, дни, недели, месяцы и годы
/// («3 года назад», а не «37 мес. назад»).
pub(super) fn format_last_played_at(lang: Lang, last: i64, now: i64) -> String {
    let secs = (now - last).max(0) as u64;
    let minutes = secs / 60;
    let hours = secs / 3600;
    let days = secs / 86_400;
    // «{n} <форма> назад» / "{n} <form> ago"; для 1 — «год назад» /
    // "a year ago" без цифры, так говорят по-человечески.
    let ago = |n: u64, ru: (&str, &str, &str), en: &str, ru_one: &str, en_one: &str| -> String {
        match (lang, n) {
            (Lang::Ru, 1) => format!("{ru_one} назад"),
            (Lang::Ru, _) => format!("{} назад", plural_ru(n, ru.0, ru.1, ru.2)),
            (Lang::En, 1) => format!("a {en_one} ago"),
            (Lang::En, _) => format!("{n} {en} ago"),
        }
    };
    match (minutes, hours, days) {
        (0, _, _) => tr(lang, "just_now").into(),
        (m, 0, _) => ago(
            m,
            ("минуту", "минуты", "минут"),
            "minutes",
            "минуту",
            "minute",
        ),
        (_, h, 0) if h < 12 => ago(h, ("час", "часа", "часов"), "hours", "час", "hour"),
        (_, _, 0) => tr(lang, "today").into(),
        (_, _, 1) => tr(lang, "yesterday").into(),
        (_, _, d) if d < 7 => ago(d, ("день", "дня", "дней"), "days", "день", "day"),
        (_, _, d) if d < 30 => ago(
            d / 7,
            ("неделю", "недели", "недель"),
            "weeks",
            "неделю",
            "week",
        ),
        (_, _, d) => {
            let months = (d / 30).max(1);
            if months >= 12 {
                ago(months / 12, ("год", "года", "лет"), "years", "год", "year")
            } else {
                ago(
                    months,
                    ("месяц", "месяца", "месяцев"),
                    "months",
                    "месяц",
                    "month",
                )
            }
        }
    }
}

/// Доля 0..=1 процентами: «18%» вместо «0.18».
pub(super) fn format_percent(value: f32) -> String {
    format!("{}%", (value.clamp(0.0, 1.0) * 100.0).round() as i32)
}

/// Положение стика по-человечески: в покое (внутри мёртвой зоны)
/// «в центре», иначе стрелки с процентами вместо «X +0.00 · Y +0.00».
pub(super) fn format_stick(lang: Lang, value: (f32, f32), deadzone: f32) -> String {
    let magnitude = (value.0 * value.0 + value.1 * value.1).sqrt();
    if magnitude <= deadzone.max(0.02) {
        return tr(lang, "stick_center").to_string();
    }
    let x = format!(
        "{} {}",
        if value.0 >= 0.0 { "→" } else { "←" },
        format_percent(value.0.abs())
    );
    let y = format!(
        "{} {}",
        if value.1 >= 0.0 { "↑" } else { "↓" },
        format_percent(value.1.abs())
    );
    format!("{x} · {y}")
}

/// Размер по-человечески на языке интерфейса: «1 ГБ», «512 МБ»,
/// «37,3 ГБ» (EN "37.3 GB"). Ноль — «0 КБ», не «0 Б»: пустой кэш
/// честнее назвать пустым, для этого format_size_or_empty.
pub(super) fn format_size(lang: Lang, bytes: u64) -> String {
    let units: [&str; 5] = match lang {
        Lang::Ru => ["Б", "КБ", "МБ", "ГБ", "ТБ"],
        Lang::En => ["B", "KB", "MB", "GB", "TB"],
    };
    if bytes == 0 {
        return format!("0 {}", units[1]);
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < units.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        return format!("{bytes} {}", units[0]);
    }
    // Целые без десятичных (1 ГБ, 512 МБ), дробные — один знак.
    let text = if (value - value.round()).abs() < 0.05 || value >= 100.0 {
        format!("{}", value.round() as u64)
    } else {
        let one = format!("{value:.1}");
        match lang {
            Lang::Ru => one.replace('.', ","),
            Lang::En => one,
        }
    };
    format!("{text} {}", units[unit])
}

/// Размер, где ноль значит «пусто» (кэш арта, освобождено).
pub(super) fn format_size_or_empty(lang: Lang, bytes: u64) -> String {
    if bytes == 0 {
        tr(lang, "size_empty").to_string()
    } else {
        format_size(lang, bytes)
    }
}

/// Лимит в мегабайтах по-человечески: 1024 → «1 ГБ», 512 → «512 МБ».
pub(super) fn format_size_mb(lang: Lang, mb: u64) -> String {
    format_size(lang, mb.saturating_mul(1024 * 1024))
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

/// Круг-визуализатор стика: кольцо мёртвой зоны хорошо видно
/// (заливка + толстый акцентный контур + подпись процента внутри),
/// точка положения, человеческая подпись под кругом.
pub(super) fn stick_visualizer(
    ui: &mut egui::Ui,
    title: &str,
    // Подпись под стиком (format_stick у вызывающего).
    caption: &str,
    // Откалиброванное значение — то, что видит навигация.
    value: (f32, f32),
    // Сырое значение gilrs: бледная точка, чтобы калибровка
    // центра не прятала дрейф/устаревшее смещение при подключении.
    raw: (f32, f32),
    deadzone: f32,
    theme: Theme,
) {
    let size = 250.0;
    ui.vertical(|ui| {
        ui.set_width(size);
        ui.label(
            egui::RichText::new(title)
                .size(type_scale::BODY_SMALL)
                .color(theme.muted),
        );
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
        let painter = ui.painter();
        let center = rect.center();
        let radius = size / 2.0 - 6.0;
        painter.circle_filled(center, radius, alpha(theme.ink, 16));
        painter.circle_stroke(center, radius, Stroke::new(1.2_f32, alpha(theme.ink, 70)));
        // Мёртвая зона: залитый диск + толстое кольцо, чтобы границу
        // было видно с дивана, а не только вблизи.
        let dz_radius = radius * deadzone.clamp(0.0, 1.0);
        painter.circle_filled(center, dz_radius, alpha(theme.accent, 34));
        painter.circle_stroke(
            center,
            dz_radius,
            Stroke::new(3.0_f32, alpha(theme.accent, 235)),
        );
        if dz_radius > 26.0 {
            painter.text(
                center + Vec2::new(0.0, dz_radius * 0.55),
                Align2::CENTER_CENTER,
                format_percent(deadzone),
                tabular(type_scale::MICRO),
                theme.accent,
            );
        }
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
        let raw_dot = Pos2::new(
            center.x + raw.0.clamp(-1.0, 1.0) * radius,
            center.y - raw.1.clamp(-1.0, 1.0) * radius,
        );
        if (raw.0 - value.0).abs() > 0.01 || (raw.1 - value.1).abs() > 0.01 {
            painter.circle_filled(raw_dot, 7.0, alpha(theme.ink, 70));
            painter.circle_stroke(raw_dot, 7.0, Stroke::new(1.0_f32, alpha(theme.ink, 120)));
        }
        let dot = Pos2::new(
            center.x + value.0.clamp(-1.0, 1.0) * radius,
            center.y - value.1.clamp(-1.0, 1.0) * radius,
        );
        let outside = (value.0 * value.0 + value.1 * value.1).sqrt() > deadzone;
        if outside {
            painter.circle_stroke(dot, 15.0, Stroke::new(2.0_f32, alpha(theme.accent, 160)));
        }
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
            egui::RichText::new(caption)
                .color(theme.muted)
                .size(type_scale::CAPTION),
        );
    });
}

// --- Масштаб интерфейса ----------------------------------------------------

/// Авто-масштаб от высоты экрана: логическая высота приводится к
/// ~1080 точкам дизайн-холста. 1366×768 → ~0.71, 1920×1080 → 1.0,
/// 4K → 2.0, ultrawide 3440×1440 → ~1.33 (ширина при этом шире
/// холста, раскладка тянется по краям). Поверх — настройка пользователя.
pub(super) fn auto_ui_scale(logical_height: f32, user_scale: f32) -> f32 {
    // Пользовательский масштаб — до 150% (доступность).
    if logical_height <= 0.0 {
        return user_scale.clamp(0.8, 1.5);
    }
    ((logical_height / 1080.0).clamp(0.62, 2.0) * user_scale.clamp(0.8, 1.5)).clamp(0.5, 3.0)
}

/// Ошибка backend для UI без протекания русского в EN:
/// известный i18n-ключ переводится; русская строка в английском
/// интерфейсе заменяется общим сообщением (детали уже в логе);
/// остальное (ошибки ОС на языке системы) проходит как есть.
pub(super) fn localize_error(lang: Lang, raw: &str, fallback_key: &'static str) -> String {
    let translated = tr(lang, raw);
    if translated != raw {
        return translated.to_string();
    }
    if lang == Lang::En && raw.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c)) {
        return tr(lang, fallback_key).to_string();
    }
    raw.to_string()
}

/// Компактная дата топбара: «пн, 27 дек» / "Mon, Dec 27".
pub(super) fn compact_date(lang: Lang, weekday: usize, day: u32, month: usize) -> String {
    const RU_WEEKDAYS: [&str; 7] = ["пн", "вт", "ср", "чт", "пт", "сб", "вс"];
    const EN_WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    const RU_MONTHS: [&str; 12] = [
        "янв", "фев", "мар", "апр", "май", "июн", "июл", "авг", "сен", "окт", "ноя", "дек",
    ];
    const EN_MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let weekday = weekday.min(6);
    let month = month.min(11);
    match lang {
        Lang::Ru => format!("{}, {} {}", RU_WEEKDAYS[weekday], day, RU_MONTHS[month]),
        Lang::En => format!("{}, {} {}", EN_WEEKDAYS[weekday], EN_MONTHS[month], day),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_are_whole_and_declined() {
        assert_eq!(format_hours_count(Lang::Ru, 1), "1 час");
        assert_eq!(format_hours_count(Lang::Ru, 3), "3 часа");
        assert_eq!(format_hours_count(Lang::Ru, 5), "5 часов");
        assert_eq!(format_hours_count(Lang::Ru, 11), "11 часов");
        assert_eq!(format_hours_count(Lang::Ru, 21), "21 час");
        assert_eq!(format_hours_count(Lang::Ru, 722), "722 часа");
        assert_eq!(format_hours_value(Lang::Ru, 722.2), "722 часа");
        assert_eq!(format_hours_count(Lang::En, 1), "1 hour");
        assert_eq!(format_hours_count(Lang::En, 722), "722 hours");
    }

    #[test]
    fn playtime_is_human() {
        assert_eq!(format_playtime(Lang::Ru, 100 * 3600), "100 часов");
        assert_eq!(
            format_playtime(Lang::Ru, 2 * 3600 + 15 * 60),
            "2 часа 15 мин"
        );
        assert_eq!(format_playtime(Lang::Ru, 45 * 60), "45 мин");
        assert_eq!(format_playtime(Lang::Ru, 722 * 3600 + 30 * 60), "722 часа");
        assert_eq!(format_playtime(Lang::En, 3600), "1 hour");
        assert_eq!(format_playtime(Lang::En, 90 * 60), "1 hour 30 min");
    }

    #[test]
    fn last_played_months_become_years() {
        let now = 1_800_000_000;
        let ago_days = |d: i64| format_last_played_at(Lang::Ru, now - d * 86_400, now);
        assert_eq!(ago_days(0), "только что");
        assert_eq!(
            format_last_played_at(Lang::Ru, now - 12 * 3600, now),
            "сегодня"
        );
        assert_eq!(ago_days(1), "вчера");
        assert_eq!(ago_days(3), "3 дня назад");
        assert_eq!(ago_days(5), "5 дней назад");
        assert_eq!(ago_days(7), "неделю назад");
        assert_eq!(ago_days(21), "3 недели назад");
        assert_eq!(ago_days(30), "месяц назад");
        assert_eq!(ago_days(150), "5 месяцев назад");
        assert_eq!(ago_days(365), "год назад");
        assert_eq!(ago_days(37 * 30), "3 года назад");
        assert_eq!(ago_days(5 * 365), "5 лет назад");
        assert_eq!(
            format_last_played_at(Lang::En, now - 37 * 30 * 86_400, now),
            "3 years ago"
        );
        assert_eq!(
            format_last_played_at(Lang::En, now - 150 * 86_400, now),
            "5 months ago"
        );
        assert_eq!(
            format_last_played_at(Lang::Ru, now - 60, now),
            "минуту назад"
        );
        assert_eq!(
            format_last_played_at(Lang::Ru, now - 5 * 60, now),
            "5 минут назад"
        );
        assert_eq!(
            format_last_played_at(Lang::Ru, now - 3600, now),
            "час назад"
        );
        assert_eq!(
            format_last_played_at(Lang::Ru, now - 3 * 3600, now),
            "3 часа назад"
        );
    }

    #[test]
    fn errors_do_not_leak_russian_into_english() {
        // Известный ключ переводится.
        assert_eq!(
            localize_error(Lang::En, "err_already_running", "toast_generic_error"),
            tr(Lang::En, "err_already_running")
        );
        // Русская строка backend в EN — общее сообщение.
        let leaked = localize_error(Lang::En, "не удалось открыть папку", "toast_generic_error");
        assert_eq!(leaked, tr(Lang::En, "toast_generic_error"));
        // В RU та же строка проходит как есть.
        assert_eq!(
            localize_error(Lang::Ru, "не удалось открыть папку", "toast_generic_error"),
            "не удалось открыть папку"
        );
        assert_eq!(compact_date(Lang::Ru, 0, 27, 11), "пн, 27 дек");
        assert_eq!(compact_date(Lang::En, 0, 27, 11), "Mon, Dec 27");
    }

    #[test]
    fn percent_stick_and_sizes_are_human() {
        assert_eq!(format_percent(0.18), "18%");
        assert_eq!(format_percent(0.0), "0%");
        assert_eq!(format_percent(1.0), "100%");
        assert_eq!(format_stick(Lang::Ru, (0.0, 0.0), 0.18), "в центре");
        assert_eq!(format_stick(Lang::En, (0.05, -0.05), 0.18), "centered");
        assert_eq!(format_stick(Lang::Ru, (0.42, 0.1), 0.18), "→ 42% · ↑ 10%");
        assert_eq!(format_size_mb(Lang::Ru, 1024), "1 ГБ");
        assert_eq!(format_size_mb(Lang::Ru, 512), "512 МБ");
        assert_eq!(format_size_mb(Lang::Ru, 2048), "2 ГБ");
        assert_eq!(format_size_mb(Lang::En, 1024), "1 GB");
        assert_eq!(format_size(Lang::Ru, 0), "0 КБ");
        assert_eq!(format_size_or_empty(Lang::Ru, 0), "пусто");
        assert_eq!(format_size_or_empty(Lang::En, 0), "empty");
        assert_eq!(
            format_size(Lang::Ru, (37.3 * 1_073_741_824.0) as u64),
            "37,3 ГБ"
        );
        assert_eq!(
            format_size(Lang::En, (37.3 * 1_073_741_824.0) as u64),
            "37.3 GB"
        );
    }
}
