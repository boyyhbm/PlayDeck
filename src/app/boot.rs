use super::*;

impl PlayDeck {
    pub(super) fn draw_boot(&mut self, ctx: &egui::Context) {
        // reduce_motion уважается и в boot: статичный логотип и
        // название, без движения фона/пульса/overshoot.
        let reduce_motion = self.lib.settings().reduce_motion;
        let t = self.started.elapsed().as_secs_f32();
        let fade_out = 1.0 - smoothstep((t - 2.55) / 0.8);
        if fade_out <= 0.0 {
            self.boot_done = true;
            return;
        }
        let _ = self.ensure_logo(ctx);
        let rect = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("boot"),
        ));
        let a = |v: u8| (v as f32 * fade_out) as u8;
        painter.rect_filled(rect, CornerRadius::ZERO, alpha(self.theme.bg, a(255)));
        let hues = [
            Color32::from_rgb(28, 78, 200),
            Color32::from_rgb(110, 44, 200),
            Color32::from_rgb(20, 150, 190),
        ];
        for (i, color) in hues.iter().enumerate() {
            let phase = if reduce_motion {
                i as f32 * 2.1
            } else {
                t * 0.55 + i as f32 * 2.1
            };
            let cx = rect.center().x + phase.sin() * rect.width() * 0.30;
            let cy = rect.center().y + (phase * 0.8).cos() * rect.height() * 0.22;
            for step in 0..28 {
                let f = step as f32 / 28.0;
                painter.circle_filled(
                    Pos2::new(cx, cy),
                    430.0 * (1.0 - f * 0.6),
                    alpha(*color, a((11.0 * (1.0 - f)) as u8)),
                );
            }
        }
        let appear = if reduce_motion {
            1.0
        } else {
            smoothstep(t / 0.9)
        };
        let overshoot = if reduce_motion {
            1.0
        } else {
            1.0 + (appear * std::f32::consts::PI).sin() * 0.04
        };
        let logo_size = 196.0 * (0.72 + 0.28 * appear) * overshoot;
        let center = Pos2::new(rect.center().x, rect.center().y - 92.0);
        let pulse = if reduce_motion {
            0.85
        } else {
            0.75 + 0.25 * (t * 2.2).sin()
        };
        for step in 0..12 {
            let f = step as f32 / 12.0;
            painter.circle_filled(
                center,
                logo_size * (0.95 - f * 0.35),
                alpha(self.theme.accent, a((16.0 * pulse * (1.0 - f)) as u8)),
            );
        }
        if let Some(tex) = &self.boot_icon {
            let logo_rect = Rect::from_center_size(center, Vec2::splat(logo_size));
            painter.image(
                tex.id(),
                logo_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                alpha(Color32::WHITE, a((255.0 * appear) as u8)),
            );
        }
        let title_a = if reduce_motion {
            1.0
        } else {
            smoothstep((t - 0.45) / 0.7)
        };
        let slide = (1.0 - title_a) * 26.0;
        painter.text(
            Pos2::new(rect.center().x, center.y + 168.0 + slide),
            Align2::CENTER_CENTER,
            "P L A Y D E C K",
            extrabold(type_scale::DISPLAY),
            alpha(self.theme.ink, a((255.0 * title_a) as u8)),
        );
        painter.text(
            Pos2::new(rect.center().x, center.y + 222.0 + slide),
            Align2::CENTER_CENTER,
            self.t("boot_tagline"),
            font(type_scale::SUBHEADING),
            alpha(self.theme.muted, a((235.0 * title_a) as u8)),
        );
        let bar_w = 300.0;
        let bar = Rect::from_center_size(
            Pos2::new(rect.center().x, rect.bottom() - 110.0),
            Vec2::new(bar_w, 4.0),
        );
        painter.rect_filled(bar, CornerRadius::same(2), alpha(self.theme.ink, a(46)));
        let progress = smoothstep(t / 2.5);
        painter.rect_filled(
            Rect::from_min_size(bar.min, Vec2::new(bar_w * progress, 4.0)),
            CornerRadius::same(2),
            alpha(self.theme.ink, a(230)),
        );
        painter.text(
            Pos2::new(rect.center().x, rect.bottom() - 76.0),
            Align2::CENTER_CENTER,
            self.t("boot_skip"),
            font(type_scale::CAPTION),
            alpha(self.theme.muted, a(170)),
        );
    }
}
