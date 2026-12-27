//! Живой фон выбранной игры и индикатор кадров фона.
use super::super::*;
use super::widgets::*;

impl PlayDeck {
    pub(in crate::app) fn draw_background(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        deep: Color32,
        glow: Color32,
    ) {
        let t = self.started.elapsed().as_secs_f32();
        for i in 0..48 {
            let f = i as f32 / 47.0;
            let color = mix(mix(deep, self.theme.bg, 0.25), self.theme.bg, f.powf(1.4));
            let y0 = rect.top() + rect.height() * f;
            let y1 = rect.top() + rect.height() * (f + 1.0 / 48.0) + 1.0;
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(rect.left(), y0), Pos2::new(rect.right(), y1)),
                CornerRadius::ZERO,
                color,
            );
        }
        let drift = if self.lib.settings().reduce_motion {
            0.0
        } else {
            (t * 0.07).sin() * 26.0
        };
        for (cx, cy, r, a) in [
            (0.82, 0.16, 420.0, 52u8),
            (0.94, 0.42, 300.0, 36),
            (0.68, 0.05, 240.0, 30),
        ] {
            for step in 0..14 {
                let f = step as f32 / 14.0;
                painter.circle_filled(
                    Pos2::new(
                        rect.left() + rect.width() * cx + drift,
                        rect.top() + rect.height() * cy,
                    ),
                    r * (1.0 - f * 0.55),
                    alpha(glow, (a as f32 * 0.16) as u8),
                );
            }
        }
        let fade_elapsed = self.frame_since.elapsed().as_secs_f32();
        let fade_t = if self.lib.settings().reduce_motion {
            1.0
        } else {
            smoothstep(fade_elapsed / FADE_SECS)
        };
        let parallax = if self.lib.settings().reduce_motion {
            0.0
        } else {
            parallax_offset(self.parallax.0, self.parallax.1.elapsed().as_secs_f32())
        };
        if let Some(fading) = &self.fading {
            if fade_t < 1.0 {
                // Уходящий кадр не замирает: его Ken Burns продолжается
                // весь кроссфейд, параллакс у него вдвое слабее — слои
                // расходятся, как в кино.
                let phase = fading.phase + fade_elapsed / FRAME_SECS;
                draw_cover_image(
                    painter,
                    rect,
                    &fading.tex,
                    255,
                    phase,
                    fading.dir,
                    parallax * 0.5,
                );
            }
        }
        if let Some(tex) = self.current_frame() {
            // Один кадр (только hero, без скриншотов) движется
            // туда-обратно и не замирает; несколько — по очереди.
            let frame_count = self
                .selected_id()
                .and_then(|id| self.art.backdrop(&id).map(|b| b.frames.len()))
                .unwrap_or(1);
            let phase = if self.lib.settings().reduce_motion {
                0.5
            } else {
                ken_burns_phase(fade_elapsed, FRAME_SECS, frame_count <= 1)
            };
            let a = if self.fading.is_some() {
                (fade_t * 255.0) as u8
            } else {
                255
            };
            draw_cover_image(painter, rect, &tex, a, phase, self.frame_dir(), parallax);
        }
        // Затемнение/осветление по яркости кадра: яркий арт
        // затемняется сильнее под белый текст, тёмный — слабее;
        // в светлой теме вуаль светлая под тёмный текст.
        let shade = self.theme.scrim;
        let brightness = self.current_frame_brightness().unwrap_or(0.35);
        let side_alpha = self.theme.backdrop_shade_alpha(brightness);
        gradient_rect(
            painter,
            rect,
            [
                alpha(shade, side_alpha),
                alpha(shade, 24),
                alpha(shade, 24),
                alpha(shade, side_alpha),
            ],
        );
        gradient_rect(
            painter,
            Rect::from_min_max(
                Pos2::new(rect.left(), rect.bottom() - rect.height() * 0.52),
                rect.right_bottom(),
            ),
            [
                alpha(shade, 0),
                alpha(shade, 0),
                alpha(shade, side_alpha.saturating_add(30)),
                alpha(shade, side_alpha.saturating_add(30)),
            ],
        );
        gradient_rect(
            painter,
            Rect::from_min_max(rect.left_top(), Pos2::new(rect.right(), rect.top() + 130.0)),
            [
                alpha(shade, side_alpha.saturating_sub(40)),
                alpha(shade, side_alpha.saturating_sub(40)),
                alpha(shade, 0),
                alpha(shade, 0),
            ],
        );
    }

    pub(in crate::app) fn draw_frame_dots(&self, painter: &egui::Painter, rect: Rect) {
        if self.lib.settings().reduce_motion {
            return;
        }
        let Some(game) = self.lib.library().games.get(self.selected) else {
            return;
        };
        let Some(loaded) = self.art.backdrop(&game.id) else {
            return;
        };
        if loaded.frames.len() < 2 {
            return;
        }
        let n = loaded.frames.len();
        let total_w = n as f32 * 18.0;
        let mut x = rect.center().x - total_w / 2.0 + 9.0;
        let y = rect.bottom() - 98.0;
        for i in 0..n {
            let active = i == self.frame_idx % n;
            painter.circle_filled(
                Pos2::new(x, y),
                if active { 4.5 } else { 3.0 },
                alpha(self.theme.ink, if active { 255 } else { 90 }),
            );
            x += 18.0;
        }
    }
}
