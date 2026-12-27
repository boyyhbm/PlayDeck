//! Ряды библиотеки и карточки игр.
use super::super::*;
use super::widgets::*;

impl PlayDeck {
    /// Ряды как на PS5: «Продолжить», «Избранное», источники.
    /// Фокусный ряд — крупные карточки, соседние выглядывают сверху
    /// и снизу; вертикальная прокрутка анимируется за фокусом.
    pub(in crate::app) fn draw_rows(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        accent: Color32,
        dt: f32,
    ) {
        let painter = ui.painter().clone();
        let left = rect.left() + 72.0;
        let rows_top = rect.top() + rect.height() * 0.50;
        let rows_bottom = rect.bottom() - 92.0;
        const CARD_W: f32 = 156.0;
        const CARD_H: f32 = 234.0;
        const GAP: f32 = 20.0;
        const TITLE_H: f32 = 40.0;
        const BLOCK_H: f32 = TITLE_H + CARD_H + 34.0;

        // Анимация вертикальной прокрутки к фокусному ряду.
        let target = self.row_focus as f32;
        let speed = if self.lib.settings().reduce_motion {
            1.0
        } else {
            1.0 - (-dt * 8.0).exp()
        };
        self.rows_scroll += (target - self.rows_scroll) * speed;
        if (target - self.rows_scroll).abs() < 0.002 {
            self.rows_scroll = target;
        }

        // Сводка библиотеки справа от заголовка фокусного ряда.
        let summary = {
            let mut parts = vec![format!("Steam: {}", self.lib.counts().steam)];
            if self.lib.counts().epic > 0 {
                parts.push(format!("Epic: {}", self.lib.counts().epic));
            }
            if self.lib.counts().gog > 0 {
                parts.push(format!("GOG: {}", self.lib.counts().gog));
            }
            if self.lib.counts().xbox > 0 {
                parts.push(format!("Xbox: {}", self.lib.counts().xbox));
            }
            parts.push(format!(
                "{}: {}",
                self.t("row_local"),
                self.lib.counts().local
            ));
            parts.push(format!(
                "{}: {}",
                self.t("row_browser"),
                self.lib.counts().browser
            ));
            parts.join("  ·  ")
        };
        let summary_w = painter
            .layout_no_wrap(
                summary.clone(),
                tabular(type_scale::CAPTION + 1.0),
                self.theme.muted,
            )
            .size()
            .x;
        text_backdrop(
            &painter,
            Rect::from_min_size(
                Pos2::new(rect.right() - 72.0 - summary_w - 18.0, rows_top - 10.0),
                Vec2::new(summary_w + 36.0, 36.0),
            ),
            self.theme,
            110,
        );
        painter.text(
            Pos2::new(rect.right() - 72.0, rows_top + 8.0),
            Align2::RIGHT_CENTER,
            summary,
            tabular(type_scale::CAPTION + 1.0),
            alpha(self.theme.muted, 235),
        );

        // Приоритет последнего ввода явный: ховер выбирает только
        // когда последний ввод — мышь и она реально двигалась.
        let hover_select_allowed = self.mouse_moved
            && self.last_input_kind == InputKind::Mouse
            && self.last_pad_nav.elapsed() > Duration::from_millis(600);
        let clip = painter.with_clip_rect(Rect::from_min_max(
            Pos2::new(rect.left(), rows_top - 6.0),
            Pos2::new(rect.right(), rows_bottom),
        ));

        for row_idx in 0..self.rows.len() {
            let row = self.rows[row_idx].clone();
            let block_y = rows_top + (row_idx as f32 - self.rows_scroll) * BLOCK_H;
            if block_y + BLOCK_H < rows_top - 10.0 || block_y > rows_bottom {
                continue;
            }
            let focused_row = row_idx == self.row_focus;
            let title_alpha = if focused_row { 255 } else { 165 };
            // Подложка под заголовком ряда — читаемость поверх арта.
            let title_w = clip
                .layout_no_wrap(
                    self.t(row.kind.title_key()).to_string(),
                    extrabold(if focused_row { 23.0 } else { 19.0 }),
                    self.theme.ink,
                )
                .size()
                .x;
            text_backdrop(
                &clip,
                Rect::from_min_size(
                    Pos2::new(left - 14.0, block_y - 4.0),
                    Vec2::new(title_w + 28.0, 36.0),
                ),
                self.theme,
                if focused_row { 120 } else { 80 },
            );
            clip.text(
                Pos2::new(left, block_y + 14.0),
                Align2::LEFT_CENTER,
                self.t(row.kind.title_key()),
                extrabold(if focused_row { 23.0 } else { 19.0 }),
                alpha(self.theme.ink, title_alpha),
            );
            if focused_row {
                let col = row
                    .indices
                    .iter()
                    .position(|&i| i == self.selected)
                    .unwrap_or(0);
                clip.text(
                    Pos2::new(
                        left + clip
                            .layout_no_wrap(
                                self.t(row.kind.title_key()).to_string(),
                                extrabold(23.0),
                                self.theme.ink,
                            )
                            .size()
                            .x
                            + 18.0,
                        block_y + 15.0,
                    ),
                    Align2::LEFT_CENTER,
                    format!("{} {} {}", col + 1, self.t("of"), row.indices.len()),
                    semibold(14.5),
                    alpha(self.theme.muted, 215),
                );
            }

            // Горизонтальная прокрутка ряда за выбранной карточкой.
            let col = row
                .indices
                .iter()
                .position(|&i| i == self.selected)
                .unwrap_or_else(|| self.row_cols.get(row.kind.id()).copied().unwrap_or(0));
            let total_w = row.indices.len() as f32 * (CARD_W + GAP) - GAP;
            let max_scroll = (total_w - (rect.width() - left * 2.0 + rect.left() * 2.0)).max(0.0);
            let target_scroll = (col as f32 * (CARD_W + GAP)
                - (rect.width() - 144.0 - CARD_W) * 0.36)
                .clamp(0.0, max_scroll);
            let scroll_entry = self
                .row_scrolls
                .entry(row.kind.id().to_string())
                .or_insert(target_scroll);
            *scroll_entry += (target_scroll - *scroll_entry) * speed;
            if (target_scroll - *scroll_entry).abs() < 0.5 {
                *scroll_entry = target_scroll;
            }
            let scroll = *scroll_entry;

            let cards_y = block_y + TITLE_H;
            for (col_idx, &game_idx) in row.indices.iter().enumerate() {
                let x = left + col_idx as f32 * (CARD_W + GAP) - scroll;
                if x + CARD_W < rect.left() - 40.0 || x > rect.right() + 40.0 {
                    continue;
                }
                let is_selected = focused_row && game_idx == self.selected;
                // Анимация подъёма выбранной карточки.
                let game_id = self.lib.library().games[game_idx].id.clone();
                // Анимация по (ряд, игра): одна игра в нескольких рядах
                // не должна дёргать карточку в соседнем ряду.
                let anim_key = format!("{}:{game_id}", row.kind.id());
                let anim_entry = self.card_anim.entry(anim_key).or_insert(0.0);
                let anim_target = if is_selected { 1.0 } else { 0.0 };
                *anim_entry += (anim_target - *anim_entry)
                    * if self.lib.settings().reduce_motion {
                        1.0
                    } else {
                        1.0 - (-dt * 11.0).exp()
                    };
                let a = smoothstep(*anim_entry);
                let scale = 1.0 + a * 0.13;
                let w = CARD_W * scale;
                let h = CARD_H * scale;
                let card = Rect::from_min_size(
                    Pos2::new(x - (w - CARD_W) / 2.0, cards_y - a * 7.0),
                    Vec2::new(w, h),
                );
                self.draw_card(
                    ui,
                    &clip,
                    card,
                    game_idx,
                    a,
                    accent,
                    hover_select_allowed,
                    row_idx,
                );
            }
        }
        // Подсказка, что ниже/выше есть ещё ряды.
        if self.row_focus + 1 < self.rows.len() {
            let label = format!("↓ {}", self.t("more_rows_below"));
            let w = painter
                .layout_no_wrap(
                    label.clone(),
                    semibold(type_scale::CAPTION),
                    self.theme.muted,
                )
                .size()
                .x;
            let pill = Rect::from_min_size(
                Pos2::new(rect.right() - 72.0 - w - 32.0, rows_bottom - 40.0),
                Vec2::new(w + 32.0, 32.0),
            );
            text_backdrop(&painter, pill, self.theme, 150);
            painter.text(
                pill.center(),
                Align2::CENTER_CENTER,
                label,
                semibold(type_scale::CAPTION),
                self.theme.muted,
            );
        }
    }

    /// Заглушка обложки: паттерн диагональных полос, силуэт
    /// инициала, иконка источника и типографика названия.
    pub(in crate::app) fn draw_cover_placeholder(
        &self,
        painter: &egui::Painter,
        card: Rect,
        game: &Game,
        large: bool,
    ) {
        let (deep, glow, acc) = palette_for(&game.title);
        let clipped = painter.with_clip_rect(card);
        for step in 0..24 {
            let f = step as f32 / 23.0;
            let c = mix(glow, deep, f);
            let y0 = card.top() + card.height() * f;
            let y1 = card.top() + card.height() * (f + 1.0 / 24.0) + 1.0;
            clipped.rect_filled(
                Rect::from_min_max(Pos2::new(card.left(), y0), Pos2::new(card.right(), y1)),
                CornerRadius::ZERO,
                c,
            );
        }
        // Диагональный паттерн.
        let stripe = alpha(acc, 46);
        let mut offset = -card.height();
        while offset < card.width() {
            clipped.line_segment(
                [
                    Pos2::new(card.left() + offset, card.bottom()),
                    Pos2::new(card.left() + offset + card.height() * 0.6, card.top()),
                ],
                Stroke::new(10.0_f32, stripe),
            );
            offset += 44.0;
        }
        clipped.circle_filled(
            Pos2::new(card.right() - 16.0, card.top() + 32.0),
            52.0,
            alpha(acc, 80),
        );
        // Силуэт инициала: контурный крупный знак.
        let initial = game
            .title
            .chars()
            .next()
            .unwrap_or('▶')
            .to_uppercase()
            .to_string();
        let initial_size = if large { 150.0 } else { 84.0 };
        for (dx, dy) in [(2.0, 0.0), (-2.0, 0.0), (0.0, 2.0), (0.0, -2.0)] {
            clipped.text(
                Pos2::new(
                    card.center().x + dx,
                    card.center().y - card.height() * 0.10 + dy,
                ),
                Align2::CENTER_CENTER,
                &initial,
                extrabold(initial_size),
                alpha(acc, 200),
            );
        }
        clipped.text(
            Pos2::new(card.center().x, card.center().y - card.height() * 0.10),
            Align2::CENTER_CENTER,
            &initial,
            extrabold(initial_size),
            alpha(Color32::WHITE, 242),
        );
        // Типографика: название в две строки внизу.
        let title_font = extrabold(if large { 30.0 } else { 19.0 });
        let galley = clipped.layout(
            game.title.clone(),
            title_font,
            Color32::WHITE,
            card.width() - 32.0,
        );
        let lines = galley.rows.len().min(2);
        let height = galley.size().y / galley.rows.len().max(1) as f32 * lines as f32;
        let text_clip = clipped.with_clip_rect(Rect::from_min_size(
            Pos2::new(card.left() + 16.0, card.bottom() - height - 44.0),
            Vec2::new(card.width() - 32.0, height + 4.0),
        ));
        text_clip.galley(
            Pos2::new(card.left() + 16.0, card.bottom() - height - 44.0),
            galley,
            Color32::WHITE,
        );
        clipped.text(
            Pos2::new(card.left() + 16.0, card.bottom() - 22.0),
            Align2::LEFT_CENTER,
            source_label(self.lang(), &game.source),
            semibold(type_scale::MICRO),
            alpha(Color32::WHITE, 215),
        );
    }

    /// Одна карточка игры в ряду.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::app) fn draw_card(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        card: Rect,
        game_idx: usize,
        a: f32,
        accent: Color32,
        hover_select_allowed: bool,
        row_idx: usize,
    ) {
        let radius = 17.0 + a * 4.0;
        let rounding = CornerRadius::same(radius as u8);
        painter.rect_filled(
            card.translate(Vec2::new(0.0, 14.0 + a * 10.0)),
            rounding,
            alpha(Color32::BLACK, 130),
        );
        if a > 0.02 {
            painter.rect_filled(
                card.expand(11.0 * a),
                CornerRadius::same(25),
                alpha(accent, (52.0 * a) as u8),
            );
        }
        let dim = (175.0 + 80.0 * a) as u8;
        let game = self.lib.library().games[game_idx].clone();
        let tex = self.texture_for(&game.id, game.cover.as_ref());
        let selected_card = a > 0.45;
        let has_cover = tex.is_some();
        match tex {
            Some(tex) => {
                draw_rounded_image(
                    painter,
                    card,
                    radius,
                    &tex,
                    Color32::from_rgb(dim, dim, dim),
                );
            }
            None if self.art.is_cover_pending(&game.id) || self.scan.is_pending() => {
                // Скелетон карточки при скане/загрузке обложки:
                // пульсирующая подложка и силуэт названия.
                let pulse = if self.lib.settings().reduce_motion {
                    34
                } else {
                    (34.0
                        + 22.0
                            * (self.started.elapsed().as_secs_f32() * 3.2 + game_idx as f32 * 0.7)
                                .sin()) as u8
                };
                painter.rect_filled(card, rounding, alpha(self.theme.ink, pulse));
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(card.left() + 14.0, card.bottom() - 44.0),
                        Vec2::new(card.width() * 0.62, 14.0),
                    ),
                    CornerRadius::same(7),
                    alpha(self.theme.ink, pulse + 26),
                );
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(card.left() + 14.0, card.bottom() - 24.0),
                        Vec2::new(card.width() * 0.4, 10.0),
                    ),
                    CornerRadius::same(5),
                    alpha(self.theme.ink, pulse + 16),
                );
            }
            None => {
                self.draw_cover_placeholder(painter, card, &game, false);
            }
        }
        // Бейдж источника иконкой вместо текста на каждой карточке.
        draw_source_badge(
            painter,
            Pos2::new(card.left() + 22.0, card.top() + 22.0),
            14.0,
            &game.source,
            self.theme,
        );
        if game.favorite {
            painter.circle_filled(
                Pos2::new(card.right() - 22.0, card.top() + 22.0),
                14.0,
                alpha(self.theme.scrim, 165),
            );
            painter.text(
                Pos2::new(card.right() - 22.0, card.top() + 22.5),
                Align2::CENTER_CENTER,
                "★",
                semibold(15.0),
                self.theme.warning,
            );
        }
        // Текст только у выбранной карточки (PS5): название и
        // источник поверх градиента-подложки.
        // У заглушки своя типографика названия — второй заголовок
        // поверх неё не рисуем.
        if selected_card && has_cover {
            gradient_rect(
                &painter.with_clip_rect(card),
                Rect::from_min_max(
                    Pos2::new(card.left(), card.bottom() - 92.0),
                    card.right_bottom(),
                ),
                [
                    alpha(self.theme.scrim, 0),
                    alpha(self.theme.scrim, 0),
                    alpha(self.theme.scrim, 225),
                    alpha(self.theme.scrim, 225),
                ],
            );
            let clipped = painter.with_clip_rect(card);
            clipped.text(
                Pos2::new(card.left() + 14.0, card.bottom() - 28.0),
                Align2::LEFT_CENTER,
                ellipsize(
                    painter,
                    &game.title,
                    semibold(type_scale::BODY_SMALL),
                    self.theme.ink,
                    card.width() - 28.0,
                ),
                semibold(type_scale::BODY_SMALL),
                self.theme.ink,
            );
            clipped.text(
                Pos2::new(card.left() + 14.0, card.bottom() - 52.0),
                Align2::LEFT_CENTER,
                source_label(self.lang(), &game.source),
                font(type_scale::MICRO),
                alpha(self.theme.muted, 235),
            );
        }
        // Полоска внизу: обновление — предупреждающая, иначе
        // прогресс достижений акцентом.
        if game.extra.update_bytes.is_some() || game.extra.install_incomplete {
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(card.left() + 10.0, card.bottom() - 8.0),
                    Vec2::new(card.width() - 20.0, 4.0),
                ),
                CornerRadius::same(2),
                self.theme.warning,
            );
        } else if let Some(pct) = game.extra.achievements_percent() {
            if pct > 0 {
                let bar = Rect::from_min_size(
                    Pos2::new(card.left() + 10.0, card.bottom() - 8.0),
                    Vec2::new(card.width() - 20.0, 4.0),
                );
                painter.rect_filled(bar, CornerRadius::same(2), alpha(self.theme.scrim, 140));
                painter.rect_filled(
                    Rect::from_min_size(bar.min, Vec2::new(bar.width() * pct as f32 / 100.0, 4.0)),
                    CornerRadius::same(2),
                    accent,
                );
            }
        }
        if a > 0.02 {
            painter.rect_stroke(
                card.expand(2.5 * a),
                CornerRadius::same((radius + 2.0) as u8),
                Stroke::new(2.5_f32, alpha(self.theme.ink, (255.0 * a) as u8)),
                egui::StrokeKind::Inside,
            );
        }
        let resp = ui.interact(
            card,
            egui::Id::new(("card", row_idx, game_idx)),
            Sense::click(),
        );
        if resp.secondary_clicked() {
            self.row_focus = row_idx;
            self.set_selected(game_idx);
            self.focus_zone = FocusZone::Library;
            self.open_context();
        } else if resp.clicked() {
            let now = Instant::now();
            let double = matches!(self.last_click, Some((idx, at)) if idx == game_idx && now.duration_since(at).as_millis() < 450);
            let was_selected = self.selected == game_idx && self.row_focus == row_idx;
            self.row_focus = row_idx;
            self.set_selected(game_idx);
            self.focus_zone = FocusZone::Library;
            self.last_click = Some((game_idx, now));
            if double {
                self.launch_selected();
            } else if was_selected {
                // Клик по выбранной карточке — экран игры.
                self.open_game_screen();
            }
        }
        if resp.hovered()
            && hover_select_allowed
            && (self.selected != game_idx || self.row_focus != row_idx)
        {
            self.row_focus = row_idx;
            self.set_selected(game_idx);
            self.focus_zone = FocusZone::Library;
        }
    }
}
