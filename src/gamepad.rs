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
//! Мёртвая зона из настроек применяется честно, без скрытого клампа.

use crate::model::Settings;
use gilrs::{Axis, Button, EventType, GamepadId, Gilrs, PowerInfo};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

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

/// Дефолт повтора как на PS5: задержка 0.35 с, дальше шаг
/// каждые 0.12 с — быстрее прежних 0.45/0.16, но контролируемо.
/// Пользовательский дефолт живёт в model.rs
/// (default_repeat_delay_ms/default_repeat_interval_ms) и должен
/// совпадать с этими значениями; здесь — фолбэк повторителя
/// (мёртвая зона) и эталон для тестов.
pub const REPEAT_DELAY: f32 = 0.35;
pub const REPEAT_INTERVAL: f32 = 0.12;

#[derive(Clone, Debug, Default)]
pub struct DirectionRepeater {
    current: Option<Nav>,
    /// Секунды до следующего повтора.
    countdown: f32,
}

impl DirectionRepeater {
    pub fn new() -> Self {
        Self::default()
    }

    /// Подать текущее удерживаемое направление (None — отпущено) и
    /// прошедшее время. Возвращает направление, если пора сработать.
    pub fn update(&mut self, held: Option<Nav>, dt: f32) -> Option<Nav> {
        self.update_with(held, dt, REPEAT_DELAY, REPEAT_INTERVAL)
    }

    /// То же с настройками доступности: задержка и интервал повтора
    /// из настроек пользователя (секунды).
    pub fn update_with(
        &mut self,
        held: Option<Nav>,
        dt: f32,
        delay_secs: f32,
        interval_secs: f32,
    ) -> Option<Nav> {
        match held {
            None => {
                self.current = None;
                self.countdown = 0.0;
                None
            }
            Some(dir) if self.current != Some(dir) => {
                self.current = Some(dir);
                self.countdown = delay_secs.max(0.0);
                Some(dir)
            }
            Some(dir) => {
                self.countdown -= dt;
                if self.countdown <= 0.0 {
                    // Переносим перерасход кадра в следующий
                    // интервал: средний темп равен заданному на
                    // любой частоте кадров (без переноса интервал
                    // округлялся вверх до целого числа кадров и
                    // повтор «плавал»). Долг после долгой паузы
                    // не накапливаем: максимум одно срабатывание
                    // за кадр.
                    self.countdown += interval_secs.max(0.01);
                    if self.countdown <= 0.0 {
                        self.countdown = interval_secs.max(0.01);
                    }
                    Some(dir)
                } else {
                    None
                }
            }
        }
    }

    pub fn reset(&mut self) {
        self.current = None;
        self.countdown = 0.0;
    }
}

/// Направление стика с честной мёртвой зоной: порог срабатывания —
/// ровно значение из настроек, без скрытых клампов. Доминирующая ось
/// побеждает, чтобы диагональ не дёргала навигацию в две стороны.
pub fn stick_direction(x: f32, y: f32, deadzone: f32) -> Option<Nav> {
    let dz = deadzone.clamp(0.0, 0.95);
    if x.abs() < dz && y.abs() < dz {
        return None;
    }
    if x.abs() >= y.abs() {
        if x > 0.0 {
            Some(Nav::Right)
        } else {
            Some(Nav::Left)
        }
    } else if y > 0.0 {
        Some(Nav::Up)
    } else {
        Some(Nav::Down)
    }
}

/// Состояние одного физического геймпада. Xbox и DualSense могут
/// быть подключены одновременно: события каждого обрабатываются,
/// подсказки и тестер показывают последний активный.
#[derive(Default)]
struct PadState {
    kind: PadKind,
    name: String,
    pressed: HashSet<Button>,
    left_stick: (f32, f32),
    right_stick: (f32, f32),
    triggers: (f32, f32),
    ff_supported: bool,
    power: Option<PadPower>,
    /// Когда нажата кнопка Confirm (для удержания = меню игры).
    confirm_since: Option<Instant>,
    confirm_fired_context: bool,
}

/// Сколько держать Confirm, чтобы открылось меню игры вместо запуска.
pub const CONFIRM_HOLD_SECS: f32 = 0.55;
/// Порог триггера для быстрой прокрутки.
pub const TRIGGER_THRESHOLD: f32 = 0.45;

pub struct Gamepads {
    gilrs: Option<Gilrs>,
    /// Вид последнего активного геймпада (для подсказок).
    pub kind: PadKind,
    pub name: Option<String>,
    repeater: DirectionRepeater,
    page_repeater: DirectionRepeater,
    /// Сейчас нажатые кнопки последнего активного (для тестера).
    pub pressed: HashSet<Button>,
    /// Значения осей последнего активного: стики и триггеры.
    pub left_stick: (f32, f32),
    pub right_stick: (f32, f32),
    pub triggers: (f32, f32),
    /// Последняя нажатая кнопка — для переназначения.
    pub last_pressed: Option<Button>,
    pub ff_supported: bool,
    pads: HashMap<GamepadId, PadState>,
    last_active: Option<GamepadId>,
    /// Сколько геймпадов подключено сейчас.
    pub connected_count: usize,
    /// Заряд/подключение последнего активного (`None` — gilrs не знает).
    pub power: Option<PadPower>,
    /// События подключения/отключения с прошлого опроса.
    events: Vec<PadEvent>,
    /// Известные геймпады прошлого опроса: id -> (имя, вид).
    known: HashMap<GamepadId, (String, PadKind)>,
    /// Первый опрос задаёт базовый набор без тостов: геймпад,
    /// подключённый до запуска, виден в статус-баре, а не тостом.
    baseline_done: bool,
    last_power_poll: Option<Instant>,
    /// Ошибка вибрации уже записана в лог (не спамить каждый тик).
    ff_error_logged: bool,
}

impl Gamepads {
    pub fn new() -> Self {
        Self {
            gilrs: Gilrs::new().ok(),
            kind: PadKind::None,
            name: None,
            repeater: DirectionRepeater::new(),
            page_repeater: DirectionRepeater::new(),
            pressed: HashSet::new(),
            left_stick: (0.0, 0.0),
            right_stick: (0.0, 0.0),
            triggers: (0.0, 0.0),
            last_pressed: None,
            ff_supported: false,
            pads: HashMap::new(),
            last_active: None,
            connected_count: 0,
            power: None,
            events: Vec::new(),
            known: HashMap::new(),
            baseline_done: false,
            last_power_poll: None,
            ff_error_logged: false,
        }
    }

    fn action_for(button: Button, settings: &Settings) -> Option<Nav> {
        // Предохранители: «назад» и «настройки» доступны всегда.
        match button {
            Button::East => return Some(Nav::Back),
            Button::Start => return Some(Nav::Menu),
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
                    "context" => Nav::Context,
                    "search" => Nav::Search,
                    "menu" => Nav::Menu,
                    _ => Nav::Select,
                });
            }
        }
        None
    }

    fn kind_of(name: &str) -> PadKind {
        let lower = name.to_lowercase();
        if lower.contains("dualsense") || lower.contains("dualshock") {
            PadKind::DualSense
        } else if lower.contains("xbox") || lower.contains("xinput") {
            PadKind::Xbox
        } else {
            PadKind::Generic
        }
    }

    /// Удерживаемое направление любого геймпада: крестовина в
    /// приоритете, затем левый и правый стики.
    fn held_direction(&self, settings: &Settings) -> Option<Nav> {
        let deadzone = settings.deadzone;
        // Сначала последний активный, затем остальные.
        let mut states: Vec<&PadState> = Vec::new();
        if let Some(id) = self.last_active {
            if let Some(state) = self.pads.get(&id) {
                states.push(state);
            }
        }
        for (id, state) in &self.pads {
            if Some(*id) != self.last_active {
                states.push(state);
            }
        }
        for state in &states {
            for (button, dir) in [
                (Button::DPadLeft, Nav::Left),
                (Button::DPadRight, Nav::Right),
                (Button::DPadUp, Nav::Up),
                (Button::DPadDown, Nav::Down),
            ] {
                if state.pressed.contains(&button) {
                    return Some(dir);
                }
            }
        }
        // Инверсия стиков из настроек доступности применяется к
        // обоим стикам; крестовина не инвертируется (она дискретная).
        let inv = |stick: (f32, f32)| {
            (
                if settings.invert_stick_x {
                    -stick.0
                } else {
                    stick.0
                },
                if settings.invert_stick_y {
                    -stick.1
                } else {
                    stick.1
                },
            )
        };
        for state in &states {
            let left = inv(state.left_stick);
            let right = inv(state.right_stick);
            if let Some(dir) = stick_direction(left.0, left.1, deadzone)
                .or_else(|| stick_direction(right.0, right.1, deadzone))
            {
                return Some(dir);
            }
        }
        None
    }

    /// Удерживаемый триггер быстрой прокрутки любого геймпада.
    fn held_page(&self) -> Option<Nav> {
        for state in self.pads.values() {
            if state.triggers.1 > TRIGGER_THRESHOLD {
                return Some(Nav::PageRight);
            }
            if state.triggers.0 > TRIGGER_THRESHOLD {
                return Some(Nav::PageLeft);
            }
        }
        None
    }

    /// Опрос событий каждый кадр. dt — секунды с прошлого кадра.
    pub fn poll(&mut self, dt: f32, settings: &Settings, capture: Capture) -> Vec<Nav> {
        let mut actions = Vec::new();
        let Some(gilrs) = &mut self.gilrs else {
            return actions;
        };
        // Сначала синхронизируем список подключённых геймпадов.
        let mut connected: HashMap<GamepadId, (String, bool)> = HashMap::new();
        for (id, pad) in gilrs.gamepads() {
            if pad.is_connected() {
                connected.insert(id, (pad.name().to_string(), pad.is_ff_supported()));
            }
        }
        self.connected_count = connected.len();
        // Подключение/отключение на ходу: сравниваем с прошлым
        // опросом. Первый опрос — базовый набор без событий.
        let now_known: HashMap<GamepadId, (String, PadKind)> = connected
            .iter()
            .map(|(id, (name, _))| (*id, (name.clone(), Self::kind_of(name))))
            .collect();
        if self.baseline_done {
            for (id, (name, kind)) in &now_known {
                if !self.known.contains_key(id) {
                    self.events.push(PadEvent::Connected {
                        name: name.clone(),
                        kind: *kind,
                    });
                    crate::log::info(format!("геймпад подключён: {name}"));
                }
            }
            for (id, (name, kind)) in &self.known {
                if !now_known.contains_key(id) {
                    self.events.push(PadEvent::Disconnected {
                        name: name.clone(),
                        kind: *kind,
                    });
                    crate::log::info(format!("геймпад отключён: {name}"));
                }
            }
        }
        self.baseline_done = true;
        self.known = now_known;
        self.pads.retain(|id, _| connected.contains_key(id));
        for (id, (name, ff)) in &connected {
            let state = self.pads.entry(*id).or_default();
            state.kind = Self::kind_of(name);
            state.name = name.clone();
            state.ff_supported = *ff;
        }
        // Заряд опрашиваем не каждый кадр (на Windows это COM-вызов
        // WGI / XInput), а раз в две секунды и при смене активного.
        let power_due = self
            .last_power_poll
            .map(|at| at.elapsed() > std::time::Duration::from_secs(2))
            .unwrap_or(true);
        if power_due {
            self.last_power_poll = Some(Instant::now());
            let powers: Vec<(GamepadId, Option<PadPower>)> = gilrs
                .gamepads()
                .filter(|(_, pad)| pad.is_connected())
                .map(|(id, pad)| (id, PadPower::from_gilrs(pad.power_info())))
                .collect();
            for (id, power) in powers {
                if let Some(state) = self.pads.get_mut(&id) {
                    state.power = power;
                }
            }
        }
        if self
            .last_active
            .map(|id| !connected.contains_key(&id))
            .unwrap_or(true)
        {
            self.last_active = connected.keys().next().copied();
        }

        while let Some(event) = gilrs.next_event() {
            let id = event.id;
            if !self.pads.contains_key(&id) {
                continue;
            }
            match event.event {
                EventType::ButtonPressed(button, _) => {
                    self.last_active = Some(id);
                    self.last_pressed = Some(button);
                    let nav = Self::action_for(button, settings);
                    if let Some(state) = self.pads.get_mut(&id) {
                        state.pressed.insert(button);
                        if nav == Some(Nav::Confirm) && capture == Capture::Normal {
                            // Confirm срабатывает при отпускании, а
                            // удержание открывает меню игры.
                            state.confirm_since = Some(Instant::now());
                            state.confirm_fired_context = false;
                        }
                    }
                    if capture == Capture::Normal {
                        let is_dpad = matches!(
                            button,
                            Button::DPadLeft
                                | Button::DPadRight
                                | Button::DPadUp
                                | Button::DPadDown
                        );
                        if !is_dpad {
                            if let Some(nav) = nav {
                                if nav != Nav::Confirm {
                                    actions.push(nav);
                                }
                            }
                        }
                    } else if nav == Some(Nav::Back) {
                        actions.push(Nav::Back);
                    }
                }
                EventType::ButtonReleased(button, _) => {
                    let nav = Self::action_for(button, settings);
                    let mut fire_confirm = false;
                    if let Some(state) = self.pads.get_mut(&id) {
                        state.pressed.remove(&button);
                        if nav == Some(Nav::Confirm) {
                            fire_confirm =
                                state.confirm_since.is_some() && !state.confirm_fired_context;
                            state.confirm_since = None;
                            state.confirm_fired_context = false;
                        }
                    }
                    if fire_confirm && capture == Capture::Normal {
                        self.last_active = Some(id);
                        actions.push(Nav::Confirm);
                    }
                }
                EventType::AxisChanged(axis, value, _) => {
                    // Значимое движение стика/триггера делает геймпад
                    // последним активным (подсказки переключатся на него).
                    if value.abs() > 0.35 {
                        self.last_active = Some(id);
                    }
                    if let Some(state) = self.pads.get_mut(&id) {
                        match axis {
                            Axis::LeftStickX => state.left_stick.0 = value,
                            Axis::LeftStickY => state.left_stick.1 = value,
                            Axis::RightStickX => state.right_stick.0 = value,
                            Axis::RightStickY => state.right_stick.1 = value,
                            Axis::LeftZ => state.triggers.0 = value,
                            Axis::RightZ => state.triggers.1 = value,
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }

        // Удержание Confirm -> меню игры (один раз на нажатие).
        if capture == Capture::Normal {
            for state in self.pads.values_mut() {
                if let Some(since) = state.confirm_since {
                    if !state.confirm_fired_context
                        && since.elapsed().as_secs_f32() >= CONFIRM_HOLD_SECS
                    {
                        state.confirm_fired_context = true;
                        actions.push(Nav::Context);
                    }
                }
            }
        }

        // Публичное состояние — последнего активного геймпада.
        match self.last_active.and_then(|id| self.pads.get(&id)) {
            Some(state) => {
                self.kind = state.kind;
                self.name = Some(state.name.clone());
                self.pressed = state.pressed.clone();
                self.left_stick = state.left_stick;
                self.right_stick = state.right_stick;
                self.triggers = state.triggers;
                self.ff_supported = state.ff_supported;
                self.power = state.power;
            }
            None => {
                self.kind = PadKind::None;
                self.name = None;
                self.pressed.clear();
                self.left_stick = (0.0, 0.0);
                self.right_stick = (0.0, 0.0);
                self.triggers = (0.0, 0.0);
                self.ff_supported = false;
                self.power = None;
                self.repeater.reset();
                self.page_repeater.reset();
            }
        }

        if capture == Capture::Normal && self.kind != PadKind::None {
            let held = self.held_direction(settings);
            let delay = settings.repeat_delay_ms as f32 / 1000.0;
            let interval = settings.repeat_interval_ms as f32 / 1000.0;
            if let Some(dir) = self.repeater.update_with(held, dt, delay, interval) {
                actions.push(dir);
            }
            // Триггеры: тот же спокойный повторитель, шаг больше.
            let page = self.held_page();
            if let Some(dir) = self.page_repeater.update_with(page, dt, delay, interval) {
                actions.push(dir);
            }
        } else {
            self.repeater.reset();
            self.page_repeater.reset();
        }
        actions
    }

    /// Забрать события подключения/отключения для тостов.
    pub fn take_events(&mut self) -> Vec<PadEvent> {
        std::mem::take(&mut self.events)
    }

    /// Вибрация заданной силы на последнем активном геймпаде
    /// (или на любом с force feedback).
    fn vibrate_magnitude(&mut self, magnitude: u16, ms: u32) -> Result<String, String> {
        use gilrs::ff::{BaseEffect, BaseEffectType, EffectBuilder, Replay, Ticks};
        let Some(gilrs) = &mut self.gilrs else {
            return Err("err_no_gamepad".into());
        };
        let mut ids: Vec<_> = gilrs
            .gamepads()
            .filter(|(_, gp)| gp.is_connected() && gp.is_ff_supported())
            .map(|(id, _)| id)
            .collect();
        if let Some(active) = self.last_active {
            if ids.contains(&active) {
                ids = vec![active];
            }
        }
        if ids.is_empty() {
            return Err(
                "Этот геймпад не поддерживает вибрацию через gilrs (или не подключён)".into(),
            );
        }
        let effect = EffectBuilder::new()
            .add_effect(BaseEffect {
                kind: BaseEffectType::Strong { magnitude },
                scheduling: Replay {
                    play_for: Ticks::from_ms(ms),
                    ..Default::default()
                },
                envelope: Default::default(),
            })
            .add_effect(BaseEffect {
                kind: BaseEffectType::Weak {
                    magnitude: magnitude.saturating_mul(3) / 4,
                },
                scheduling: Replay {
                    play_for: Ticks::from_ms(ms),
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

    /// Проверка вибрации: короткий сильный импульс.
    pub fn vibrate(&mut self) -> Result<String, String> {
        self.vibrate_magnitude(60_000, 450)
    }

    /// Лёгкий импульс при смене фокуса.
    pub fn vibrate_light(&mut self) {
        self.vibrate_step(11_000, 40);
    }

    /// Один шаг паттерна вибрации (сила, длительность мс).
    /// Ошибка (нет устройства/ff) не глотается молча, но и не
    /// спамит лог на каждый тик фокуса: пишем один раз до
    /// следующего успешного импульса.
    pub fn vibrate_step(&mut self, magnitude: u16, ms: u32) {
        match self.vibrate_magnitude(magnitude, ms) {
            Ok(_) => self.ff_error_logged = false,
            Err(e) => {
                if !self.ff_error_logged {
                    self.ff_error_logged = true;
                    crate::log::warn(format!("вибрация недоступна: {e}"));
                }
            }
        }
    }
}

/// Паттерны вибрации по событиям: подтверждение, ошибка, граница
/// ряда и запуск игры различаются на ощупь, а не одним импульсом.
/// Шаг: (сила 0..=65535, длительность мс, задержка перед шагом мс).
/// Последовательность отыгрывает приложение (очередь в update),
/// потому что gilrs-эффект — один импульс за раз.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VibratePattern {
    /// Смена фокуса: едва заметный тик.
    Focus,
    /// Подтверждение: короткий уверенный импульс.
    Confirm,
    /// Ошибка/недоступно: два низких толчка.
    Error,
    /// Граница ряда/списка: глухой упор.
    RowEdge,
    /// Запуск игры: нарастающая пара импульсов.
    Launch,
}

pub fn pattern_steps(pattern: VibratePattern) -> &'static [(u16, u32, u32)] {
    match pattern {
        VibratePattern::Focus => &[(11_000, 40, 0)],
        VibratePattern::Confirm => &[(26_000, 90, 0)],
        VibratePattern::Error => &[(34_000, 110, 0), (34_000, 140, 170)],
        VibratePattern::RowEdge => &[(20_000, 130, 0)],
        VibratePattern::Launch => &[(22_000, 90, 0), (44_000, 220, 140)],
    }
}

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
