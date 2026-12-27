use super::*;

impl eframe::App for PlayDeck {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_settings_now();
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Масштаб UI от высоты экрана: дизайн-холст ~1080 логических
        // пикселей по высоте на любом экране (768p, 4K, ultrawide),
        // поверх — пользовательский множитель из настроек.
        {
            let logical_height = ctx.screen_rect().height() * ctx.zoom_factor();
            let desired = auto_ui_scale(logical_height, self.settings.ui_scale);
            if (desired - ctx.zoom_factor()).abs() > 0.005 {
                ctx.set_zoom_factor(desired);
            }
        }
        if !self.fullscreen_forced {
            self.fullscreen_forced = true;
            if self.settings.monitor_index > 0 && (self.settings.fullscreen || self.settings.kiosk)
            {
                self.apply_monitor(ctx);
            } else if self.settings.fullscreen || self.settings.kiosk {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            }
        }
        // Отложенный вход в fullscreen после переезда на монитор.
        if let Some(frames) = self.pending_monitor_frames {
            if frames <= 1 {
                self.pending_monitor_frames = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(false));
            } else {
                self.pending_monitor_frames = Some(frames - 1);
            }
        }
        // Режим «приставка»: курсор прячется, пока мышь не двигается.
        if self.settings.kiosk && self.last_mouse_move.elapsed() > Duration::from_secs(3) {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let focused = ctx.input(|i| i.focused);
        ctx.request_repaint_after(self.repaint_interval(focused));

        // Мышь: ховер выбирает карточку, только если мышь реально
        // двигалась — иначе лента, прокручиваясь под неподвижным
        // курсором у края, листала бы всю библиотеку сама.
        let pointer_pos = ctx.input(|i| i.pointer.latest_pos());
        self.mouse_moved = match (pointer_pos, self.last_mouse_pos) {
            (Some(pos), Some(prev)) => pos.distance(prev) > 2.0,
            _ => false,
        };
        if pointer_pos.is_some() {
            self.last_mouse_pos = pointer_pos;
        }
        if self.mouse_moved {
            self.last_mouse_move = Instant::now();
        }
        if self.mouse_moved || ctx.input(|i| i.pointer.any_click()) {
            self.last_input = Instant::now();
        }

        // Возврат фокуса окну — повод тихо пересканировать Steam.
        if focused && !self.was_focused && self.last_scan.elapsed() > Duration::from_secs(60) {
            self.queue_scan(false);
        }
        self.was_focused = focused;
        if self.last_scan.elapsed() > Duration::from_secs(STEAM_RESCAN_SECS) {
            self.queue_scan(false);
        }

        // --- Результаты фоновых задач
        while let Ok((game_id, path)) = self.cover_dl_rx.try_recv() {
            self.cover_dl_active = self.cover_dl_active.saturating_sub(1);
            self.cover_dl_queued.remove(&game_id);
            if let Some(path) = path {
                if let Some(game) = self.library.games.iter_mut().find(|g| g.id == game_id) {
                    game.cover = Some(path);
                }
                self.cover_img_failed.remove(&game_id);
                self.library.save();
            }
        }
        self.pump_cover_downloads();
        while let Ok((game_id, image)) = self.cover_img_rx.try_recv() {
            self.cover_img_pending.remove(&game_id);
            match image {
                Some(image) => {
                    let tex = ctx.load_texture(&game_id, image, TextureOptions::LINEAR);
                    self.textures.insert(game_id, tex);
                }
                None => {
                    self.cover_img_failed.insert(game_id);
                }
            }
        }
        self.pump_cover_decodes();
        while let Ok((game_id, data)) = self.backdrop_rx.try_recv() {
            self.backdrop_active = self.backdrop_active.saturating_sub(1);
            self.backdrop_pending.remove(&game_id);
            let frames = data
                .frames
                .into_iter()
                .enumerate()
                .map(|(i, image)| {
                    ctx.load_texture(format!("bg:{game_id}:{i}"), image, TextureOptions::LINEAR)
                })
                .collect();
            let is_shown = self.shown_game.as_deref() == Some(game_id.as_str());
            self.backdrops.insert(
                game_id,
                LoadedBackdrop {
                    frames,
                    description: data.description,
                    genres: data.genres,
                },
            );
            self.hero_cache = None;
            if is_shown {
                self.frame_idx = 0;
                self.frame_since = Instant::now();
            }
            self.evict_pending = true;
        }
        self.pump_backdrops();
        while let Ok((bundle, manual)) = self.scan_rx.try_recv() {
            self.apply_scan(bundle, manual);
        }
        while let Ok((game_id, icon)) = self.icon_rx.try_recv() {
            self.icon_pending.remove(&game_id);
            if let Some(icon) = icon {
                if let Some(game) = self.library.games.iter_mut().find(|g| g.id == game_id) {
                    if game.cover.is_none() && !game.custom_cover {
                        game.cover = Some(icon);
                        self.cover_img_failed.remove(&game_id);
                        self.library.save();
                    }
                }
            }
        }
        while let Ok((info, manual)) = self.update_rx.try_recv() {
            self.update_checking = false;
            match info {
                Some(info) => {
                    if info.is_newer {
                        self.toast(match self.lang() {
                            Lang::Ru => format!(
                                "Доступно обновление PlayDeck {} (у тебя {}) — детали в настройках",
                                info.latest,
                                env!("CARGO_PKG_VERSION")
                            ),
                            Lang::En => format!(
                                "PlayDeck {} is available (you have {}) — see Settings",
                                info.latest,
                                env!("CARGO_PKG_VERSION")
                            ),
                        });
                    } else if manual {
                        self.toast(match self.lang() {
                            Lang::Ru => format!(
                                "У тебя последняя версия PlayDeck {}",
                                env!("CARGO_PKG_VERSION")
                            ),
                            Lang::En => format!(
                                "You have the latest PlayDeck {}",
                                env!("CARGO_PKG_VERSION")
                            ),
                        });
                    }
                    self.update_info = Some(info);
                }
                None => {
                    if manual {
                        self.toast(match self.lang() {
                            Lang::Ru => {
                                "Не удалось проверить обновления (нет сети или GitHub недоступен)"
                            }
                            Lang::En => "Update check failed (offline or GitHub unavailable)",
                        });
                    }
                }
            }
        }

        // Фон выбранной игры и соседей по ряду — заранее, в фоне.
        let neighbor_indices: Vec<usize> = self
            .rows
            .get(self.row_focus)
            .map(|row| {
                let col = row
                    .indices
                    .iter()
                    .position(|&i| i == self.selected)
                    .unwrap_or(0);
                [-1isize, 0, 1]
                    .iter()
                    .filter_map(|offset| {
                        let idx = col as isize + offset;
                        if idx >= 0 {
                            row.indices.get(idx as usize).copied()
                        } else {
                            None
                        }
                    })
                    .collect()
            })
            .unwrap_or_else(|| vec![self.selected]);
        for (pos, game_idx) in neighbor_indices.iter().enumerate() {
            let priority = *game_idx == self.selected;
            let _ = pos;
            {
                if let Some(game) = self.library.games.get(*game_idx) {
                    if game.source == Source::Steam {
                        if let Some(appid) = game.appid {
                            let id = game.id.clone();
                            self.ensure_backdrop(&id, appid, priority);
                        }
                    }
                }
            }
        }
        self.advance_backdrop();
        if self.evict_pending {
            self.evict_pending = false;
            self.evict_far_textures();
        }

        // Время игры для локальных игр.
        if let Some((game_id, child, started)) = &mut self.running {
            if let Ok(Some(_)) = child.try_wait() {
                let secs = started.elapsed().as_secs();
                let game_id = game_id.clone();
                if let Some(g) = self.library.games.iter_mut().find(|g| g.id == game_id) {
                    g.playtime_secs += secs;
                }
                self.launch_guard.mark_finished(&game_id);
                self.library.save();
                self.hero_cache = None;
                self.running = None;
                self.last_input = Instant::now();
            }
        }

        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            self.add_paths(dropped);
        }

        // Отложенное сохранение настроек (выбор игры, мёртвая зона):
        // не пишем файл на каждое движение фокуса.
        if let Some(since) = self.settings_dirty_since {
            if since.elapsed() > Duration::from_millis(800) {
                self.save_settings_now();
            }
        }

        // --- Ввод: геймпад
        let capture = if self.show_settings && self.settings_mode != SettingsMode::List {
            Capture::SettingsMode
        } else {
            Capture::Normal
        };
        let mut navs = self.pads.poll(dt, &self.settings, capture);
        if !navs.is_empty() {
            self.last_pad_nav = Instant::now();
            self.last_input = Instant::now();
        }

        // Переназначение: захватываем нажатую кнопку (кроме B/○ —
        // она отменяет режим через Nav::Back выше по потоку).
        if self.show_settings {
            if let SettingsMode::Remap(action) = self.settings_mode.clone() {
                if let Some(button) = self.pads.last_pressed.take() {
                    if button != Button::East {
                        match apply_remap(&mut self.settings, &action, button) {
                            Ok(()) => {
                                self.save_settings_now();
                                self.settings_mode = SettingsMode::List;
                                self.remap_error = None;
                                self.toast(format!(
                                    "Кнопка назначена: {}",
                                    button_label(self.pads.kind, button)
                                ));
                            }
                            Err(e) => self.remap_error = Some(e),
                        }
                    }
                }
            }
        }

        // Мёртвая зона: крестовина ←→ регулирует, стики при этом
        // свободно тестируются и навигацию не дёргают.
        if self.show_settings && self.settings_mode == SettingsMode::Deadzone {
            let held = if self.pads.pressed.contains(&Button::DPadLeft) {
                Some(Nav::Left)
            } else if self.pads.pressed.contains(&Button::DPadRight) {
                Some(Nav::Right)
            } else {
                None
            };
            if let Some(dir) = self.deadzone_repeater.update(held, dt) {
                self.adjust_deadzone(dir);
            }
        }

        // --- Ввод: клавиатура. Repeat-события игнорируются для всех
        // действий (запуск, удаление, выход не срабатывают пачками);
        // направления идут через тот же повторитель, что и геймпад:
        // начальная задержка + умеренный повтор при удержании.
        let (pressed, held_dir) = ctx.input(|i| {
            let mut pressed = HashSet::new();
            for event in &i.events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    ..
                } = event
                {
                    pressed.insert(*key);
                }
            }
            let held = if i.keys_down.contains(&egui::Key::ArrowLeft) {
                Some(Nav::Left)
            } else if i.keys_down.contains(&egui::Key::ArrowRight) {
                Some(Nav::Right)
            } else if i.keys_down.contains(&egui::Key::ArrowUp) {
                Some(Nav::Up)
            } else if i.keys_down.contains(&egui::Key::ArrowDown) {
                Some(Nav::Down)
            } else {
                None
            };
            (pressed, held)
        });
        let mut key_navs: Vec<Nav> = Vec::new();
        if !self.show_browser_form {
            if let Some(dir) = self.keyboard_repeater.update(held_dir, dt) {
                // В режиме мёртвой зоны стрелки регулируют слайдер.
                if self.show_settings && self.settings_mode == SettingsMode::Deadzone {
                    if dir == Nav::Left || dir == Nav::Right {
                        self.adjust_deadzone(dir);
                    }
                } else if !(self.show_settings && self.settings_mode != SettingsMode::List) {
                    key_navs.push(dir);
                }
            }
            if pressed.contains(&egui::Key::Enter) {
                key_navs.push(Nav::Confirm);
            }
            if pressed.contains(&egui::Key::Escape) {
                key_navs.push(Nav::Back);
            }
            if pressed.contains(&egui::Key::F5) && self.keyboard.is_none() {
                key_navs.push(Nav::Alt);
            }
            if self.keyboard.is_none()
                && (pressed.contains(&egui::Key::Delete) || pressed.contains(&egui::Key::M))
            {
                // Delete/M открывают меню игры; удаление — только через него.
                key_navs.push(Nav::Context);
            }
            if self.keyboard.is_none()
                && (pressed.contains(&egui::Key::Slash) || pressed.contains(&egui::Key::F3))
            {
                key_navs.push(Nav::Search);
            }
            if pressed.contains(&egui::Key::PageDown) {
                key_navs.push(Nav::PageRight);
            }
            if pressed.contains(&egui::Key::PageUp) {
                key_navs.push(Nav::PageLeft);
            }
            if self.keyboard.is_some() && pressed.contains(&egui::Key::Backspace) {
                key_navs.push(Nav::Alt);
            }
        } else {
            self.keyboard_repeater.reset();
            if pressed.contains(&egui::Key::Escape) {
                key_navs.push(Nav::Back);
            }
        }
        if !pressed.is_empty() {
            self.last_input = Instant::now();
        }
        // Физическая клавиатура тоже печатает в поиск/переименование.
        if self.keyboard.is_some() {
            let typed: String = ctx.input(|i| {
                i.events
                    .iter()
                    .filter_map(|event| match event {
                        egui::Event::Text(text) => Some(text.clone()),
                        _ => None,
                    })
                    .collect()
            });
            if !typed.is_empty() {
                if let Some(kb) = &mut self.keyboard {
                    for ch in typed.chars().filter(|c| !c.is_control()) {
                        kb.buffer.push(ch);
                    }
                    kb.result_focus = 0;
                }
            }
        }

        // Анимация запуска пропускается любой кнопкой, и это нажатие
        // не должно заодно запустить игру / открыть диалог.
        if self.boot_active()
            && (!navs.is_empty() || !pressed.is_empty() || ctx.input(|i| i.pointer.any_click()))
        {
            self.boot_done = true;
            navs.clear();
            key_navs.clear();
        } else {
            if pressed.contains(&egui::Key::F11) && self.dialog.is_none() {
                self.toggle_fullscreen(ctx);
            }
            if pressed.contains(&egui::Key::F2)
                && self.dialog.is_none()
                && self.keyboard.is_none()
                && self.context_menu.is_none()
            {
                if self.show_settings {
                    self.close_settings();
                } else {
                    self.open_settings();
                }
            }
            for nav in navs.into_iter().chain(key_navs) {
                self.handle_nav(nav, ctx);
            }
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BG))
            .show(ctx, |ui| {
                self.draw(ui, ctx, dt);
            });

        if self.show_browser_form {
            self.draw_browser_form(ctx);
        }
        if self.show_settings {
            self.draw_settings(ctx);
        }
        if self.context_menu.is_some() {
            self.draw_context_menu(ctx);
        }
        if self.keyboard.is_some() {
            self.draw_keyboard(ctx);
        }
        if let Some(dialog) = self.dialog {
            self.draw_dialog(ctx, dialog);
        }
        if self.boot_active() {
            self.draw_boot(ctx);
        }
    }
}
