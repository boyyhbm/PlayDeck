//! Переназначение кнопок геймпада (разрезано из gamepad.rs).

use super::PadKind;
use crate::model::Settings;
use gilrs::Button;
use std::collections::HashSet;

/// Действия PlayDeck, которые можно переназначить: (ключ, подпись).
pub const ACTIONS: [(&str, &str); 7] = [
    ("confirm", "Играть / подтвердить"),
    ("back", "Назад / меню питания"),
    ("alt", "Обновить библиотеки"),
    ("context", "Меню игры"),
    ("search", "Поиск"),
    ("menu", "Настройки"),
    ("select", "Полноэкранный режим"),
];

pub fn default_binding(action: &str) -> &'static str {
    match action {
        "confirm" => "South",
        "back" => "East",
        "alt" => "West",
        "context" => "North",
        "search" => "LeftTrigger",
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

/// Кнопка, назначенная на действие (с учётом переназначения).
pub fn bound_button(settings: &Settings, action: &str) -> Option<Button> {
    let name = settings
        .bindings
        .get(action)
        .map(|s| s.as_str())
        .unwrap_or_else(|| default_binding(action));
    button_from_name(name)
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

/// Фирменный цвет кнопки для круглых бейджей-подсказок (RGB).
/// Xbox: A зелёная, B красная, X синяя, Y жёлтая.
/// DualSense: ✕ синяя, ○ красная, □ розовая, △ зелёная (цвета символов PS).
pub fn button_color(kind: PadKind, button: Button) -> (u8, u8, u8) {
    match (kind, button) {
        (PadKind::DualSense, Button::South) => (64, 132, 255),
        (PadKind::DualSense, Button::East) => (255, 82, 82),
        (PadKind::DualSense, Button::North) => (52, 199, 123),
        (PadKind::DualSense, Button::West) => (255, 110, 180),
        (_, Button::South) => (58, 184, 74),
        (_, Button::East) => (226, 54, 54),
        (_, Button::West) => (32, 110, 220),
        (_, Button::North) => (242, 183, 7),
        _ => (120, 132, 156),
    }
}

// ---------------------------------------------------------------------------
// Предохранители переназначения: запереть себя вне настроек нельзя.
// - B/○ (East) ВСЕГДА «назад», Menu/Options (Start) ВСЕГДА «настройки»,
//   даже если эти действия переназначены на другие кнопки дополнительно.
// - East и Start нельзя назначить на чужие действия (иначе сработала бы
//   не та ветка и «назад»/«настройки» перестали бы быть предсказуемыми).
// - Крестовина не переназначается на действия: она всегда листает.
// - Guide/Mode не назначается: её перехватывает система.
// ---------------------------------------------------------------------------

pub fn validate_remap(action: &str, button: Button) -> Result<(), String> {
    match button {
        Button::DPadUp | Button::DPadDown | Button::DPadLeft | Button::DPadRight => {
            Err("err_remap_dpad".into())
        }
        Button::Mode => Err("err_remap_guide".into()),
        Button::East if action != "back" => Err("err_remap_back".into()),
        Button::Start if action != "menu" => Err(
            "Menu / Options всегда открывает настройки — её нельзя назначить на другое действие"
                .into(),
        ),
        _ if button_name(button) == "Unknown" => Err("err_remap_button".into()),
        _ => Ok(()),
    }
}

/// Применить переназначение с предохранителями: одна кнопка — одно
/// действие (кнопка снимается с прежнего действия).
pub fn apply_remap(settings: &mut Settings, action: &str, button: Button) -> Result<(), String> {
    validate_remap(action, button)?;
    let name = button_name(button).to_string();
    settings
        .bindings
        .retain(|other_action, v| other_action == action || v != &name);
    settings.bindings.insert(action.to_string(), name);
    Ok(())
}

/// Почистить сохранённые назначения (например, записанные старой
/// версией без предохранителей): выкинуть крестовину/Guide, чужие
/// назначения на East/Start и дубли кнопок.
pub fn sanitize_bindings(settings: &mut Settings) {
    // Миграция: действие "remove" (Y удаляла сразу) стало "context"
    // (Y открывает меню игры); сохранённое назначение переносим.
    if let Some(old) = settings.bindings.remove("remove") {
        settings.bindings.entry("context".into()).or_insert(old);
    }
    let mut seen: HashSet<String> = HashSet::new();
    for (action, _) in ACTIONS {
        let Some(name) = settings.bindings.get(action).cloned() else {
            continue;
        };
        let valid = button_from_name(&name)
            .map(|b| validate_remap(action, b).is_ok())
            .unwrap_or(false);
        if !valid || !seen.insert(name) {
            settings.bindings.remove(action);
        }
    }
}

// ---------------------------------------------------------------------------
// Повторитель направлений: удержание крестовины/стика/клавиши.
// Первое срабатывание — сразу, повтор — после начальной задержки,
// далее с умеренным интервалом. Смена направления — снова сразу.
// ---------------------------------------------------------------------------
