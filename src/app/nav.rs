use super::*;

impl PlayDeck {
    pub(super) fn handle_nav(&mut self, nav: Nav, ctx: &egui::Context) {
        self.last_input = Instant::now();
        // Диалог поверх всего.
        if let Some(dialog) = self.dialog {
            match nav {
                Nav::Left | Nav::Right => {
                    self.dialog_yes = !self.dialog_yes;
                    self.feedback(UiSound::Move);
                }
                Nav::Confirm => {
                    let yes = self.dialog_yes;
                    self.dialog = None;
                    if yes {
                        match dialog {
                            Dialog::Power => self.power_off(ctx),
                            Dialog::Remove => self.remove_selected(),
                        }
                    } else {
                        self.feedback(UiSound::Back);
                    }
                }
                Nav::Back => {
                    self.dialog = None;
                    self.feedback(UiSound::Back);
                }
                _ => {}
            }
            return;
        }
        if self.keyboard.is_some() {
            self.handle_keyboard_nav(nav);
            return;
        }
        if self.context_menu.is_some() {
            self.handle_context_nav(nav);
            return;
        }
        if self.show_browser_form {
            if nav == Nav::Back {
                self.show_browser_form = false;
            }
            return;
        }
        if self.show_settings {
            self.handle_settings_nav(nav, ctx);
            return;
        }
        if self.library.games.is_empty() {
            self.handle_empty_nav(nav);
            return;
        }
        match self.focus_zone {
            FocusZone::TopBar => match nav {
                // 0 — поиск, 1 — настройки, 2 — питание.
                Nav::Left => {
                    self.top_focus = self.top_focus.saturating_sub(1);
                    self.feedback(UiSound::Move);
                }
                Nav::Right => {
                    self.top_focus = (self.top_focus + 1).min(2);
                    self.feedback(UiSound::Move);
                }
                Nav::Down | Nav::Back => self.focus_zone = FocusZone::Library,
                Nav::Confirm => match self.top_focus {
                    0 => self.open_search(),
                    1 => self.open_settings(),
                    _ => self.open_dialog(Dialog::Power),
                },
                Nav::Search => self.open_search(),
                Nav::Menu => self.open_settings(),
                Nav::Select => self.toggle_fullscreen(ctx),
                _ => {}
            },
            FocusZone::Library => match nav {
                Nav::Left => self.move_in_row(-1),
                Nav::Right => self.move_in_row(1),
                Nav::PageLeft => self.move_in_row(-5),
                Nav::PageRight => self.move_in_row(5),
                Nav::Up => {
                    if self.row_focus > 0 {
                        self.move_row(-1);
                    } else {
                        self.focus_zone = FocusZone::TopBar;
                        self.top_focus = 2;
                        self.feedback(UiSound::Move);
                    }
                }
                Nav::Down => self.move_row(1),
                Nav::Confirm => self.launch_selected(),
                // B/○ не закрывает мгновенно: меню питания с подтверждением.
                Nav::Back => self.open_dialog(Dialog::Power),
                Nav::Alt => self.queue_scan(true),
                Nav::Context => self.open_context(),
                Nav::Search => self.open_search(),
                Nav::Menu => self.open_settings(),
                Nav::Select => self.toggle_fullscreen(ctx),
            },
        }
    }

    pub(super) fn handle_context_nav(&mut self, nav: Nav) {
        let Some(menu) = &self.context_menu else {
            return;
        };
        let Some(game) = self.library.games.get(self.selected).cloned() else {
            self.context_menu = None;
            return;
        };
        if game.id != menu.game_id {
            self.context_menu = None;
            return;
        }
        let items = self.context_items(&game);
        match nav {
            Nav::Up => {
                if let Some(menu) = &mut self.context_menu {
                    menu.focus = menu.focus.saturating_sub(1);
                }
                self.feedback(UiSound::Move);
            }
            Nav::Down => {
                if let Some(menu) = &mut self.context_menu {
                    menu.focus = (menu.focus + 1).min(items.len().saturating_sub(1));
                }
                self.feedback(UiSound::Move);
            }
            Nav::Confirm => {
                if let Some(&item) = items.get(menu.focus) {
                    self.activate_context_item(item);
                }
            }
            Nav::Back | Nav::Context => {
                self.context_menu = None;
                self.feedback(UiSound::Back);
            }
            _ => {}
        }
    }

    /// Раскладка экранной клавиатуры: 4 ряда символов + ряд действий.
    pub(super) fn kb_layout(&self, layout_ru: bool) -> Vec<Vec<String>> {
        let rows: &[&str] = if layout_ru {
            &["1234567890", "йцукенгшщзх", "фывапролджэ", "ячсмитьбю"]
        } else {
            &["1234567890", "qwertyuiop", "asdfghjkl", "zxcvbnm"]
        };
        let mut layout: Vec<Vec<String>> = rows
            .iter()
            .map(|row| row.chars().map(|c| c.to_string()).collect())
            .collect();
        layout.push(vec![
            self.t("kb_space").to_string(),
            self.t("kb_delete").to_string(),
            self.t("kb_clear").to_string(),
            self.t("kb_layout").to_string(),
            self.t("kb_done").to_string(),
        ]);
        layout
    }

    pub(super) fn handle_keyboard_nav(&mut self, nav: Nav) {
        let Some(kb) = &self.keyboard else {
            return;
        };
        let layout = self.kb_layout(kb.layout_ru);
        let is_search = kb.mode == KbMode::Search;
        let results = if is_search {
            search_indices(&self.library.games, &kb.buffer)
        } else {
            Vec::new()
        };
        match nav {
            Nav::Back => self.close_keyboard(),
            Nav::Alt => {
                // X/□ — стереть символ.
                if let Some(kb) = &mut self.keyboard {
                    kb.buffer.pop();
                    kb.result_focus = 0;
                }
                self.feedback(UiSound::Move);
            }
            Nav::Context => {
                if let Some(kb) = &mut self.keyboard {
                    kb.buffer.push(' ');
                }
            }
            Nav::Left | Nav::Right | Nav::Up | Nav::Down => {
                let mut moved = false;
                if let Some(kb) = &mut self.keyboard {
                    if kb.in_results {
                        match nav {
                            Nav::Left => {
                                kb.result_focus = kb.result_focus.saturating_sub(1);
                                moved = true;
                            }
                            Nav::Right => {
                                kb.result_focus =
                                    (kb.result_focus + 1).min(results.len().saturating_sub(1));
                                moved = true;
                            }
                            Nav::Up => {
                                kb.in_results = false;
                                moved = true;
                            }
                            _ => {}
                        }
                    } else {
                        match nav {
                            Nav::Left => {
                                kb.focus_col = kb.focus_col.saturating_sub(1);
                                moved = true;
                            }
                            Nav::Right => {
                                let max_col = layout[kb.focus_row].len().saturating_sub(1);
                                kb.focus_col = (kb.focus_col + 1).min(max_col);
                                moved = true;
                            }
                            Nav::Up => {
                                kb.focus_row = kb.focus_row.saturating_sub(1);
                                kb.focus_col = kb.focus_col.min(layout[kb.focus_row].len() - 1);
                                moved = true;
                            }
                            Nav::Down => {
                                if kb.focus_row + 1 < layout.len() {
                                    kb.focus_row += 1;
                                    kb.focus_col = kb.focus_col.min(layout[kb.focus_row].len() - 1);
                                } else if is_search && !results.is_empty() {
                                    kb.in_results = true;
                                }
                                moved = true;
                            }
                            _ => {}
                        }
                    }
                }
                if moved {
                    self.feedback(UiSound::Move);
                }
            }
            Nav::Confirm => {
                let Some(kb) = &self.keyboard else { return };
                if kb.in_results {
                    self.finish_keyboard();
                    return;
                }
                let (row, col) = (kb.focus_row, kb.focus_col);
                if row + 1 == layout.len() {
                    // Ряд действий: пробел, стереть, очистить, раскладка, готово.
                    match col {
                        0 => {
                            if let Some(kb) = &mut self.keyboard {
                                kb.buffer.push(' ');
                            }
                        }
                        1 => {
                            if let Some(kb) = &mut self.keyboard {
                                kb.buffer.pop();
                                kb.result_focus = 0;
                            }
                        }
                        2 => {
                            if let Some(kb) = &mut self.keyboard {
                                kb.buffer.clear();
                                kb.result_focus = 0;
                            }
                        }
                        3 => {
                            if let Some(kb) = &mut self.keyboard {
                                kb.layout_ru = !kb.layout_ru;
                                kb.focus_col = kb.focus_col.min(10);
                            }
                        }
                        _ => {
                            self.finish_keyboard();
                            return;
                        }
                    }
                    self.feedback(UiSound::Move);
                } else if let Some(ch) = layout[row].get(col).cloned() {
                    if let Some(kb) = &mut self.keyboard {
                        kb.buffer.push_str(&ch);
                        kb.result_focus = 0;
                    }
                    self.feedback(UiSound::Move);
                }
            }
            _ => {}
        }
    }

    pub(super) fn handle_settings_nav(&mut self, nav: Nav, ctx: &egui::Context) {
        match self.settings_mode.clone() {
            SettingsMode::List => {
                let rows = self.settings_rows();
                match nav {
                    Nav::Up => {
                        let before = self.settings_focus;
                        self.settings_focus = self.settings_focus.saturating_sub(1);
                        self.settings_scroll_pending = true;
                        if self.settings_focus != before {
                            self.feedback(UiSound::Move);
                        }
                    }
                    Nav::Down => {
                        let before = self.settings_focus;
                        self.settings_focus =
                            (self.settings_focus + 1).min(rows.len().saturating_sub(1));
                        self.settings_scroll_pending = true;
                        if self.settings_focus != before {
                            self.feedback(UiSound::Move);
                        }
                    }
                    Nav::Left | Nav::Right => {
                        if let Some(&row) = rows.get(self.settings_focus) {
                            self.adjust_settings_row(row, nav, ctx);
                        }
                    }
                    Nav::Confirm => {
                        if let Some(&row) = rows.get(self.settings_focus) {
                            self.activate_settings_row(row, ctx);
                        }
                    }
                    Nav::Back | Nav::Menu => self.close_settings(),
                    Nav::Select => self.toggle_fullscreen(ctx),
                    _ => {}
                }
            }
            // Отдельные режимы: выход только кнопкой «назад» (B/○ / Esc),
            // навигация списка здесь не работает и не перехватывается.
            SettingsMode::Deadzone | SettingsMode::Tester | SettingsMode::Remap(_) => {
                if nav == Nav::Back {
                    self.settings_mode = SettingsMode::List;
                    self.remap_error = None;
                    self.pads.last_pressed = None;
                    self.save_settings_now();
                }
            }
        }
    }

    pub(super) fn handle_empty_nav(&mut self, nav: Nav) {
        const ACTIONS_COUNT: usize = 4;
        match nav {
            Nav::Up | Nav::Left => {
                self.empty_focus = self.empty_focus.saturating_sub(1);
            }
            Nav::Down | Nav::Right => {
                self.empty_focus = (self.empty_focus + 1).min(ACTIONS_COUNT - 1);
            }
            Nav::Confirm => match self.empty_focus {
                0 => self.queue_scan(true),
                1 => self.add_game_dialog(),
                2 => self.show_browser_form = true,
                _ => self.open_settings(),
            },
            Nav::Alt => self.queue_scan(true),
            Nav::Menu => self.open_settings(),
            Nav::Back => self.open_dialog(Dialog::Power),
            _ => {}
        }
    }

    // --- Текстуры -------------------------------------------------------

    /// Текстура обложки, если уже декодирована; иначе ставит
    /// декодирование в фоновую очередь и возвращает None (плейсхолдер).
    pub(super) fn texture_for(
        &mut self,
        id: &str,
        cover: Option<&PathBuf>,
    ) -> Option<TextureHandle> {
        if let Some(tex) = self.textures.get(id) {
            return Some(tex.clone());
        }
        if let Some(cover) = cover {
            if !self.cover_img_pending.contains(id) && !self.cover_img_failed.contains(id) {
                self.cover_img_pending.insert(id.to_string());
                self.cover_img_queue
                    .push_back((id.to_string(), cover.clone()));
                self.pump_cover_decodes();
            }
        }
        None
    }

    pub(super) fn pump_cover_decodes(&mut self) {
        // pending включает и очередь, и активные; активных не больше лимита
        // за счёт счётчика через размер очереди.
        while self.cover_img_pending.len() - self.cover_img_queue.len() < MAX_COVER_DECODES {
            let Some((id, path)) = self.cover_img_queue.pop_front() else {
                break;
            };
            let tx = self.cover_img_tx.clone();
            std::thread::spawn(move || {
                let image = decode_downscaled(&path, COVER_MAX.0, COVER_MAX.1);
                let _ = tx.send((id, image));
            });
        }
    }

    pub(super) fn current_frame(&self) -> Option<TextureHandle> {
        let game = self.library.games.get(self.selected)?;
        let loaded = self.backdrops.get(&game.id)?;
        if loaded.frames.is_empty() {
            return None;
        }
        Some(loaded.frames[self.frame_idx % loaded.frames.len()].clone())
    }

    pub(super) fn frame_dir(&self) -> f32 {
        if self.frame_idx % 2 == 0 {
            1.0
        } else {
            -1.0
        }
    }

    pub(super) fn advance_backdrop(&mut self) {
        let selected_id = self.selected_id();
        if self.shown_game != selected_id {
            // Доступность: без движения фон меняется мгновенно,
            // без кроссфейда и смены кадров.
            if self.settings.reduce_motion {
                self.fading = None;
                self.shown_game = selected_id;
                self.frame_idx = 0;
                self.frame_since = Instant::now();
                return;
            }
            if let Some(tex) = self.current_frame_for(self.shown_game.as_deref()) {
                self.fading = Some(FadingFrame {
                    tex,
                    phase: self.frame_since.elapsed().as_secs_f32() / FRAME_SECS,
                    dir: self.frame_dir(),
                });
            }
            // Параллакс: фон слегка отстаёт от направления листания
            // и плавно догоняет выбор (см. parallax_offset).
            let old_idx = self
                .shown_game
                .as_ref()
                .and_then(|id| self.library.games.iter().position(|g| &g.id == id));
            if let Some(old) = old_idx {
                if self.selected != old {
                    self.parallax = (if self.selected > old { -1.0 } else { 1.0 }, Instant::now());
                }
            }
            self.shown_game = selected_id;
            self.frame_idx = 0;
            self.frame_since = Instant::now();
            return;
        }
        let frames = selected_id
            .as_ref()
            .and_then(|id| self.backdrops.get(id))
            .map(|b| b.frames.len())
            .unwrap_or(0);
        if !self.settings.reduce_motion
            && frames > 1
            && self.frame_since.elapsed().as_secs_f32() > FRAME_SECS
        {
            if let Some(tex) = self.current_frame() {
                self.fading = Some(FadingFrame {
                    tex,
                    phase: 1.0,
                    dir: self.frame_dir(),
                });
            }
            self.frame_idx = (self.frame_idx + 1) % frames;
            self.frame_since = Instant::now();
        }
    }

    pub(super) fn current_frame_for(&self, game_id: Option<&str>) -> Option<TextureHandle> {
        let loaded = self.backdrops.get(game_id?)?;
        if loaded.frames.is_empty() {
            return None;
        }
        Some(loaded.frames[self.frame_idx % loaded.frames.len()].clone())
    }

    /// Период перерисовки: не 60 fps всегда. Активный интерфейс — 30 fps
    /// (геймпад опрашивается с той же частотой), простой — реже,
    /// запущенная игра / потеря фокуса — почти пауза.
    pub(super) fn repaint_interval(&self, focused: bool) -> Duration {
        if self.boot_active() {
            return Duration::from_millis(16);
        }
        if self.running.is_some() {
            return Duration::from_millis(if focused { 250 } else { 1000 });
        }
        if !focused {
            return Duration::from_millis(500);
        }
        if self.show_settings && self.settings_mode != SettingsMode::List {
            return Duration::from_millis(33); // живой тестер/стики
        }
        if self.last_input.elapsed() > Duration::from_secs(25) {
            return Duration::from_millis(66);
        }
        Duration::from_millis(33)
    }
}
