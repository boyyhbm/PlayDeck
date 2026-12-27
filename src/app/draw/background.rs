//! Живой фон выбранной игры и индикатор кадров фона.
use super::super::*;
use super::widgets::*;

/// Тайл процедурного шума 256×256, кэшируется в egui-контексте:
/// тонкое зерно поверх градиентов фона против бэндинга и для
/// «киношной» фактуры. Альфа пикселей 3..=10 — на грани видимости.
fn noise_texture(painter: &egui::Painter) -> TextureHandle {
    let ctx = painter.ctx().clone();
    let id = egui::Id::new("playdeck-dither-noise");
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return tex;
    }
    let mut rgba = Vec::with_capacity(256 * 256 * 4);
    let mut state: u32 = 0x2545_f491;
    for _ in 0..256 * 256 {
        // xorshift32: детерминированный шум без зависимостей.
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        let v = if state & 1 == 0 { 255 } else { 0 };
        rgba.extend_from_slice(&[v, v, v, 3 + (state >> 8) as u8 % 8]);
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([256, 256], &rgba);
    let tex = ctx.load_texture(
        "playdeck-dither-noise",
        image,
        TextureOptions::NEAREST_REPEAT,
    );
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    tex
}

impl PlayDeck {
    pub(in crate::app) fn draw_background(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        deep: Color32,
        glow: Color32,
    ) {
        let t = self.started.elapsed().as_secs_f32();
        // Базовый вертикальный градиент дизеринг-мешем вместо
        // 48 полос: полос бэндинга больше нет.
        let top_color = mix(deep, self.theme.bg, 0.25);
        gradient_rect(
            painter,
            rect,
            [top_color, top_color, self.theme.bg, self.theme.bg],
        );
        let drift = if self.lib.settings().reduce_motion {
            0.0
        } else {
            (t * 0.07).sin() * 26.0
        };
        // Свечение палитры игры (уже подмешано акцентом в draw/mod).
        for (cx, cy, r, a) in [
            (0.82, 0.16, 560.0, 74u8),
            (0.96, 0.44, 400.0, 50),
            (0.66, 0.02, 340.0, 42),
        ] {
            radial_glow(
                painter,
                Pos2::new(
                    rect.left() + rect.width() * cx + drift,
                    rect.top() + rect.height() * cy,
                ),
                r,
                glow,
                a,
            );
        }
        // Акцентная вуаль по диагонали: розовый акцент заметно
        // перекрашивает сцену даже поверх чужого арта.
        gradient_rect(
            painter,
            rect,
            [
                alpha(self.theme.accent, 0),
                alpha(self.theme.accent, if self.theme.light { 26 } else { 34 }),
                alpha(self.theme.accent, 0),
                alpha(self.theme.accent, if self.theme.light { 14 } else { 20 }),
            ],
        );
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
        // Зерно поверх градиентов и вуалей: дизеринг бэндинга.
        // Только фон — текст и карточки рисуются позже и чисты.
        let noise = noise_texture(painter);
        let mut mesh = egui::epaint::Mesh::with_texture(noise.id());
        let uv_max = Pos2::new(rect.width() / 256.0, rect.height() / 256.0);
        let tint = alpha(Color32::WHITE, if self.theme.light { 150 } else { 255 });
        for (pos, uv) in [
            (rect.left_top(), Pos2::ZERO),
            (rect.right_top(), Pos2::new(uv_max.x, 0.0)),
            (rect.right_bottom(), uv_max),
            (rect.left_bottom(), Pos2::new(0.0, uv_max.y)),
        ] {
            mesh.vertices.push(egui::epaint::Vertex {
                pos,
                uv,
                color: tint,
            });
        }
        mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
        painter.add(Shape::mesh(mesh));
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
        // Точки кадров — в зазоре между hero и рядами по центру
        // колонки контента, а не поверх карточек у подсказок.
        let layout = library_layout(rect);
        let mut x = layout.content.center().x - total_w / 2.0 + 9.0;
        let y = layout.rows_top - 16.0;
        for i in 0..n {
            let active = i == self.frame_idx % n;
            painter.circle_filled(
                Pos2::new(x, y),
                if active { 4.5 } else { 3.0 },
                if active {
                    self.theme.accent
                } else {
                    alpha(self.theme.ink, 90)
                },
            );
            x += 18.0;
        }
    }
}
