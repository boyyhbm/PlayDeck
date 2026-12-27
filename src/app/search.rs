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
        // Полноэкранная сцена, как диалоги: библиотека не просвечивает.
        painter.rect_filled(screen, CornerRadius::ZERO, self.theme.bg);
        self.draw_overlay_backdrop(&painter, screen, ScreenKind::Menu, 205);

        let card_w = 600.0_f32.min(screen.width() - 64.0);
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
            .layout_no_wrap(
                shown_title.clone(),
                extrabold(type_scale::HEADING),
                self.theme.ink,
            )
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
            extrabold(type_scale::HEADING),
            self.theme.ink,
        );
        painter.text(
            Pos2::new(card.left() + 36.0, card.top() + 82.0),
            Align2::LEFT_CENTER,
            source_label(self.lang(), &game.source),
            font(type_scale::CAPTION),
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
                .layout_no_wrap(shown.clone(), font(type_scale::CAPTION), self.theme.muted)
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
                font(type_scale::CAPTION),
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
                ContextItem::Collection => self.t("ctx_collection"),
                ContextItem::Tag => self.t("ctx_tag"),
                ContextItem::Wishlist => self.t("ctx_wishlist"),
                ContextItem::PinApp => {
                    if game.is_app {
                        self.t("ctx_unpin_app")
                    } else {
                        self.t("ctx_pin_app")
                    }
                }
                ContextItem::SaveBackup => self.t("ctx_save_backup"),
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
                painter.rect_filled(
                    btn.translate(Vec2::new(0.0, 5.0)),
                    CornerRadius::same(16),
                    alpha(Color32::BLACK, 100),
                );
                focus_ring(&painter, btn, 16, self.theme);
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
                ContextItem::Collection => "▦",
                ContextItem::Tag => "#",
                ContextItem::Wishlist => "♥",
                ContextItem::PinApp => "⬢",
                ContextItem::SaveBackup => "⛨",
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
                semibold(type_scale::BODY),
                if *item == ContextItem::Favorite && game.favorite {
                    self.theme.favorite
                } else {
                    text_color
                },
            );
            painter.text(
                Pos2::new(btn.left() + 62.0, btn.center().y),
                Align2::LEFT_CENTER,
                label,
                semibold(type_scale::BODY),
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
            self.search_results(&buffer)
        } else {
            Vec::new()
        };
        let screen = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("keyboard"),
        ));
        // Полноэкранная сцена: непрозрачный фон перекрывает и ряды
        // библиотеки, и её панель подсказок — подсказки только одни,
        // внизу этой сцены.
        painter.rect_filled(screen, CornerRadius::ZERO, self.theme.bg);
        self.draw_overlay_backdrop(&painter, screen, ScreenKind::Search, 212);
        let progress = self.transition_progress(ScreenKind::Search);
        let slide = (1.0 - progress) * 36.0;
        let card_w = 1180.0_f32.min(screen.width() - 96.0).max(640.0);
        let card = Rect::from_min_size(
            Pos2::new(
                screen.center().x - card_w / 2.0,
                screen.top() + 48.0 + slide,
            ),
            Vec2::new(card_w, (screen.height() - 96.0).max(520.0)),
        );
        painter.text(
            Pos2::new(card.left(), card.top() + 28.0),
            Align2::LEFT_CENTER,
            match &mode {
                KbMode::Search => self.t("search_title"),
                KbMode::Rename(_) => self.t("rename_title"),
                KbMode::NewProfile => self.t("new_profile"),
                KbMode::ProfileRename(_) => self.t("profile_name"),
                KbMode::SettingsSearch => self.t("settings_search"),
                KbMode::NewCollection => self.t("collection_name"),
                KbMode::RenameCollection(_) => self.t("collection_name"),
                KbMode::AddTag(_) => self.t("tag_new"),
                KbMode::WishlistAppId => self.t("wishlist_appid_title"),
                KbMode::AppUrl => self.t("apps_url_title"),
                KbMode::ParentalPin | KbMode::ParentalUnlock => self.t("parental_pin_title"),
                KbMode::DiscordAppId => self.t("discord_id_title"),
            },
            extrabold(type_scale::TITLE),
            self.theme.ink,
        );
        // Поле ввода с курсором.
        let field = Rect::from_min_size(
            Pos2::new(card.left(), card.top() + 64.0),
            Vec2::new(card_w, 62.0),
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
            semibold(type_scale::SUBHEADING),
            if buffer.is_empty() {
                self.theme.muted
            } else {
                self.theme.ink
            },
        );

        // Клавиши компактнее в поиске: первый ряд результатов
        // виден целиком без «сгиба» и на 900p.
        let keys_top = card.top() + 142.0;
        let key_h = if is_search { 48.0 } else { 56.0 };
        let key_gap = 8.0;
        let mut clicked_key: Option<(usize, usize)> = None;
        for (row_idx, row) in layout.iter().enumerate() {
            let is_actions = row_idx + 1 == layout.len();
            let available = card_w;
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
                    painter.rect_filled(
                        btn.translate(Vec2::new(0.0, 5.0)),
                        CornerRadius::same(12),
                        alpha(Color32::BLACK, 100),
                    );
                    focus_ring(&painter, btn, 12, self.theme);
                }
                painter.rect_filled(
                    btn,
                    CornerRadius::same(12),
                    if focused {
                        self.theme.focus_fill
                    } else {
                        alpha(self.theme.ink, 24)
                    },
                );
                painter.text(
                    btn.center(),
                    Align2::CENTER_CENTER,
                    label,
                    semibold(if is_actions {
                        type_scale::BODY
                    } else {
                        type_scale::SUBHEADING
                    }),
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

        // Результаты поиска: сетка карточек нормального размера
        // (как в библиотеке), а не одна огромная карточка или лента
        // миниатюр. Навигация линейная ←/→, сетка листается за фокусом.
        if is_search {
            let results_y = keys_top + layout.len() as f32 * (key_h + key_gap) + 24.0;
            painter.text(
                Pos2::new(card.left(), results_y),
                Align2::LEFT_CENTER,
                self.t("row_search"),
                extrabold(type_scale::SUBHEADING),
                self.theme.ink,
            );
            if !buffer.is_empty() {
                painter.text(
                    Pos2::new(card.right(), results_y),
                    Align2::RIGHT_CENTER,
                    self.tf("search_found", &[("n", &results.len().to_string())]),
                    tabular(type_scale::BODY_SMALL),
                    self.theme.muted,
                );
            }
            if results.is_empty() {
                painter.text(
                    Pos2::new(card.left(), results_y + 48.0),
                    Align2::LEFT_CENTER,
                    self.t("search_empty"),
                    font(type_scale::BODY),
                    self.theme.muted,
                );
            } else {
                let gap_r = 16.0;
                let grid_top = results_y + 28.0;
                let grid_h = (card.bottom() - 64.0 - grid_top).max(150.0);
                let rows_visible = if grid_h >= 380.0 { 2 } else { 1 };
                let card_h_r = ((grid_h - (rows_visible as f32 - 1.0) * gap_r)
                    / rows_visible as f32)
                    .clamp(140.0, 195.0);
                let card_w_r = card_h_r * 0.72;
                // Справа резерв под индикатор прокрутки.
                let cols = ((((card_w - 20.0) + gap_r) / (card_w_r + gap_r)) as usize).max(1);
                if let Some(kb) = &mut self.keyboard {
                    kb.result_cols = cols;
                }
                let focus_row = result_focus / cols;
                let start_row = focus_row.saturating_sub(rows_visible - 1);
                let start = start_row * cols;
                let visible = cols * rows_visible;
                let mut clicked_result: Option<usize> = None;
                for (slot, &game_idx) in results.iter().enumerate().skip(start).take(visible) {
                    let col = (slot - start) % cols;
                    let row = (slot - start) / cols;
                    let rect_r = Rect::from_min_size(
                        Pos2::new(
                            card.left() + col as f32 * (card_w_r + gap_r),
                            grid_top + row as f32 * (card_h_r + gap_r),
                        ),
                        Vec2::new(card_w_r, card_h_r),
                    );
                    let focused = in_results && result_focus == slot;
                    let lift = if focused { 8.0 } else { 0.0 };
                    let rect_r = rect_r.translate(Vec2::new(0.0, -lift));
                    let (game_id, cover, title) = {
                        let game = &self.lib.library().games[game_idx];
                        (game.id.clone(), game.cover.clone(), game.title.clone())
                    };
                    painter.rect_filled(
                        rect_r.translate(Vec2::new(0.0, 10.0)),
                        CornerRadius::same(14),
                        alpha(Color32::BLACK, 130),
                    );
                    if focused {
                        focus_ring(&painter, rect_r, 14, self.theme);
                    }
                    let tex = self.texture_for(&game_id, cover.as_ref());
                    let has_tex = tex.is_some();
                    match tex {
                        Some(tex) => {
                            draw_rounded_image(&painter, rect_r, 14.0, &tex, Color32::WHITE)
                        }
                        None => {
                            let game = &self.lib.library().games[game_idx];
                            self.draw_cover_placeholder(&painter, rect_r, game, false);
                        }
                    }
                    let clipped = painter.with_clip_rect(rect_r);
                    if has_tex {
                        clipped.text(
                            Pos2::new(rect_r.left() + 10.0, rect_r.bottom() - 16.0),
                            Align2::LEFT_CENTER,
                            ellipsize(
                                &painter,
                                &title,
                                semibold(type_scale::MICRO),
                                self.theme.ink,
                                card_w_r - 20.0,
                            ),
                            semibold(type_scale::MICRO),
                            self.theme.ink,
                        );
                    }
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
                // Индикатор прокрутки результатов.
                let total_rows = results.len().div_ceil(cols.max(1));
                if total_rows > rows_visible {
                    let track = Rect::from_min_size(
                        Pos2::new(card.right() - 6.0, grid_top),
                        Vec2::new(5.0, grid_h),
                    );
                    painter.rect_filled(track, CornerRadius::same(3), alpha(self.theme.ink, 42));
                    let thumb_h = (grid_h * rows_visible as f32 / total_rows as f32).max(36.0);
                    let max_start = (total_rows - rows_visible) as f32;
                    let thumb_y = track.top()
                        + (track.height() - thumb_h)
                            * (start_row as f32 / max_start.max(1.0)).clamp(0.0, 1.0);
                    painter.rect_filled(
                        Rect::from_min_size(
                            Pos2::new(track.left(), thumb_y),
                            Vec2::new(5.0, thumb_h),
                        ),
                        CornerRadius::same(3),
                        self.theme.accent,
                    );
                }
            }
        }

        // Одна панель подсказок внизу сцены.
        let hint_y = card.bottom() - 26.0;
        let mut x = card.left();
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
                .layout_no_wrap(
                    label.to_string(),
                    font(type_scale::CAPTION),
                    self.theme.muted,
                )
                .size()
                .x;
            painter.text(
                Pos2::new(x + bw + 8.0, hint_y),
                Align2::LEFT_CENTER,
                label,
                font(type_scale::CAPTION),
                self.theme.muted,
            );
            x += bw + 8.0 + label_w + 28.0;
        }
        // Физическая клавиатура тоже печатает — честная подсказка
        // в той же панели, а не второй панелью поверх.
        painter.text(
            Pos2::new(card.right(), hint_y),
            Align2::RIGHT_CENTER,
            format!("⌨  {}", self.t("search_physical_hint")),
            font(type_scale::CAPTION),
            self.theme.muted,
        );
    }
}
