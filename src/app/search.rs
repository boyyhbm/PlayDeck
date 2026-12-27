use super::*;

impl PlayDeck {
    /// Контекстное меню игры: играть, избранное, переименовать,
    /// обложка, папка, убрать. Навигация геймпадом и мышью.
    pub(super) fn draw_context_menu(&mut self, ctx: &egui::Context) {
        let Some(menu) = &self.context_menu else {
            return;
        };
        let focus = menu.focus;
        let Some(game) = self.lib.library().games.get(self.selected).cloned() else {
            self.context_menu = None;
            return;
        };
        let items = self.context_items(&game);
        let screen = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("context_menu"),
        ));
        self.draw_overlay_backdrop(&painter, screen, ScreenKind::Menu, 165);

        let card_w = 520.0_f32.min(screen.width() - 48.0);
        let item_h = 62.0;
        let card_h = 154.0 + items.len() as f32 * (item_h + 8.0) + 24.0;
        let card = self.transition_rect(
            ScreenKind::Menu,
            Rect::from_center_size(screen.center(), Vec2::new(card_w, card_h)),
        );
        painter.rect_filled(
            card.translate(Vec2::new(0.0, 14.0)),
            CornerRadius::same(28),
            alpha(Color32::BLACK, 150),
        );
        painter.rect_filled(card, CornerRadius::same(28), self.theme.surface);
        painter.rect_stroke(
            card,
            CornerRadius::same(28),
            Stroke::new(1.0_f32, alpha(self.theme.ink, 52)),
            egui::StrokeKind::Inside,
        );
        // Заголовок: название (ужимается) и источник.
        let mut shown_title = game.title.clone();
        while painter
            .layout_no_wrap(shown_title.clone(), extrabold(28.0), self.theme.ink)
            .size()
            .x
            > card_w - 72.0
            && shown_title.chars().count() > 4
        {
            shown_title = truncate(&shown_title, shown_title.chars().count() - 1);
        }
        painter.text(
            Pos2::new(card.left() + 36.0, card.top() + 46.0),
            Align2::LEFT_CENTER,
            shown_title,
            extrabold(28.0),
            self.theme.ink,
        );
        painter.text(
            Pos2::new(card.left() + 36.0, card.top() + 82.0),
            Align2::LEFT_CENTER,
            source_label(self.lang(), &game.source),
            font(15.0),
            self.theme.muted,
        );
        // Полный путь запуска — видно, что именно откроется
        // (безопасность запуска), плюс параметры запуска источника.
        let detail = game
            .target
            .clone()
            .or_else(|| game.launch_uri.clone())
            .map(|target| match &game.extra.launch_options {
                Some(options) => format!("{target}  {options}"),
                None => target,
            });
        if let Some(detail) = detail {
            let mut shown = detail;
            while painter
                .layout_no_wrap(shown.clone(), font(13.5), self.theme.muted)
                .size()
                .x
                > card_w - 72.0
                && shown.chars().count() > 8
            {
                // Ужимаем середину пути, начало и имя файла важнее.
                let chars: Vec<char> = shown.chars().collect();
                let keep = chars.len() / 2;
                shown = format!(
                    "{}…{}",
                    chars[..keep / 2].iter().collect::<String>(),
                    chars[chars.len() - keep / 2..].iter().collect::<String>()
                );
            }
            painter.text(
                Pos2::new(card.left() + 36.0, card.top() + 104.0),
                Align2::LEFT_CENTER,
                shown,
                font(13.5),
                alpha(self.theme.muted, 200),
            );
        }

        let mut activate: Option<ContextItem> = None;
        for (i, item) in items.iter().enumerate() {
            let label = match item {
                ContextItem::Play => self.t("ctx_play"),
                ContextItem::Favorite => {
                    if game.favorite {
                        self.t("ctx_favorite_remove")
                    } else {
                        self.t("ctx_favorite_add")
                    }
                }
                ContextItem::Rename => self.t("ctx_rename"),
                ContextItem::Cover => self.t("ctx_cover"),
                ContextItem::Folder => self.t("ctx_folder"),
                ContextItem::Remove => self.t("ctx_remove"),
            };
            let btn = Rect::from_min_size(
                Pos2::new(
                    card.left() + 28.0,
                    card.top() + 134.0 + i as f32 * (item_h + 8.0),
                ),
                Vec2::new(card_w - 56.0, item_h),
            );
            let focused = focus == i;
            let (hovered, clicked) = ctx.input(|input| {
                let hovered = input
                    .pointer
                    .latest_pos()
                    .map(|pos| btn.contains(pos))
                    .unwrap_or(false);
                (hovered, hovered && input.pointer.primary_clicked())
            });
            if hovered && self.mouse_moved && self.last_input_kind == InputKind::Mouse {
                if let Some(menu) = &mut self.context_menu {
                    menu.focus = i;
                }
            }
            if focused {
                painter.rect_stroke(
                    btn.expand(3.0),
                    CornerRadius::same(19),
                    Stroke::new(2.5_f32, self.theme.ink),
                    egui::StrokeKind::Outside,
                );
            }
            painter.rect_filled(
                btn,
                CornerRadius::same(16),
                if focused {
                    self.theme.focus_fill
                } else {
                    alpha(self.theme.ink, 24)
                },
            );
            let glyph = match item {
                ContextItem::Play => "▶",
                ContextItem::Favorite => "★",
                ContextItem::Rename => "Aa",
                ContextItem::Cover => "◐",
                ContextItem::Folder => "≡",
                ContextItem::Remove => "×",
            };
            let text_color = if focused {
                self.theme.on_focus
            } else if *item == ContextItem::Remove {
                self.theme.danger
            } else {
                self.theme.ink
            };
            painter.text(
                Pos2::new(btn.left() + 30.0, btn.center().y),
                Align2::CENTER_CENTER,
                glyph,
                semibold(19.0),
                if *item == ContextItem::Favorite && game.favorite {
                    self.theme.warning
                } else {
                    text_color
                },
            );
            painter.text(
                Pos2::new(btn.left() + 62.0, btn.center().y),
                Align2::LEFT_CENTER,
                label,
                semibold(18.0),
                text_color,
            );
            if focused {
                draw_button_badge_styled(
                    &painter,
                    Pos2::new(btn.right() - 36.0, btn.center().y),
                    14.0,
                    self.pads.kind,
                    bound_button(self.lib.settings(), "confirm"),
                    "Enter",
                    true,
                    self.theme,
                );
            }
            if clicked {
                activate = Some(*item);
            }
        }
        if let Some(item) = activate {
            self.activate_context_item(item);
        }
    }

    /// Экранная клавиатура поиска/переименования + результаты поиска.
    pub(super) fn draw_keyboard(&mut self, ctx: &egui::Context) {
        let Some(kb) = &self.keyboard else {
            return;
        };
        let (mode, buffer, layout_ru, focus_row, focus_col, in_results, result_focus) = (
            kb.mode.clone(),
            kb.buffer.clone(),
            kb.layout_ru,
            kb.focus_row,
            kb.focus_col,
            kb.in_results,
            kb.result_focus,
        );
        let layout = self.kb_layout(layout_ru);
        let is_search = mode == KbMode::Search;
        let results = if is_search {
            search_indices(&self.lib.library().games, &buffer)
        } else {
            Vec::new()
        };
        let screen = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("keyboard"),
        ));
        self.draw_overlay_backdrop(&painter, screen, ScreenKind::Search, 190);

        let card_w = 980.0_f32.min(screen.width() - 64.0);
        let card_h = (if is_search { 760.0_f32 } else { 580.0 }).min(screen.height() - 48.0);
        let card = self.transition_rect(
            ScreenKind::Search,
            Rect::from_center_size(screen.center(), Vec2::new(card_w, card_h)),
        );
        painter.rect_filled(
            card.translate(Vec2::new(0.0, 14.0)),
            CornerRadius::same(28),
            alpha(Color32::BLACK, 150),
        );
        painter.rect_filled(card, CornerRadius::same(28), self.theme.surface);
        painter.rect_stroke(
            card,
            CornerRadius::same(28),
            Stroke::new(1.0_f32, alpha(self.theme.ink, 52)),
            egui::StrokeKind::Inside,
        );
        painter.text(
            Pos2::new(card.left() + 40.0, card.top() + 44.0),
            Align2::LEFT_CENTER,
            match &mode {
                KbMode::Search => self.t("search_title"),
                KbMode::Rename(_) => self.t("rename_title"),
                KbMode::NewProfile => self.t("new_profile"),
                KbMode::ProfileRename(_) => self.t("profile_name"),
                KbMode::SettingsSearch => self.t("settings_search"),
            },
            extrabold(30.0),
            self.theme.ink,
        );
        // Поле ввода с курсором.
        let field = Rect::from_min_size(
            Pos2::new(card.left() + 40.0, card.top() + 76.0),
            Vec2::new(card_w - 80.0, 58.0),
        );
        painter.rect_filled(field, CornerRadius::same(16), alpha(self.theme.ink, 18));
        painter.rect_stroke(
            field,
            CornerRadius::same(16),
            Stroke::new(1.5_f32, alpha(self.theme.accent, 200)),
            egui::StrokeKind::Inside,
        );
        let shown = if buffer.is_empty() {
            self.t("search_hint").to_string()
        } else {
            format!("{buffer}|")
        };
        let clipped = painter.with_clip_rect(field.shrink(6.0));
        clipped.text(
            Pos2::new(field.left() + 20.0, field.center().y),
            Align2::LEFT_CENTER,
            shown,
            semibold(22.0),
            if buffer.is_empty() {
                self.theme.muted
            } else {
                self.theme.ink
            },
        );

        // Клавиши.
        let keys_top = card.top() + 156.0;
        let key_gap = 8.0;
        let mut clicked_key: Option<(usize, usize)> = None;
        for (row_idx, row) in layout.iter().enumerate() {
            let is_actions = row_idx + 1 == layout.len();
            let key_h = 56.0;
            let available = card_w - 80.0;
            let widest = layout.iter().map(|r| r.len()).max().unwrap_or(10) as f32;
            let key_w = if is_actions {
                (available - key_gap * (row.len() as f32 - 1.0)) / row.len() as f32
            } else {
                (available - key_gap * (widest - 1.0)) / widest
            };
            let row_w = row.len() as f32 * key_w + (row.len() as f32 - 1.0) * key_gap;
            let start_x = card.center().x - row_w / 2.0;
            for (col_idx, label) in row.iter().enumerate() {
                let btn = Rect::from_min_size(
                    Pos2::new(
                        start_x + col_idx as f32 * (key_w + key_gap),
                        keys_top + row_idx as f32 * (key_h + key_gap),
                    ),
                    Vec2::new(key_w, key_h),
                );
                let focused = !in_results && focus_row == row_idx && focus_col == col_idx;
                let (hovered, clicked) = ctx.input(|input| {
                    let hovered = input
                        .pointer
                        .latest_pos()
                        .map(|pos| btn.contains(pos))
                        .unwrap_or(false);
                    (hovered, hovered && input.pointer.primary_clicked())
                });
                if hovered && self.mouse_moved && self.last_input_kind == InputKind::Mouse {
                    if let Some(kb) = &mut self.keyboard {
                        kb.focus_row = row_idx;
                        kb.focus_col = col_idx;
                        kb.in_results = false;
                    }
                }
                if clicked {
                    clicked_key = Some((row_idx, col_idx));
                }
                if focused {
                    painter.rect_stroke(
                        btn.expand(3.0),
                        CornerRadius::same(15),
                        Stroke::new(2.5_f32, self.theme.ink),
                        egui::StrokeKind::Outside,
                    );
                }
                painter.rect_filled(
                    btn,
                    CornerRadius::same(12),
                    if focused {
                        Color32::WHITE
                    } else {
                        alpha(self.theme.ink, 24)
                    },
                );
                painter.text(
                    btn.center(),
                    Align2::CENTER_CENTER,
                    label,
                    semibold(if is_actions { 16.5 } else { 21.0 }),
                    if focused {
                        self.theme.on_focus
                    } else {
                        self.theme.ink
                    },
                );
            }
        }
        if let Some((row_idx, col_idx)) = clicked_key {
            if let Some(kb) = &mut self.keyboard {
                kb.focus_row = row_idx;
                kb.focus_col = col_idx;
                kb.in_results = false;
            }
            self.handle_keyboard_nav(Nav::Confirm);
            return;
        }

        // Результаты поиска: горизонтальная лента карточек-миниатюр.
        if is_search {
            let results_y = keys_top + layout.len() as f32 * 64.0 + 26.0;
            painter.text(
                Pos2::new(card.left() + 40.0, results_y),
                Align2::LEFT_CENTER,
                self.t("row_search"),
                extrabold(19.0),
                self.theme.ink,
            );
            if results.is_empty() {
                painter.text(
                    Pos2::new(card.left() + 40.0, results_y + 44.0),
                    Align2::LEFT_CENTER,
                    self.t("search_empty"),
                    font(17.0),
                    self.theme.muted,
                );
            } else {
                let card_w_r = 104.0;
                let card_h_r = 146.0;
                let gap_r = 14.0;
                let visible = ((card_w - 80.0) / (card_w_r + gap_r)) as usize;
                let start = result_focus
                    .saturating_sub(visible / 2)
                    .min(results.len().saturating_sub(visible.max(1)));
                let mut clicked_result: Option<usize> = None;
                for (slot, &game_idx) in results.iter().enumerate().skip(start).take(visible.max(1))
                {
                    let x = card.left() + 40.0 + (slot - start) as f32 * (card_w_r + gap_r);
                    let rect_r = Rect::from_min_size(
                        Pos2::new(x, results_y + 24.0),
                        Vec2::new(card_w_r, card_h_r),
                    );
                    let focused = in_results && result_focus == slot;
                    let (game_id, cover, title) = {
                        let game = &self.lib.library().games[game_idx];
                        (game.id.clone(), game.cover.clone(), game.title.clone())
                    };
                    let tex = self.texture_for(&game_id, cover.as_ref());
                    match tex {
                        Some(tex) => {
                            draw_rounded_image(&painter, rect_r, 12.0, &tex, Color32::WHITE)
                        }
                        None => {
                            let game = self.lib.library().games[game_idx].clone();
                            self.draw_cover_placeholder(&painter, rect_r, &game, false);
                        }
                    }
                    if focused {
                        painter.rect_stroke(
                            rect_r.expand(3.0),
                            CornerRadius::same(15),
                            Stroke::new(2.5_f32, self.theme.ink),
                            egui::StrokeKind::Outside,
                        );
                    }
                    let clipped = painter.with_clip_rect(rect_r);
                    clipped.text(
                        Pos2::new(rect_r.left() + 8.0, rect_r.bottom() - 14.0),
                        Align2::LEFT_CENTER,
                        truncate(&title, 12),
                        semibold(11.5),
                        self.theme.ink,
                    );
                    let (hovered, clicked) = ctx.input(|input| {
                        let hovered = input
                            .pointer
                            .latest_pos()
                            .map(|pos| rect_r.contains(pos))
                            .unwrap_or(false);
                        (hovered, hovered && input.pointer.primary_clicked())
                    });
                    if hovered && self.mouse_moved && self.last_input_kind == InputKind::Mouse {
                        if let Some(kb) = &mut self.keyboard {
                            kb.in_results = true;
                            kb.result_focus = slot;
                        }
                    }
                    if clicked {
                        clicked_result = Some(slot);
                    }
                }
                if let Some(slot) = clicked_result {
                    if let Some(kb) = &mut self.keyboard {
                        kb.in_results = true;
                        kb.result_focus = slot;
                    }
                    self.finish_keyboard();
                    return;
                }
            }
        }

        // Подсказки внизу карточки.
        let hint_y = card.bottom() - 30.0;
        let mut x = card.left() + 40.0;
        for (action, label, key) in [
            ("confirm", self.t("hint_choose"), "Enter"),
            ("alt", self.t("hint_delete"), "Bksp"),
            ("back", self.t("hint_back"), "Esc"),
        ] {
            let bw = badge_width(self.pads.kind, key, 12.0);
            draw_button_badge(
                &painter,
                Pos2::new(x + bw / 2.0, hint_y),
                12.0,
                self.pads.kind,
                bound_button(self.lib.settings(), action),
                key,
                self.theme,
            );
            let label_w = painter
                .layout_no_wrap(label.to_string(), font(14.0), self.theme.muted)
                .size()
                .x;
            painter.text(
                Pos2::new(x + bw + 8.0, hint_y),
                Align2::LEFT_CENTER,
                label,
                font(14.0),
                self.theme.muted,
            );
            x += bw + 8.0 + label_w + 28.0;
        }
    }
}
