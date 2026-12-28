//! Калибровка центра осей геймпада при подключении.
//!
//! Баг, ради которого это существует: геймпад подключили после
//! запуска PlayDeck, никто его не трогает, а выбор в библиотеке
//! сам листается вправо. При горячем подключении gilrs может
//! отдать начальное/устаревшее значение оси (например 0.5), и
//! пока стик физически не двинут, событий, исправляющих это
//! значение, не приходит: навигация видит «удержание вправо» и
//! автоповтор листает библиотеку. То же возможно при старте с
//! уже подключённым геймпадом и на триггерах (быстрая прокрутка).
//!
//! Лечение классом, на каждую ось каждого геймпада:
//!
//! - ось стартует некалиброванной и отдаёт 0, пока сырое
//!   значение не побывает в зоне покоя у физического центра
//!   несколько кадров подряд — тогда центр фиксируется по
//!   среднему этих значений. Стик, зажатый при подключении,
//!   центром не становится: после отпускания ось просто
//!   откалибруется, а не листает в обратную сторону;
//! - дальше выход — отклонение от откалиброванного центра,
//!   мёртвая зона из настроек применяется уже к нему;
//! - пока ось в покое, центр медленно следует за дрейфом
//!   (износ стика, температура), но в жёстких пределах: увести
//!   центр зажатым стиком нельзя, отслеживание работает только
//!   в узкой полосе вокруг текущего центра;
//! - отключение геймпада выбрасывает состояние целиком
//!   (pads.rs), переподключение калибруется заново.
//!
//! Тестер и экран мёртвой зоны показывают откалиброванные
//! значения (то, что видит навигация), а сырое — бледной
//! точкой рядом, чтобы калибровка не прятала реальный дрейф.

/// Зона покоя у физического центра: сырое значение внутри неё
/// считается «стик отпущен» при первичной калибровке.
pub const REST_ZONE: f32 = 0.20;
/// Сколько секунд подряд ось должна пробыть в зоне покоя,
/// чтобы центр зафиксировался (отсекает пролёт через центр
/// при резком движении стика).
pub const ARM_SECONDS: f32 = 0.08;
/// Предел откалиброванного центра: реальный дрейф покоя больше
/// этого — уже сломанный стик, а не калибровка.
pub const MAX_CENTER: f32 = 0.30;
/// Полоса вокруг центра, внутри которой отслеживается дрейф.
const DRIFT_BAND: f32 = 0.12;
/// Скорость следования центра за дрейфом (доля в секунду,
/// экспоненциальное сглаживание): покой компенсируется за
/// пару секунд, движение стика центр не уводит.
const DRIFT_RATE: f32 = 1.5;

/// Калибровка одной оси (стик X/Y или триггер).
#[derive(Clone, Copy, Debug)]
pub struct AxisCalibration {
    /// Зафиксированный центр покоя; до калибровки не используется.
    center: f32,
    armed: bool,
    /// Накопление зоны покоя до калибровки: время и сумма значений.
    rest_seconds: f32,
    rest_sum: f32,
    rest_samples: u32,
}

impl Default for AxisCalibration {
    fn default() -> Self {
        Self::new()
    }
}

impl AxisCalibration {
    pub fn new() -> Self {
        Self {
            center: 0.0,
            armed: false,
            rest_seconds: 0.0,
            rest_sum: 0.0,
            rest_samples: 0,
        }
    }

    pub fn is_armed(&self) -> bool {
        self.armed
    }

    #[cfg(test)]
    pub fn center(&self) -> f32 {
        self.center
    }

    /// Кадр с текущим сырым значением оси. Вызывать каждый кадр
    /// для каждого подключённого геймпада, а не только по
    /// событиям: устаревшее начальное значение событий не
    /// порождает, а покой для калибровки нужно именно наблюдать.
    pub fn tick(&mut self, raw: f32, dt: f32) {
        let raw = raw.clamp(-1.0, 1.0);
        let dt = dt.clamp(0.0, 0.05);
        if !self.armed {
            if raw.abs() <= REST_ZONE {
                self.rest_seconds += dt;
                self.rest_sum += raw;
                self.rest_samples += 1;
                if self.rest_seconds >= ARM_SECONDS && self.rest_samples > 0 {
                    self.center =
                        (self.rest_sum / self.rest_samples as f32).clamp(-MAX_CENTER, MAX_CENTER);
                    self.armed = true;
                }
            } else {
                // Вне зоны покоя: зажатый при подключении стик или
                // устаревшее значение. Не калибруемся по нему и
                // не листаем — ждём возврата к центру.
                self.rest_seconds = 0.0;
                self.rest_sum = 0.0;
                self.rest_samples = 0;
            }
            return;
        }
        // Дрейф центра: только в узкой полосе покоя вокруг
        // текущего центра. Зажатый стик (даже внутри большой
        // пользовательской мёртвой зоны) центр не уводит.
        let offset = raw - self.center;
        if offset.abs() <= DRIFT_BAND {
            let blend = 1.0 - (-DRIFT_RATE * dt).exp();
            self.center = (self.center + offset * blend).clamp(-MAX_CENTER, MAX_CENTER);
        }
    }

    /// Откалиброванное значение: отклонение от центра.
    /// Некалиброванная ось честно отдаёт 0 — навигация её не видит.
    pub fn value(&self, raw: f32) -> f32 {
        if self.armed {
            (raw - self.center).clamp(-1.0, 1.0)
        } else {
            0.0
        }
    }
}

/// Калибровки всех осей одного геймпада: оба стика и триггеры.
#[derive(Clone, Copy, Debug, Default)]
pub struct PadCalibration {
    pub left_x: AxisCalibration,
    pub left_y: AxisCalibration,
    pub right_x: AxisCalibration,
    pub right_y: AxisCalibration,
    pub left_trigger: AxisCalibration,
    pub right_trigger: AxisCalibration,
}

impl PadCalibration {
    /// Кадр калибровки по сырым значениям состояния геймпада.
    pub fn tick(&mut self, left: (f32, f32), right: (f32, f32), triggers: (f32, f32), dt: f32) {
        self.left_x.tick(left.0, dt);
        self.left_y.tick(left.1, dt);
        self.right_x.tick(right.0, dt);
        self.right_y.tick(right.1, dt);
        self.left_trigger.tick(triggers.0, dt);
        self.right_trigger.tick(triggers.1, dt);
    }

    pub fn left_stick(&self, raw: (f32, f32)) -> (f32, f32) {
        (self.left_x.value(raw.0), self.left_y.value(raw.1))
    }

    pub fn right_stick(&self, raw: (f32, f32)) -> (f32, f32) {
        (self.right_x.value(raw.0), self.right_y.value(raw.1))
    }

    /// Триггеры живут в 0..=1: откалиброванное отклонение ниже
    /// центра не уходит в минус.
    pub fn triggers(&self, raw: (f32, f32)) -> (f32, f32) {
        (
            self.left_trigger.value(raw.0).clamp(0.0, 1.0),
            self.right_trigger.value(raw.1).clamp(0.0, 1.0),
        )
    }

    /// Все ли оси стиков откалиброваны (для честной подписи в
    /// тестере: пока нет — стик ещё не виден навигации).
    pub fn sticks_armed(&self) -> bool {
        self.left_x.is_armed()
            && self.left_y.is_armed()
            && self.right_x.is_armed()
            && self.right_y.is_armed()
    }
}

#[cfg(test)]
mod tests {
    use super::super::repeater::stick_direction;
    use super::super::Nav;
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn run(axis: &mut AxisCalibration, raw: f32, seconds: f32) {
        let frames = (seconds / DT) as usize;
        for _ in 0..frames {
            axis.tick(raw, DT);
        }
    }

    #[test]
    fn stale_offset_at_connect_does_not_scroll() {
        // Баг Bohdan: горячее подключение, ось отдаёт 0.5 и
        // молчит. Навигация не должна видеть направление ни
        // сразу, ни через секунды «удержания».
        let mut x = AxisCalibration::new();
        let mut y = AxisCalibration::new();
        for _ in 0..600 {
            x.tick(0.5, DT);
            y.tick(0.0, DT);
            assert_eq!(
                stick_direction(x.value(0.5), y.value(0.0), 0.18),
                None,
                "некалиброванная ось не листает"
            );
        }
        assert!(!x.is_armed());
        assert!(y.is_armed());
    }

    #[test]
    fn after_return_to_center_deflection_scrolls() {
        let mut x = AxisCalibration::new();
        run(&mut x, 0.5, 1.0); // устаревшее значение при подключении
        assert_eq!(x.value(0.5), 0.0);
        run(&mut x, 0.02, 0.2); // стик побывал в центре
        assert!(x.is_armed());
        assert!((x.center() - 0.02).abs() < 0.01);
        // Покой не листает, реальное отклонение — листает.
        assert_eq!(stick_direction(x.value(0.02), 0.0, 0.18), None);
        x.tick(0.9, DT);
        assert_eq!(stick_direction(x.value(0.9), 0.0, 0.18), Some(Nav::Right));
        x.tick(-0.9, DT);
        assert_eq!(stick_direction(x.value(-0.9), 0.0, 0.18), Some(Nav::Left));
    }

    #[test]
    fn stick_held_at_connect_does_not_become_center() {
        // Стик физически зажат вправо при подключении, потом
        // отпущен: центр — настоящий покой, обратного листания нет.
        let mut x = AxisCalibration::new();
        run(&mut x, 0.95, 2.0);
        assert!(!x.is_armed());
        run(&mut x, 0.0, 0.2);
        assert!(x.is_armed());
        assert!(x.center().abs() < 0.01);
        assert_eq!(stick_direction(x.value(0.0), 0.0, 0.18), None);
    }

    #[test]
    fn brief_pass_through_center_does_not_arm() {
        // Пролёт через центр при резком движении — не покой.
        let mut x = AxisCalibration::new();
        x.tick(0.9, DT);
        x.tick(0.0, DT);
        x.tick(-0.9, DT);
        assert!(!x.is_armed());
        assert_eq!(x.value(-0.9), 0.0);
    }

    #[test]
    fn resting_drift_is_compensated() {
        // Центр покоя уехал на 0.10 (износ стика): калибровка
        // фиксирует его, покой не листает даже при малой
        // мёртвой зоне, отклонение считается от нового центра.
        let mut x = AxisCalibration::new();
        run(&mut x, 0.10, 0.5);
        assert!(x.is_armed());
        assert!((x.center() - 0.10).abs() < 0.01);
        assert_eq!(stick_direction(x.value(0.10), 0.0, 0.05), None);
        assert_eq!(stick_direction(x.value(0.30), 0.0, 0.18), Some(Nav::Right));
        // Дальнейший медленный дрейф покоя отслеживается.
        run(&mut x, 0.16, 3.0);
        assert!((x.center() - 0.16).abs() < 0.02, "центр: {}", x.center());
        assert_eq!(stick_direction(x.value(0.16), 0.0, 0.05), None);
    }

    #[test]
    fn held_stick_does_not_drag_center() {
        // Зажатый стик внутри даже большой мёртвой зоны центр
        // не уводит: после отпускания покой остаётся покоем.
        let mut x = AxisCalibration::new();
        run(&mut x, 0.0, 0.5);
        run(&mut x, 0.5, 5.0);
        assert!(x.center().abs() < 0.01, "центр: {}", x.center());
        assert_eq!(stick_direction(x.value(0.0), 0.0, 0.05), None);
    }

    #[test]
    fn center_is_clamped_to_reasonable_limit() {
        let mut x = AxisCalibration::new();
        run(&mut x, REST_ZONE, 0.5);
        assert!(x.center() <= MAX_CENTER);
        // Дрейф за предел не уводит центр дальше MAX_CENTER.
        run(&mut x, 0.45, 5.0);
        assert!(x.center() <= MAX_CENTER);
    }

    #[test]
    fn reset_on_disconnect_requires_recalibration() {
        let mut pad = PadCalibration::default();
        for _ in 0..60 {
            pad.tick((0.0, 0.0), (0.0, 0.0), (0.0, 0.0), DT);
        }
        assert!(pad.sticks_armed());
        assert_eq!(pad.left_stick((0.9, 0.0)).0, 0.9);
        // Отключение выбрасывает состояние; переподключение с
        // устаревшим 0.5 снова молчит до возврата в центр.
        pad = PadCalibration::default();
        assert!(!pad.sticks_armed());
        for _ in 0..120 {
            pad.tick((0.5, 0.0), (0.0, 0.0), (0.8, 0.0), DT);
        }
        assert_eq!(pad.left_stick((0.5, 0.0)), (0.0, 0.0));
        // Триггер с устаревшим значением быструю прокрутку не жмёт.
        assert_eq!(pad.triggers((0.8, 0.0)), (0.0, 0.0));
    }

    #[test]
    fn trigger_calibrates_and_stays_in_range() {
        let mut pad = PadCalibration::default();
        for _ in 0..60 {
            pad.tick((0.0, 0.0), (0.0, 0.0), (0.03, 0.0), DT);
        }
        let triggers = pad.triggers((0.03, 0.9));
        assert!(triggers.0.abs() < 0.01);
        assert!(triggers.1 > 0.8);
        // Ниже центра триггер в минус не уходит.
        assert_eq!(pad.triggers((0.0, 0.0)).0, 0.0);
    }
}
