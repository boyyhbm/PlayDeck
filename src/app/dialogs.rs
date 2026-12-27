use super::*;

impl PlayDeck {
    /// Диалог подтверждения (питание / удаление) как на приставке:
    /// Да/Нет, навигация геймпадом и клавиатурой, по умолчанию «Нет».
    pub(super) fn draw_dialog(&mut self, ctx: &egui::Context, dialog: Dialog) {
        let screen = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("dialog"),
        ));
        painter.rect_filled(screen, CornerRadius::ZERO, alpha(Color32::BLACK, 178));

        let lang = self.lang();
        let (title, subtitle) = match dialog {
            Dialog::Power => (
                tr(lang, "power_title").to_string(),
                tr(lang, "power_subtitle").to_string(),
            ),
            Dialog::Remove => {
                let game = self.library.games.get(self.selected);
                let title = game
                    .map(|g| match lang {
                        Lang::Ru => format!("Убрать «{}»?", g.title),
                        Lang::En => format!("Remove \u{201c}{}\u{201d}?", g.title),
                    })
                    .unwrap_or_else(|| match lang {
                        Lang::Ru => "Убрать игру?".into(),
                        Lang::En => "Remove game?".into(),
                    });
                let subtitle = match game.map(|g| g.source.is_imported()) {
                    Some(true) => match lang {
                        Lang::Ru => "Игра скроется из PlayDeck и не вернётся при обновлении источника. Вернуть можно в настройках".to_string(),
                        Lang::En => "The game will be hidden and won't come back on refresh. You can restore it in Settings".to_string(),
                    },
                    _ => match lang {
                        Lang::Ru => "Игра будет удалена из библиотеки PlayDeck".to_string(),
                        Lang::En => "The game will be removed from your PlayDeck library".to_string(),
                    },
                };
                (title, subtitle)
            }
        };

        let card = Rect::from_center_size(
            screen.center(),
            Vec2::new(
                640.0_f32.min(screen.width() - 48.0),
                380.0_f32.min(screen.height() - 48.0),
            ),
        );
        painter.rect_filled(
            card.translate(Vec2::new(0.0, 14.0)),
            CornerRadius::same(28),
            alpha(Color32::BLACK, 150),
        );
        painter.rect_filled(card, CornerRadius::same(28), Color32::from_rgb(15, 19, 31));
        painter.rect_stroke(
            card,
            CornerRadius::same(28),
            Stroke::new(1.0_f32, alpha(INK, 52)),
            egui::StrokeKind::Inside,
        );

        if dialog == Dialog::Power {
            let center = Pos2::new(card.center().x, card.top() + 78.0);
            painter.circle_filled(center, 38.0, alpha(Color32::from_rgb(226, 54, 54), 36));
            painter.circle_stroke(
                center,
                38.0,
                Stroke::new(1.5_f32, alpha(Color32::from_rgb(255, 110, 110), 160)),
            );
            draw_power_glyph(&painter, center, 17.0, Color32::from_rgb(255, 130, 130));
        }
        painter.text(
            Pos2::new(
                card.center().x,
                card.top() + if dialog == Dialog::Power { 152.0 } else { 84.0 },
            ),
            Align2::CENTER_CENTER,
            &title,
            extrabold(32.0),
            INK,
        );
        // Подзаголовок с переносом по ширине карточки.
        let galley = painter.layout(subtitle, font(16.5), MUTED, card.width() - 110.0);
        let galley_h = galley.size().y;
        painter.galley(
            Pos2::new(
                card.center().x - galley.size().x / 2.0,
                card.top()
                    + if dialog == Dialog::Power {
                        186.0
                    } else {
                        118.0
                    },
            ),
            galley,
            MUTED,
        );
        let _ = galley_h;

        // Кнопки Да / Нет.
        let btn_y = card.bottom() - 86.0;
        for (yes, label, cx) in [
            (true, self.t("yes"), card.center().x - 128.0),
            (false, self.t("no"), card.center().x + 128.0),
        ] {
            let btn = Rect::from_center_size(Pos2::new(cx, btn_y), Vec2::new(220.0, 60.0));
            let focused = self.dialog_yes == yes;
            // Мышь: ховер двигает фокус, клик подтверждает выбор.
            let (hovered, clicked) = ctx.input(|i| {
                let hovered = i
                    .pointer
                    .latest_pos()
                    .map(|pos| btn.contains(pos))
                    .unwrap_or(false);
                (hovered, hovered && i.pointer.primary_clicked())
            });
            if hovered && self.mouse_moved {
                self.dialog_yes = yes;
            }
            if focused {
                painter.rect_stroke(
                    btn.expand(3.5),
                    CornerRadius::same(33),
                    Stroke::new(2.5_f32, INK),
                    egui::StrokeKind::Outside,
                );
            }
            painter.rect_filled(
                btn,
                CornerRadius::same(30),
                if focused {
                    Color32::WHITE
                } else {
                    alpha(INK, 30)
                },
            );
            painter.text(
                btn.center() + Vec2::new(-14.0, 0.0),
                Align2::CENTER_CENTER,
                label,
                semibold(19.0),
                if focused {
                    Color32::from_rgb(8, 11, 18)
                } else {
                    INK
                },
            );
            if focused {
                draw_button_badge_styled(
                    &painter,
                    Pos2::new(btn.right() - 38.0, btn.center().y),
                    14.0,
                    self.pads.kind,
                    bound_button(&self.settings, "confirm"),
                    "Enter",
                    true,
                );
            }
            if clicked {
                self.dialog_yes = yes;
                self.handle_nav(Nav::Confirm, ctx);
            }
        }

        // Подсказка внизу карточки.
        let hint_y = card.bottom() - 32.0;
        draw_button_badge(
            &painter,
            Pos2::new(card.center().x - 118.0, hint_y),
            11.0,
            self.pads.kind,
            bound_button(&self.settings, "back"),
            "Esc",
        );
        painter.text(
            Pos2::new(card.center().x - 98.0, hint_y),
            Align2::LEFT_CENTER,
            self.t("cancel_hint"),
            font(14.0),
            MUTED,
        );
    }
}

/// Значок питания: дуга с разрывом сверху и вертикальная черта.
pub(super) fn draw_power_glyph(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    let stroke = Stroke::new((radius * 0.22).max(2.0), color);
    // Дуга от -50° до 230° (разрыв сверху).
    let steps = 28;
    let mut prev: Option<Pos2> = None;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let ang = (-50.0 + t * 280.0).to_radians();
        let pos = Pos2::new(center.x + radius * ang.cos(), center.y + radius * ang.sin());
        if let Some(prev) = prev {
            painter.line_segment([prev, pos], stroke);
        }
        prev = Some(pos);
    }
    painter.line_segment(
        [
            Pos2::new(center.x, center.y - radius * 1.25),
            Pos2::new(center.x, center.y - radius * 0.15),
        ],
        stroke,
    );
}
