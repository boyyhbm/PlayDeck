//! Переходы между экранами: слайд/фейд/масштаб от точки вызова.
//!
//! Открытие настроек, поиска, меню игры, экрана игры, профилей и
//! онбординга анимируется от кнопки/карточки, которая его вызвала:
//! панель слегка уменьшена и сдвинута к точке вызова и «вырастает»
//! на место, затемнение фона нарастает. Закрытие — короткая вуаль.
//! Настройка отключения движения (reduce_motion) уважается:
//! переход мгновенный, вуали нет.

use super::*;

pub(super) const TRANSITION_SECS: f32 = 0.26;

impl PlayDeck {
    /// Начать переход открытия экрана от точки вызова.
    pub(super) fn start_transition(&mut self, kind: ScreenKind, origin: Pos2) {
        if self.lib.settings().reduce_motion {
            self.transition = None;
            return;
        }
        self.transition = Some(Transition {
            kind,
            started: Instant::now(),
            origin,
        });
    }

    /// Закрытие экрана: короткая затухающая вуаль поверх библиотеки.
    pub(super) fn start_close_veil(&mut self) {
        if !self.lib.settings().reduce_motion {
            self.close_veil = Some(Instant::now());
        }
    }

    /// Прогресс перехода экрана 0..1 (1 — перехода нет/завершён).
    pub(super) fn transition_progress(&self, kind: ScreenKind) -> f32 {
        match &self.transition {
            Some(t) if t.kind == kind => {
                smoothstep(t.started.elapsed().as_secs_f32() / TRANSITION_SECS)
            }
            _ => 1.0,
        }
    }

    /// Прямоугольник панели с учётом перехода: масштаб 0.94→1 и
    /// сдвиг к точке вызова, затухающие к концу перехода.
    pub(super) fn transition_rect(&self, kind: ScreenKind, rect: Rect) -> Rect {
        let Some(t) = &self.transition else {
            return rect;
        };
        if t.kind != kind {
            return rect;
        }
        let p = self.transition_progress(kind);
        if p >= 1.0 {
            return rect;
        }
        let scale = 0.94 + 0.06 * p;
        let size = rect.size() * scale;
        let center = rect.center() + (t.origin - rect.center()) * (1.0 - p) * 0.18;
        Rect::from_center_size(center, size)
    }

    /// Альфа затемнения под оверлеем с учётом перехода.
    pub(super) fn transition_dim_alpha(&self, kind: ScreenKind, full: u8) -> u8 {
        (full as f32 * self.transition_progress(kind)) as u8
    }

    /// Фон оверлея: размытый кадр выбранной игры (предобработка)
    /// под вуалью темы. Нет кадра — просто вуаль. Так настройки и
    /// поиск живут «поверх» игры, а не на чёрном экране.
    pub(super) fn draw_overlay_backdrop(
        &self,
        painter: &egui::Painter,
        screen: Rect,
        kind: ScreenKind,
        dim: u8,
    ) {
        if let Some(tex) = self.current_blurred_frame() {
            let a = (255.0 * self.transition_progress(kind)) as u8;
            draw_cover_image(painter, screen, &tex, a, 0.5, 1.0, 0.0);
        }
        painter.rect_filled(
            screen,
            CornerRadius::ZERO,
            alpha(self.theme.scrim, self.transition_dim_alpha(kind, dim)),
        );
    }

    /// Вуаль закрытия поверх библиотеки (рисуется последней).
    pub(super) fn draw_close_veil(&mut self, ctx: &egui::Context) {
        let Some(since) = self.close_veil else {
            return;
        };
        let t = since.elapsed().as_secs_f32() / 0.18;
        if t >= 1.0 {
            self.close_veil = None;
            return;
        }
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("close_veil"),
        ));
        painter.rect_filled(
            ctx.screen_rect(),
            CornerRadius::ZERO,
            alpha(self.theme.scrim, ((1.0 - t) * 90.0) as u8),
        );
        ctx.request_repaint();
    }

    /// Текущий размытый кадр фона выбранной игры.
    pub(super) fn current_blurred_frame(&self) -> Option<TextureHandle> {
        let game = self.lib.library().games.get(self.selected)?;
        let loaded = self.art.backdrop(&game.id)?;
        if loaded.blurred.is_empty() {
            return None;
        }
        Some(loaded.blurred[self.frame_idx % loaded.blurred.len()].clone())
    }

    /// Средняя яркость текущего кадра фона (0..=1), если известна.
    pub(super) fn current_frame_brightness(&self) -> Option<f32> {
        let game = self.lib.library().games.get(self.selected)?;
        let loaded = self.art.backdrop(&game.id)?;
        loaded
            .brightness
            .get(self.frame_idx % loaded.brightness.len().max(1))
            .copied()
    }
}

#[cfg(test)]
mod tests {
    use super::TRANSITION_SECS;

    #[test]
    fn transition_is_short() {
        let secs = TRANSITION_SECS;
        assert!(secs > 0.1 && secs < 0.5);
    }
}
