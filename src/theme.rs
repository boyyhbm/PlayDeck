//! Тема интерфейса: структура вместо разбросанных констант.
//!
//! Тёмная тема — основная «приставочная», светлая — полноценная
//! альтернатива, «авто» выбирает по местному времени (светлая
//! днём 07:00–19:00, тёмная ночью). Акцент выбирается из палитры
//! и применяется к фокусу, прогрессу, бейджам и свечению: фон и
//! поверхности слегка подмешивают акцент, поэтому смена акцента
//! перекрашивает всю сцену, а не только логотип. Светлая тема —
//! не инверсия тёмной: мягкий холодный фон, почти белые панели,
//! тени вместо свечения, тёмный текст с запасом контраста.
//! Типографическая шкала, радиусы и сетка контента — здесь же,
//! чтобы размеры не плодились магическими числами по экранам.

use eframe::egui::{Color32, CornerRadius};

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

/// Акцент: (код, RGB для тёмной темы, RGB для светлой).
/// Светлые варианты темнее — контраст на белом фоне не ниже
/// ~4.5:1, чтобы акцент годился и для мелкого текста.
pub type AccentDef = (&'static str, (u8, u8, u8), (u8, u8, u8));

pub const ACCENTS: [AccentDef; 6] = [
    ("blue", (64, 156, 255), (0, 102, 204)),
    ("violet", (176, 110, 255), (124, 58, 237)),
    ("teal", (52, 224, 196), (0, 120, 106)),
    ("orange", (255, 140, 66), (196, 80, 0)),
    ("pink", (255, 92, 168), (214, 0, 110)),
    ("green", (96, 220, 110), (18, 122, 46)),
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

fn mix_rgb(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.0, b.0), l(a.1, b.1), l(a.2, b.2))
}

/// Полная палитра одного кадра. `Copy`: кладётся в приложение и
/// обновляется раз в кадр (авто-тема и акцент применяются сразу).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub light: bool,
    /// Фон окна за артом (с лёгкой примесью акцента).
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
    /// Полупрозрачная заливка акцентом: пилюли счётчиков,
    /// гало фокуса, активные подложки.
    pub accent_soft: Color32,
    /// Текст/глиф поверх акцента. На тёмной теме акценты яркие,
    /// поэтому поверх них тёмный текст (белый даёт <3:1).
    pub on_accent: Color32,
    /// Заливка сфокусированной кнопки (белая на тёмной, тёмная на светлой).
    pub focus_fill: Color32,
    pub on_focus: Color32,
    /// Затемнение/осветление фона под оверлеями.
    pub scrim: Color32,
    /// Волосяная обводка панелей/чипов (альфа уже в цвете).
    pub border: Color32,
    /// Цвет мягкой тени панелей и карточек (альфа уже в цвете):
    /// чёрная на тёмной теме, холодная сине-серая на светлой.
    pub shadow: Color32,
    pub danger: Color32,
    pub success: Color32,
    pub warning: Color32,
}

impl Theme {
    pub fn resolve(mode: ThemeMode, accent: &str, hour: u32) -> Theme {
        let (_, dark_accent, light_accent) = ACCENTS[accent_index(accent)];
        if mode.is_light(hour) {
            let a = light_accent;
            Theme {
                light: true,
                // Мягкий холодный фон с примесью акцента: сцена
                // розовеет/зеленеет вместе с выбором пользователя,
                // но не спорит с белыми панелями поверх.
                bg: mix_rgb((234, 237, 245), a, 0.06),
                surface: Color32::from_rgb(252, 253, 255),
                surface2: mix_rgb((237, 240, 248), a, 0.07),
                ink: Color32::from_rgb(18, 22, 36),
                muted: Color32::from_rgb(82, 92, 114),
                accent: Color32::from_rgb(a.0, a.1, a.2),
                accent_soft: Color32::from_rgba_unmultiplied(a.0, a.1, a.2, 34),
                on_accent: Color32::WHITE,
                focus_fill: Color32::from_rgb(18, 22, 36),
                on_focus: Color32::WHITE,
                scrim: Color32::from_rgb(230, 234, 243),
                border: Color32::from_rgba_unmultiplied(18, 22, 36, 38),
                shadow: Color32::from_rgba_unmultiplied(32, 40, 68, 74),
                danger: Color32::from_rgb(196, 28, 44),
                success: Color32::from_rgb(16, 128, 66),
                warning: Color32::from_rgb(172, 100, 0),
            }
        } else {
            let a = dark_accent;
            Theme {
                light: false,
                // Глубокий фон и поверхности подмешивают акцент:
                // розовый акцент делает сцену розовой, а не только
                // красит логотип и кольцо фокуса.
                bg: mix_rgb((7, 9, 15), a, 0.08),
                surface: mix_rgb((15, 19, 31), a, 0.06),
                surface2: mix_rgb((26, 34, 56), a, 0.09),
                ink: Color32::from_rgb(246, 248, 253),
                muted: Color32::from_rgb(196, 204, 222),
                accent: Color32::from_rgb(a.0, a.1, a.2),
                accent_soft: Color32::from_rgba_unmultiplied(a.0, a.1, a.2, 46),
                on_accent: Color32::from_rgb(8, 11, 18),
                focus_fill: Color32::WHITE,
                on_focus: Color32::from_rgb(8, 11, 18),
                scrim: Color32::BLACK,
                border: Color32::from_rgba_unmultiplied(246, 248, 253, 46),
                shadow: Color32::from_rgba_unmultiplied(0, 0, 0, 150),
                danger: Color32::from_rgb(255, 110, 110),
                success: Color32::from_rgb(96, 220, 140),
                warning: Color32::from_rgb(255, 201, 64),
            }
        }
    }

    /// Альфа затемнения поверх кадра фона по его средней яркости
    /// (0..=1): яркий кадр затемняется сильнее, чтобы белый текст
    /// читался; тёмный — слабее, чтобы арт не умирал. В светлой
    /// теме наоборот осветляем под тёмный текст, но вуаль тоньше:
    /// арт на светлой теме не должен выцветать в молоко.
    pub fn backdrop_shade_alpha(&self, brightness: f32) -> u8 {
        let b = brightness.clamp(0.0, 1.0);
        if self.light {
            // Чем темнее кадр, тем сильнее светлая вуаль.
            (64.0 + (1.0 - b) * 112.0) as u8
        } else {
            (58.0 + b * 142.0) as u8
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

/// Система радиусов: одна шкала на весь интерфейс вместо
/// случайных 16/17/22/29/30 по экранам. Пилюля — половина высоты
/// элемента (см. `pill`), а не магическое число.
pub mod radius {
    use super::CornerRadius;

    /// Карточки игр в рядах и поиске.
    pub const CARD: f32 = 18.0;
    /// Крупная обложка экрана игры.
    pub const CARD_LARGE: f32 = 24.0;
    /// Панели: подсказки, настройки, hero-подложки.
    pub const PANEL: f32 = 28.0;
    /// Диалоги и экранные клавиатуры (для экранов диалогов).
    #[allow(dead_code)]
    pub const DIALOG: f32 = 32.0;
    /// Чипы, бейджи, мелкие подложки под текстом.
    pub const CHIP: f32 = 16.0;

    pub fn corner(r: f32) -> CornerRadius {
        CornerRadius::same(r.clamp(0.0, 255.0) as u8)
    }

    /// Радиус пилюли высотой `height`.
    pub fn pill(height: f32) -> CornerRadius {
        corner(height / 2.0)
    }
}

/// Сетка контента: на ultrawide интерфейс не растягивается и не
/// прижимается влево, а живёт в центрированной колонке с
/// симметричными полями; фон при этом остаётся на весь экран.
pub mod layout {
    /// Максимальная ширина колонки контента (логические точки).
    pub const CONTENT_MAX_W: f32 = 1840.0;
    /// Боковое поле на широком экране.
    pub const GUTTER: f32 = 64.0;
    /// Боковое поле на узком экране.
    pub const GUTTER_NARROW: f32 = 40.0;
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

    fn contrast(a: Color32, b: Color32) -> f32 {
        let la = luminance(a.r(), a.g(), a.b());
        let lb = luminance(b.r(), b.g(), b.b());
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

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
    fn accent_tints_the_scene_not_only_the_logo() {
        // Фон и поверхности следуют за акцентом в обеих темах.
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let blue = Theme::resolve(mode, "blue", 12);
            let pink = Theme::resolve(mode, "pink", 12);
            assert_ne!(blue.bg, pink.bg, "фон не следует за акцентом: {mode:?}");
            assert_ne!(blue.surface2, pink.surface2);
            let soft_r = pink.accent_soft.to_srgba_unmultiplied()[0] as i16;
            assert!((soft_r - pink.accent.r() as i16).abs() <= 8);
        }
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
            let ratio = contrast(th.ink, th.surface);
            assert!(ratio > 7.0, "контраст текста {ratio} для {mode:?}");
            // Вторичный текст — не ниже WCAG AA для обычного текста.
            let muted = contrast(th.muted, th.surface);
            assert!(muted > 4.5, "контраст muted {muted} для {mode:?}");
        }
    }

    #[test]
    fn every_accent_is_legible_in_both_themes() {
        for (code, _, _) in ACCENTS {
            for mode in [ThemeMode::Dark, ThemeMode::Light] {
                let th = Theme::resolve(mode, code, 12);
                // Акцент как текст/иконка на фоне — крупный/UI порог.
                let on_bg = contrast(th.accent, th.bg);
                assert!(on_bg > 3.0, "{code} на фоне {mode:?}: {on_bg}");
                // Текст поверх акцентной заливки.
                let on_accent = contrast(th.on_accent, th.accent);
                assert!(on_accent > 4.5, "{code} on_accent {mode:?}: {on_accent}");
            }
        }
    }

    #[test]
    fn radius_scale_is_ordered() {
        const { assert!(radius::CHIP < radius::CARD) };
        const { assert!(radius::CARD < radius::CARD_LARGE) };
        const { assert!(radius::CARD_LARGE < radius::PANEL) };
        const { assert!(radius::PANEL < radius::DIALOG) };
    }
}
