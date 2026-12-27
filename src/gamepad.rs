//! Геймпад через gilrs: Xbox и DualSense, переназначаемые кнопки,
//! сырое состояние для тестера в настройках, вибрация (force feedback).

use crate::model::Settings;
use gilrs::{Axis, Button, EventType, Gilrs};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadKind {
    Xbox,
    DualSense,
    Generic,
    None,
}

impl PadKind {
    /// Подсказки кнопок: (подтвердить, назад, доп., убрать, меню).
    pub fn hints(&self) -> (&'static str, &'static str, &'static str, &'static str, &'static str) {
        match self {
            PadKind::Xbox => ("A", "B", "X", "Y", "☰"),
            PadKind::DualSense => ("✕", "○", "□", "△", "☰"),
            PadKind::Generic => ("A", "B", "X", "Y", "☰"),
            PadKind::None => ("Enter", "Esc", "F5", "Del", "F2"),
        }
    }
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
    Remove,
    Menu,
    Select,
}

/// Действия PlayDeck, которые можно переназначить: (ключ, подпись).
pub const ACTIONS: [(&str, &str); 6] = [
    ("confirm", "Играть / подтвердить"),
    ("back", "Назад / выход"),
    ("alt", "Обновить Steam"),
    ("remove", "Убрать из библиотеки"),
    ("menu", "Настройки"),
    ("select", "Полноэкранный режим"),
];

pub fn default_binding(action: &str) -> &'static str {
    match action {
        "confirm" => "South",
        "back" => "East",
        "alt" => "West",
        "remove" => "North",
        "menu" => "Start",
        "select" => "Select",
        _ => "Unknown",
    }
}

pub fn button_name(button: Button) -> &'static str {
    match button {
        Button::South => "South",
        Button::East => "East",
        Button::North => "North",
        Button::West => "West",
        Button::LeftTrigger => "LeftTrigger",
        Button::LeftTrigger2 => "LeftTrigger2",
        Button::RightTrigger => "RightTrigger",
        Button::RightTrigger2 => "RightTrigger2",
        Button::Select => "Select",
        Button::Start => "Start",
        Button::Mode => "Mode",
        Button::LeftThumb => "LeftThumb",
        Button::RightThumb => "RightThumb",
        Button::DPadUp => "DPadUp",
        Button::DPadDown => "DPadDown",
        Button::DPadLeft => "DPadLeft",
        Button::DPadRight => "DPadRight",
        _ => "Unknown",
    }
}

pub fn button_from_name(name: &str) -> Option<Button> {
    Some(match name {
        "South" => Button::South,
        "East" => Button::East,
        "North" => Button::North,
        "West" => Button::West,
        "LeftTrigger" => Button::LeftTrigger,
        "LeftTrigger2" => Button::LeftTrigger2,
        "RightTrigger" => Button::RightTrigger,
        "RightTrigger2" => Button::RightTrigger2,
        "Select" => Button::Select,
        "Start" => Button::Start,
        "Mode" => Button::Mode,
        "LeftThumb" => Button::LeftThumb,
        "RightThumb" => Button::RightThumb,
        "DPadUp" => Button::DPadUp,
        "DPadDown" => Button::DPadDown,
        "DPadLeft" => Button::DPadLeft,
        "DPadRight" => Button::DPadRight,
        _ => return None,
    })
}

/// Человеческая подпись кнопки под конкретный контроллер.
pub fn button_label(kind: PadKind, button: Button) -> &'static str {
    match (kind, button) {
        (PadKind::DualSense, Button::South) => "✕",
        (PadKind::DualSense, Button::East) => "○",
        (PadKind::DualSense, Button::North) => "△",
        (PadKind::DualSense, Button::West) => "□",
        (PadKind::DualSense, Button::LeftTrigger) => "L1",
        (PadKind::DualSense, Button::LeftTrigger2) => "L2",
        (PadKind::DualSense, Button::RightTrigger) => "R1",
        (PadKind::DualSense, Button::RightTrigger2) => "R2",
        (PadKind::DualSense, Button::Select) => "Create",
        (PadKind::DualSense, Button::Start) => "Options",
        (_, Button::South) => "A",
        (_, Button::East) => "B",
        (_, Button::North) => "Y",
        (_, Button::West) => "X",
        (_, Button::LeftTrigger) => "LB",
        (_, Button::LeftTrigger2) => "LT",
        (_, Button::RightTrigger) => "RB",
        (_, Button::RightTrigger2) => "RT",
        (_, Button::Select) => "View",
        (_, Button::Start) => "Menu",
        (_, Button::Mode) => "Guide",
        (_, Button::LeftThumb) => "L3",
        (_, Button::RightThumb) => "R3",
        (_, Button::DPadUp) => "Крестовина ↑",
        (_, Button::DPadDown) => "Крестовина ↓",
        (_, Button::DPadLeft) => "Крестовина ←",
        (_, Button::DPadRight) => "Крестовина →",
        _ => "?",
    }
}

/// Все кнопки для тестера, в порядке раскладки геймпада.
pub const TEST_BUTTONS: [Button; 17] = [
    Button::LeftTrigger2,
    Button::LeftTrigger,
    Button::RightTrigger,
    Button::RightTrigger2,
    Button::DPadUp,
    Button::DPadLeft,
    Button::DPadRight,
    Button::DPadDown,
    Button::Select,
    Button::Mode,
    Button::Start,
    Button::North,
    Button::West,
    Button::East,
    Button::South,
    Button::LeftThumb,
    Button::RightThumb,
];

pub struct Gamepads {
    gilrs: Option<Gilrs>,
    pub kind: PadKind,
    pub name: Option<String>,
    axis_cooldown: f32,
    /// Сейчас нажатые кнопки (для тестера).
    pub pressed: HashSet<Button>,
    /// Значения осей: левый стик, правый стик, триггеры.
    pub left_stick: (f32, f32),
    pub right_stick: (f32, f32),
    pub triggers: (f32, f32),
    /// Последняя нажатая кнопка — для переназначения.
    pub last_pressed: Option<Button>,
    pub ff_supported: bool,
}

impl Gamepads {
    pub fn new() -> Self {
        Self {
            gilrs: Gilrs::new().ok(),
            kind: PadKind::None,
            name: None,
            axis_cooldown: 0.0,
            pressed: HashSet::new(),
            left_stick: (0.0, 0.0),
            right_stick: (0.0, 0.0),
            triggers: (0.0, 0.0),
            last_pressed: None,
            ff_supported: false,
        }
    }

    fn action_for(button: Button, settings: &Settings) -> Option<Nav> {
        // Крестовина всегда листает, её не переназначаем.
        match button {
            Button::DPadLeft => return Some(Nav::Left),
            Button::DPadRight => return Some(Nav::Right),
            Button::DPadUp => return Some(Nav::Up),
            Button::DPadDown => return Some(Nav::Down),
            _ => {}
        }
        let name = button_name(button);
        for (action, _) in ACTIONS {
            let bound = settings
                .bindings
                .get(action)
                .map(|s| s.as_str())
                .unwrap_or_else(|| default_binding(action));
            if bound == name {
                return Some(match action {
                    "confirm" => Nav::Confirm,
                    "back" => Nav::Back,
                    "alt" => Nav::Alt,
                    "remove" => Nav::Remove,
                    "menu" => Nav::Menu,
                    _ => Nav::Select,
                });
            }
        }
        None
    }

    /// Опрос событий каждый кадр. dt — секунды с прошлого кадра.
    pub fn poll(&mut self, dt: f32, settings: &Settings) -> Vec<Nav> {
        let mut actions = Vec::new();
        self.axis_cooldown = (self.axis_cooldown - dt).max(0.0);
        let Some(gilrs) = &mut self.gilrs else {
            return actions;
        };
        while let Some(event) = gilrs.next_event() {
            match event.event {
                EventType::ButtonPressed(button, _) => {
                    self.pressed.insert(button);
                    self.last_pressed = Some(button);
                    if let Some(nav) = Self::action_for(button, settings) {
                        actions.push(nav);
                    }
                }
                EventType::ButtonReleased(button, _) => {
                    self.pressed.remove(&button);
                }
                EventType::AxisChanged(axis, value, _) => {
                    match axis {
                        Axis::LeftStickX => self.left_stick.0 = value,
                        Axis::LeftStickY => self.left_stick.1 = value,
                        Axis::RightStickX => self.right_stick.0 = value,
                        Axis::RightStickY => self.right_stick.1 = value,
                        Axis::LeftZ => self.triggers.0 = value,
                        Axis::RightZ => self.triggers.1 = value,
                        _ => {}
                    }
                    if axis == Axis::LeftStickX || axis == Axis::LeftStickY {
                        if self.axis_cooldown <= 0.0 {
                            let threshold = settings.deadzone.clamp(0.15, 0.85);
                            let action = match axis {
                                Axis::LeftStickX if value < -threshold => Some(Nav::Left),
                                Axis::LeftStickX if value > threshold => Some(Nav::Right),
                                Axis::LeftStickY if value > threshold => Some(Nav::Up),
                                Axis::LeftStickY if value < -threshold => Some(Nav::Down),
                                _ => None,
                            };
                            if let Some(a) = action {
                                actions.push(a);
                                self.axis_cooldown = 0.22;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        let mut found = (PadKind::None, None, false);
        for (_id, pad) in gilrs.gamepads() {
            if pad.is_connected() {
                let name = pad.name().to_string();
                let lower = name.to_lowercase();
                let kind = if lower.contains("dualsense") || lower.contains("dualshock") {
                    PadKind::DualSense
                } else if lower.contains("xbox") || lower.contains("xinput") {
                    PadKind::Xbox
                } else {
                    PadKind::Generic
                };
                found = (kind, Some(name), pad.is_ff_supported());
                break;
            }
        }
        self.kind = found.0;
        self.name = found.1;
        self.ff_supported = found.2;
        if self.kind == PadKind::None {
            self.pressed.clear();
        }
        actions
    }

    /// Проверка вибрации: короткий сильный импульс.
    pub fn vibrate(&mut self) -> Result<String, String> {
        use gilrs::ff::{BaseEffect, BaseEffectType, EffectBuilder, Replay, Ticks};
        let Some(gilrs) = &mut self.gilrs else {
            return Err("Геймпад не найден".into());
        };
        let ids: Vec<_> = gilrs
            .gamepads()
            .filter(|(_, gp)| gp.is_connected() && gp.is_ff_supported())
            .map(|(id, _)| id)
            .collect();
        if ids.is_empty() {
            return Err(
                "Этот геймпад не поддерживает вибрацию через gilrs (или не подключён)".into(),
            );
        }
        let effect = EffectBuilder::new()
            .add_effect(BaseEffect {
                kind: BaseEffectType::Strong { magnitude: 60_000 },
                scheduling: Replay {
                    play_for: Ticks::from_ms(450),
                    ..Default::default()
                },
                envelope: Default::default(),
            })
            .add_effect(BaseEffect {
                kind: BaseEffectType::Weak { magnitude: 45_000 },
                scheduling: Replay {
                    play_for: Ticks::from_ms(450),
                    ..Default::default()
                },
                envelope: Default::default(),
            })
            .gamepads(&ids)
            .finish(gilrs)
            .map_err(|e| format!("Вибрация недоступна: {e}"))?;
        effect
            .play()
            .map_err(|e| format!("Вибрация недоступна: {e}"))?;
        Ok("Вибрация отправлена на геймпад".into())
    }
}
