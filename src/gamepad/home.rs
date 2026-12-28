//! «Кнопка PS»: удержание Guide (или Select+Start) во время игры
//! возвращает в PlayDeck и закрывает игру. Чистая логика комбинации
//! и удержания — без gilrs, покрыта тестами; опрос кнопок делает
//! pads.rs, закрытие игры — game_close.rs.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Сколько держать комбинацию, чтобы она сработала. Одиночное
/// нажатие Guide открывает Game Bar/Steam — случайное срабатывание
/// исключено удержанием.
pub const HOME_HOLD: Duration = Duration::from_millis(800);

/// Какая комбинация возвращает в PlayDeck.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeCombo {
    /// Только удержание Guide/Mode.
    Guide,
    /// Только Select+Start (View+Menu / Create+Options).
    SelectStart,
    /// Guide, а если её перехватывает Windows/Steam — Select+Start.
    GuideOrSelectStart,
}

impl HomeCombo {
    pub fn from_settings(code: &str) -> Self {
        match code {
            "guide" => HomeCombo::Guide,
            "select_start" => HomeCombo::SelectStart,
            _ => HomeCombo::GuideOrSelectStart,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            HomeCombo::Guide => "guide",
            HomeCombo::SelectStart => "select_start",
            HomeCombo::GuideOrSelectStart => "guide_or_select_start",
        }
    }

    pub const ALL: [HomeCombo; 3] = [
        HomeCombo::GuideOrSelectStart,
        HomeCombo::Guide,
        HomeCombo::SelectStart,
    ];

    /// Удерживается ли комбинация при данном наборе нажатых кнопок
    /// одного геймпада. Guide — gilrs Button::Mode, Select+Start —
    /// обе кнопки одновременно (порядок нажатия не важен).
    pub fn held(self, pressed: &HashSet<gilrs::Button>) -> bool {
        let guide = pressed.contains(&gilrs::Button::Mode);
        let select_start =
            pressed.contains(&gilrs::Button::Select) && pressed.contains(&gilrs::Button::Start);
        match self {
            HomeCombo::Guide => guide,
            HomeCombo::SelectStart => select_start,
            HomeCombo::GuideOrSelectStart => guide || select_start,
        }
    }
}

/// Детектор удержания: срабатывает один раз, когда комбинация
/// непрерывно удерживается HOME_HOLD, и не срабатывает повторно,
/// пока комбинацию не отпустят. Если комбинация уже была нажата
/// в момент первого опроса (игра только запустилась, кнопку ещё
/// держат от запуска), сначала требуется отпускание — иначе
/// возврат срабатывал бы сам через 0.8 с после старта игры.
#[derive(Debug, Default)]
pub struct HomeHoldDetector {
    /// Комбинацию видели отпущенной — можно засекать удержание.
    armed: bool,
    since: Option<Instant>,
    fired: bool,
}

impl HomeHoldDetector {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Один опрос. `held` — комбинация нажата сейчас.
    /// Возвращает true ровно в кадре срабатывания.
    pub fn update(&mut self, held: bool, now: Instant) -> bool {
        if !held {
            self.armed = true;
            self.since = None;
            self.fired = false;
            return false;
        }
        if !self.armed || self.fired {
            return false;
        }
        let since = *self.since.get_or_insert(now);
        if now.duration_since(since) >= HOME_HOLD {
            self.fired = true;
            self.since = None;
            return true;
        }
        false
    }
}

/// Снимок состояния фонового наблюдателя для диагностики:
/// вооружён ли возврат, сколько геймпадов видит поток, когда
/// комбинацию последний раз держали и когда она сработала.
#[derive(Clone, Copy, Debug, Default)]
pub struct HomeWatchStatus {
    pub armed: bool,
    pub combo: Option<HomeCombo>,
    pub pads: usize,
    pub gilrs_ok: bool,
    pub last_hold: Option<Instant>,
    pub last_fired: Option<Instant>,
}

enum WatchCmd {
    Arm {
        combo: HomeCombo,
        wake: Arc<dyn Fn() + Send + Sync>,
    },
    Disarm,
}

/// Фоновый наблюдатель «кнопки PS» (v0.6.6).
///
/// Почему отдельный поток со своим gilrs: раньше комбинацию
/// опрашивал UI-поток в `update()` по repaint-таймеру 50 мс.
/// На Windows полноэкранная игра перекрывает/минимизирует окно
/// PlayDeck, winit перестаёт доставлять кадры — и опрос умирал
/// ровно тогда, когда он нужен. Поток не зависит от фокуса,
/// repaint и видимости окна: пока возврат вооружён, он читает
/// геймпад каждые 20 мс и будит UI только при срабатывании.
///
/// Guide на Windows через gilrs не приходит вообще: ни WGI
/// (GamepadButtons без Guide), ни XInput кнопку Guide не
/// отдают, в таблице маппинга gilrs-core BTN_MODE для Windows
/// нет. Рабочая комбинация на Windows — Select+Start
/// (View+Menu / Create+Options); Guide сработает там, где её
/// отдаёт драйвер (Linux, часть DualSense-подключений).
pub struct HomeWatcher {
    cmd_tx: Option<Sender<WatchCmd>>,
    event_rx: Option<Receiver<()>>,
    status: Arc<Mutex<HomeWatchStatus>>,
    /// Последняя отправленная команда: UI синхронизирует
    /// состояние каждый кадр, в поток шлём только изменения.
    sent: Option<Option<HomeCombo>>,
}

impl Default for HomeWatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl HomeWatcher {
    pub fn new() -> Self {
        Self {
            cmd_tx: None,
            event_rx: None,
            status: Arc::new(Mutex::new(HomeWatchStatus::default())),
            sent: None,
        }
    }

    fn ensure_thread(&mut self) {
        if self.cmd_tx.is_some() {
            return;
        }
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<WatchCmd>();
        let (event_tx, event_rx) = std::sync::mpsc::channel::<()>();
        let status = Arc::clone(&self.status);
        let spawned = std::thread::Builder::new()
            .name("playdeck-home-button".into())
            .spawn(move || watch_loop(cmd_rx, event_tx, status));
        match spawned {
            Ok(_) => {
                self.cmd_tx = Some(cmd_tx);
                self.event_rx = Some(event_rx);
            }
            Err(e) => {
                crate::log::error(format!(
                    "кнопка PS: не удалось запустить фоновый поток опроса геймпада: {e}"
                ));
            }
        }
    }

    /// Синхронизировать вооружение с UI-состоянием. `combo` —
    /// `None` означает «не вооружён» (нет игры или функция
    /// выключена). `wake` будит UI при срабатывании
    /// (egui::Context::request_repaint).
    pub fn sync(&mut self, combo: Option<HomeCombo>, wake: Arc<dyn Fn() + Send + Sync>) {
        if self.sent == Some(combo) {
            return;
        }
        self.sent = Some(combo);
        match combo {
            Some(combo) => {
                self.ensure_thread();
                if let Some(tx) = &self.cmd_tx {
                    let _ = tx.send(WatchCmd::Arm { combo, wake });
                }
            }
            None => {
                if let Some(tx) = &self.cmd_tx {
                    let _ = tx.send(WatchCmd::Disarm);
                }
            }
        }
    }

    /// Сработала ли комбинация с прошлого опроса UI.
    pub fn take_fired(&mut self) -> bool {
        let Some(rx) = &self.event_rx else {
            return false;
        };
        let mut fired = false;
        while rx.try_recv().is_ok() {
            fired = true;
        }
        fired
    }

    pub fn status(&self) -> HomeWatchStatus {
        self.status.lock().map(|status| *status).unwrap_or_default()
    }
}

fn watch_loop(
    cmd_rx: Receiver<WatchCmd>,
    event_tx: Sender<()>,
    status: Arc<Mutex<HomeWatchStatus>>,
) {
    let mut armed: Option<(HomeCombo, Arc<dyn Fn() + Send + Sync>)> = None;
    let mut gilrs: Option<gilrs::Gilrs> = None;
    let mut gilrs_retry_at = Instant::now();
    let mut pressed: HashMap<gilrs::GamepadId, HashSet<gilrs::Button>> = HashMap::new();
    // DualSense по Bluetooth gilrs/WGI не видит: тот же HID-
    // бэкенд, что и у UI (один читающий поток на приложение).
    let hid_rx = super::dualsense::subscribe();
    let mut hid_pressed: HashSet<gilrs::Button> = HashSet::new();
    let mut detector = HomeHoldDetector::new();
    let mut prev_held = false;
    let mut hold_started: Option<Instant> = None;

    loop {
        // Команды: без вооружения блокируемся, с вооружением —
        // опрос геймпада каждые 20 мс между командами.
        let cmd = if armed.is_some() {
            match cmd_rx.recv_timeout(Duration::from_millis(20)) {
                Ok(cmd) => Some(cmd),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match cmd_rx.recv() {
                Ok(cmd) => Some(cmd),
                Err(_) => return,
            }
        };
        if let Some(cmd) = cmd {
            match cmd {
                WatchCmd::Arm { combo, wake } => {
                    let changed = armed.as_ref().map(|(c, _)| *c) != Some(combo);
                    armed = Some((combo, wake));
                    if changed {
                        detector.reset();
                        prev_held = false;
                        hold_started = None;
                        crate::log::info(format!(
                            "кнопка PS: возврат вооружён, комбинация {} \
                             (удержание {} мс, опрос в фоновом потоке)",
                            combo.code(),
                            HOME_HOLD.as_millis()
                        ));
                    }
                    if let Ok(mut s) = status.lock() {
                        s.armed = true;
                        s.combo = Some(combo);
                    }
                }
                WatchCmd::Disarm => {
                    if armed.take().is_some() {
                        crate::log::info("кнопка PS: возврат снят с вооружения");
                    }
                    detector.reset();
                    prev_held = false;
                    hold_started = None;
                    if let Ok(mut s) = status.lock() {
                        s.armed = false;
                        s.combo = None;
                    }
                }
            }
        }
        let Some((combo, wake)) = &armed else {
            continue;
        };
        let combo = *combo;
        let wake = Arc::clone(wake);

        // Свой gilrs: UI-экземпляр в другом потоке и может не
        // опрашиваться, пока окно перекрыто игрой.
        if gilrs.is_none() && Instant::now() >= gilrs_retry_at {
            match gilrs::Gilrs::new() {
                Ok(instance) => {
                    crate::log::info("кнопка PS: фоновый gilrs инициализирован");
                    gilrs = Some(instance);
                }
                Err(e) => {
                    crate::log::warn(format!(
                        "кнопка PS: фоновый gilrs не инициализировался ({e}), \
                         повтор через 5 с"
                    ));
                    gilrs_retry_at = Instant::now() + Duration::from_secs(5);
                }
            }
        }
        let Some(gilrs) = &mut gilrs else {
            if let Ok(mut s) = status.lock() {
                s.gilrs_ok = false;
                s.pads = 0;
            }
            continue;
        };
        while let Some(event) = gilrs.next_event() {
            match event.event {
                gilrs::EventType::Connected => {
                    pressed.entry(event.id).or_default();
                }
                gilrs::EventType::Disconnected => {
                    pressed.remove(&event.id);
                }
                gilrs::EventType::ButtonPressed(button, _) => {
                    pressed.entry(event.id).or_default().insert(button);
                }
                gilrs::EventType::ButtonReleased(button, _) => {
                    if let Some(set) = pressed.get_mut(&event.id) {
                        set.remove(&button);
                    }
                }
                _ => {}
            }
        }
        // Состояние кнопок комбинации сверяем с gilrs напрямую,
        // а не только по событиям: пропущенное событие нажатия
        // (подключение на ходу, переполнение очереди) не должно
        // делать комбинацию невидимой.
        let mut pads = 0usize;
        for (id, pad) in gilrs.gamepads() {
            if !pad.is_connected() {
                continue;
            }
            pads += 1;
            let set = pressed.entry(id).or_default();
            for button in [
                gilrs::Button::Mode,
                gilrs::Button::Select,
                gilrs::Button::Start,
            ] {
                if pad.is_pressed(button) {
                    set.insert(button);
                } else {
                    set.remove(&button);
                }
            }
        }
        while let Ok(snapshot) = hid_rx.try_recv() {
            hid_pressed = snapshot.map(|state| state.pressed).unwrap_or_default();
        }
        let held = pressed.values().any(|set| combo.held(set)) || combo.held(&hid_pressed);
        let now = Instant::now();
        if held && !prev_held {
            hold_started = Some(now);
            crate::log::info(format!(
                "кнопка PS: комбинация {} нажата, ждём удержание {} мс",
                combo.code(),
                HOME_HOLD.as_millis()
            ));
            if let Ok(mut s) = status.lock() {
                s.last_hold = Some(now);
            }
        } else if !held && prev_held {
            if let Some(started) = hold_started.take() {
                let held_ms = now.duration_since(started).as_millis();
                if held_ms < HOME_HOLD.as_millis() {
                    crate::log::info(format!(
                        "кнопка PS: комбинация отпущена через {held_ms} мс, \
                         нужно удержание {} мс",
                        HOME_HOLD.as_millis()
                    ));
                }
            }
        }
        prev_held = held;
        if let Ok(mut s) = status.lock() {
            s.gilrs_ok = true;
            s.pads = pads + usize::from(!hid_pressed.is_empty());
        }
        if detector.update(held, now) {
            crate::log::info("кнопка PS: удержание детектировано, возвращаем PlayDeck");
            if let Ok(mut s) = status.lock() {
                s.last_fired = Some(now);
            }
            let _ = event_tx.send(());
            wake();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gilrs::Button;

    fn pressed(buttons: &[Button]) -> HashSet<Button> {
        buttons.iter().copied().collect()
    }

    #[test]
    fn combo_variants() {
        let guide = pressed(&[Button::Mode]);
        let both = pressed(&[Button::Select, Button::Start]);
        let only_select = pressed(&[Button::Select]);
        let only_start = pressed(&[Button::Start]);
        assert!(HomeCombo::Guide.held(&guide));
        assert!(!HomeCombo::Guide.held(&both));
        assert!(HomeCombo::SelectStart.held(&both));
        assert!(!HomeCombo::SelectStart.held(&only_select));
        assert!(!HomeCombo::SelectStart.held(&only_start));
        assert!(HomeCombo::GuideOrSelectStart.held(&guide));
        assert!(HomeCombo::GuideOrSelectStart.held(&both));
        assert!(!HomeCombo::GuideOrSelectStart.held(&pressed(&[])));
        // Коды настроек туда-обратно, мусор — дефолт «Guide или Select+Start».
        for combo in HomeCombo::ALL {
            assert_eq!(HomeCombo::from_settings(combo.code()), combo);
        }
        assert_eq!(
            HomeCombo::from_settings("мусор"),
            HomeCombo::GuideOrSelectStart
        );
    }

    #[test]
    fn hold_fires_once_after_800ms() {
        let t0 = Instant::now();
        let mut d = HomeHoldDetector::new();
        // Отпущена — детектор вооружён.
        assert!(!d.update(false, t0));
        // Короткое нажатие не срабатывает.
        assert!(!d.update(true, t0));
        assert!(!d.update(true, t0 + Duration::from_millis(799)));
        assert!(!d.update(false, t0 + Duration::from_millis(799)));
        // Полное удержание — срабатывание ровно на 800 мс, один раз.
        let t1 = t0 + Duration::from_secs(2);
        assert!(!d.update(true, t1));
        assert!(!d.update(true, t1 + Duration::from_millis(400)));
        assert!(d.update(true, t1 + HOME_HOLD));
        assert!(!d.update(true, t1 + Duration::from_secs(3)));
        // После отпускания можно снова.
        assert!(!d.update(false, t1 + Duration::from_secs(3)));
        assert!(!d.update(true, t1 + Duration::from_secs(4)));
        assert!(d.update(true, t1 + Duration::from_secs(4) + HOME_HOLD));
    }

    #[test]
    fn held_at_first_poll_needs_release_first() {
        // Кнопку держат с момента запуска игры: без отпускания
        // срабатывания нет, сколько ни держи.
        let t0 = Instant::now();
        let mut d = HomeHoldDetector::new();
        assert!(!d.update(true, t0));
        assert!(!d.update(true, t0 + Duration::from_secs(5)));
        assert!(!d.update(false, t0 + Duration::from_secs(5)));
        assert!(!d.update(true, t0 + Duration::from_secs(6)));
        assert!(d.update(true, t0 + Duration::from_secs(6) + HOME_HOLD));
    }

    #[test]
    fn select_start_tolerates_extra_buttons_and_order() {
        // Back+Start на Manba One и подобных: порядок нажатия и
        // лишние кнопки (стик-клик, плечи) детект не ломают.
        let both = pressed(&[Button::Start, Button::Select, Button::LeftThumb]);
        assert!(HomeCombo::SelectStart.held(&both));
        assert!(HomeCombo::GuideOrSelectStart.held(&both));
    }

    #[test]
    fn watcher_arms_and_disarms_in_background_thread() {
        // Поток независим от UI: вооружение видно в статусе без
        // единого кадра интерфейса. Геймпада в CI может не быть —
        // статус всё равно armed, gilrs честно может быть не ок.
        let mut watcher = HomeWatcher::new();
        assert!(!watcher.status().armed);
        watcher.sync(Some(HomeCombo::SelectStart), Arc::new(|| {}));
        let deadline = Instant::now() + Duration::from_secs(5);
        while !watcher.status().armed && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let status = watcher.status();
        assert!(status.armed, "фоновый поток не вооружился: {status:?}");
        assert_eq!(status.combo, Some(HomeCombo::SelectStart));
        assert!(!watcher.take_fired());
        watcher.sync(None, Arc::new(|| {}));
        let deadline = Instant::now() + Duration::from_secs(5);
        while watcher.status().armed && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!watcher.status().armed);
    }

    #[test]
    fn interrupted_hold_restarts_timing() {
        let t0 = Instant::now();
        let mut d = HomeHoldDetector::new();
        assert!(!d.update(false, t0));
        assert!(!d.update(true, t0));
        assert!(!d.update(true, t0 + Duration::from_millis(700)));
        // Отпустил на кадр — отсчёт сначала.
        assert!(!d.update(false, t0 + Duration::from_millis(750)));
        assert!(!d.update(true, t0 + Duration::from_millis(800)));
        assert!(!d.update(true, t0 + Duration::from_millis(1500)));
        assert!(d.update(true, t0 + Duration::from_millis(1600)));
    }
}
