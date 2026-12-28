//! «Кнопка PS»: удержание Guide (или Select+Start) во время игры
//! возвращает в PlayDeck и закрывает игру. Чистая логика комбинации
//! и удержания — без gilrs, покрыта тестами; опрос кнопок делает
//! pads.rs, закрытие игры — game_close.rs.

use std::collections::HashSet;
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
