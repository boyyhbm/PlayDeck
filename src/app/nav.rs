use super::*;

impl PlayDeck {
    pub(super) fn handle_nav(&mut self, nav: Nav, ctx: &egui::Context) {
        self.last_input = Instant::now();
        // Диалог поверх всего.
        if let Some(dialog) = self.dialog.clone() {
            match nav {
                Nav::Left | Nav::Right => {
                    self.dialog_yes = !self.dialog_yes;
                    self.feedback(UiSound::Move);
                }
                Nav::Confirm => {
                    let yes = self.dialog_yes;
                    // Полное удаление: подтверждение зависит от
                    // настройки альтернативы удержаниям. "hold" —
                    // удержание 1.2 с (update), одиночное нажатие
                    // только подсказывает; "double" — два нажатия;
                    // "confirm" — обычное подтверждение диалогом.
                    if matches!(dialog, Dialog::Uninstall) && yes {
                        match self.lib.settings().hold_mode.as_str() {
                            "confirm" => {
                                self.dialog = None;
                                self.execute_uninstall(ctx);
                                return;
                            }
                            "double" => {
                                let armed = self
                                    .uninstall_confirm_armed
                                    .map(|at| at.elapsed() < Duration::from_millis(2000))
                                    .unwrap_or(false);
                                if armed {
                                    self.uninstall_confirm_armed = None;
                                    self.dialog = None;
                                    self.execute_uninstall(ctx);
                                } else {
                                    self.uninstall_confirm_armed = Some(Instant::now());
                                    self.toast(self.t("uninstall_double_hint"));
                                    self.feedback_error();
                                }
                                return;
                            }
                            _ => {
                                self.toast(self.t("uninstall_hold_hint"));
                                self.feedback_error();
                                return;
                            }
                        }
                    }
                    self.dialog = None;
                    self.start_close_veil();
                    if yes {
                        match dialog {
                            Dialog::Power => self.power_off(ctx),
                            Dialog::Remove => self.remove_selected(),
                            Dialog::LaunchConfirm { game_id, .. } => {
                                self.confirm_launch(&game_id);
                            }
                            Dialog::SelfUpdate => self.start_self_update(),
                            Dialog::RestartUpdate => self.restart_after_update(ctx),
                            Dialog::ProfileDelete(id) => self.delete_profile(&id),
                            Dialog::Uninstall => {}
                            Dialog::Confirm { action, .. } => self.execute_confirm(action, ctx),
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
        if self.onboarding.is_some() {
            self.handle_onboarding_nav(nav);
            return;
        }
        if self.keyboard.is_some() {
            self.handle_keyboard_nav(nav);
            return;
        }
        if self.collection_picker.is_some() {
            self.handle_collection_picker_nav(nav);
            return;
        }
        if self.power_menu.is_some() {
            self.handle_power_nav(nav, ctx);
            return;
        }
        if self.hub.is_some() {
            self.handle_hub_nav(nav, ctx);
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
        if self.profile_picker.is_some() {
            self.handle_profile_nav(nav);
            return;
        }
        if self.game_screen.is_some() {
            self.handle_game_screen_nav(nav);
            return;
        }
        if self.all_games.is_some() {
            self.handle_all_games_nav(nav);
            return;
        }
        if self.lib.library().games.is_empty() {
            self.handle_empty_nav(nav);
            return;
        }
        match self.focus_zone {
            FocusZone::TopBar => match nav {
                // 0 — поиск, 1 — все игры, 2 — профиль,
                // 3 — настройки, 4 — питание.
                Nav::Left => {
                    if self.top_focus == 0 {
                        self.bump_edge(-1.0, 0.0);
                    } else {
                        self.top_focus -= 1;
                        self.feedback(UiSound::Move);
                    }
                }
                Nav::Right => {
                    if self.top_focus >= 5 {
                        self.bump_edge(1.0, 0.0);
                    } else {
                        self.top_focus += 1;
                        self.feedback(UiSound::Move);
                    }
                }
                Nav::Up => self.bump_edge(0.0, -1.0),
                Nav::Down | Nav::Back => {
                    self.focus_zone = FocusZone::Library;
                    self.feedback(UiSound::Move);
                }
                Nav::Confirm => match self.top_focus {
                    0 => self.open_search(),
                    1 => self.open_all_games(),
                    2 => self.open_hub(HubSection::Collections),
                    3 => self.open_profile_picker(),
                    4 => self.open_settings(),
                    _ => self.open_power_menu(),
                },
                Nav::Search => self.open_search(),
                Nav::Menu => self.open_settings(),
                Nav::Select => self.toggle_fullscreen(ctx),
                Nav::First => self.top_focus = 0,
                Nav::Last => self.top_focus = 5,
                _ => {}
            },
            FocusZone::Banner => match nav {
                Nav::Confirm => self.retry_from_banner(),
                Nav::Down => {
                    self.focus_zone = FocusZone::Actions;
                    self.feedback(UiSound::Move);
                }
                Nav::Up | Nav::Back => {
                    self.focus_zone = FocusZone::Library;
                    self.feedback(UiSound::Move);
                }
                Nav::Left => self.bump_edge(-1.0, 0.0),
                Nav::Right => self.bump_edge(1.0, 0.0),
                Nav::Search => self.open_search(),
                Nav::Menu => self.open_settings(),
                _ => {}
            },
            FocusZone::Actions => match nav {
                // 0 — все игры, 1 — + игра, 2 — + браузерная.
                Nav::Left => {
                    if self.actions_focus == 0 {
                        self.bump_edge(-1.0, 0.0);
                    } else {
                        self.actions_focus -= 1;
                        self.feedback(UiSound::Move);
                    }
                }
                Nav::Right => {
                    if self.actions_focus >= 2 {
                        self.bump_edge(1.0, 0.0);
                    } else {
                        self.actions_focus += 1;
                        self.feedback(UiSound::Move);
                    }
                }
                Nav::Up | Nav::Back => {
                    self.focus_zone = if self.banner_retry_visible() {
                        FocusZone::Banner
                    } else {
                        FocusZone::Library
                    };
                    self.feedback(UiSound::Move);
                }
                Nav::Down => self.bump_edge(0.0, 1.0),
                Nav::Confirm => match self.actions_focus {
                    0 => self.open_all_games(),
                    1 => self.add_game_dialog(),
                    _ => self.show_browser_form = true,
                },
                Nav::Search => self.open_search(),
                Nav::Menu => self.open_settings(),
                Nav::First => self.actions_focus = 0,
                Nav::Last => self.actions_focus = 2,
                _ => {}
            },
            FocusZone::Library => match nav {
                Nav::Left => self.move_in_row(-1),
                Nav::Right => self.move_in_row(1),
                Nav::PageLeft => self.move_in_row(-5),
                Nav::PageRight => self.move_in_row(5),
                Nav::First => self.move_in_row(isize::MIN / 2),
                Nav::Last => self.move_in_row(isize::MAX / 2),
                Nav::Up => {
                    if self.row_focus > 0 {
                        self.move_row(-1);
                    } else {
                        // Вверх из первого ряда — на поиск, НЕ на
                        // питание: случайный ↑ не должен подводить
                        // к выключению.
                        self.focus_zone = FocusZone::TopBar;
                        self.top_focus = 0;
                        self.feedback(UiSound::Move);
                    }
                }
                Nav::Down => {
                    if self.row_focus + 1 < self.rows.len() {
                        self.move_row(1);
                    } else if self.banner_retry_visible() {
                        self.focus_zone = FocusZone::Banner;
                        self.feedback(UiSound::Move);
                    } else {
                        self.focus_zone = FocusZone::Actions;
                        self.feedback(UiSound::Move);
                    }
                }
                // A — играть сразу; экран игры — Y (детали).
                Nav::Confirm => self.launch_selected(),
                Nav::Delete => self.open_dialog(Dialog::Remove),
                // B/○ не закрывает мгновенно: настоящее меню
                // питания ПК с подтверждением действий.
                Nav::Back => self.open_power_menu(),
                // X и RB — избранное; рескан живёт в настройках/меню.
                Nav::Alt => self.toggle_favorite_selected(),
                // Удержание Confirm / M — меню игры.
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
        let Some(game) = self.lib.library().games.get(self.selected).cloned() else {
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
                if menu.focus == 0 {
                    self.bump_edge(0.0, -1.0);
                } else {
                    if let Some(menu) = &mut self.context_menu {
                        menu.focus -= 1;
                    }
                    self.feedback(UiSound::Move);
                }
            }
            Nav::Down => {
                if menu.focus + 1 >= items.len() {
                    self.bump_edge(0.0, 1.0);
                } else {
                    if let Some(menu) = &mut self.context_menu {
                        menu.focus += 1;
                    }
                    self.feedback(UiSound::Move);
                }
            }
            Nav::First => {
                if let Some(menu) = &mut self.context_menu {
                    menu.focus = 0;
                }
            }
            Nav::Last => {
                if let Some(menu) = &mut self.context_menu {
                    menu.focus = items.len().saturating_sub(1);
                }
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
        let buffer = kb.buffer.clone();
        let results = if is_search {
            self.search_results(&buffer)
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
                                // Сетка: вверх — на ряд выше, с
                                // первого ряда — обратно на клавиатуру.
                                if kb.result_focus >= kb.result_cols.max(1) {
                                    kb.result_focus -= kb.result_cols.max(1);
                                } else {
                                    kb.in_results = false;
                                }
                                moved = true;
                            }
                            Nav::Down => {
                                let next = kb.result_focus + kb.result_cols.max(1);
                                if next < results.len() {
                                    kb.result_focus = next;
                                    moved = true;
                                }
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
                                if kb.mode == KbMode::Search {
                                    self.last_search_layout_ru = Some(kb.layout_ru);
                                }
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
                // Фокус на колонке разделов: вверх/вниз — раздел,
                // вправо/Confirm — в список, Back — закрыть.
                if self.settings_focus_sections && self.settings_query.is_empty() {
                    match nav {
                        Nav::Up => self.switch_settings_section(-1),
                        Nav::Down => self.switch_settings_section(1),
                        Nav::Right | Nav::Confirm => {
                            self.settings_focus_sections = false;
                            self.feedback(UiSound::Move);
                        }
                        Nav::Back | Nav::Menu => self.close_settings(),
                        Nav::PageLeft => self.switch_settings_section(-1),
                        Nav::PageRight => self.switch_settings_section(1),
                        _ => {}
                    }
                    return;
                }
                match nav {
                    Nav::Up => {
                        let before = self.settings_focus;
                        self.settings_focus = self.settings_focus.saturating_sub(1);
                        self.settings_scroll_pending = true;
                        if self.settings_focus != before {
                            self.feedback(UiSound::Move);
                        } else {
                            self.bump_edge(0.0, -1.0);
                        }
                    }
                    Nav::Down => {
                        let before = self.settings_focus;
                        self.settings_focus =
                            (self.settings_focus + 1).min(rows.len().saturating_sub(1));
                        self.settings_scroll_pending = true;
                        if self.settings_focus != before {
                            self.feedback(UiSound::Move);
                        } else {
                            self.bump_edge(0.0, 1.0);
                        }
                    }
                    Nav::First => {
                        self.settings_focus = 0;
                        self.settings_scroll_pending = true;
                    }
                    Nav::Last => {
                        self.settings_focus = rows.len().saturating_sub(1);
                        self.settings_scroll_pending = true;
                    }
                    Nav::PageLeft => self.switch_settings_section(-1),
                    Nav::PageRight => self.switch_settings_section(1),
                    Nav::Left | Nav::Right => {
                        if let Some(&row) = rows.get(self.settings_focus) {
                            // ←/→ в списке меняют значения; в разделы
                            // уходим только с левого края значения
                            // (или с нерегулируемого пункта) и по B.
                            let at_left_edge = nav == Nav::Left
                                && self.settings_query.is_empty()
                                && (!Self::settings_row_adjustable(row)
                                    || self.settings_row_at_left_edge(row));
                            if at_left_edge {
                                self.settings_focus_sections = true;
                                self.feedback(UiSound::Move);
                            } else if !self.adjust_settings_row(row, nav, ctx) {
                                self.bump_edge(if nav == Nav::Left { -1.0 } else { 1.0 }, 0.0);
                            }
                        }
                    }
                    Nav::Confirm => {
                        if let Some(&row) = rows.get(self.settings_focus) {
                            self.activate_settings_row(row, ctx);
                        }
                    }
                    Nav::Search => self.open_settings_search(),
                    Nav::Back | Nav::Menu => {
                        if !self.settings_query.is_empty() {
                            self.settings_query.clear();
                            self.settings_focus = 0;
                            self.feedback(UiSound::Back);
                        } else if nav == Nav::Back {
                            // B из списка — сначала в разделы,
                            // повторный B (уже в разделах) закрывает.
                            self.settings_focus_sections = true;
                            self.feedback(UiSound::Move);
                        } else {
                            self.close_settings();
                        }
                    }
                    Nav::Select => self.toggle_fullscreen(ctx),
                    _ => {}
                }
            }
            // Подэкран рядов: вверх/вниз — фокус, Confirm и ←/→ —
            // переключатель, LT/RT (PgUp/PgDn) — порядок включённого
            // ряда, Back — в список настроек.
            SettingsMode::Rows => {
                let candidates = self.library_row_candidates();
                let focused_id = candidates
                    .get(self.rows_focus)
                    .map(|candidate| candidate.id.clone());
                match nav {
                    Nav::Up => {
                        let before = self.rows_focus;
                        self.rows_focus = self.rows_focus.saturating_sub(1);
                        self.rows_scroll_pending = true;
                        if self.rows_focus != before {
                            self.feedback(UiSound::Move);
                        } else {
                            self.bump_edge(0.0, -1.0);
                        }
                    }
                    Nav::Down => {
                        let before = self.rows_focus;
                        self.rows_focus =
                            (self.rows_focus + 1).min(candidates.len().saturating_sub(1));
                        self.rows_scroll_pending = true;
                        if self.rows_focus != before {
                            self.feedback(UiSound::Move);
                        } else {
                            self.bump_edge(0.0, 1.0);
                        }
                    }
                    Nav::First => {
                        self.rows_focus = 0;
                        self.rows_scroll_pending = true;
                    }
                    Nav::Last => {
                        self.rows_focus = candidates.len().saturating_sub(1);
                        self.rows_scroll_pending = true;
                    }
                    Nav::Confirm => {
                        if let Some(id) = focused_id {
                            self.toggle_library_row(&id);
                        }
                    }
                    Nav::Left | Nav::Right => {
                        if let Some(id) = focused_id {
                            self.set_library_row_enabled(&id, nav == Nav::Right);
                        }
                    }
                    Nav::PageLeft => {
                        if let Some(id) = focused_id {
                            self.move_library_row(&id, -1);
                        }
                    }
                    Nav::PageRight => {
                        if let Some(id) = focused_id {
                            self.move_library_row(&id, 1);
                        }
                    }
                    Nav::Back => {
                        self.settings_mode = SettingsMode::List;
                        self.pads.last_pressed = None;
                        self.save_settings_now();
                        self.feedback(UiSound::Back);
                    }
                    _ => {}
                }
            }
            // Отдельные режимы: выход только кнопкой «назад» (B/○ / Esc),
            // навигация списка здесь не работает и не перехватывается.
            SettingsMode::Deadzone
            | SettingsMode::Tester
            | SettingsMode::Remap(_)
            | SettingsMode::Diagnostics
            | SettingsMode::About => {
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
                if self.empty_focus == 0 {
                    self.bump_edge(-1.0, 0.0);
                } else {
                    self.empty_focus -= 1;
                    self.feedback(UiSound::Move);
                }
            }
            Nav::Down | Nav::Right => {
                if self.empty_focus + 1 >= ACTIONS_COUNT {
                    self.bump_edge(1.0, 0.0);
                } else {
                    self.empty_focus += 1;
                    self.feedback(UiSound::Move);
                }
            }
            Nav::First => self.empty_focus = 0,
            Nav::Last => self.empty_focus = ACTIONS_COUNT - 1,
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

    /// Текстура обложки через ArtService: декодирование ставится
    /// в пул задач, до готовности рисуется плейсхолдер.
    pub(super) fn texture_for(
        &mut self,
        id: &str,
        cover: Option<&PathBuf>,
    ) -> Option<TextureHandle> {
        self.art.request_texture(id, cover, &self.tasks)
    }

    pub(super) fn current_frame(&self) -> Option<TextureHandle> {
        let game = self.lib.library().games.get(self.selected)?;
        let loaded = self.art.backdrop(&game.id)?;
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
            if self.lib.settings().reduce_motion {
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
                .and_then(|id| self.lib.library().games.iter().position(|g| &g.id == id));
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
            .and_then(|id| self.art.backdrop(id))
            .map(|b| b.frames.len())
            .unwrap_or(0);
        if !self.lib.settings().reduce_motion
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
        let loaded = self.art.backdrop(game_id?)?;
        if loaded.frames.is_empty() {
            return None;
        }
        Some(loaded.frames[self.frame_idx % loaded.frames.len()].clone())
    }

    /// Режим перерисовки текущего состояния. Чистая логика —
    /// в `repaint_mode_for`, здесь только собираем входы.
    pub(super) fn repaint_mode(&self, focused: bool) -> RepaintMode {
        let toast_animating = self
            .toast
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() < Duration::from_secs(6));
        let backdrop_moving = !self.lib.settings().reduce_motion
            && self.current_frame().is_some()
            && self.dialog.is_none()
            && !self.show_settings;
        repaint_mode_for(RepaintInputs {
            boot: self.boot_active(),
            game_running: self.any_game_running(),
            focused,
            // Свежий ввод при потерянном фокусе: пользователь уже
            // вернулся в PlayDeck (геймпад/клавиатура), а ОС фокус
            // окну не отдала. Интерфейс обязан быть активным, а
            // watchdog в update вернёт foreground. Во время игры
            // ввод геймпада — ввод в игру, не в PlayDeck, поэтому
            // recent_input учитывается только без запущенной игры
            // (см. repaint_mode_for).
            recent_input: self.last_input.elapsed() < Duration::from_secs(3),
            animating: toast_animating
                || self.transition.is_some()
                || self.close_veil.is_some()
                || (self.show_settings && self.settings_mode != SettingsMode::List),
            idle: self.last_input.elapsed(),
            backdrop_moving,
        })
    }
}

/// Режим перерисовки интерфейса. Явная машина состояний вместо
/// россыпи условий: переходы логируются в update, текущий режим
/// виден в диагностике. Баг v0.6.7: после закрытия игры вручную
/// окно не получало фокус обратно, и `!focused` навсегда давал
/// интервал 500 мс — интерфейс работал в ~2-3 fps, хотя
/// пользователь уже листал библиотеку геймпадом. Плюс троттлинг
/// «игра запущена» действовал и в фокусе, и от одного факта
/// вооружения кнопки PS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RepaintMode {
    /// Активный интерфейс: repaint сразу, темп — vsync.
    Active,
    /// Покой с движущимся фоном (Ken Burns ~30 fps).
    IdleBackdrop,
    /// Покой без движения фона.
    Idle,
    /// Долгий простой / скринсейвер.
    Screensaver,
    /// Игра запущена и окно не в фокусе: кадры нужны только
    /// наблюдателям процессов, детект кнопки PS — в фоне.
    GameBackground,
    /// Окно без фокуса и без свежего ввода.
    Unfocused,
}

impl RepaintMode {
    pub(super) fn interval(self) -> Option<Duration> {
        match self {
            RepaintMode::Active => None,
            RepaintMode::IdleBackdrop => Some(Duration::from_millis(33)),
            RepaintMode::Idle => Some(Duration::from_millis(120)),
            RepaintMode::Screensaver => Some(Duration::from_millis(250)),
            RepaintMode::GameBackground | RepaintMode::Unfocused => {
                Some(Duration::from_millis(500))
            }
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            RepaintMode::Active => "active (vsync)",
            RepaintMode::IdleBackdrop => "idle-backdrop 33ms",
            RepaintMode::Idle => "idle 120ms",
            RepaintMode::Screensaver => "screensaver 250ms",
            RepaintMode::GameBackground => "game-background 500ms",
            RepaintMode::Unfocused => "unfocused 500ms",
        }
    }
}

/// Входы выбора режима repaint (чистая функция — тесты).
#[derive(Clone, Copy, Debug)]
pub(super) struct RepaintInputs {
    pub boot: bool,
    pub game_running: bool,
    pub focused: bool,
    pub recent_input: bool,
    pub animating: bool,
    pub idle: Duration,
    pub backdrop_moving: bool,
}

pub(super) fn repaint_mode_for(input: RepaintInputs) -> RepaintMode {
    if input.boot {
        return RepaintMode::Active;
    }
    if input.game_running && !input.focused {
        // Игра на переднем плане: PlayDeck в фоне, редкие кадры.
        // Свежий ввод геймпада здесь — ввод в игру, не повод
        // оживлять интерфейс позади неё.
        return RepaintMode::GameBackground;
    }
    if !input.focused {
        // Игры нет, а фокуса нет: если пользователь только что
        // давал ввод, он уже в PlayDeck — активный режим, фокус
        // вернёт watchdog. Без ввода — честный троттлинг.
        return if input.recent_input {
            RepaintMode::Active
        } else {
            RepaintMode::Unfocused
        };
    }
    // Окно в фокусе: запущенная игра и вооружённая кнопка PS
    // троттлинг не дают — пользователь смотрит в PlayDeck.
    if input.animating || input.idle <= Duration::from_secs(4) {
        return RepaintMode::Active;
    }
    if input.idle > Duration::from_secs(180) {
        return RepaintMode::Screensaver;
    }
    if input.backdrop_moving {
        RepaintMode::IdleBackdrop
    } else {
        RepaintMode::Idle
    }
}

#[cfg(test)]
mod repaint_mode_tests {
    use super::*;

    fn inputs() -> RepaintInputs {
        RepaintInputs {
            boot: false,
            game_running: false,
            focused: true,
            recent_input: true,
            animating: false,
            idle: Duration::ZERO,
            backdrop_moving: false,
        }
    }

    #[test]
    fn after_game_close_unfocused_with_input_is_active() {
        // Регрессия v0.6.7: игра закрыта вручную, ОС фокус окну
        // не вернула, пользователь листает геймпадом — было
        // 500 мс (~2 fps), должно быть vsync.
        let mut input = inputs();
        input.focused = false;
        assert_eq!(repaint_mode_for(input), RepaintMode::Active);
        assert_eq!(repaint_mode_for(input).interval(), None);
    }

    #[test]
    fn game_running_unfocused_throttles_despite_pad_input() {
        let mut input = inputs();
        input.game_running = true;
        input.focused = false;
        assert_eq!(repaint_mode_for(input), RepaintMode::GameBackground);
    }

    #[test]
    fn game_running_focused_is_active() {
        // Alt-tab в PlayDeck во время игры: интерфейс живой.
        let mut input = inputs();
        input.game_running = true;
        assert_eq!(repaint_mode_for(input), RepaintMode::Active);
    }

    #[test]
    fn unfocused_without_input_throttles() {
        let mut input = inputs();
        input.focused = false;
        input.recent_input = false;
        assert_eq!(repaint_mode_for(input), RepaintMode::Unfocused);
    }

    #[test]
    fn idle_ladder_unchanged() {
        let mut input = inputs();
        input.recent_input = false;
        input.idle = Duration::from_secs(30);
        assert_eq!(repaint_mode_for(input), RepaintMode::Idle);
        input.backdrop_moving = true;
        assert_eq!(repaint_mode_for(input), RepaintMode::IdleBackdrop);
        input.idle = Duration::from_secs(300);
        assert_eq!(repaint_mode_for(input), RepaintMode::Screensaver);
    }
}
