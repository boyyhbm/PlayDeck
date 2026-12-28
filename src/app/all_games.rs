//! Экран «Все игры»: сетка всей библиотеки с сортировкой
//! (алфавит / время в игре / последний запуск / размер) и
//! фильтром по источнику. A — играть сразу, Y — экран игры,
//! X — сортировка, RB — избранное, LB/поиск — поиск, B — назад.
//! Фильтр источника листается кнопкой меню игры (удержание/M)
//! и кликом по чипу: Y занята деталями, как в библиотеке.

use super::draw::widgets::*;
use super::*;
use crate::theme::radius;

impl PlayDeck {
    pub(super) fn open_all_games(&mut self) {
        let mut screen = AllGames {
            focus: 0,
            chip_focus: None,
            sort: AllSort::Alpha,
            source: None,
            collection: None,
            tag: None,
            cols: 6,
            indices: Vec::new(),
            revision: u64::MAX,
            scroll: 0.0,
        };
        self.refresh_all_games(&mut screen);
        // Фокус — на текущей выбранной игре, если она в списке.
        if let Some(pos) = screen.indices.iter().position(|&i| i == self.selected) {
            screen.focus = pos;
        }
        self.all_games = Some(screen);
        let origin = Pos2::new(self.screen_rect.center().x, 60.0);
        self.start_transition(ScreenKind::AllGames, origin);
        self.feedback(UiSound::Enter);
    }

    pub(super) fn close_all_games(&mut self) {
        self.all_games = None;
        self.start_close_veil();
        self.feedback(UiSound::Exit);
    }

    /// Открыть «Все игры» сразу с фильтром коллекции или тега
    /// (из хаба): связка коллекций/тегов с экраном всех игр.
    pub(super) fn open_all_games_filtered(
        &mut self,
        collection: Option<String>,
        tag: Option<String>,
    ) {
        self.open_all_games();
        if let Some(screen) = &mut self.all_games {
            screen.collection = collection;
            screen.tag = tag;
            screen.focus = 0;
        }
        if let Some(mut screen) = self.all_games.take() {
            self.refresh_all_games(&mut screen);
            self.all_games = Some(screen);
        }
    }

    fn refresh_all_games(&self, screen: &mut AllGames) {
        let collection = screen
            .collection
            .as_ref()
            .and_then(|id| self.lib.library().collections.iter().find(|c| &c.id == id));
        screen.indices = crate::rows::all_games_indices_filtered(
            &self.lib.library().games,
            screen.sort,
            screen.source.clone(),
            collection,
            screen.tag.as_deref(),
        );
        screen.revision = self.library_revision;
        screen.focus = screen.focus.min(screen.indices.len().saturating_sub(1));
    }

    /// Источники, присутствующие в библиотеке (для фильтра):
    /// Steam объединяет ярлыки.
    pub(super) fn all_games_sources(&self) -> Vec<Option<Source>> {
        let mut sources = vec![None];
        for source in [
            Source::Steam,
            Source::Epic,
            Source::Gog,
            Source::Xbox,
            Source::Local,
            Source::Browser,
        ] {
            let present = self.lib.library().games.iter().any(|game| {
                game.source == source
                    || (source == Source::Steam && game.source == Source::SteamShortcut)
            });
            if present {
                sources.push(Some(source));
            }
        }
        sources
    }

    pub(super) fn cycle_all_games_filter(&mut self) {
        let sources = self.all_games_sources();
        if sources.len() <= 1 {
            self.bump_edge(1.0, 0.0);
            return;
        }
        if let Some(screen) = &mut self.all_games {
            let current = sources
                .iter()
                .position(|source| *source == screen.source)
                .unwrap_or(0);
            screen.source = sources[(current + 1) % sources.len()].clone();
            screen.focus = 0;
        }
        if let Some(mut screen) = self.all_games.take() {
            self.refresh_all_games(&mut screen);
            self.all_games = Some(screen);
        }
        self.feedback(UiSound::Move);
    }

    pub(super) fn cycle_all_games_sort(&mut self) {
        if let Some(screen) = &mut self.all_games {
            screen.sort = screen.sort.next();
            screen.focus = 0;
        }
        if let Some(mut screen) = self.all_games.take() {
            self.refresh_all_games(&mut screen);
            self.all_games = Some(screen);
        }
        self.feedback(UiSound::Move);
    }

    pub(super) fn cycle_all_games_collection(&mut self) {
        let mut options: Vec<Option<String>> = vec![None];
        options.extend(
            self.lib
                .library()
                .collections
                .iter()
                .map(|c| Some(c.id.clone())),
        );
        if let Some(screen) = &mut self.all_games {
            let current = options
                .iter()
                .position(|o| *o == screen.collection)
                .unwrap_or(0);
            screen.collection = options[(current + 1) % options.len()].clone();
            screen.focus = 0;
        }
        if let Some(mut screen) = self.all_games.take() {
            self.refresh_all_games(&mut screen);
            self.all_games = Some(screen);
        }
        self.feedback(UiSound::Move);
    }

    pub(super) fn cycle_all_games_tag(&mut self) {
        let mut options: Vec<Option<String>> = vec![None];
        options.extend(
            crate::rows::all_tags(&self.lib.library().games)
                .into_iter()
                .map(Some),
        );
        if let Some(screen) = &mut self.all_games {
            let current = options.iter().position(|o| *o == screen.tag).unwrap_or(0);
            screen.tag = options[(current + 1) % options.len()].clone();
            screen.focus = 0;
        }
        if let Some(mut screen) = self.all_games.take() {
            self.refresh_all_games(&mut screen);
            self.all_games = Some(screen);
        }
        self.feedback(UiSound::Move);
    }

    /// Выбранная игра экрана «Все игры» становится выбранной в
    /// библиотеке (hero/ряды синхронизируются при закрытии).
    pub(super) fn sync_all_games_selection(&mut self) {
        if let Some(screen) = &self.all_games {
            if let Some(&game_idx) = screen.indices.get(screen.focus) {
                self.selected = game_idx;
                self.hero_cache = None;
                self.evict_pending = true;
            }
        }
    }

    pub(super) fn handle_all_games_nav(&mut self, nav: Nav) {
        // Библиотека изменилась под экраном (скан/избранное) —
        // индексы пересчитываем, фокус держим в границах.
        if let Some(mut screen) = self.all_games.take() {
            if screen.revision != self.library_revision {
                let focused_id = screen
                    .indices
                    .get(screen.focus)
                    .and_then(|&i| self.lib.library().games.get(i))
                    .map(|game| game.id.clone());
                self.refresh_all_games(&mut screen);
                if let Some(id) = focused_id {
                    if let Some(pos) = screen
                        .indices
                        .iter()
                        .position(|&i| self.lib.library().games.get(i).map(|g| &g.id) == Some(&id))
                    {
                        screen.focus = pos;
                    }
                }
            }
            self.all_games = Some(screen);
        }
        let Some(screen) = &self.all_games else {
            return;
        };
        let len = screen.indices.len();
        let cols = screen.cols.max(1);
        let focus = screen.focus;
        // Фокус на чипах (ховер или вверх из первого ряда):
        // влево/вправо — чип, вниз — обратно в сетку, Confirm —
        // листает значение чипа, как клик по нему.
        if let Some(chip) = screen.chip_focus {
            match nav {
                Nav::Left => {
                    if chip == 0 {
                        self.bump_edge(-1.0, 0.0);
                    } else if let Some(screen) = &mut self.all_games {
                        screen.chip_focus = Some(chip - 1);
                        self.feedback(UiSound::Move);
                    }
                    return;
                }
                Nav::Right => {
                    if chip >= 3 {
                        self.bump_edge(1.0, 0.0);
                    } else if let Some(screen) = &mut self.all_games {
                        screen.chip_focus = Some(chip + 1);
                        self.feedback(UiSound::Move);
                    }
                    return;
                }
                Nav::Up => {
                    self.bump_edge(0.0, -1.0);
                    return;
                }
                Nav::Down => {
                    if let Some(screen) = &mut self.all_games {
                        screen.chip_focus = None;
                    }
                    self.feedback(UiSound::Move);
                    return;
                }
                Nav::Confirm => {
                    match chip {
                        0 => self.cycle_all_games_sort(),
                        1 => self.cycle_all_games_filter(),
                        2 => self.cycle_all_games_collection(),
                        _ => self.cycle_all_games_tag(),
                    }
                    return;
                }
                _ => {}
            }
        }
        let move_focus = |app: &mut Self, next: usize| {
            if let Some(screen) = &mut app.all_games {
                screen.focus = next.min(len.saturating_sub(1));
            }
            app.sync_all_games_selection();
            app.feedback(UiSound::Move);
        };
        match nav {
            Nav::Left => {
                if focus % cols == 0 {
                    self.bump_edge(-1.0, 0.0);
                } else {
                    move_focus(self, focus - 1);
                }
            }
            Nav::Right => {
                if focus + 1 >= len || (focus + 1) % cols == 0 {
                    self.bump_edge(1.0, 0.0);
                } else {
                    move_focus(self, focus + 1);
                }
            }
            Nav::Up => {
                if focus < cols {
                    // Вверх из первого ряда — на чипы сортировки/
                    // фильтров, а не упор в край.
                    if let Some(screen) = &mut self.all_games {
                        screen.chip_focus = Some(0);
                    }
                    self.feedback(UiSound::Move);
                } else {
                    move_focus(self, focus - cols);
                }
            }
            Nav::Down => {
                if focus + cols >= len {
                    self.bump_edge(0.0, 1.0);
                } else {
                    move_focus(self, focus + cols);
                }
            }
            Nav::PageLeft => move_focus(self, focus.saturating_sub(cols * 3)),
            Nav::PageRight => move_focus(self, (focus + cols * 3).min(len.saturating_sub(1))),
            Nav::First => move_focus(self, 0),
            Nav::Last => move_focus(self, len.saturating_sub(1)),
            Nav::Confirm => {
                self.sync_all_games_selection();
                self.launch_selected();
            }
            Nav::Context => {
                // Y — детали, как в библиотеке (edge-трансляция
                // в update превращает Y в Context; удержание/M
                // приходит как Nav::MenuAction через handle_nav).
                self.sync_all_games_selection();
                self.open_game_screen();
            }
            Nav::Alt => self.cycle_all_games_sort(),
            Nav::Search => {
                self.close_all_games();
                self.open_search();
            }
            Nav::Back => {
                self.sync_all_games_selection();
                self.sync_row_to_selected();
                self.close_all_games();
            }
            Nav::Delete => {
                self.sync_all_games_selection();
                self.open_dialog(Dialog::Remove);
            }
            _ => {}
        }
    }
}

impl PlayDeck {
    /// Отрисовка экрана «Все игры»: заголовок, чипы сортировки/
    /// фильтра, сетка карточек с индикатором прокрутки, подсказки.
    pub(super) fn draw_all_games(&mut self, ctx: &egui::Context, dt: f32) {
        let screen_rect = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("all_games"),
        ));
        painter.rect_filled(screen_rect, CornerRadius::ZERO, self.theme.bg);
        self.draw_overlay_backdrop(&painter, screen_rect, ScreenKind::AllGames, 196);
        let content = content_rect(screen_rect);
        let progress = self.transition_progress(ScreenKind::AllGames);
        let slide = (1.0 - progress) * 40.0;
        let top = screen_rect.top() + 64.0 + slide;

        // Заголовок + счётчик табличными цифрами.
        painter.text(
            Pos2::new(content.left(), top),
            Align2::LEFT_CENTER,
            self.t("all_games_title"),
            extrabold(type_scale::TITLE),
            self.theme.ink,
        );
        let (sort, source, total, focus) = match &self.all_games {
            Some(screen) => (
                screen.sort,
                screen.source.clone(),
                screen.indices.len(),
                screen.focus,
            ),
            None => return,
        };
        painter.text(
            Pos2::new(content.right(), top),
            Align2::RIGHT_CENTER,
            format!("{} / {}", focus + 1.min(total), total),
            tabular(type_scale::BODY),
            alpha(self.theme.ink, 220),
        );

        // Чипы сортировки и фильтра (клик тоже работает).
        let chip_y = top + 52.0;
        let mut chip_x = content.left();
        let source_label = match &source {
            None => self.t("filter_all_sources").to_string(),
            Some(source) => source_label(self.lang(), source).to_string(),
        };
        let collection_label = self
            .all_games
            .as_ref()
            .and_then(|screen| screen.collection.clone())
            .and_then(|id| {
                self.lib
                    .library()
                    .collections
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| c.name.clone())
            })
            .unwrap_or_else(|| self.t("filter_all").to_string());
        let tag_label = self
            .all_games
            .as_ref()
            .and_then(|screen| screen.tag.clone())
            .unwrap_or_else(|| self.t("filter_all").to_string());
        for (chip_idx, (id, label)) in [
            (
                "all_sort",
                format!("{}: {}", self.t("hint_sort"), self.t(sort.title_key())),
            ),
            (
                "all_filter",
                format!("{}: {}", self.t("hint_filter"), source_label),
            ),
            (
                "all_collection",
                format!("{}: {}", self.t("filter_collection"), collection_label),
            ),
            (
                "all_tag",
                format!("{}: {}", self.t("filter_tag"), tag_label),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let w = painter
                .layout_no_wrap(
                    label.clone(),
                    semibold(type_scale::BODY_SMALL),
                    self.theme.ink,
                )
                .size()
                .x
                + 40.0;
            let chip = Rect::from_min_size(Pos2::new(chip_x, chip_y), Vec2::new(w, 42.0));
            // Клик по чипу через interact на временном Ui слоя.
            let ui = egui::Ui::new(
                ctx.clone(),
                egui::Id::new("all_games_ui"),
                egui::UiBuilder::new()
                    .layer_id(painter.layer_id())
                    .max_rect(screen_rect),
            );
            let resp = ui.interact(chip, egui::Id::new(id), Sense::click());
            let chip_focused = self
                .all_games
                .as_ref()
                .map(|screen| screen.chip_focus == Some(chip_idx))
                .unwrap_or(false);
            if resp.hovered() && self.hover_select() && !chip_focused {
                if let Some(screen) = &mut self.all_games {
                    screen.chip_focus = Some(chip_idx);
                }
            }
            soft_shadow(&painter, chip, radius::CHIP, self.theme, 0.5);
            painter.rect_filled(
                chip,
                radius::pill(chip.height()),
                alpha(
                    self.theme.surface,
                    if chip_focused || (resp.hovered() && self.hover_highlight()) {
                        225
                    } else {
                        180
                    },
                ),
            );
            if chip_focused {
                focus_ring(&painter, chip, (chip.height() / 2.0) as u8, self.theme);
            }
            painter.rect_stroke(
                chip,
                radius::pill(chip.height()),
                Stroke::new(1.0_f32, self.theme.border),
                egui::StrokeKind::Inside,
            );
            painter.text(
                chip.center(),
                Align2::CENTER_CENTER,
                label,
                semibold(type_scale::BODY_SMALL),
                self.theme.ink,
            );
            if resp.clicked() {
                if let Some(screen) = &mut self.all_games {
                    screen.chip_focus = Some(chip_idx);
                }
                match id {
                    "all_sort" => self.cycle_all_games_sort(),
                    "all_collection" => self.cycle_all_games_collection(),
                    "all_tag" => self.cycle_all_games_tag(),
                    _ => self.cycle_all_games_filter(),
                }
            }
            chip_x += w + 14.0;
        }

        // Сетка.
        let grid_top = chip_y + 66.0;
        let grid_bottom = screen_rect.bottom() - 104.0;
        let gap = 20.0;
        let cols = (((content.width() + gap) / (168.0 + gap)).floor() as usize).clamp(4, 9);
        let card_w = (content.width() - gap * (cols - 1) as f32) / cols as f32;
        let card_h = card_w * 1.5;
        let label_h = 46.0;
        let block_h = card_h + label_h + gap;
        let visible_rows = (((grid_bottom - grid_top) + gap) / block_h)
            .floor()
            .max(1.0) as usize;
        let total_rows = total.div_ceil(cols.max(1));
        if let Some(screen) = &mut self.all_games {
            screen.cols = cols;
            // Прокрутка за фокусом с анимацией.
            let focus_row = focus / cols.max(1);
            let max_first = total_rows.saturating_sub(visible_rows) as f32;
            let target = (focus_row as f32)
                .min(max_first)
                .max((focus_row + 1).saturating_sub(visible_rows) as f32)
                .clamp(0.0, max_first);
            let speed = if self.lib.settings().reduce_motion {
                1.0
            } else {
                1.0 - (-dt * 9.0).exp()
            };
            screen.scroll += (target - screen.scroll) * speed;
            if (target - screen.scroll).abs() < 0.002 {
                screen.scroll = target;
            }
        }
        let scroll = self.all_games.as_ref().map(|s| s.scroll).unwrap_or(0.0);
        let indices = self
            .all_games
            .as_ref()
            .map(|s| s.indices.clone())
            .unwrap_or_default();
        let clip = painter.with_clip_rect(Rect::from_min_max(
            Pos2::new(content.left() - 18.0, grid_top - 10.0),
            Pos2::new(content.right() + 18.0, grid_bottom + 8.0),
        ));
        let mut ui = egui::Ui::new(
            ctx.clone(),
            egui::Id::new("all_games_grid"),
            egui::UiBuilder::new()
                .layer_id(painter.layer_id())
                .max_rect(screen_rect),
        );
        for (pos, &game_idx) in indices.iter().enumerate() {
            let row = pos / cols;
            let col = pos % cols;
            let x = content.left() + col as f32 * (card_w + gap);
            let y = grid_top + (row as f32 - scroll) * block_h;
            if y + block_h < grid_top - 10.0 || y > grid_bottom {
                continue;
            }
            let focused = pos == focus;
            let bump = if focused {
                self.edge_bump_offset()
            } else {
                Vec2::ZERO
            };
            let card = Rect::from_min_size(Pos2::new(x, y) + bump, Vec2::new(card_w, card_h));
            let a = if focused { 1.0 } else { 0.0 };
            let resp = self.draw_card(
                &mut ui,
                &clip,
                card,
                game_idx,
                a,
                self.theme.accent,
                egui::Id::new(("all_games_card", pos, game_idx)),
            );
            // Мышь в сетке — та же модель, что в рядах: ховер
            // выбирает, клик по выбранной — экран игры, двойной
            // клик — запуск, правая кнопка — меню игры.
            if resp.secondary_clicked() {
                if let Some(screen) = &mut self.all_games {
                    screen.focus = pos;
                    screen.chip_focus = None;
                }
                self.sync_all_games_selection();
                self.open_context();
            } else if resp.clicked() {
                let now = Instant::now();
                let double = matches!(self.last_click, Some((idx, at)) if idx == game_idx && now.duration_since(at).as_millis() < 450);
                let was_focused = focused
                    && self
                        .all_games
                        .as_ref()
                        .map(|screen| screen.chip_focus.is_none())
                        .unwrap_or(false);
                if let Some(screen) = &mut self.all_games {
                    screen.focus = pos;
                    screen.chip_focus = None;
                }
                self.sync_all_games_selection();
                self.last_click = Some((game_idx, now));
                if double {
                    self.launch_selected();
                } else if was_focused {
                    self.open_game_screen();
                }
            } else if resp.hovered()
                && self.hover_select()
                && (!focused
                    || self
                        .all_games
                        .as_ref()
                        .map(|screen| screen.chip_focus.is_some())
                        .unwrap_or(false))
            {
                if let Some(screen) = &mut self.all_games {
                    screen.focus = pos;
                    screen.chip_focus = None;
                }
                self.sync_all_games_selection();
            }
            // Название под карточкой, две строки с многоточием.
            if let Some(game) = self.lib.library().games.get(game_idx) {
                let title = ellipsize(
                    &clip,
                    &game.title,
                    semibold(type_scale::CAPTION),
                    self.theme.ink,
                    card_w * 1.8,
                );
                let galley = clip.layout(
                    title,
                    semibold(type_scale::CAPTION),
                    alpha(self.theme.ink, if focused { 255 } else { 205 }),
                    card_w,
                );
                let lines = galley.rows.len().min(2);
                let height = galley.size().y / galley.rows.len().max(1) as f32 * lines as f32;
                let text_clip = clip.with_clip_rect(Rect::from_min_size(
                    Pos2::new(x, y + card_h + 6.0),
                    Vec2::new(card_w, height + 4.0),
                ));
                text_clip.galley(
                    Pos2::new(x, y + card_h + 6.0),
                    galley,
                    alpha(self.theme.ink, if focused { 255 } else { 205 }),
                );
            }
        }
        // Индикатор прокрутки сетки.
        if total_rows > visible_rows {
            let track = Rect::from_min_size(
                Pos2::new(content.right() + 10.0, grid_top),
                Vec2::new(5.0, grid_bottom - grid_top),
            );
            painter.rect_filled(track, radius::corner(2.5), alpha(self.theme.ink, 42));
            let thumb_h = track.height() * visible_rows as f32 / total_rows as f32;
            let max_first = (total_rows - visible_rows) as f32;
            let thumb_y = track.top()
                + (track.height() - thumb_h) * (scroll / max_first.max(1.0)).clamp(0.0, 1.0);
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(track.left(), thumb_y), Vec2::new(5.0, thumb_h)),
                radius::corner(2.5),
                self.theme.accent,
            );
        }

        // Подсказки с глифами.
        let hints: [(&str, &str, &str); 6] = [
            ("confirm", "hint_play", "Enter"),
            ("context", "hint_details", "I"),
            ("alt", "hint_sort", "X"),
            ("search", "hint_search", "/"),
            ("menu", "hint_filter", "M"),
            ("back", "hint_back", "Esc"),
        ];
        let y = screen_rect.bottom() - 52.0;
        let mut x = content.left();
        let kind = if self.last_input_kind == InputKind::Keyboard {
            PadKind::None
        } else {
            self.pads.kind
        };
        for (action, label_key, key) in hints {
            let label = self.t(label_key);
            let r = 15.0;
            let bw = badge_width(kind, key, r);
            draw_button_badge(
                &painter,
                Pos2::new(x + bw / 2.0, y),
                r,
                kind,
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
                Pos2::new(x + bw + 10.0, y),
                Align2::LEFT_CENTER,
                label,
                font(type_scale::CAPTION),
                alpha(self.theme.ink, 225),
            );
            x += bw + 10.0 + label_w + 28.0;
        }
    }
}
