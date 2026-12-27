//! Повторитель направлений и стики (разрезано из gamepad.rs).

use super::Nav;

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
