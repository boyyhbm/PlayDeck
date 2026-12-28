//! Переходы между экранами: слайд/фейд/масштаб от точки вызова.
//!
//! Открытие настроек, поиска, меню игры, экрана игры, профилей и
//! онбординга анимируется от кнопки/карточки, которая его вызвала:
//! панель слегка уменьшена и сдвинута к точке вызова и «вырастает»
//! на место, затемнение фона нарастает. Закрытие — короткая вуаль.
//! Настройка отключения движения (reduce_motion) уважается:
//! переход мгновенный, вуали нет.

use super::*;

/// Открытие экрана: 0.24 с — при 60 fps это ~14 кадров плавного
/// движения (не ступенчатого, как на прежних 30 fps).
pub(super) const TRANSITION_SECS: f32 = 0.24;
/// Вуаль закрытия: чуть короче открытия, 0.22 с (~13 кадров).
pub(super) const CLOSE_VEIL_SECS: f32 = 0.22;

/// Easing перехода: ease-out cubic — быстрый старт от точки
/// вызова и мягкая посадка на место, как на PS5. Монотонна,
/// концы ровно 0 и 1, шаг между кадрами 60 fps без рывков.
pub(super) fn transition_ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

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
                transition_ease(t.started.elapsed().as_secs_f32() / TRANSITION_SECS)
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

    /// Фон оверлея: размытый кадр выбранной игры под градиентной
    /// вуалью темы. Нет кадра — градиент bg→surface2 с мягким
    /// свечением и точечным паттерном: настройки/поиск/диалоги
    /// не должны быть чёрной пустотой без арта.
    pub(super) fn draw_overlay_backdrop(
        &self,
        painter: &egui::Painter,
        screen: Rect,
        kind: ScreenKind,
        dim: u8,
    ) {
        let progress = self.transition_progress(kind);
        // Экран игры согласован с библиотекой: в акцентном
        // режиме арт — та же верхняя правая зона с растворением
        // краёв поверх спокойного фона темы, а не размытые обои
        // на весь экран; без арта — только фон темы. Остальные
        // оверлеи (настройки/хаб/диалоги) не меняются.
        if matches!(kind, ScreenKind::Game) && self.lib.settings().backdrop_style != "full" {
            gradient_rect(
                painter,
                screen,
                [
                    self.theme.surface2,
                    self.theme.bg,
                    self.theme.bg,
                    mix(self.theme.bg, self.theme.surface2, 0.55),
                ],
            );
            radial_glow(
                painter,
                Pos2::new(screen.right() - screen.width() * 0.18, screen.top() + 90.0),
                520.0,
                self.theme.accent,
                if self.theme.light { 26 } else { 40 },
            );
            if self.lib.settings().backdrop_style != "none" {
                if let Some(tex) = self.current_frame() {
                    let a = (255.0 * progress) as u8;
                    draw_cover_image_masked(painter, accent_zone(screen), &tex, a, 0.5, 1.0, 0.0);
                }
            }
            return;
        }
        if let Some(tex) = self.current_blurred_frame() {
            let a = (255.0 * progress) as u8;
            draw_cover_image(painter, screen, &tex, a, 0.5, 1.0, 0.0);
            // Вуаль градиентная: плотнее снизу и слева, где текст.
            let full = self.transition_dim_alpha(kind, dim);
            gradient_rect(
                painter,
                screen,
                [
                    alpha(self.theme.scrim, full),
                    alpha(self.theme.scrim, full * 3 / 4),
                    alpha(self.theme.scrim, full),
                    alpha(self.theme.scrim, full),
                ],
            );
        } else {
            gradient_rect(
                painter,
                screen,
                [
                    self.theme.surface2,
                    self.theme.bg,
                    self.theme.bg,
                    mix(self.theme.bg, self.theme.surface2, 0.55),
                ],
            );
            radial_glow(
                painter,
                Pos2::new(screen.right() - screen.width() * 0.18, screen.top() + 90.0),
                520.0,
                self.theme.accent,
                if self.theme.light { 26 } else { 40 },
            );
            // Тонкий точечный паттерн в правой половине — одним
            // мешем, а не ~420 отдельными фигурами каждый кадр.
            let step = 46.0;
            let color = alpha(self.theme.ink, if self.theme.light { 22 } else { 30 });
            let mut mesh = egui::epaint::Mesh::default();
            let mut y = screen.top() + 60.0;
            while y < screen.bottom() - 40.0 {
                let mut x = screen.center().x + 80.0;
                while x < screen.right() - 40.0 {
                    let base = mesh.vertices.len() as u32;
                    for (dx, dy) in [(0.0, -2.0), (2.0, 0.0), (0.0, 2.0), (-2.0, 0.0)] {
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: Pos2::new(x + dx, y + dy),
                            uv: Pos2::ZERO,
                            color,
                        });
                    }
                    mesh.indices.extend_from_slice(&[
                        base,
                        base + 1,
                        base + 2,
                        base,
                        base + 2,
                        base + 3,
                    ]);
                    x += step;
                }
                y += step;
            }
            painter.add(Shape::mesh(mesh));
        }
    }

    /// Вуаль закрытия поверх библиотеки (рисуется последней).
    pub(super) fn draw_close_veil(&mut self, ctx: &egui::Context) {
        let Some(since) = self.close_veil else {
            return;
        };
        let t = since.elapsed().as_secs_f32() / CLOSE_VEIL_SECS;
        if t >= 1.0 {
            self.close_veil = None;
            return;
        }
        // Затухание с easing, а не линейной ступенькой альфы.
        let t = transition_ease(t);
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
    use super::{transition_ease, CLOSE_VEIL_SECS, TRANSITION_SECS};

    #[test]
    fn transition_is_short() {
        // Диапазон PS5-подобных переходов: 0.22–0.28 с.
        assert!((0.22..=0.28).contains(&TRANSITION_SECS));
        assert!((0.22..=0.28).contains(&CLOSE_VEIL_SECS));
    }

    #[test]
    fn ease_is_smooth_at_60fps() {
        assert_eq!(transition_ease(0.0), 0.0);
        assert_eq!(transition_ease(1.0), 1.0);
        assert_eq!(transition_ease(-1.0), 0.0);
        assert_eq!(transition_ease(2.0), 1.0);
        // Кадры 60 fps за время перехода: монотонно, без ступенек
        // (ни один шаг не съедает больше трети пути) и без пауз
        // (каждый кадр реально двигает панель).
        let frames = (TRANSITION_SECS * 60.0).ceil() as usize;
        let mut prev = 0.0;
        for i in 1..=frames {
            let p = transition_ease(i as f32 / frames as f32);
            assert!(p > prev, "кадр {i}: {p} <= {prev}");
            assert!(p - prev < 0.34, "кадр {i}: рывок {}", p - prev);
            prev = p;
        }
        assert_eq!(prev, 1.0);
    }
}
