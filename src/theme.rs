//! Тема интерфейса: структура вместо разбросанных констант.
//!
//! Тёмная тема — основная «приставочная», светлая — полноценная
//! альтернатива, «авто» выбирает по местному времени (светлая
//! днём 07:00–19:00, тёмная ночью). Акцент выбирается из палитры
//! и применяется к фокусу, прогрессу, бейджам и свечению.
//! Типографическая шкала — здесь же, чтобы размеры не плодились
//! магическими числами по экранам.

use eframe::egui::Color32;

/// Режим темы из настроек.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
    Auto,
}

impl ThemeMode {
    pub fn from_settings(code: &str) -> ThemeMode {
        match code {
            "light" => ThemeMode::Light,
            "auto" => ThemeMode::Auto,
            _ => ThemeMode::Dark,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            ThemeMode::Dark => "dark",
            ThemeMode::Light => "light",
            ThemeMode::Auto => "auto",
        }
    }

    pub fn next(self) -> ThemeMode {
        match self {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Auto,
            ThemeMode::Auto => ThemeMode::Dark,
        }
    }

    pub fn prev(self) -> ThemeMode {
        match self {
            ThemeMode::Dark => ThemeMode::Auto,
            ThemeMode::Light => ThemeMode::Dark,
            ThemeMode::Auto => ThemeMode::Light,
        }
    }

    /// Светлая ли тема при заданном местном часе (0..24).
    pub fn is_light(self, hour: u32) -> bool {
        match self {
            ThemeMode::Dark => false,
            ThemeMode::Light => true,
            // Днём светлая, вечером/ночью тёмная — как у приставок
            // с авто-темой; граница честно задокументирована в README.
            ThemeMode::Auto => (7..19).contains(&(hour % 24)),
        }
    }
}

/// Акцентные цвета: (код, RGB для тёмной темы, RGB для светлой).
/// Светлые варианты темнее — контраст на белом фоне.
/// Акцент: (код, RGB для тёмной темы, RGB для светлой).
pub type AccentDef = (&'static str, (u8, u8, u8), (u8, u8, u8));

pub const ACCENTS: [AccentDef; 6] = [
    ("blue", (64, 156, 255), (0, 102, 204)),
    ("violet", (176, 110, 255), (124, 58, 237)),
    ("teal", (52, 224, 196), (0, 138, 122)),
    ("orange", (255, 140, 66), (214, 90, 0)),
    ("pink", (255, 92, 168), (214, 0, 110)),
    ("green", (96, 220, 110), (22, 140, 52)),
];

pub fn accent_index(code: &str) -> usize {
    ACCENTS
        .iter()
        .position(|(name, _, _)| *name == code)
        .unwrap_or(0)
}

pub fn accent_code(index: usize) -> &'static str {
    ACCENTS[index % ACCENTS.len()].0
}

/// Полная палитра одного кадра. `Copy`: кладётся в приложение и
/// обновляется раз в кадр (авто-тема и акцент применяются сразу).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub light: bool,
    /// Фон окна за артом.
    pub bg: Color32,
    /// Поверхность панелей/диалогов.
    pub surface: Color32,
    /// Приподнятая поверхность (карточки настроек, поля).
    pub surface2: Color32,
    /// Основной текст.
    pub ink: Color32,
    /// Вторичный текст.
    pub muted: Color32,
    /// Акцент пользователя.
    pub accent: Color32,
    /// Текст поверх акцента/белой кнопки фокуса.
    pub on_accent: Color32,
    /// Заливка сфокусированной кнопки (белая на тёмной, тёмная на светлой).
    pub focus_fill: Color32,
    pub on_focus: Color32,
    /// Затемнение/осветление фона под оверлеями.
    pub scrim: Color32,
    pub danger: Color32,
    pub success: Color32,
    pub warning: Color32,
}

impl Theme {
    pub fn resolve(mode: ThemeMode, accent: &str, hour: u32) -> Theme {
        let (_, dark_accent, light_accent) = ACCENTS[accent_index(accent)];
        if mode.is_light(hour) {
            let (r, g, b) = light_accent;
            Theme {
                light: true,
                bg: Color32::from_rgb(238, 240, 246),
                surface: Color32::from_rgb(250, 251, 253),
                surface2: Color32::from_rgb(232, 235, 243),
                ink: Color32::from_rgb(16, 20, 32),
                muted: Color32::from_rgb(84, 94, 116),
                accent: Color32::from_rgb(r, g, b),
                on_accent: Color32::WHITE,
                focus_fill: Color32::from_rgb(16, 20, 32),
                on_focus: Color32::WHITE,
                scrim: Color32::from_rgb(226, 230, 240),
                danger: Color32::from_rgb(200, 30, 45),
                success: Color32::from_rgb(18, 138, 72),
                warning: Color32::from_rgb(178, 106, 0),
            }
        } else {
            let (r, g, b) = dark_accent;
            Theme {
                light: false,
                bg: Color32::from_rgb(7, 9, 15),
                surface: Color32::from_rgb(15, 19, 31),
                surface2: Color32::from_rgb(26, 34, 56),
                ink: Color32::from_rgb(246, 248, 253),
                muted: Color32::from_rgb(196, 204, 222),
                accent: Color32::from_rgb(r, g, b),
                on_accent: Color32::WHITE,
                focus_fill: Color32::WHITE,
                on_focus: Color32::from_rgb(8, 11, 18),
                scrim: Color32::BLACK,
                danger: Color32::from_rgb(255, 110, 110),
                success: Color32::from_rgb(96, 220, 140),
                warning: Color32::from_rgb(255, 201, 64),
            }
        }
    }

    /// Альфа затемнения поверх кадра фона по его средней яркости
    /// (0..=1): яркий кадр затемняется сильнее, чтобы белый текст
    /// читался; тёмный — слабее, чтобы арт не умирал. В светлой
    /// теме наоборот осветляем под тёмный текст.
    pub fn backdrop_shade_alpha(&self, brightness: f32) -> u8 {
        let b = brightness.clamp(0.0, 1.0);
        if self.light {
            // Чем темнее кадр, тем сильнее светлая вуаль.
            (90.0 + (1.0 - b) * 130.0) as u8
        } else {
            (70.0 + b * 150.0) as u8
        }
    }
}

/// Типографическая шкала (логические точки дизайн-холста 1080p).
/// Иерархия: display > title > heading > body > caption > micro.
/// Цифры часов/статистики — tabular: Onest даёт табличные цифры
/// при выравнивании по правому краю и фиксированной ширине поля;
/// для этого в UI часы рисуются в поле постоянной ширины.
pub mod type_scale {
    pub const DISPLAY: f32 = 76.0;
    pub const TITLE: f32 = 40.0;
    pub const HEADING: f32 = 28.0;
    pub const SUBHEADING: f32 = 21.0;
    pub const BODY: f32 = 17.0;
    pub const BODY_SMALL: f32 = 15.5;
    pub const CAPTION: f32 = 14.0;
    pub const MICRO: f32 = 12.5;
}

/// Относительная яркость RGB (WCAG), 0..=1.
pub fn luminance(r: u8, g: u8, b: u8) -> f32 {
    let f = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_theme_follows_time_of_day() {
        assert!(ThemeMode::Auto.is_light(12));
        assert!(ThemeMode::Auto.is_light(7));
        assert!(!ThemeMode::Auto.is_light(19));
        assert!(!ThemeMode::Auto.is_light(3));
        assert!(!ThemeMode::Dark.is_light(12));
        assert!(ThemeMode::Light.is_light(3));
        assert_eq!(ThemeMode::from_settings("auto"), ThemeMode::Auto);
        assert_eq!(ThemeMode::from_settings("мусор"), ThemeMode::Dark);
    }

    #[test]
    fn accents_resolve_and_cycle() {
        let dark = Theme::resolve(ThemeMode::Dark, "violet", 12);
        assert_eq!(dark.accent, Color32::from_rgb(176, 110, 255));
        let light = Theme::resolve(ThemeMode::Light, "violet", 12);
        assert!(light.light);
        // Светлый акцент темнее тёмного — контраст на белом.
        assert!(
            luminance(light.accent.r(), light.accent.g(), light.accent.b())
                < luminance(dark.accent.r(), dark.accent.g(), dark.accent.b())
        );
        assert_eq!(accent_code(accent_index("teal") + 1), "orange");
        assert_eq!(accent_index("нет-такого"), 0);
    }

    #[test]
    fn shade_alpha_reacts_to_frame_brightness() {
        let dark = Theme::resolve(ThemeMode::Dark, "blue", 0);
        // Яркий кадр затемняется сильнее тёмного.
        assert!(dark.backdrop_shade_alpha(0.9) > dark.backdrop_shade_alpha(0.1));
        let light = Theme::resolve(ThemeMode::Light, "blue", 0);
        // В светлой теме тёмный кадр осветляется сильнее.
        assert!(light.backdrop_shade_alpha(0.1) > light.backdrop_shade_alpha(0.9));
        // Вне диапазона не паникует и остаётся в разумных пределах.
        assert_eq!(
            dark.backdrop_shade_alpha(5.0),
            dark.backdrop_shade_alpha(1.0)
        );
    }

    #[test]
    fn ink_contrasts_with_surface_in_both_themes() {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let th = Theme::resolve(mode, "blue", 12);
            let ink = luminance(th.ink.r(), th.ink.g(), th.ink.b());
            let surface = luminance(th.surface.r(), th.surface.g(), th.surface.b());
            let ratio = (ink.max(surface) + 0.05) / (ink.min(surface) + 0.05);
            assert!(ratio > 7.0, "контраст текста {ratio} для {mode:?}");
        }
    }
}
