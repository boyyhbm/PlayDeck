//! Мышь и ховер: единый детект реального движения и единый
//! гейт «ховер выбирает» для всех экранов.
//!
//! Правило класса: фокус/выбор следует за мышью только когда
//! она реально двигалась, а неподвижный курсор никогда не
//! крадёт фокус у геймпада/клавиатуры — лента, скролл и
//! анимации могут ездить под курсором, выбор не прыгает.
//!
//! Детект — накоплением от опорной позиции, а не покадровым
//! смещением: медленное движение (<2 px/кадр при 60+ fps)
//! раньше никогда не давало `mouse_moved`, и ховер умирал
//! (баг «О программе»: выбор стоял на «Удалить PlayDeck…»,
//! курсор на другом пункте — фокус не следовал). Теперь
//! движение считается, когда суммарное смещение от опоры
//! превысило порог; только тогда опора обновляется.
//! Микродрожание и случайный сдвиг на 1 px порога не
//! достигают и фокус не дёргают.

use super::*;

/// Порог реального движения мыши, px от опорной позиции.
/// Больше случайного дрожания руки/датчика, заметно меньше
/// высоты любого интерактивного элемента: при пересечении
/// границы пункта ховер срабатывает сразу.
const HOVER_MOVE_THRESHOLD: f32 = 4.0;

/// Трекер движения мыши с накоплением от опорной позиции.
pub(super) struct MouseTracker {
    /// Опорная позиция: последняя зафиксированная точка
    /// (срабатывание ховера, клик или не-мышиный ввод).
    anchor: Option<Pos2>,
    /// Мышь реально двигалась в текущем кадре.
    moved: bool,
}

impl MouseTracker {
    pub(super) fn new() -> Self {
        Self {
            anchor: None,
            moved: false,
        }
    }

    /// Кадр: позиция курсора -> двигалась ли мышь реально.
    /// Первое появление курсора движением не считается (при
    /// старте он висит по центру экрана сам по себе), уход
    /// курсора из окна опору не сбрасывает: возвращение в
    /// другом месте — настоящее перемещение.
    pub(super) fn update(&mut self, pos: Option<Pos2>) -> bool {
        self.moved = match (pos, self.anchor) {
            (Some(pos), Some(anchor)) if pos.distance(anchor) > HOVER_MOVE_THRESHOLD => {
                self.anchor = Some(pos);
                true
            }
            (Some(pos), None) => {
                self.anchor = Some(pos);
                false
            }
            _ => false,
        };
        self.moved
    }

    pub(super) fn moved(&self) -> bool {
        self.moved
    }

    /// Клик фиксирует опору в точке клика: клик уже выбрал
    /// элемент под курсором, следующий миллиметр движения не
    /// должен считаться новым перемещением от старой опоры.
    pub(super) fn anchor_to(&mut self, pos: Option<Pos2>) {
        if pos.is_some() {
            self.anchor = pos;
        }
    }

    /// Не-мышиный ввод (геймпад/клавиатура) забирает фокус:
    /// опора переставляется на текущий курсор и движение
    /// этого кадра гасится. Дальше мышь снова должна пройти
    /// порог от этой точки — накопленный до геймпада дрейф
    /// и случайный 1 px после него фокус не украдут.
    pub(super) fn reanchor(&mut self, pos: Option<Pos2>) {
        self.anchor_to(pos);
        self.moved = false;
    }
}

impl PlayDeck {
    /// Единый гейт ховер-выбора для ВСЕХ экранов: элемент под
    /// курсором становится фокусом/выбором, только если мышь
    /// реально двигалась в этом кадре и последний ввод —
    /// мышь. Никаких локальных вариантов условия по экранам:
    /// новый интерактивный элемент обязан использовать этот
    /// хелпер, иначе класс бага вернётся.
    pub(super) fn hover_select(&self) -> bool {
        self.mouse_tracker.moved() && self.last_input_kind == InputKind::Mouse
    }

    /// Визуальная подсветка под курсором для элементов без
    /// собственной фокусной модели (hero «Играть», чипы,
    /// баннер): подсвечивается, пока последний ввод — мышь.
    /// После геймпада/клавиатуры припаркованный курсор не
    /// изображает второй фокус.
    pub(super) fn hover_highlight(&self) -> bool {
        self.last_input_kind == InputKind::Mouse
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(x: f32, y: f32) -> Option<Pos2> {
        Some(Pos2::new(x, y))
    }

    #[test]
    fn slow_movement_accumulates_and_fires() {
        // 1 px/кадр: покадровый детект (>2 px) молчал вечно,
        // накопление от опоры срабатывает на пятом кадре.
        let mut tracker = MouseTracker::new();
        assert!(!tracker.update(pos(100.0, 100.0)), "первое появление");
        for step in 1..=4 {
            assert!(
                !tracker.update(pos(100.0 + step as f32, 100.0)),
                "шаг {step}: ещё ниже порога"
            );
        }
        assert!(
            tracker.update(pos(105.0, 100.0)),
            "суммарно 5 px — движение"
        );
        // Опора обновилась: следующие 4 px снова копятся.
        for step in 1..=4 {
            assert!(!tracker.update(pos(105.0 + step as f32, 100.0)));
        }
        assert!(tracker.update(pos(110.0, 100.0)));
    }

    #[test]
    fn stationary_mouse_never_fires() {
        // Лента/скролл ездят под неподвижным курсором: позиция
        // та же — ховер не срабатывает никогда.
        let mut tracker = MouseTracker::new();
        assert!(!tracker.update(pos(640.0, 360.0)));
        for _ in 0..600 {
            assert!(!tracker.update(pos(640.0, 360.0)));
        }
        assert!(!tracker.moved());
    }

    #[test]
    fn micro_jitter_below_threshold_never_fires() {
        let mut tracker = MouseTracker::new();
        assert!(!tracker.update(pos(100.0, 100.0)));
        // Дрожание ±2 px вокруг опоры и случайный сдвиг на 1 px.
        for (x, y) in [
            (101.0, 100.0),
            (102.0, 101.0),
            (100.0, 102.0),
            (98.0, 100.0),
            (99.0, 99.0),
            (100.0, 100.0),
        ] {
            assert!(!tracker.update(pos(x, y)), "дрожание ({x}, {y})");
        }
    }

    #[test]
    fn anchor_updates_only_on_fire_click_or_reanchor() {
        let mut tracker = MouseTracker::new();
        assert!(!tracker.update(pos(0.0, 0.0)));
        assert!(tracker.update(pos(10.0, 0.0)), "рывок — движение");
        // От новой опоры 1 px — не движение, ещё 4 — движение.
        assert!(!tracker.update(pos(11.0, 0.0)));
        assert!(tracker.update(pos(15.0, 0.0)));
        // Клик фиксирует опору: дрейф от старой точки не копит.
        assert!(!tracker.update(pos(18.0, 0.0)));
        tracker.anchor_to(pos(18.0, 0.0));
        assert!(!tracker.update(pos(21.0, 0.0)));
        assert!(tracker.update(pos(23.0, 0.0)));
    }

    #[test]
    fn pad_input_reanchors_and_suppresses() {
        // Мышь дрейфовала 3 px, геймпад забрал фокус: опора
        // переставлена, случайный миллиметр после геймпада
        // фокус не крадёт, настоящее движение — выбирает.
        let mut tracker = MouseTracker::new();
        assert!(!tracker.update(pos(100.0, 100.0)));
        assert!(!tracker.update(pos(103.0, 100.0)));
        tracker.reanchor(pos(103.0, 100.0));
        assert!(!tracker.moved());
        assert!(!tracker.update(pos(104.0, 100.0)), "1 px после геймпада");
        assert!(!tracker.update(pos(107.0, 100.0)), "4 px — ещё порог");
        assert!(tracker.update(pos(108.0, 100.0)), "5 px — мышь вернулась");
    }

    #[test]
    fn pointer_leaving_and_returning() {
        let mut tracker = MouseTracker::new();
        assert!(!tracker.update(pos(100.0, 100.0)));
        assert!(!tracker.update(None), "курсор ушёл из окна");
        assert!(!tracker.update(pos(102.0, 100.0)), "вернулся рядом");
        assert!(!tracker.update(None));
        assert!(tracker.update(pos(400.0, 300.0)), "вернулся в другом месте");
    }
}
