//! Геймпады через gilrs: Xbox и DualSense работают одновременно
//! (ввод от обоих, подсказки — по последнему активному),
//! переназначаемые кнопки, сырое состояние для тестера в настройках,
//! вибрация (force feedback). Удержание Confirm открывает меню игры,
//! короткое нажатие подтверждает при отпускании; триггеры LT/RT —
//! быстрая прокрутка.
//!
//! Навигация направлениями (крестовина и оба стика) идёт через
//! повторитель: первое срабатывание сразу, затем начальная задержка
//! и умеренный повтор — удержание не пролетает всю библиотеку.
//! Мёртвая зона из настроек применяется честно, без скрытого клампа,
//! к откалиброванным значениям: при подключении центр каждой оси
//! калибруется по покою, устаревшее начальное значение навигацию
//! не двигает (calibration.rs).

#[cfg(test)]
use crate::model::Settings;
#[cfg(test)]
use gilrs::Button;
use gilrs::PowerInfo;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PadKind {
    Xbox,
    DualSense,
    Generic,
    #[default]
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nav {
    Left,
    Right,
    Up,
    Down,
    Confirm,
    Back,
    Alt,
    /// Меню игры (Y/△, удержание Confirm, клавиша M).
    Context,
    /// Поиск (LB/L1, клавиша /).
    Search,
    Menu,
    Select,
    /// Быстрая прокрутка триггерами LT/RT (прыжок на несколько карточек).
    PageLeft,
    PageRight,
    /// Первая карточка ряда / первый пункт списка (клавиша Home).
    First,
    /// Последняя карточка ряда / последний пункт списка (End).
    Last,
    /// Удалить (клавиша Delete; на геймпаде — Select/View в профилях).
    Delete,
}

/// Событие подключения/отключения геймпада на ходу: приложение
/// показывает тост, подсказки следуют за последним активным.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PadEvent {
    Connected { name: String, kind: PadKind },
    Disconnected { name: String, kind: PadKind },
}

/// Заряд и тип подключения активного геймпада — только то, что
/// реально отдаёт gilrs (`PowerInfo`). `Unknown` превращается в
/// `None`: выдуманный процент не показываем.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadPower {
    /// Проводное подключение (батареи нет или питание по кабелю).
    Wired,
    Discharging(u8),
    Charging(u8),
    Charged,
}

impl PadPower {
    pub fn from_gilrs(info: PowerInfo) -> Option<Self> {
        match info {
            PowerInfo::Unknown => None,
            PowerInfo::Wired => Some(PadPower::Wired),
            PowerInfo::Discharging(pct) => Some(PadPower::Discharging(pct.min(100))),
            PowerInfo::Charging(pct) => Some(PadPower::Charging(pct.min(100))),
            PowerInfo::Charged => Some(PadPower::Charged),
        }
    }

    /// Короткая подпись для статус-бара; `None` — показывать нечего.
    pub fn label(self, ru: bool) -> String {
        match (self, ru) {
            (PadPower::Wired, true) => "провод".into(),
            (PadPower::Wired, false) => "wired".into(),
            (PadPower::Discharging(pct), _) => format!("{pct}%"),
            (PadPower::Charging(pct), true) => format!("заряжается · {pct}%"),
            (PadPower::Charging(pct), false) => format!("charging · {pct}%"),
            (PadPower::Charged, true) => "заряжен".into(),
            (PadPower::Charged, false) => "charged".into(),
        }
    }
}

/// Режим опроса геймпада. В специальных режимах настроек навигация
/// не перехватывается: работает только кнопка «назад» (B/○), чтобы
/// из режима всегда можно было выйти, а стики/кнопки честно тестировались.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capture {
    /// Обычная навигация по интерфейсу.
    Normal,
    /// Тестер кнопок / проверка мёртвых зон / переназначение:
    /// направления и действия подавлены, наружу выходит только Back.
    SettingsMode,
}

mod bindings;
mod calibration;
mod dualsense;
mod home;
mod pads;
mod repeater;

#[allow(unused_imports)]
pub use bindings::{
    apply_remap, bound_button, button_color, button_from_name, button_label, button_name,
    default_binding, sanitize_bindings, validate_remap, ACTIONS,
};
#[allow(unused_imports)]
pub use calibration::{AxisCalibration, PadCalibration};
#[allow(unused_imports)]
pub use home::{HomeCombo, HomeHoldDetector, HomeWatchStatus, HomeWatcher, HOME_HOLD};
#[allow(unused_imports)]
pub use pads::{pattern_steps, Gamepads, VibratePattern, CONFIRM_HOLD_SECS, TRIGGER_THRESHOLD};
#[allow(unused_imports)]
pub use repeater::{stick_direction, DirectionRepeater, REPEAT_DELAY, REPEAT_INTERVAL};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeater_has_initial_delay_and_moderate_rate() {
        let mut r = DirectionRepeater::new();
        let dt = 1.0 / 60.0;
        // Первое срабатывание — сразу.
        assert_eq!(r.update(Some(Nav::Right), dt), Some(Nav::Right));
        // В течение начальной задержки повторов нет.
        let mut repeats = 0;
        for _ in 0..((REPEAT_DELAY / dt) as usize - 2) {
            if r.update(Some(Nav::Right), dt).is_some() {
                repeats += 1;
            }
        }
        assert_eq!(repeats, 0);
        // Дальше — темп PS5: интервал 0.12 с, за секунду удержания
        // около 8 шагов, но не больше 10.
        let mut steps = 0;
        for _ in 0..60 {
            if r.update(Some(Nav::Right), dt).is_some() {
                steps += 1;
            }
        }
        assert!((6..=10).contains(&steps), "шагов за секунду: {steps}");
        // Смена направления — сразу, отпускание сбрасывает.
        assert_eq!(r.update(Some(Nav::Left), dt), Some(Nav::Left));
        assert_eq!(r.update(None, dt), None);
        assert_eq!(r.update(Some(Nav::Left), dt), Some(Nav::Left));
    }

    #[test]
    fn repeater_rate_is_exact_even_at_30fps() {
        // Перерасход кадра переносится: на 30 fps интервал 0.12 с
        // не округляется вверх до 4 кадров (0.133 с). За 3 с
        // удержания: первый шаг + повторы с 0.35 с каждые 0.12 с.
        let mut r = DirectionRepeater::new();
        let dt = 1.0 / 30.0;
        let mut fires = 0;
        for _ in 0..90 {
            if r.update(Some(Nav::Right), dt).is_some() {
                fires += 1;
            }
        }
        assert!((22..=24).contains(&fires), "срабатываний за 3 с: {fires}");
    }

    #[test]
    fn deadzone_is_honest_no_hidden_clamp() {
        // Маленькая мёртвая зона реально пропускает малые отклонения
        // (раньше внутренний кламп 0.15 их съедал).
        assert_eq!(stick_direction(0.08, 0.0, 0.05), Some(Nav::Right));
        assert_eq!(stick_direction(0.08, 0.0, 0.18), None);
        assert_eq!(stick_direction(0.0, -0.5, 0.18), Some(Nav::Down));
        assert_eq!(stick_direction(0.0, 0.5, 0.18), Some(Nav::Up));
        // Доминирующая ось побеждает на диагонали.
        assert_eq!(stick_direction(0.9, 0.4, 0.18), Some(Nav::Right));
        assert_eq!(stick_direction(0.4, -0.9, 0.18), Some(Nav::Down));
    }

    #[test]
    fn remap_safeguards_keep_back_and_menu_reachable() {
        let mut settings = Settings::default();
        // Крестовину и Guide назначить нельзя.
        assert!(apply_remap(&mut settings, "confirm", Button::DPadRight).is_err());
        assert!(apply_remap(&mut settings, "confirm", Button::Mode).is_err());
        // B/○ и Menu/Options нельзя увести на чужие действия.
        assert!(apply_remap(&mut settings, "confirm", Button::East).is_err());
        assert!(apply_remap(&mut settings, "confirm", Button::Start).is_err());
        // Переназначение «назад» и «настроек» на другие кнопки разрешено,
        // но физические B и Menu продолжают работать как предохранитель.
        apply_remap(&mut settings, "back", Button::North).unwrap();
        apply_remap(&mut settings, "menu", Button::LeftTrigger).unwrap();
        assert_eq!(
            Gamepads::action_for(Button::East, &settings),
            Some(Nav::Back)
        );
        assert_eq!(
            Gamepads::action_for(Button::Start, &settings),
            Some(Nav::Menu)
        );
        assert_eq!(
            Gamepads::action_for(Button::North, &settings),
            Some(Nav::Back)
        );
        // Одна кнопка — одно действие.
        apply_remap(&mut settings, "confirm", Button::North).unwrap();
        assert_eq!(
            Gamepads::action_for(Button::North, &settings),
            Some(Nav::Confirm)
        );
        assert!(!settings.bindings.contains_key("back"));
    }

    #[test]
    fn sanitize_drops_unsafe_saved_bindings() {
        let mut settings = Settings::default();
        settings
            .bindings
            .insert("confirm".into(), "DPadRight".into());
        settings.bindings.insert("alt".into(), "East".into());
        // Старое действие remove мигрирует в context.
        settings.bindings.insert("remove".into(), "North".into());
        settings.bindings.insert("context".into(), "West".into());
        settings.bindings.insert("select".into(), "West".into()); // дубль
        sanitize_bindings(&mut settings);
        assert!(!settings.bindings.contains_key("confirm"));
        assert!(!settings.bindings.contains_key("alt"));
        // Дубль: первое действие в порядке ACTIONS сохраняет кнопку.
        assert_eq!(
            settings.bindings.get("context").map(|s| s.as_str()),
            Some("West")
        );
        assert!(!settings.bindings.contains_key("select"));
        assert!(!settings.bindings.contains_key("remove"));
    }

    #[test]
    fn context_and_search_default_bindings() {
        let settings = Settings::default();
        assert_eq!(
            Gamepads::action_for(Button::North, &settings),
            Some(Nav::Context)
        );
        assert_eq!(
            Gamepads::action_for(Button::LeftTrigger, &settings),
            Some(Nav::Search)
        );
        assert_eq!(PadKind::default(), PadKind::None);
    }

    #[test]
    fn pad_power_unknown_is_honest_none() {
        assert_eq!(PadPower::from_gilrs(PowerInfo::Unknown), None);
        assert_eq!(
            PadPower::from_gilrs(PowerInfo::Wired),
            Some(PadPower::Wired)
        );
        assert_eq!(
            PadPower::from_gilrs(PowerInfo::Discharging(140)),
            Some(PadPower::Discharging(100))
        );
        assert_eq!(PadPower::Discharging(80).label(true), "80%");
        assert_eq!(PadPower::Wired.label(true), "провод");
        assert!(PadPower::Charging(50).label(false).contains("50%"));
    }

    #[test]
    fn repeater_respects_custom_speed() {
        // Быстрый пресет: задержка 0.2, интервал 0.08.
        let mut r = DirectionRepeater::new();
        let dt = 1.0 / 60.0;
        assert_eq!(
            r.update_with(Some(Nav::Down), dt, 0.2, 0.08),
            Some(Nav::Down)
        );
        let mut steps = 0;
        for _ in 0..60 {
            if r.update_with(Some(Nav::Down), dt, 0.2, 0.08).is_some() {
                steps += 1;
            }
        }
        // За секунду удержания быстрый пресет даёт заметно больше
        // шагов, чем стандартный (~7), но не лавину.
        assert!((9..=14).contains(&steps), "шагов: {steps}");
        // Медленный пресет: задержка 0.6, интервал 0.22.
        let mut r = DirectionRepeater::new();
        assert!(r.update_with(Some(Nav::Down), dt, 0.6, 0.22).is_some());
        let mut steps = 0;
        for _ in 0..60 {
            if r.update_with(Some(Nav::Down), dt, 0.6, 0.22).is_some() {
                steps += 1;
            }
        }
        assert!(steps <= 3, "шагов: {steps}");
    }
    #[test]
    fn vibration_patterns_differ_by_event() {
        // Ошибка и запуск — двухшаговые, фокус — самый слабый и короткий.
        assert_eq!(pattern_steps(VibratePattern::Error).len(), 2);
        assert_eq!(pattern_steps(VibratePattern::Launch).len(), 2);
        let focus = pattern_steps(VibratePattern::Focus)[0];
        let confirm = pattern_steps(VibratePattern::Confirm)[0];
        let edge = pattern_steps(VibratePattern::RowEdge)[0];
        assert!(focus.0 < confirm.0 && focus.1 < edge.1);
        // Запуск нарастает: второй импульс сильнее первого.
        let launch = pattern_steps(VibratePattern::Launch);
        assert!(launch[1].0 > launch[0].0 && launch[1].2 > 0);
    }
}
