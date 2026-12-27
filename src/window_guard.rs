//! Спасение окна после сна/пробуждения/смены монитора.
//!
//! После отключения монитора или пробуждения окно может оказаться
//! на исчезнувшем мониторе (координаты вне всех экранов) —
//! пользователь видит «PlayDeck не открывается», хотя процесс жив.
//! Чистые функции здесь решают, видимо ли окно и куда его вернуть;
//! приложение вызывает их при возврате фокуса, после долгой паузы
//! кадра (сон) и при запросе фокуса от второго запуска.
//!
//! Координаты — логические точки egui; мониторы приложение приводит
//! к тем же единицам делением на DPI-масштаб.

/// Прямоугольник окна/монитора в логических точках.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    fn intersection_area(&self, other: &RectF) -> f32 {
        let x_overlap = (self.x + self.w).min(other.x + other.w) - self.x.max(other.x);
        let y_overlap = (self.y + self.h).min(other.y + other.h) - self.y.max(other.y);
        if x_overlap > 0.0 && y_overlap > 0.0 {
            x_overlap * y_overlap
        } else {
            0.0
        }
    }
}

/// Окно достаточно видимо, чтобы пользователь мог его найти и
/// ухватить: пересечение с каким-то монитором не меньше 160×100
/// точек или 20% площади окна.
pub fn window_visible_enough(window: RectF, monitors: &[RectF]) -> bool {
    if monitors.is_empty() || window.w <= 0.0 || window.h <= 0.0 {
        // Нет данных о мониторах — не дёргаем окно вслепую.
        return true;
    }
    let window_area = window.w * window.h;
    monitors.iter().any(|monitor| {
        let visible = window.intersection_area(monitor);
        visible >= 160.0 * 100.0 || visible >= window_area * 0.2
    })
}

/// Куда вернуть потерянное окно: центр первого монитора с
/// прижимом внутрь его границ. `None` — окно и так видимо или
/// мониторов не знаем.
pub fn rescue_position(window: RectF, monitors: &[RectF]) -> Option<(f32, f32)> {
    if window_visible_enough(window, monitors) {
        return None;
    }
    let monitor = monitors.first()?;
    let x = monitor.x + ((monitor.w - window.w) / 2.0).max(0.0);
    let y = monitor.y + ((monitor.h - window.h) / 2.0).max(0.0);
    Some((x, y))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRIMARY: RectF = RectF {
        x: 0.0,
        y: 0.0,
        w: 1920.0,
        h: 1080.0,
    };
    const SECOND: RectF = RectF {
        x: 1920.0,
        y: 0.0,
        w: 2560.0,
        h: 1440.0,
    };

    #[test]
    fn window_on_second_monitor_is_fine() {
        let window = RectF::new(2200.0, 200.0, 1600.0, 900.0);
        assert!(window_visible_enough(window, &[PRIMARY, SECOND]));
        assert_eq!(rescue_position(window, &[PRIMARY, SECOND]), None);
    }

    #[test]
    fn window_on_vanished_monitor_is_rescued() {
        // Второй монитор отключили: окно осталось на x=2200,
        // а экран теперь только 1920 шириной.
        let window = RectF::new(2200.0, 200.0, 1600.0, 900.0);
        assert!(!window_visible_enough(window, &[PRIMARY]));
        let (x, y) = rescue_position(window, &[PRIMARY]).expect("rescue");
        assert!((x - 160.0).abs() < 1.0);
        assert!((y - 90.0).abs() < 1.0);
    }

    #[test]
    fn mostly_offscreen_window_is_rescued_but_edge_is_ok() {
        // Виден только уголок 40×40 — не ухватить.
        let lost = RectF::new(1880.0, 1040.0, 1600.0, 900.0);
        assert!(!window_visible_enough(lost, &[PRIMARY]));
        // Половина окна на экране — нормально, не трогаем.
        let half = RectF::new(1200.0, 100.0, 1600.0, 900.0);
        assert!(window_visible_enough(half, &[PRIMARY]));
        // Без данных о мониторах окно не двигаем.
        assert!(window_visible_enough(lost, &[]));
        assert_eq!(rescue_position(lost, &[]), None);
    }
}
