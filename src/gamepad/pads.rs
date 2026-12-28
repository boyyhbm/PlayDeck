//! Опрос геймпадов и вибрация (разрезано из gamepad.rs).

use super::bindings::{button_name, default_binding, ACTIONS};
use super::calibration::PadCalibration;
use super::dualsense::{self, DualSenseState};
use super::repeater::{stick_direction, DirectionRepeater};
use super::{Capture, Nav, PadEvent, PadKind, PadPower};
use crate::model::Settings;
use gilrs::{Axis, Button, EventType, GamepadId, Gilrs};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

/// Состояние одного физического геймпада. Xbox и DualSense могут
/// быть подключены одновременно: события каждого обрабатываются,
/// подсказки и тестер показывают последний активный.
#[derive(Default)]
struct PadState {
    kind: PadKind,
    name: String,
    pressed: HashSet<Button>,
    /// Сырые значения осей как отдаёт gilrs. Навигация и тестер
    /// смотрят не сюда, а в откалиброванные (см. calibration.rs):
    /// при горячем подключении сырое значение может быть
    /// устаревшим смещением, а не удержанием стика.
    left_stick: (f32, f32),
    right_stick: (f32, f32),
    triggers: (f32, f32),
    calibration: PadCalibration,
    ff_supported: bool,
    power: Option<PadPower>,
    /// Когда нажата кнопка Confirm (для удержания = меню игры).
    confirm_since: Option<Instant>,
    confirm_fired_context: bool,
}

impl PadState {
    fn calibrated_left(&self) -> (f32, f32) {
        self.calibration.left_stick(self.left_stick)
    }

    fn calibrated_right(&self) -> (f32, f32) {
        self.calibration.right_stick(self.right_stick)
    }

    fn calibrated_triggers(&self) -> (f32, f32) {
        self.calibration.triggers(self.triggers)
    }
}

/// Ключ физического геймпада: gilrs или HID-бэкенд DualSense
/// (WGI по Bluetooth его часто не видит, dualsense.rs).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum PadKey {
    Gilrs(GamepadId),
    HidDualSense,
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
    /// Объединение нажатых кнопок ВСЕХ геймпадов: edge-детект
    /// Confirm/Context в app. `pressed` только последнего
    /// активного мерцал при двух подключённых геймпадах
    /// (Manba + DualSense): last_active переключался, множество
    /// «отпускало» и снова «нажимало» удерживаемую кнопку, и
    /// Confirm срабатывал повторно без отпускания.
    pub pressed_any: HashSet<Button>,
    /// Откалиброванные значения осей последнего активного —
    /// те же, что видит навигация (тестер показывает их честно).
    pub left_stick: (f32, f32),
    pub right_stick: (f32, f32),
    pub triggers: (f32, f32),
    /// Сырые значения стиков последнего активного: тестер рисует
    /// их бледной точкой, чтобы калибровка центра не прятала
    /// реальный дрейф или устаревшее значение при подключении.
    pub raw_left_stick: (f32, f32),
    pub raw_right_stick: (f32, f32),
    /// Откалиброваны ли стики последнего активного. Пока нет,
    /// стики навигацию не двигают (ждём возврата в центр).
    pub sticks_calibrated: bool,
    /// Последняя нажатая кнопка — для переназначения.
    pub last_pressed: Option<Button>,
    pub ff_supported: bool,
    pads: HashMap<PadKey, PadState>,
    last_active: Option<PadKey>,
    /// Сколько геймпадов подключено сейчас.
    pub connected_count: usize,
    /// Заряд/подключение последнего активного (`None` — gilrs не знает).
    pub power: Option<PadPower>,
    /// События подключения/отключения с прошлого опроса.
    events: Vec<PadEvent>,
    /// Известные геймпады прошлого опроса: id -> (имя, вид).
    known: HashMap<PadKey, (String, PadKind)>,
    /// Первый опрос задаёт базовый набор без тостов: геймпад,
    /// подключённый до запуска, виден в статус-баре, а не тостом.
    baseline_done: bool,
    last_power_poll: Option<Instant>,
    /// Последняя синхронизация списка подключённых (не каждый кадр).
    last_sync: Option<Instant>,
    /// Ошибка вибрации уже записана в лог (не спамить каждый тик).
    ff_error_logged: bool,
    /// Живые эффекты вибрации с дедлайнами (B9): gilrs Effect
    /// должен жить до конца паттерна, иначе драйвер может оборвать
    /// импульс при Drop. Чистятся по дедлайну в poll/vibrate.
    active_effects: Vec<(gilrs::ff::Effect, Instant)>,
    /// Снимки DualSense из HID-бэкенда (Windows; на других
    /// платформах канал молчит, gilrs видит DualSense сам).
    hid_rx: std::sync::mpsc::Receiver<Option<DualSenseState>>,
    /// HID-DualSense сейчас присутствует (для дедупа с gilrs).
    hid_present: bool,
    /// Дедуп уже залогирован (не спамить каждую синхронизацию).
    hid_dedup_logged: bool,
    /// Повторные попытки инициализации gilrs, если первая упала
    /// (драйвер/служба могли стартовать позже приложения).
    next_init_retry: Option<Instant>,
    init_attempts: u32,
}

impl Gamepads {
    pub fn new() -> Self {
        let (gilrs, next_init_retry) = match Gilrs::new() {
            Ok(gilrs) => (Some(gilrs), None),
            Err(e) => {
                crate::log::warn(format!(
                    "геймпады: инициализация gilrs не удалась ({e}),                      будем повторять попытки в фоне"
                ));
                (
                    None,
                    Some(Instant::now() + std::time::Duration::from_secs(5)),
                )
            }
        };
        Self {
            gilrs,
            kind: PadKind::None,
            name: None,
            repeater: DirectionRepeater::new(),
            page_repeater: DirectionRepeater::new(),
            pressed: HashSet::new(),
            pressed_any: HashSet::new(),
            left_stick: (0.0, 0.0),
            right_stick: (0.0, 0.0),
            triggers: (0.0, 0.0),
            raw_left_stick: (0.0, 0.0),
            raw_right_stick: (0.0, 0.0),
            sticks_calibrated: false,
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
            last_sync: None,
            ff_error_logged: false,
            active_effects: Vec::new(),
            hid_rx: dualsense::subscribe(),
            hid_present: false,
            hid_dedup_logged: false,
            next_init_retry,
            init_attempts: 0,
        }
    }

    /// Сбросить накопленную очередь событий геймпада без
    /// обработки: при запуске игры остаточные нажатия не должны
    /// доиграть после анимации запуска и открыть вторую игру.
    /// Состояние кнопок при этом честно обновляется по событиям
    /// нажатия/отпускания, чтобы edge-детект не выдумал нажатие.
    pub fn drain_events(&mut self) {
        if let Some(gilrs) = &mut self.gilrs {
            while let Some(event) = gilrs.next_event() {
                let id = PadKey::Gilrs(event.id);
                match event.event {
                    EventType::ButtonPressed(button, _) => {
                        if let Some(state) = self.pads.get_mut(&id) {
                            state.pressed.insert(button);
                        }
                    }
                    EventType::ButtonReleased(button, _) => {
                        if let Some(state) = self.pads.get_mut(&id) {
                            state.pressed.remove(&button);
                            state.confirm_since = None;
                            state.confirm_fired_context = false;
                        }
                    }
                    EventType::Disconnected => {
                        self.pads.remove(&id);
                    }
                    _ => {}
                }
            }
        }
        // Снимки DualSense-HID тоже не копим.
        while self.hid_rx.try_recv().is_ok() {}
        self.repeater.reset();
        self.page_repeater.reset();
        self.last_pressed = None;
    }

    /// Повторная инициализация gilrs после неудачного старта:
    /// попытки с растущей паузой (5с, 10с, ... до 30с), ошибка
    /// логируется, успех — тоже. Вызывается из poll.
    fn retry_init_if_due(&mut self) {
        if self.gilrs.is_some() {
            return;
        }
        let Some(due) = self.next_init_retry else {
            return;
        };
        if Instant::now() < due {
            return;
        }
        self.init_attempts += 1;
        match Gilrs::new() {
            Ok(gilrs) => {
                crate::log::info(format!(
                    "геймпады: gilrs инициализирован с попытки {}",
                    self.init_attempts + 1
                ));
                self.gilrs = Some(gilrs);
                self.next_init_retry = None;
            }
            Err(e) => {
                let backoff = (5u64 << self.init_attempts.min(3)).min(30);
                crate::log::warn(format!(
                    "геймпады: повторная инициализация gilrs не удалась ({e}),                      следующая попытка через {backoff} с"
                ));
                self.next_init_retry =
                    Some(Instant::now() + std::time::Duration::from_secs(backoff));
            }
        }
    }

    fn prune_effects(&mut self) {
        let now = Instant::now();
        self.active_effects.retain(|(_, deadline)| *deadline > now);
    }

    pub(super) fn action_for(button: Button, settings: &Settings) -> Option<Nav> {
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
        if let Some(id) = &self.last_active {
            if let Some(state) = self.pads.get(id) {
                states.push(state);
            }
        }
        for (id, state) in &self.pads {
            if Some(id) != self.last_active.as_ref() {
                states.push(state);
            }
        }
        for state in &states {
            for button in [
                Button::DPadLeft,
                Button::DPadRight,
                Button::DPadUp,
                Button::DPadDown,
            ] {
                if state.pressed.contains(&button) {
                    return dpad_direction(button, settings.swap_pad_axes);
                }
            }
        }
        // Инверсия стиков из настроек доступности применяется к
        // обоим стикам; крестовина не инвертируется (она дискретная).
        let inv = |stick: (f32, f32)| {
            // Обмен осей применяется до инверсий: драйвер отдал
            // (y, x) вместо (x, y), возвращаем исходный порядок.
            let stick = if settings.swap_pad_axes {
                (stick.1, stick.0)
            } else {
                stick
            };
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
            // Только откалиброванные значения: некалиброванная
            // ось (горячее подключение, стик ещё не побывал в
            // центре) направления не даёт и не автоповторяет.
            let left = inv(state.calibrated_left());
            let right = inv(state.calibrated_right());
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
            if let Some(dir) = page_direction(state.calibrated_triggers()) {
                return Some(dir);
            }
        }
        None
    }

    /// Опрос событий каждый кадр. dt — секунды с прошлого кадра.
    pub fn poll(&mut self, dt: f32, settings: &Settings, capture: Capture) -> Vec<Nav> {
        self.prune_effects();
        self.retry_init_if_due();
        if self.gilrs.is_none() {
            // gilrs не поднялся, но HID-DualSense может работать.
            return self.poll_events(dt, settings, capture);
        }
        let gilrs = self.gilrs.as_mut().expect("gilrs проверен выше");
        // Синхронизация списка подключённых — раз в 500 мс, а не
        // каждый кадр: gilrs.gamepads() + клоны имён + HashMap на
        // кадр были чистой аллокационной работой. События кнопок
        // и осей ниже опрашиваются каждый кадр как раньше.
        let sync_due = self
            .last_sync
            .map(|at| at.elapsed() > std::time::Duration::from_millis(500))
            .unwrap_or(true);
        if !sync_due {
            return self.poll_events(dt, settings, capture);
        }
        self.last_sync = Some(Instant::now());
        // Сырые оси нужны при создании состояния: начальное
        // значение gilrs может не прийти событием, а калибровка
        // должна видеть реальный покой/смещение с первого кадра.
        type RawAxes = ((f32, f32), (f32, f32), (f32, f32));
        let mut connected: HashMap<PadKey, (String, bool, RawAxes)> = HashMap::new();
        for (id, pad) in gilrs.gamepads() {
            if pad.is_connected() {
                let axes = (
                    (pad.value(Axis::LeftStickX), pad.value(Axis::LeftStickY)),
                    (pad.value(Axis::RightStickX), pad.value(Axis::RightStickY)),
                    (pad.value(Axis::LeftZ), pad.value(Axis::RightZ)),
                );
                connected.insert(
                    PadKey::Gilrs(id),
                    (pad.name().to_string(), pad.is_ff_supported(), axes),
                );
            }
        }
        self.connected_count = connected.len();
        // Подключение/отключение на ходу: сравниваем с прошлым
        // опросом. Первый опрос — базовый набор без событий.
        let now_known: HashMap<PadKey, (String, PadKind)> = connected
            .iter()
            .map(|(id, (name, _, _))| (id.clone(), (name.clone(), Self::kind_of(name))))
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
        // Отключение выбрасывает состояние целиком вместе с
        // калибровкой: переподключение калибруется заново.
        // Дедуп: если gilrs DualSense видит (USB), HID-копия того
        // же физического геймпада подавляется, иначе каждое
        // нажатие приходило бы дважды.
        let gilrs_has_dualsense = connected
            .values()
            .any(|(name, _, _)| Self::kind_of(name) == PadKind::DualSense);
        if gilrs_has_dualsense && self.pads.contains_key(&PadKey::HidDualSense) {
            self.pads.remove(&PadKey::HidDualSense);
            if !self.hid_dedup_logged {
                self.hid_dedup_logged = true;
                crate::log::info(
                    "DualSense виден через gilrs, HID-бэкенд для него подавлен (дедуп)",
                );
            }
        }
        self.pads.retain(|id, _| match id {
            PadKey::Gilrs(_) => connected.contains_key(id),
            PadKey::HidDualSense => self.hid_present && !gilrs_has_dualsense,
        });
        for (id, (name, ff, axes)) in &connected {
            // Новое состояние или созданное событием Connected до
            // синхронизации (имя ещё пустое): сырые оси нужно
            // посеять из gilrs, событий о начальном значении
            // может не быть.
            let is_new = self
                .pads
                .get(id)
                .map(|state| state.name.is_empty())
                .unwrap_or(true);
            let state = self.pads.entry(id.clone()).or_default();
            state.kind = Self::kind_of(name);
            state.name = name.clone();
            state.ff_supported = *ff;
            if is_new {
                // Новое подключение (или старт с подключённым):
                // сырые оси — как отдаёт gilrs, калибровка с нуля.
                // Устаревшее смещение навигацию не двигает, пока
                // стик не побывает в центре (calibration.rs).
                state.left_stick = axes.0;
                state.right_stick = axes.1;
                state.triggers = axes.2;
            }
        }
        // Заряд опрашиваем не каждый кадр (на Windows это COM-вызов
        // WGI / XInput), а раз в две секунды и при смене активного.
        let power_due = self
            .last_power_poll
            .map(|at| at.elapsed() > std::time::Duration::from_secs(2))
            .unwrap_or(true);
        if power_due {
            self.last_power_poll = Some(Instant::now());
            let powers: Vec<(PadKey, Option<PadPower>)> = gilrs
                .gamepads()
                .filter(|(_, pad)| pad.is_connected())
                .map(|(id, pad)| (PadKey::Gilrs(id), PadPower::from_gilrs(pad.power_info())))
                .collect();
            for (id, power) in powers {
                if let Some(state) = self.pads.get_mut(&id) {
                    state.power = power;
                }
            }
        }
        if self
            .last_active
            .as_ref()
            .map(|id| !self.pads.contains_key(id))
            .unwrap_or(true)
        {
            self.last_active = self.pads.keys().next().cloned();
        }

        self.poll_events(dt, settings, capture)
    }

    /// Нажатие/отпускание кнопки любого бэкенда (gilrs или
    /// HID-DualSense): одна логика навигации, Confirm при
    /// отпускании и предохранителей.
    fn apply_button(
        &mut self,
        key: &PadKey,
        button: Button,
        pressed: bool,
        settings: &Settings,
        capture: Capture,
        actions: &mut Vec<Nav>,
    ) {
        let nav = Self::action_for(button, settings);
        if pressed {
            self.last_active = Some(key.clone());
            self.last_pressed = Some(button);
            if let Some(state) = self.pads.get_mut(key) {
                state.pressed.insert(button);
                if nav == Some(Nav::Confirm) && capture == Capture::Normal {
                    state.confirm_since = Some(Instant::now());
                    state.confirm_fired_context = false;
                }
            }
            if capture == Capture::Normal {
                let is_dpad = matches!(
                    button,
                    Button::DPadLeft | Button::DPadRight | Button::DPadUp | Button::DPadDown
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
        } else {
            let mut fire_confirm = false;
            if let Some(state) = self.pads.get_mut(key) {
                state.pressed.remove(&button);
                if nav == Some(Nav::Confirm) {
                    fire_confirm = state.confirm_since.is_some() && !state.confirm_fired_context;
                    state.confirm_since = None;
                    state.confirm_fired_context = false;
                }
            }
            if fire_confirm && capture == Capture::Normal {
                self.last_active = Some(key.clone());
                actions.push(Nav::Confirm);
            }
        }
    }

    /// Снимки DualSense-HID: дифф кнопок в ту же логику, оси —
    /// в состояние геймпада (калибровка общая). Дедуп с gilrs
    /// делается в синхронизации списка: если gilrs DualSense
    /// видит, HID-состояние не создаётся.
    fn poll_hid(&mut self, settings: &Settings, capture: Capture, actions: &mut Vec<Nav>) {
        let mut latest: Option<Option<DualSenseState>> = None;
        while let Ok(snapshot) = self.hid_rx.try_recv() {
            latest = Some(snapshot);
        }
        let Some(snapshot) = latest else {
            return;
        };
        let key = PadKey::HidDualSense;
        match snapshot {
            None => {
                if self.hid_present {
                    self.hid_present = false;
                    self.pads.remove(&key);
                    if self.last_active.as_ref() == Some(&key) {
                        self.last_active = self.pads.keys().next().cloned();
                    }
                    self.events.push(PadEvent::Disconnected {
                        name: "DualSense".into(),
                        kind: PadKind::DualSense,
                    });
                    crate::log::info("DualSense HID: отключён");
                }
            }
            Some(state) => {
                let gilrs_has_dualsense = self.pads.iter().any(|(id, pad)| {
                    matches!(id, PadKey::Gilrs(_)) && pad.kind == PadKind::DualSense
                });
                if gilrs_has_dualsense {
                    return;
                }
                if !self.hid_present {
                    self.hid_present = true;
                    let entry = self.pads.entry(key.clone()).or_default();
                    entry.kind = PadKind::DualSense;
                    entry.name = "DualSense".into();
                    entry.left_stick = state.left_stick;
                    entry.right_stick = state.right_stick;
                    entry.triggers = state.triggers;
                    self.events.push(PadEvent::Connected {
                        name: "DualSense".into(),
                        kind: PadKind::DualSense,
                    });
                    crate::log::info("DualSense HID: подключён напрямую по HID (WGI его не видит)");
                }
                let prev_pressed = self
                    .pads
                    .get(&key)
                    .map(|pad| pad.pressed.clone())
                    .unwrap_or_default();
                for button in state.pressed.difference(&prev_pressed) {
                    self.apply_button(&key, *button, true, settings, capture, actions);
                }
                for button in prev_pressed.difference(&state.pressed) {
                    self.apply_button(&key, *button, false, settings, capture, actions);
                }
                let stick_active = [state.left_stick, state.right_stick]
                    .iter()
                    .any(|(x, y)| x.abs() > 0.35 || y.abs() > 0.35);
                if stick_active {
                    self.last_active = Some(key.clone());
                }
                if let Some(entry) = self.pads.get_mut(&key) {
                    entry.left_stick = state.left_stick;
                    entry.right_stick = state.right_stick;
                    entry.triggers = state.triggers;
                }
                self.connected_count = self.pads.len();
            }
        }
    }

    /// События кнопок/осей и повторители — каждый кадр, без
    /// синхронизации списка подключённых.
    fn poll_events(&mut self, dt: f32, settings: &Settings, capture: Capture) -> Vec<Nav> {
        let mut actions = Vec::new();
        // События gilrs собираем сначала: borrow gilrs нельзя
        // держать, пока apply_button трогает self.
        let mut gilrs_events = Vec::new();
        if let Some(gilrs) = &mut self.gilrs {
            while let Some(event) = gilrs.next_event() {
                gilrs_events.push(event);
            }
        }
        for event in gilrs_events {
            let id = PadKey::Gilrs(event.id);
            match event.event {
                EventType::Connected => {
                    // Состояние сразу, не дожидаясь синхронизации
                    // списка (до 500 мс): начальные AxisChanged не
                    // теряются, калибровка стартует с подключения.
                    // Имя/вид/сырые оси дозаполнит ближайшая
                    // синхронизация; тост — тоже она (known).
                    self.pads.entry(id.clone()).or_default();
                    continue;
                }
                EventType::Disconnected => {
                    // Сразу выбрасываем состояние с калибровкой и
                    // сбрасываем повторители: «залипшее» направление
                    // отключённого геймпада не листает дальше.
                    self.pads.remove(&id);
                    if self.last_active.as_ref() == Some(&id) {
                        self.last_active = self.pads.keys().next().cloned();
                    }
                    self.repeater.reset();
                    self.page_repeater.reset();
                    continue;
                }
                _ => {}
            }
            if !self.pads.contains_key(&id) {
                continue;
            }
            match event.event {
                EventType::ButtonPressed(button, _) => {
                    self.apply_button(&id, button, true, settings, capture, &mut actions);
                }
                EventType::ButtonReleased(button, _) => {
                    self.apply_button(&id, button, false, settings, capture, &mut actions);
                }
                EventType::AxisChanged(axis, value, _) => {
                    let mut calibrated = 0.0;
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
                        calibrated = match axis {
                            Axis::LeftStickX => state.calibration.left_x.value(value),
                            Axis::LeftStickY => state.calibration.left_y.value(value),
                            Axis::RightStickX => state.calibration.right_x.value(value),
                            Axis::RightStickY => state.calibration.right_y.value(value),
                            Axis::LeftZ => state.calibration.left_trigger.value(value),
                            Axis::RightZ => state.calibration.right_trigger.value(value),
                            _ => 0.0,
                        };
                    }
                    // Значимое движение делает геймпад последним
                    // активным (подсказки переключатся на него).
                    // Считаем по откалиброванному значению:
                    // устаревшее смещение при подключении активный
                    // геймпад не перехватывает.
                    if calibrated.abs() > 0.35 {
                        self.last_active = Some(id.clone());
                    }
                }
                _ => {}
            }
        }

        // DualSense напрямую по HID (Bluetooth на Windows).
        self.poll_hid(settings, capture, &mut actions);

        // Калибровка осей каждый кадр по сырым значениям, в том
        // числе в тестере: покой нужно наблюдать, а устаревшее
        // начальное значение событий не порождает.
        for state in self.pads.values_mut() {
            let (left, right, triggers) = (state.left_stick, state.right_stick, state.triggers);
            state.calibration.tick(left, right, triggers, dt);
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

        // Объединение кнопок всех геймпадов для edge-детекта.
        self.pressed_any = self
            .pads
            .values()
            .flat_map(|state| state.pressed.iter().copied())
            .collect();
        // Публичное состояние — последнего активного геймпада.
        match self.last_active.as_ref().and_then(|id| self.pads.get(id)) {
            Some(state) => {
                self.kind = state.kind;
                self.name = Some(state.name.clone());
                self.pressed = state.pressed.clone();
                self.left_stick = state.calibrated_left();
                self.right_stick = state.calibrated_right();
                self.triggers = state.calibrated_triggers();
                self.raw_left_stick = state.left_stick;
                self.raw_right_stick = state.right_stick;
                self.sticks_calibrated = state.calibration.sticks_armed();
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
                self.raw_left_stick = (0.0, 0.0);
                self.raw_right_stick = (0.0, 0.0);
                self.sticks_calibrated = false;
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
        if let Some(PadKey::Gilrs(active)) = self.last_active {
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
        // B9: эффект живёт в структуре до конца паттерна (+ запас),
        // а не дропается сразу после play().
        self.prune_effects();
        self.active_effects.push((
            effect,
            Instant::now() + std::time::Duration::from_millis(ms as u64 + 100),
        ));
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

/// Крестовина -> направление навигации. Чистая функция для
/// тестов маппинга: влево — влево, вниз — вниз. `swap_axes` —
/// компенсация драйвера, переставившего оси местами (физическое
/// «вправо» приходит как DPadUp и т.д.).
pub fn dpad_direction(button: Button, swap_axes: bool) -> Option<Nav> {
    Some(match (button, swap_axes) {
        (Button::DPadLeft, false) | (Button::DPadDown, true) => Nav::Left,
        (Button::DPadRight, false) | (Button::DPadUp, true) => Nav::Right,
        (Button::DPadUp, false) | (Button::DPadRight, true) => Nav::Up,
        (Button::DPadDown, false) | (Button::DPadLeft, true) => Nav::Down,
        _ => return None,
    })
}

/// Триггеры быстрой прокрутки: LT — прыжок влево, RT — вправо.
pub fn page_direction(triggers: (f32, f32)) -> Option<Nav> {
    if triggers.1 > TRIGGER_THRESHOLD {
        Some(Nav::PageRight)
    } else if triggers.0 > TRIGGER_THRESHOLD {
        Some(Nav::PageLeft)
    } else {
        None
    }
}

#[cfg(test)]
mod mapping_tests {
    use super::*;

    #[test]
    fn dpad_maps_to_same_direction_by_default() {
        assert_eq!(dpad_direction(Button::DPadLeft, false), Some(Nav::Left));
        assert_eq!(dpad_direction(Button::DPadRight, false), Some(Nav::Right));
        assert_eq!(dpad_direction(Button::DPadUp, false), Some(Nav::Up));
        assert_eq!(dpad_direction(Button::DPadDown, false), Some(Nav::Down));
        assert_eq!(dpad_direction(Button::South, false), None);
    }

    #[test]
    fn dpad_swap_axes_undoes_rotated_driver() {
        // Драйвер переставил оси: физическое вправо приходит
        // как Up, вверх — как Right. Обмен возвращает смысл.
        assert_eq!(dpad_direction(Button::DPadUp, true), Some(Nav::Right));
        assert_eq!(dpad_direction(Button::DPadRight, true), Some(Nav::Up));
        assert_eq!(dpad_direction(Button::DPadDown, true), Some(Nav::Left));
        assert_eq!(dpad_direction(Button::DPadLeft, true), Some(Nav::Down));
    }

    #[test]
    fn triggers_page_left_and_right() {
        assert_eq!(page_direction((0.9, 0.0)), Some(Nav::PageLeft));
        assert_eq!(page_direction((0.0, 0.9)), Some(Nav::PageRight));
        assert_eq!(page_direction((0.0, 0.0)), None);
        assert_eq!(page_direction((0.2, 0.2)), None);
    }
}
