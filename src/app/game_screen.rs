//! Экран игры: достижения и процент, часы за неделю (честно, если
//! данных нет), «последний раз играли» по-человечески, друзья,
//! облако и обновление из локальных данных источника, действия
//! играть / избранное / меню / назад.

use super::*;

impl PlayDeck {
    pub(super) fn open_game_screen(&mut self) {
        let Some(game) = self.lib.library().games.get(self.selected) else {
            return;
        };
        self.game_screen = Some(GameScreen {
            game_id: game.id.clone(),
            focus: 0,
        });
        // Точка вызова — выбранная карточка слева внизу.
        let origin = Pos2::new(
            self.screen_rect.left() + 150.0,
            self.screen_rect.bottom() - 260.0,
        );
        self.start_transition(ScreenKind::Game, origin);
        self.feedback(UiSound::Enter);
    }

    pub(super) fn close_game_screen(&mut self) {
        if self.game_screen.take().is_some() {
            self.start_close_veil();
            self.feedback(UiSound::Exit);
        }
    }

    fn game_screen_actions(&self, game: &Game) -> Vec<(&'static str, &'static str)> {
        vec![
            ("ctx_play", "play"),
            (
                if game.favorite {
                    "game_favorite_remove"
                } else {
                    "game_favorite"
                },
                "favorite",
            ),
            ("game_menu", "menu"),
            ("game_back", "back"),
        ]
    }

    pub(super) fn handle_game_screen_nav(&mut self, nav: Nav) {
        let Some(screen) = &self.game_screen else {
            return;
        };
        let focus = screen.focus;
        match nav {
            Nav::Up | Nav::Left => {
                if focus > 0 {
                    if let Some(screen) = &mut self.game_screen {
                        screen.focus = focus - 1;
                    }
                    self.feedback(UiSound::Move);
                } else {
                    self.vibrate_pattern(VibratePattern::RowEdge);
                }
            }
            Nav::Down | Nav::Right => {
                if focus < 3 {
                    if let Some(screen) = &mut self.game_screen {
                        screen.focus = focus + 1;
                    }
                    self.feedback(UiSound::Move);
                } else {
                    self.vibrate_pattern(VibratePattern::RowEdge);
                }
            }
            Nav::Confirm => match focus {
                0 => {
                    self.game_screen = None;
                    self.launch_selected();
                }
                1 => {
                    self.toggle_favorite_selected();
                }
                2 => self.open_context(),
                _ => self.close_game_screen(),
            },
            Nav::Context => self.open_context(),
            Nav::Back => self.close_game_screen(),
            _ => {}
        }
    }

    pub(super) fn draw_game_screen(&mut self, ctx: &egui::Context) {
        let Some(screen_state) = &self.game_screen else {
            return;
        };
        let focus = screen_state.focus;
        let Some(game) = self
            .lib
            .library()
            .games
            .iter()
            .find(|g| g.id == screen_state.game_id)
            .cloned()
        else {
            self.game_screen = None;
            return;
        };
        let screen = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("game_screen"),
        ));
        // Размытый фон игры + вуаль темы.
        self.draw_overlay_backdrop(&painter, screen, ScreenKind::Game, 150);

        let progress = self.transition_progress(ScreenKind::Game);
        let slide = (1.0 - progress) * 60.0;
        let left = screen.left() + 96.0;
        let top = screen.top() + 110.0 + slide;

        // Обложка слева.
        let cover_rect = Rect::from_min_size(Pos2::new(left, top), Vec2::new(300.0, 450.0));
        painter.rect_filled(
            cover_rect.translate(Vec2::new(0.0, 16.0)),
            CornerRadius::same(22),
            alpha(Color32::BLACK, 150),
        );
        let tex = self.texture_for(&game.id, game.cover.as_ref());
        match tex {
            Some(tex) => draw_rounded_image(&painter, cover_rect, 22.0, &tex, Color32::WHITE),
            None => self.draw_cover_placeholder(&painter, cover_rect, &game, true),
        }
        draw_source_badge(
            &painter,
            Pos2::new(cover_rect.left() + 34.0, cover_rect.top() + 34.0),
            20.0,
            &game.source,
            self.theme,
        );
        if game.favorite {
            painter.circle_filled(
                Pos2::new(cover_rect.right() - 34.0, cover_rect.top() + 34.0),
                20.0,
                alpha(self.theme.scrim, 165),
            );
            painter.text(
                Pos2::new(cover_rect.right() - 34.0, cover_rect.top() + 35.0),
                Align2::CENTER_CENTER,
                "★",
                semibold(20.0),
                self.theme.warning,
            );
        }

        // Правая колонка: название, мета, статистика, действия.
        let x = left + 360.0;
        let max_w = screen.right() - x - 96.0;
        let mut y = top;
        // Подложка под весь текстовый блок — читаемость на арте.
        let panel = Rect::from_min_size(
            Pos2::new(x - 28.0, y - 24.0),
            Vec2::new(max_w + 56.0, 640.0_f32.min(screen.height() - 220.0)),
        );
        painter.rect_filled(
            panel,
            CornerRadius::same(28),
            alpha(self.theme.surface, 225),
        );
        painter.rect_stroke(
            panel,
            CornerRadius::same(28),
            Stroke::new(1.0_f32, alpha(self.theme.ink, 36)),
            egui::StrokeKind::Inside,
        );

        let title = ellipsize(
            &painter,
            &game.title,
            extrabold(type_scale::TITLE + 16.0),
            self.theme.ink,
            max_w,
        );
        painter.text(
            Pos2::new(x, y + 30.0),
            Align2::LEFT_CENTER,
            title,
            extrabold(type_scale::TITLE + 16.0),
            self.theme.ink,
        );
        y += 78.0;
        let mut meta = vec![source_label(self.lang(), &game.source).to_string()];
        if let Some(genres) = self.art.backdrop(&game.id).map(|b| b.genres.clone()) {
            meta.extend(genres);
        }
        if let Some(size) = game.size_on_disk {
            meta.push(format!(
                "{}: {:.1} {}",
                self.t("size"),
                size as f64 / 1_073_741_824.0,
                self.t("gb")
            ));
        }
        painter.text(
            Pos2::new(x, y),
            Align2::LEFT_CENTER,
            ellipsize(
                &painter,
                &meta.join("  ·  "),
                semibold(type_scale::BODY_SMALL),
                self.theme.muted,
                max_w,
            ),
            semibold(type_scale::BODY_SMALL),
            self.theme.muted,
        );
        y += 34.0;
        if let Some(desc) = self
            .art
            .backdrop(&game.id)
            .and_then(|b| b.description.clone())
        {
            let galley = painter.layout(desc, font(type_scale::BODY), self.theme.muted, max_w);
            let lines = galley.rows.len().min(3);
            let height = galley.size().y / galley.rows.len().max(1) as f32 * lines as f32;
            let clipped = painter.with_clip_rect(Rect::from_min_size(
                Pos2::new(x, y),
                Vec2::new(max_w, height + 4.0),
            ));
            clipped.galley(Pos2::new(x, y), galley, self.theme.muted);
            y += height + 22.0;
        }

        // Статистика строками с табличными цифрами.
        let lang = self.lang();
        let stat = |painter: &egui::Painter, y: f32, label: String, value: String| {
            painter.text(
                Pos2::new(x, y),
                Align2::LEFT_CENTER,
                label,
                font(type_scale::BODY_SMALL),
                self.theme.muted,
            );
            painter.text(
                Pos2::new(x + max_w, y),
                Align2::RIGHT_CENTER,
                value,
                tabular(type_scale::BODY),
                self.theme.ink,
            );
        };
        // Достижения + полоса прогресса.
        match (
            game.extra.achievements_unlocked,
            game.extra.achievements_total,
            game.extra.achievements_percent(),
        ) {
            (Some(done), Some(total), Some(pct)) => {
                stat(
                    &painter,
                    y,
                    self.t("game_achievements").to_string(),
                    format!("{done}/{total} · {pct}%"),
                );
                y += 24.0;
                let bar = Rect::from_min_size(Pos2::new(x, y), Vec2::new(max_w, 8.0));
                painter.rect_filled(bar, CornerRadius::same(4), alpha(self.theme.ink, 40));
                painter.rect_filled(
                    Rect::from_min_size(bar.min, Vec2::new(max_w * pct as f32 / 100.0, 8.0)),
                    CornerRadius::same(4),
                    self.theme.accent,
                );
                y += 30.0;
            }
            _ => {
                stat(
                    &painter,
                    y,
                    self.t("game_achievements").to_string(),
                    self.t("game_achievements_none").to_string(),
                );
                y += 36.0;
            }
        }
        // Часы за неделю — честно, если истории сессий нет.
        match game.playtime_last_week(now_unix()) {
            Some(secs) => stat(
                &painter,
                y,
                self.t("game_week").to_string(),
                format_playtime(lang, secs),
            ),
            None => stat(
                &painter,
                y,
                self.t("game_week").to_string(),
                self.t("game_week_none").to_string(),
            ),
        }
        y += 36.0;
        if game.playtime_secs > 60 {
            stat(
                &painter,
                y,
                self.t("playtime").to_string(),
                format_playtime(lang, game.playtime_secs),
            );
            y += 36.0;
        }
        stat(
            &painter,
            y,
            self.t("game_last_played").to_string(),
            match game.last_played {
                Some(last) => format_last_played(lang, last),
                None => self.t("never_played").to_string(),
            },
        );
        y += 36.0;
        if game.launch_count > 0 {
            stat(
                &painter,
                y,
                self.tf("game_launches", &[("n", "")])
                    .trim_end()
                    .to_string(),
                game.launch_count.to_string(),
            );
            y += 36.0;
        }
        // Друзья / облако / обновление / новости — только реальные данные.
        let mut notes: Vec<String> = Vec::new();
        if let Some(friends) = game.extra.friends_online.filter(|&n| n > 0) {
            notes.push(self.tf("game_friends", &[("n", &friends.to_string())]));
        }
        if let Some(sync) = game.extra.cloud_last_sync {
            notes.push(self.tf("game_cloud", &[("when", &format_last_played(lang, sync))]));
        } else if let Some(status) = &game.extra.cloud_status {
            notes.push(self.tf("game_cloud", &[("when", status)]));
        }
        if let Some(bytes) = game.extra.update_bytes {
            notes.push(self.tf(
                "game_update",
                &[("size", &crate::cache::format_bytes(bytes))],
            ));
        } else if game.extra.install_incomplete {
            notes.push(self.t("game_install_incomplete").to_string());
        }
        if let Some(news) = &game.extra.news_title {
            notes.push(self.tf("game_news", &[("title", news)]));
        }
        for note in notes {
            painter.text(
                Pos2::new(x, y),
                Align2::LEFT_CENTER,
                ellipsize(
                    &painter,
                    &note,
                    semibold(type_scale::BODY_SMALL),
                    self.theme.accent,
                    max_w,
                ),
                semibold(type_scale::BODY_SMALL),
                self.theme.accent,
            );
            y += 30.0;
        }

        // Действия.
        y += 14.0;
        let actions = self.game_screen_actions(&game);
        let mut clicked: Option<usize> = None;
        for (i, (label_key, _)) in actions.iter().enumerate() {
            let btn = Rect::from_min_size(
                Pos2::new(x, y + i as f32 * 68.0),
                Vec2::new(420.0_f32.min(max_w), 58.0),
            );
            let focused = focus == i;
            let (hovered, click) = ctx.input(|input| {
                let hovered = input
                    .pointer
                    .latest_pos()
                    .map(|pos| btn.contains(pos))
                    .unwrap_or(false);
                (hovered, hovered && input.pointer.primary_clicked())
            });
            if hovered && self.mouse_moved {
                if let Some(screen_state) = &mut self.game_screen {
                    screen_state.focus = i;
                }
            }
            if click {
                clicked = Some(i);
            }
            if focused {
                painter.rect_stroke(
                    btn.expand(3.5),
                    CornerRadius::same(32),
                    Stroke::new(2.5_f32, self.theme.accent),
                    egui::StrokeKind::Outside,
                );
            }
            painter.rect_filled(
                btn,
                CornerRadius::same(29),
                if focused {
                    self.theme.focus_fill
                } else {
                    alpha(self.theme.scrim, 150)
                },
            );
            let glyph = match i {
                0 => "▶",
                1 => "★",
                2 => "≡",
                _ => "←",
            };
            let color = if focused {
                self.theme.on_focus
            } else {
                self.theme.ink
            };
            painter.text(
                Pos2::new(btn.left() + 34.0, btn.center().y),
                Align2::CENTER_CENTER,
                glyph,
                semibold(19.0),
                if i == 1 && game.favorite && !focused {
                    self.theme.warning
                } else {
                    color
                },
            );
            painter.text(
                Pos2::new(btn.left() + 64.0, btn.center().y),
                Align2::LEFT_CENTER,
                self.t(label_key),
                semibold(type_scale::BODY),
                color,
            );
            if focused {
                draw_button_badge_styled(
                    &painter,
                    Pos2::new(btn.right() - 38.0, btn.center().y),
                    15.0,
                    self.pads.kind,
                    bound_button(self.lib.settings(), "confirm"),
                    "Enter",
                    true,
                    self.theme,
                );
            }
        }
        if let Some(index) = clicked {
            if let Some(screen_state) = &mut self.game_screen {
                screen_state.focus = index;
            }
            self.handle_game_screen_nav(Nav::Confirm);
        }
    }
}
