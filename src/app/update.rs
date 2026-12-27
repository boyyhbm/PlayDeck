use super::*;

/// Полная клавиатурная навигация: клавиша -> действие.
/// Чистая функция для сценарных тестов. WASD работает, только
/// когда экранная клавиатура закрыта (иначе буквы печатают поиск).
pub(super) fn keyboard_navs(
    pressed: &HashSet<egui::Key>,
    keyboard_open: bool,
    browser_form_open: bool,
) -> Vec<Nav> {
    let mut navs = Vec::new();
    if browser_form_open {
        if pressed.contains(&egui::Key::Escape) {
            navs.push(Nav::Back);
        }
        return navs;
    }
    if pressed.contains(&egui::Key::Enter) {
        navs.push(Nav::Confirm);
    }
    if pressed.contains(&egui::Key::Escape) {
        navs.push(Nav::Back);
    }
    if pressed.contains(&egui::Key::F5) && !keyboard_open {
        navs.push(Nav::Alt);
    }
    if !keyboard_open && pressed.contains(&egui::Key::M) {
        navs.push(Nav::Context);
    }
    if !keyboard_open && pressed.contains(&egui::Key::Delete) {
        navs.push(Nav::Delete);
    }
    if !keyboard_open && (pressed.contains(&egui::Key::Slash) || pressed.contains(&egui::Key::F3)) {
        navs.push(Nav::Search);
    }
    if pressed.contains(&egui::Key::PageDown) {
        navs.push(Nav::PageRight);
    }
    if pressed.contains(&egui::Key::PageUp) {
        navs.push(Nav::PageLeft);
    }
    if pressed.contains(&egui::Key::Home) {
        navs.push(Nav::First);
    }
    if pressed.contains(&egui::Key::End) {
        navs.push(Nav::Last);
    }
    if keyboard_open && pressed.contains(&egui::Key::Backspace) {
        navs.push(Nav::Alt);
    }
    navs
}

/// Удерживаемое направление с клавиатуры: стрелки и WASD.
pub(super) fn keyboard_held_direction(
    keys_down: &HashSet<egui::Key>,
    keyboard_open: bool,
) -> Option<Nav> {
    let wasd = !keyboard_open;
    if keys_down.contains(&egui::Key::ArrowLeft) || (wasd && keys_down.contains(&egui::Key::A)) {
        Some(Nav::Left)
    } else if keys_down.contains(&egui::Key::ArrowRight)
        || (wasd && keys_down.contains(&egui::Key::D))
    {
        Some(Nav::Right)
    } else if keys_down.contains(&egui::Key::ArrowUp) || (wasd && keys_down.contains(&egui::Key::W))
    {
        Some(Nav::Up)
    } else if keys_down.contains(&egui::Key::ArrowDown)
        || (wasd && keys_down.contains(&egui::Key::S))
    {
        Some(Nav::Down)
    } else {
        None
    }
}

impl PlayDeck {
    /// Перепроверка геометрии окна после сна/пробуждения/смены
    /// монитора/возврата фокуса: окно на исчезнувшем мониторе
    /// возвращается на видимый, fullscreen по настройкам
    /// восстанавливается, если ОС его сбросила.
    pub(super) fn check_window_geometry(&mut self, ctx: &egui::Context, reason: &str) {
        self.monitors = install::list_monitors();
        let (outer_rect, viewport_fullscreen, dpi) = ctx.input(|i| {
            let viewport = i.viewport();
            (
                viewport.outer_rect.or(viewport.inner_rect),
                viewport.fullscreen,
                viewport.native_pixels_per_point.unwrap_or(1.0).max(0.5),
            )
        });
        let want_fullscreen = self.lib.settings().fullscreen || self.lib.settings().kiosk;
        if want_fullscreen && viewport_fullscreen == Some(false) && self.fullscreen_forced {
            crate::log::warn(format!(
                "окно: fullscreen потерян ({reason}), восстанавливаем"
            ));
            if self.lib.settings().monitor_index > 0 {
                self.apply_monitor(ctx);
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(false));
            }
            return;
        }
        if want_fullscreen {
            return; // в fullscreen геометрию держит ОС
        }
        let Some(rect) = outer_rect else {
            return; // Wayland не отдаёт позицию окна — честно пропускаем
        };
        // Мониторы install::list_monitors — физические пиксели,
        // outer_rect — логические точки: приводим к одним единицам.
        let monitors: Vec<crate::window_guard::RectF> = self
            .monitors
            .iter()
            .map(|&(x, y, w, h)| {
                crate::window_guard::RectF::new(
                    x as f32 / dpi,
                    y as f32 / dpi,
                    w as f32 / dpi,
                    h as f32 / dpi,
                )
            })
            .collect();
        let window =
            crate::window_guard::RectF::new(rect.min.x, rect.min.y, rect.width(), rect.height());
        if let Some((x, y)) = crate::window_guard::rescue_position(window, &monitors) {
            crate::log::warn(format!(
                "окно: оказалось вне видимых мониторов ({reason}), возвращаем на ({x:.0}, {y:.0})"
            ));
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(Pos2::new(x, y)));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }
}

impl eframe::App for PlayDeck {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        sound::set_ambient(false, 0.0);
        if self.uninstalling {
            // Удаление уже идёт: сохранение пересоздало бы папку данных.
            return;
        }
        self.save_settings_now();
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.screen_rect = ctx.screen_rect();
        // Тема кадра: режим/акцент/авто по времени применяются сразу.
        let theme_before = self.theme;
        self.refresh_theme();
        if self.theme != theme_before {
            let mut visuals = if self.theme.light {
                egui::Visuals::light()
            } else {
                egui::Visuals::dark()
            };
            visuals.window_fill = self.theme.surface;
            visuals.panel_fill = self.theme.bg;
            visuals.override_text_color = Some(self.theme.ink);
            for widget in [
                &mut visuals.widgets.noninteractive,
                &mut visuals.widgets.inactive,
                &mut visuals.widgets.hovered,
                &mut visuals.widgets.active,
            ] {
                widget.corner_radius = egui::CornerRadius::same(12);
            }
            ctx.set_visuals(visuals);
        }
        // Очередь шагов вибрации и амбиент меню.
        {
            let now = Instant::now();
            let mut due = Vec::new();
            self.pending_vibrations.retain(|(at, magnitude, ms)| {
                if *at <= now {
                    due.push((*magnitude, *ms));
                    false
                } else {
                    true
                }
            });
            for (magnitude, ms) in due {
                self.pads.vibrate_step(magnitude, ms);
            }
        }
        self.ensure_ambient();
        // Быстрый старт: замер до первого кадра/интерактива в лог,
        // тяжёлая инициализация — после первого кадра.
        if !self.first_frame_logged {
            self.first_frame_logged = true;
            crate::log::info(format!(
                "старт: первый кадр через {} мс от запуска процесса, интерфейс интерактивен (ряды из кэша)",
                crate::process_elapsed_ms()
            ));
        } else if !self.deferred_done {
            self.deferred_init();
        }
        // Сон/пробуждение: большой разрыв между кадрами при живом
        // процессе — повод перепроверить мониторы и геометрию.
        let frame_gap = self.last_frame_at.elapsed();
        self.last_frame_at = Instant::now();
        if frame_gap > Duration::from_secs(10) && self.fullscreen_forced {
            crate::log::info(format!(
                "окно: пауза кадра {} с (сон/пробуждение?), перепроверяем геометрию",
                frame_gap.as_secs()
            ));
            self.check_window_geometry(ctx, "пробуждение");
            self.queue_scan(false);
        }
        // Запрос фокуса от второго запуска (один экземпляр):
        // поднимаем своё окно сами — на Wayland иначе нельзя.
        if self.last_window_check.elapsed() > Duration::from_millis(500) {
            self.last_window_check = Instant::now();
            let focus_requested = self
                .instance_guard
                .as_mut()
                .map(|guard| guard.focus_watcher.poll())
                .unwrap_or(false);
            if focus_requested {
                crate::log::info("окно: второй запуск передал фокус, поднимаем окно");
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                self.check_window_geometry(ctx, "запрос фокуса");
            }
        }
        // Масштаб UI от высоты экрана: дизайн-холст ~1080 логических
        // пикселей по высоте на любом экране (768p, 4K, ultrawide),
        // поверх — пользовательский множитель из настроек.
        {
            let logical_height = ctx.screen_rect().height() * ctx.zoom_factor();
            let desired = auto_ui_scale(logical_height, self.lib.settings().ui_scale);
            if (desired - ctx.zoom_factor()).abs() > 0.005 {
                ctx.set_zoom_factor(desired);
            }
        }
        if !self.fullscreen_forced {
            self.fullscreen_forced = true;
            if self.lib.settings().monitor_index > 0
                && (self.lib.settings().fullscreen || self.lib.settings().kiosk)
            {
                self.apply_monitor(ctx);
            } else if self.lib.settings().fullscreen || self.lib.settings().kiosk {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            }
        }
        // Fullscreen нового профиля после переключения.
        if let Some(fullscreen) = self.pending_fullscreen.take() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(fullscreen));
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(!fullscreen));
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
        // Курсор прячется в конце кадра (после всей отрисовки):
        // set_cursor_icon в начале перекрывался виджетами под
        // курсором, и при старте он был виден по центру экрана.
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
            self.mouse_seen = true;
            self.last_mouse_move = Instant::now();
            self.last_input_kind = InputKind::Mouse;
        }
        if ctx.input(|i| i.pointer.any_click()) {
            self.mouse_seen = true;
            self.last_input_kind = InputKind::Mouse;
            self.last_mouse_move = Instant::now();
        }
        if self.mouse_moved || ctx.input(|i| i.pointer.any_click()) {
            self.last_input = Instant::now();
        }

        // Возврат фокуса окну — повод тихо пересканировать Steam
        // и перепроверить геометрию (монитор мог смениться, пока
        // окно было не в фокусе / машина спала).
        if focused && !self.was_focused {
            if self.scan.last_scan().elapsed() > Duration::from_secs(60) {
                self.queue_scan(false);
            }
            if self.fullscreen_forced {
                self.check_window_geometry(ctx, "возврат фокуса");
            }
        }
        self.was_focused = focused;
        if self.scan.last_scan().elapsed() > Duration::from_secs(STEAM_RESCAN_SECS) {
            self.queue_scan(false);
        }

        // --- Результаты фоновых задач: сервисы отдают события,
        // приложение применяет их к UI. Ошибки пула — в лог.
        for error in self.tasks.take_errors() {
            let message = format!(
                "{} ({}): {}",
                error.kind.label(),
                error.key.as_deref().unwrap_or("-"),
                error.message
            );
            // Сетевые ошибки арта/обновлений: баннер «нет сети —
            // показываю кэш» с кнопкой повторить.
            if matches!(
                error.kind,
                crate::tasks::TaskKind::UpdateCheck
                    | crate::tasks::TaskKind::CoverDownload
                    | crate::tasks::TaskKind::Backdrop
            ) {
                self.offline = true;
            }
            // Недоступность обновлений — не авария, а предупреждение.
            if error.kind == crate::tasks::TaskKind::UpdateCheck {
                crate::log::warn(message);
            } else {
                crate::log::error(message);
            }
        }
        for event in self.art.poll() {
            match event {
                ArtEvent::CoverDownloaded { game_id, path } => {
                    if let Some(path) = path {
                        if self.lib.set_cover_path(&game_id, path, false) {
                            self.art.clear_decode_failed(&game_id);
                        }
                    }
                }
                ArtEvent::CoverDecoded { game_id, image } => {
                    if let Some(image) = image {
                        let tex = ctx.load_texture(&game_id, image, TextureOptions::LINEAR);
                        self.art.insert_texture(game_id, tex);
                    }
                }
                ArtEvent::BackdropLoaded { game_id, data } => {
                    let mut frames = Vec::new();
                    let mut blurred = Vec::new();
                    let mut brightness = Vec::new();
                    for (i, frame) in data.frames.into_iter().enumerate() {
                        frames.push(ctx.load_texture(
                            format!("bg:{game_id}:{i}"),
                            frame.image,
                            TextureOptions::LINEAR,
                        ));
                        blurred.push(ctx.load_texture(
                            format!("bg-blur:{game_id}:{i}"),
                            frame.blurred,
                            TextureOptions::LINEAR,
                        ));
                        brightness.push(frame.brightness);
                    }
                    let is_shown = self.shown_game.as_deref() == Some(game_id.as_str());
                    self.art.insert_backdrop(
                        game_id,
                        LoadedBackdrop {
                            frames,
                            blurred,
                            brightness,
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
                ArtEvent::IconReady { game_id, path } => {
                    if let Some(path) = path {
                        if self.lib.set_cover_path(&game_id, path, true) {
                            self.art.clear_decode_failed(&game_id);
                        }
                    }
                }
            }
        }
        for (bundle, manual) in self.scan.poll() {
            self.apply_scan(bundle, manual);
        }
        for (info, manual) in self.updates.poll() {
            match info {
                Some(info) => {
                    self.offline = false;
                    if info.is_newer {
                        self.toast(self.tf(
                            "toast_update_available",
                            &[
                                ("latest", &info.latest),
                                ("current", env!("CARGO_PKG_VERSION")),
                            ],
                        ));
                    } else if manual {
                        self.toast(self.tf("toast_latest", &[("v", env!("CARGO_PKG_VERSION"))]));
                    }
                }
                None => {
                    self.offline = true;
                    if manual {
                        crate::log::warn("проверка обновлений не удалась (сеть/GitHub)");
                        self.toast_error(self.t("toast_update_failed"));
                        self.feedback_error();
                    }
                }
            }
        }

        // Итог самообновления: тост и предложение перезапуска.
        if let Some(result) = self.updates.poll_self_update() {
            match result {
                Ok(outcome) => {
                    let hash = self.t(if outcome.hash_verified {
                        "toast_hash_verified"
                    } else {
                        "toast_hash_missing"
                    });
                    self.toast(self.tf(
                        "toast_installed",
                        &[("v", &outcome.version), ("hash", hash)],
                    ));
                    self.dialog = Some(Dialog::RestartUpdate);
                    self.dialog_yes = false;
                }
                Err(e) => {
                    crate::log::error(format!("самообновление: {e}"));
                    self.toast_error(e);
                    self.feedback_error();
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
        for game_idx in neighbor_indices.iter() {
            let priority = *game_idx == self.selected;
            {
                if let Some(game) = self.lib.library().games.get(*game_idx) {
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

        // Время игры: локальный процесс и игра из лаунчера.
        self.poll_detached_watch();
        if let Some((game_id, child, started)) = &mut self.running {
            if let Ok(Some(_)) = child.try_wait() {
                let secs = started.elapsed().as_secs();
                let game_id = game_id.clone();
                self.lib.add_playtime(&game_id, secs);
                self.launch_guard.mark_finished(&game_id);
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
        let mut navs = self.pads.poll(dt, self.lib.settings(), capture);
        // Геймпад подключили/отключили на ходу: тост, а подсказки
        // уже следуют за последним активным (pads.kind/name).
        for event in self.pads.take_events() {
            match event {
                PadEvent::Connected { name, .. } => {
                    self.toast(self.tf("toast_pad_connected", &[("name", &name)]));
                    self.feedback(UiSound::Confirm);
                }
                PadEvent::Disconnected { name, .. } => {
                    self.toast(self.tf("toast_pad_disconnected", &[("name", &name)]));
                    self.feedback(UiSound::Back);
                }
            }
        }
        if !navs.is_empty() {
            self.last_pad_nav = Instant::now();
            self.last_input = Instant::now();
            self.last_input_kind = InputKind::Pad;
        }

        // Переназначение: захватываем нажатую кнопку (кроме B/○ —
        // она отменяет режим через Nav::Back выше по потоку).
        if self.show_settings {
            if let SettingsMode::Remap(action) = self.settings_mode.clone() {
                if let Some(button) = self.pads.last_pressed.take() {
                    if button != Button::East {
                        match apply_remap(self.lib.settings_mut(), &action, button) {
                            Ok(()) => {
                                self.save_settings_now();
                                self.settings_mode = SettingsMode::List;
                                self.remap_error = None;
                                let label = button_label(self.pads.kind, button);
                                self.toast(self.tf("toast_button_assigned", &[("button", label)]));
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
        let keyboard_open = self.keyboard.is_some();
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
            let held = keyboard_held_direction(&i.keys_down, keyboard_open);
            (pressed, held)
        });
        let mut key_navs: Vec<Nav> = Vec::new();
        if !self.show_browser_form {
            let repeat_delay = self.lib.settings().repeat_delay_ms as f32 / 1000.0;
            let repeat_interval = self.lib.settings().repeat_interval_ms as f32 / 1000.0;
            if let Some(dir) =
                self.keyboard_repeater
                    .update_with(held_dir, dt, repeat_delay, repeat_interval)
            {
                // В режиме мёртвой зоны стрелки регулируют слайдер.
                if self.show_settings && self.settings_mode == SettingsMode::Deadzone {
                    if dir == Nav::Left || dir == Nav::Right {
                        self.adjust_deadzone(dir);
                    }
                } else if !(self.show_settings && self.settings_mode != SettingsMode::List) {
                    key_navs.push(dir);
                }
            }
            key_navs.extend(keyboard_navs(&pressed, keyboard_open, false));
        } else {
            self.keyboard_repeater.reset();
            key_navs.extend(keyboard_navs(&pressed, keyboard_open, true));
        }
        if !pressed.is_empty() {
            self.last_input = Instant::now();
            self.last_input_kind = InputKind::Keyboard;
        }
        // Tab листает разделы настроек с клавиатуры.
        if self.show_settings
            && self.settings_mode == SettingsMode::List
            && pressed.contains(&egui::Key::Tab)
        {
            let shift = ctx.input(|i| i.modifiers.shift);
            self.switch_settings_section(if shift { -1 } else { 1 });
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

        // Удержание подтверждения полного удаления: Enter или
        // кнопка confirm геймпада удерживается 1.2 с на кнопке
        // «Удалить всё» (по умолчанию фокус на «Отмена»).
        if matches!(self.dialog, Some(Dialog::Uninstall)) && self.dialog_yes {
            let confirm_button = bound_button(self.lib.settings(), "confirm");
            let held = ctx.input(|i| i.key_down(egui::Key::Enter))
                || confirm_button
                    .map(|button| self.pads.pressed.contains(&button))
                    .unwrap_or(false)
                || ctx.input(|i| i.pointer.primary_down());
            if held {
                let since = *self.uninstall_hold_since.get_or_insert(Instant::now());
                if since.elapsed() > Duration::from_millis(1200) {
                    self.uninstall_hold_since = None;
                    self.execute_uninstall(ctx);
                }
                ctx.request_repaint();
            } else {
                self.uninstall_hold_since = None;
            }
        } else {
            self.uninstall_hold_since = None;
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(self.theme.bg))
            .show(ctx, |ui| {
                self.draw(ui, ctx, dt);
            });

        if self.game_screen.is_some() {
            self.draw_game_screen(ctx);
        }
        if self.profile_picker.is_some() {
            self.draw_profile_picker(ctx);
        }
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
        if self.onboarding.is_some() {
            self.draw_onboarding(ctx);
        }
        // Тост-статус: после настроек/поиска/онбординга (ошибки
        // там видны), но до диалогов и boot — поверх них не висит.
        if self.dialog.is_none() && !self.boot_active() {
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("playdeck_toast"),
            ));
            self.draw_toast(&painter, ctx.screen_rect());
        }
        if let Some(dialog) = self.dialog.clone() {
            self.draw_dialog(ctx, dialog);
        }
        self.draw_close_veil(ctx);
        if self.boot_active() {
            self.draw_boot(ctx);
        }
        // Курсор: скрыт при старте до первого реального движения
        // мыши (mouse_seen), дальше — обычное скрытие после 3.5 с
        // бездействия; движение возвращает его в том же кадре.
        // Ставится последним, чтобы виджеты не перекрыли иконку.
        if !self.mouse_seen || self.last_mouse_move.elapsed() > Duration::from_millis(3500) {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }
    }
}
