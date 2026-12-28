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
    // F5 — рескан напрямую в update (Alt теперь избранное).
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

/// Действия, которые app синтезирует из edge нажатий геймпада/
/// клавиатуры поверх backend Nav: детали (Y/I), меню игры
/// (удержание Confirm/M/двойное нажатие), избранное (RB/F).
#[derive(Clone, Copy, PartialEq, Eq)]
enum DirectAction {
    Details,
    Menu,
    Favorite,
}

impl PlayDeck {
    fn execute_direct(&mut self, action: DirectAction) {
        match action {
            DirectAction::Details => {
                if self.all_games.is_some() {
                    self.handle_all_games_nav(Nav::Context);
                } else {
                    self.open_game_screen();
                }
            }
            DirectAction::Menu => {
                if self.all_games.is_some() {
                    // В «Всех играх» меню-кнопка листает фильтр
                    // источника (Y занята деталями).
                    self.cycle_all_games_filter();
                } else {
                    self.open_context();
                }
            }
            DirectAction::Favorite => {
                if self.all_games.is_some() {
                    self.sync_all_games_selection();
                }
                self.toggle_favorite_selected();
            }
        }
    }

    /// Контекст, где Y означает детали, а удержание/M — меню.
    fn game_action_context(&self) -> bool {
        self.dialog.is_none()
            && self.onboarding.is_none()
            && self.keyboard.is_none()
            && self.context_menu.is_none()
            && !self.show_browser_form
            && self.hub.is_none()
            && self.power_menu.is_none()
            && self.collection_picker.is_none()
            && !self.show_settings
            && self.profile_picker.is_none()
            && (self.all_games.is_some()
                || self.game_screen.is_some()
                || (!self.lib.library().games.is_empty() && self.focus_zone == FocusZone::Library))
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
        // Выход — save_sync: debounce-очередь может не успеть.
        let _ = self.lib.save_sync();
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let perf_frame_start = Instant::now();
        let perf_interval_ms = self.perf.frame_start(perf_frame_start);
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
        // Детект отсутствия vsync-пейсинга: кадры быстрее 2.6 мс
        // подряд не даёт ни один реальный дисплей из целевых
        // (240 Гц = 4.2 мс) — значит, swap не ждёт развёртку и
        // request_repaint() превратился бы в busy-loop. Включаем
        // пол 3 мс (~333 fps максимум) на сессию и честно пишем
        // в лог: на таком драйвере темп задаёт таймер, не vsync.
        if perf_interval_ms > 0.0 && perf_interval_ms < 2.6 {
            self.fast_frames += 1;
            if self.fast_frames >= 12 && !self.repaint_floor {
                self.repaint_floor = true;
                crate::log::warn(
                    "vsync не пейсит кадры (интервалы <2.6 мс): активный repaint ограничен полом 3 мс",
                );
            }
        } else {
            self.fast_frames = 0;
        }
        // Режим repaint — явная машина состояний (nav.rs):
        // переходы в лог, чтобы по playdeck.log было видно, не
        // застрял ли интерфейс в троттлинге после игры.
        let mode = self.repaint_mode(focused);
        if mode != self.repaint_mode {
            crate::log::info(format!(
                "repaint: {} -> {} (focused={focused}, игра запущена={}, вооружена кнопка PS={})",
                self.repaint_mode.label(),
                mode.label(),
                self.any_game_running(),
                self.home_armed_game.is_some()
            ));
            self.repaint_mode = mode;
        }
        match mode.interval() {
            None if self.repaint_floor => {
                ctx.request_repaint_after(Duration::from_millis(3));
            }
            None => ctx.request_repaint(),
            Some(interval) => ctx.request_repaint_after(interval),
        }
        // Watchdog возврата фокуса после игры: игра закрылась
        // вручную, а ОС фокус окну PlayDeck не отдала — без этого
        // окно оставалось без фокуса и интерфейс жил в троттлинге
        // (v0.6.7: ~2-3 fps после FC 27). Пока фокус не вернулся
        // и не прошло окно попыток, периодически поднимаем окно
        // в fullscreen на передний план.
        if focused {
            if self.return_focus_pending_since.take().is_some() {
                crate::log::info("окно: фокус после игры возвращён, активный режим");
            }
        } else if let Some(since) = self.return_focus_pending_since {
            if since.elapsed() > Duration::from_secs(30) {
                self.return_focus_pending_since = None;
                crate::log::warn(
                    "окно: фокус после игры не вернулся за 30 с, прекращаем попытки; \
                     интерфейс останется активным по вводу",
                );
            } else if self
                .last_focus_reclaim
                .is_none_or(|at| at.elapsed() > Duration::from_secs(2))
            {
                self.last_focus_reclaim = Some(Instant::now());
                crate::log::info("окно: возвращаем фокус и fullscreen после игры");
                self.bring_to_front(ctx);
            }
        }

        // Мышь: ховер выбирает элемент, только если мышь реально
        // двигалась — иначе лента, прокручиваясь под неподвижным
        // курсором, листала бы библиотеку сама. Детект —
        // накоплением от опорной позиции (hover.rs): покадровый
        // порог убивал ховер при медленном движении мыши.
        let pointer_pos = ctx.input(|i| i.pointer.latest_pos());
        let mouse_moved = self.mouse_tracker.update(pointer_pos);
        if mouse_moved {
            self.mouse_seen = true;
            self.last_mouse_move = Instant::now();
            self.last_input_kind = InputKind::Mouse;
        }
        if ctx.input(|i| i.pointer.any_click()) {
            self.mouse_seen = true;
            self.last_input_kind = InputKind::Mouse;
            self.last_mouse_move = Instant::now();
            // Клик выбрал элемент под курсором — опора здесь.
            self.mouse_tracker.anchor_to(pointer_pos);
        }
        if mouse_moved || ctx.input(|i| i.pointer.any_click()) {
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
        let mut art_save_needed = false;
        let mut art_rebuild_needed = false;
        for event in self.art.poll_limited(24) {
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
                        self.texture_queue
                            .push_back(PendingTexture::Cover { game_id, image });
                    }
                }
                ArtEvent::BackdropLoaded {
                    game_id,
                    data,
                    full,
                } => {
                    // Жанры/категории из appdetails — в библиотеку:
                    // умные ряды и co-op строятся по ним офлайн.
                    if !data.genres.is_empty() || !data.categories.is_empty() {
                        let mut changed = false;
                        if let Some(game) = self
                            .lib
                            .library_mut()
                            .games
                            .iter_mut()
                            .find(|g| g.id == game_id)
                        {
                            if !data.genres.is_empty() && game.extra.genres != data.genres {
                                game.extra.genres = data.genres.clone();
                                changed = true;
                            }
                            if !data.categories.is_empty()
                                && game.extra.categories != data.categories
                            {
                                game.extra.categories = data.categories.clone();
                                changed = true;
                            }
                        }
                        if changed {
                            art_save_needed = true;
                            art_rebuild_needed = true;
                        }
                    }
                    // Пустой фон не кэшируем (art-сервис его и не
                    // шлёт, но защита на месте вставки — здесь).
                    if !data.is_empty() {
                        self.texture_queue.push_back(PendingTexture::Backdrop {
                            game_id,
                            full,
                            frames: data.frames.into(),
                            half: None,
                            loaded_frames: Vec::new(),
                            loaded_blurred: Vec::new(),
                            brightness: Vec::new(),
                            description: data.description,
                            genres: data.genres,
                        });
                    }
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
        if art_save_needed {
            let _ = self.lib.save();
        }
        if art_rebuild_needed {
            self.rebuild_rows();
        }
        // Бюджет загрузки текстур на кадр в байтах: пачка готовых
        // обложек и фонов не роняет кадр; остальное подождёт.
        // Раньше бюджет был в штуках и кадр фона 1080p считался
        // за 2 — до 16 МБ glTexImage2D за кадр.
        {
            // ~3 МБ RGBA за кадр: кадр фона 720p (3.7 МБ) грузится
            // один и всегда (иначе очередь встанет), обложек —
            // несколько. На 144/240 Гц пропускная способность
            // очереди всё равно выше, а спайк одного кадра ниже:
            // раньше фон+blur+обложки одним кадром давали десятки
            // мс на слабом GPU/драйвере.
            const TEXTURE_BUDGET_BYTES: usize = 3 * 1024 * 1024;
            let mut spent = 0usize;
            while spent < TEXTURE_BUDGET_BYTES {
                let Some(mut pending) = self.texture_queue.pop_front() else {
                    break;
                };
                match &mut pending {
                    PendingTexture::Cover { game_id, image } => {
                        spent += image.size[0] * image.size[1] * 4;
                        let tex = ctx.load_texture(
                            game_id.clone(),
                            std::mem::replace(
                                image,
                                egui::ColorImage::new([1, 1], vec![egui::Color32::TRANSPARENT]),
                            ),
                            TextureOptions::LINEAR,
                        );
                        self.art.insert_texture(game_id.clone(), tex);
                    }
                    PendingTexture::Backdrop {
                        game_id,
                        frames,
                        half,
                        loaded_frames,
                        loaded_blurred,
                        brightness,
                        ..
                    } => {
                        // Изображение и blur одного кадра — разными
                        // кадрами: суммарная загрузка та же, спайк
                        // одного кадра вдвое ниже.
                        if let Some((blurred, bright)) = half.take() {
                            spent += blurred.size[0] * blurred.size[1] * 4;
                            let index = loaded_blurred.len();
                            loaded_blurred.push(ctx.load_texture(
                                format!("bg-blur:{game_id}:{index}"),
                                blurred,
                                TextureOptions::LINEAR,
                            ));
                            brightness.push(bright);
                        } else if let Some(frame) = frames.pop_front() {
                            spent += frame.image.size[0] * frame.image.size[1] * 4;
                            let index = loaded_frames.len();
                            loaded_frames.push(ctx.load_texture(
                                format!("bg:{game_id}:{index}"),
                                frame.image,
                                TextureOptions::LINEAR,
                            ));
                            *half = Some((frame.blurred, frame.brightness));
                        }
                        if !frames.is_empty() || half.is_some() {
                            self.texture_queue.push_front(pending);
                            continue;
                        }
                        if let PendingTexture::Backdrop {
                            game_id,
                            full,
                            loaded_frames,
                            loaded_blurred,
                            brightness,
                            description,
                            genres,
                            ..
                        } = pending
                        {
                            let is_shown = self.shown_game.as_deref() == Some(game_id.as_str());
                            // Hero-only не затирает уже полный фон.
                            if full || !self.art.backdrop_is_full(&game_id) {
                                self.art.insert_backdrop(
                                    game_id,
                                    LoadedBackdrop {
                                        full,
                                        frames: loaded_frames,
                                        blurred: loaded_blurred,
                                        brightness,
                                        description,
                                        genres,
                                    },
                                );
                            }
                            self.hero_cache = None;
                            if is_shown && full {
                                self.frame_idx = 0;
                                self.frame_since = Instant::now();
                            }
                            self.evict_pending = true;
                        }
                        continue;
                    }
                }
            }
        }
        // Очистка кэша арта завершилась: применить к библиотеке,
        // сбросить текстуры/фоны и перекачать арт.
        if let Some(rx) = &self.cache_clear_rx {
            if let Ok(report) = rx.try_recv() {
                self.cache_clear_rx = None;
                self.cache_epoch_seen = crate::cache::cache_epoch();
                self.lib.apply_cache_clear();
                self.art.clear_all_textures();
                self.texture_queue.clear();
                self.hero_cache = None;
                self.cache_size_bytes = crate::cache::art_cache_size();
                self.queue_missing_covers();
                self.queue_missing_icons();
                self.toast(self.tf(
                    "toast_cache_cleared",
                    &[(
                        "size",
                        &format_size_or_empty(self.lang(), report.freed_bytes),
                    )],
                ));
                crate::log::info(format!(
                    "кэш арта очищен вручную: единиц {}, освобождено {}",
                    report.removed_units,
                    format_size_or_empty(self.lang(), report.freed_bytes)
                ));
            }
        }
        // Поколение кэша изменилось без нас (LRU-прунинг в фоне):
        // пути обложек, файлов которых больше нет, сбрасываем,
        // текстуры отсутствующих файлов не показываем.
        {
            let epoch = crate::cache::cache_epoch();
            if epoch != self.cache_epoch_seen {
                self.cache_epoch_seen = epoch;
                let cleared = self.lib.apply_cache_clear();
                if cleared > 0 {
                    self.art.clear_all_textures();
                    self.texture_queue.clear();
                    self.hero_cache = None;
                    self.queue_missing_covers();
                    self.queue_missing_icons();
                }
            }
        }
        // Ошибки фонового сохранения и само-установки — тостом,
        // а не только в лог.
        for error in crate::profiles::take_save_errors() {
            crate::log::error(format!("сохранение профилей: {error}"));
            let text = localize_error(self.lang(), &error, "toast_generic_error");
            self.toast_error(self.tf("toast_save_failed", &[("error", &text)]));
        }
        if let Some(message) = install::take_self_install_message() {
            crate::log::info(format!("само-установка: {message}"));
            let text = localize_error(self.lang(), &message, "toast_self_install_done");
            self.toast(text);
        }
        for (bundle, manual) in self.scan.poll() {
            match bundle {
                Some(bundle) => self.apply_scan(bundle, manual),
                None => self.apply_scan_failure(manual),
            }
        }
        // Ручной скан, запрошенный во время фонового, не теряется:
        // повторяем сразу после завершения фонового.
        if self.scan.take_rerun_request() && !self.scan.is_pending() {
            self.queue_scan(true);
        }
        for (result, manual) in self.updates.poll() {
            match result {
                Ok(info) => {
                    self.offline = false;
                    let current = crate::updates::current_build().display(self.lang() == Lang::Ru);
                    if info.is_newer {
                        let title = self.tf("notif_update", &[("v", &info.latest)]);
                        crate::product::push_notification(
                            self.lib.library_mut(),
                            &format!("update:{}", info.latest),
                            "update",
                            title,
                            String::new(),
                        );
                        let _ = self.lib.save();
                        self.toast(self.tf(
                            "toast_update_available",
                            &[("latest", &info.latest), ("current", &current)],
                        ));
                    } else if manual {
                        // Релиз есть, но не новее нашей сборки —
                        // честное «обновлений нет», не ошибка.
                        self.toast(self.tf("toast_latest", &[("v", &current)]));
                    }
                }
                Err(error) => {
                    // 404/rate limit — GitHub достижим, офлайна нет.
                    self.offline = error.is_offline();
                    crate::log::warn(error.log_detail());
                    if manual {
                        self.toast_error(self.t(error.i18n_key()));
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
                    self.toast_backend_error(&e);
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
            // Скриншоты фона — только выбранной игре после паузы
            // 400 мс: при листании соседи и сама игра получают
            // hero, а не 7 кадров декода на каждый шаг.
            let full = priority && self.selected_since.elapsed() >= Duration::from_millis(400);
            {
                if let Some(game) = self.lib.library().games.get(*game_idx) {
                    if game.source == Source::Steam {
                        if let Some(appid) = game.appid {
                            let id = game.id.clone();
                            self.ensure_backdrop(&id, appid, priority, full);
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

        // Время игры: наблюдатели запущенных игр (несколько
        // одновременно, время — профилю запустившего).
        self.poll_watchers(ctx, focused);
        self.poll_store();
        self.poll_remote(ctx);
        // Родительский лимит сессии: предупреждение за 5 минут,
        // затем запуск игр закрыт до PIN (launch_selected).
        {
            let session_secs = self.session_started.elapsed().as_secs();
            if crate::product::session_limit_warning(self.lib.settings(), session_secs)
                && !self.session_warned
            {
                self.session_warned = true;
                self.toast(self.t("session_limit_warn"));
            }
            if crate::product::session_limit_reached(self.lib.settings(), session_secs)
                && !self.session_blocked_notified
            {
                self.session_blocked_notified = true;
                self.toast_error(self.t("session_limit_reached"));
            }
        }
        // Режим покоя при простое (не во время игры и не на буте).
        if !self.screensaver_active
            && self.lib.settings().screensaver_minutes > 0
            && !self.boot_active()
            && !self.any_game_running()
            && self.dialog.is_none()
            && self.last_input.elapsed().as_secs()
                >= self.lib.settings().screensaver_minutes as u64 * 60
        {
            self.screensaver_active = true;
            self.screensaver_since = Some(Instant::now());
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

        let perf_pre_end = Instant::now();
        // --- Ввод: геймпад
        let capture = if self.show_settings
            && !matches!(self.settings_mode, SettingsMode::List | SettingsMode::Rows)
        {
            Capture::SettingsMode
        } else {
            Capture::Normal
        };
        let mut navs = self.pads.poll(dt, self.lib.settings(), capture);
        // «Кнопка PS» в игре: удержание Guide/Select+Start.
        self.poll_home_button(ctx);
        // Любое использование геймпада (кнопка или стик за мёртвой
        // зоной) делает его последним вводом: курсор при
        // подключённом геймпаде прячется сразу, уводить мышь за
        // экран не нужно.
        {
            let deadzone = self.lib.settings().deadzone;
            let stick_active = [self.pads.left_stick, self.pads.right_stick]
                .iter()
                .any(|(x, y)| x.abs() > deadzone || y.abs() > deadzone);
            if !self.pads.pressed.is_empty() || stick_active {
                self.last_input_kind = InputKind::Pad;
                self.last_pad_nav = Instant::now();
            }
        }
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
            // Геймпад забрал фокус: мышь должна снова пройти
            // порог от текущего курсора, чтобы его вернуть.
            self.mouse_tracker.reanchor(pointer_pos);
        }
        // --- Confirm по нажатию, Y — детали, RB — избранное.
        // Backend эмитит Confirm при отпускании, а удержание
        // 0.55 с — Nav::Context. App синтезирует Confirm по
        // edge нажатия (без задержки подтверждения), backend-
        // Confirm при отпускании подавляет (удержание не
        // дублирует действие), а Context от удержания трактует
        // как меню игры. Y-edge подавляет свой backend-Context
        // и становится деталями.
        let mut direct_actions: Vec<DirectAction> = Vec::new();
        {
            // Edge по объединению кнопок всех геймпадов, а не
            // только последнего активного: при двух геймпадах
            // last_active переключался и удерживаемая кнопка
            // «нажималась» заново каждый такой кадр.
            let pressed_now = self.pads.pressed_any.clone();
            let confirm_button = bound_button(self.lib.settings(), "confirm");
            let context_button = bound_button(self.lib.settings(), "context");
            let edge = |button: Option<Button>| {
                button
                    .map(|b| pressed_now.contains(&b) && !self.prev_pad_pressed.contains(&b))
                    .unwrap_or(false)
            };
            let confirm_edge = edge(confirm_button);
            let context_edge = edge(context_button);
            let rb_edge = pressed_now.contains(&Button::RightTrigger)
                && !self.prev_pad_pressed.contains(&Button::RightTrigger);
            self.prev_pad_pressed = pressed_now;
            if confirm_edge || context_edge || rb_edge {
                self.last_pad_nav = Instant::now();
                self.last_input = Instant::now();
                self.last_input_kind = InputKind::Pad;
                self.mouse_tracker.reanchor(pointer_pos);
            }
            let hold_mode = self.lib.settings().hold_mode.clone();
            let mut transformed = Vec::with_capacity(navs.len() + 1);
            for nav in navs.into_iter() {
                match nav {
                    // Backend-Confirm при отпускании: действие уже
                    // выполнено по нажатию, дубль не нужен.
                    Nav::Confirm => {}
                    // Context от Y: детали синтезируем ниже.
                    Nav::Context if context_edge => {}
                    // Context от удержания Confirm: меню игры,
                    // если режим удержаний включён.
                    Nav::Context => {
                        if hold_mode == "hold" && self.game_action_context() {
                            direct_actions.push(DirectAction::Menu);
                        } else if hold_mode == "hold" {
                            transformed.push(Nav::Context);
                        }
                        // double/confirm: удержание меню не открывает.
                    }
                    other => transformed.push(other),
                }
            }
            navs = transformed;
            if confirm_edge {
                let double_press = hold_mode == "double"
                    && self.game_action_context()
                    && self
                        .last_confirm_press
                        .map(|at| at.elapsed() < Duration::from_millis(450))
                        .unwrap_or(false);
                if double_press {
                    // Второе нажатие — меню вместо повторного Confirm.
                    self.last_confirm_press = None;
                    direct_actions.push(DirectAction::Menu);
                } else {
                    self.last_confirm_press = Some(Instant::now());
                    navs.insert(0, Nav::Confirm);
                }
            }
            if context_edge {
                if self.game_action_context() && self.game_screen.is_none() {
                    direct_actions.push(DirectAction::Details);
                } else {
                    // Клавиатура (пробел), профили (переименование),
                    // экран игры (меню), контекстное меню (закрыть).
                    navs.push(Nav::Context);
                }
            }
            if rb_edge && self.game_action_context() {
                direct_actions.push(DirectAction::Favorite);
            }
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
                } else if !(self.show_settings
                    && !matches!(self.settings_mode, SettingsMode::List | SettingsMode::Rows))
                {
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
            self.mouse_tracker.reanchor(pointer_pos);
        }
        // Tab листает разделы настроек с клавиатуры.
        if self.show_settings
            && self.settings_mode == SettingsMode::List
            && pressed.contains(&egui::Key::Tab)
        {
            let shift = ctx.input(|i| i.modifiers.shift);
            self.switch_settings_section(if shift { -1 } else { 1 });
        }
        // Клавиатурные эквиваленты: I — детали, F — избранное,
        // F5 — рескан, M — меню (в «Всех играх» — фильтр).
        if self.keyboard.is_none() && !self.show_browser_form {
            if pressed.contains(&egui::Key::I)
                && self.game_action_context()
                && self.game_screen.is_none()
            {
                direct_actions.push(DirectAction::Details);
            }
            if pressed.contains(&egui::Key::F) && self.game_action_context() {
                direct_actions.push(DirectAction::Favorite);
            }
            if pressed.contains(&egui::Key::F5) && self.dialog.is_none() {
                self.queue_scan(true);
            }
            if pressed.contains(&egui::Key::M) && self.game_action_context() {
                key_navs.retain(|nav| *nav != Nav::Context);
                direct_actions.push(DirectAction::Menu);
            }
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
                // Раскладка следующего поиска — по скрипту ввода.
                if typed
                    .chars()
                    .any(|c| ('\u{0400}'..='\u{04FF}').contains(&c))
                {
                    self.last_search_layout_ru = Some(true);
                } else if typed.chars().any(|c| c.is_ascii_alphabetic()) {
                    self.last_search_layout_ru = Some(false);
                }
                if let Some(kb) = &mut self.keyboard {
                    for ch in typed.chars().filter(|c| !c.is_control()) {
                        kb.buffer.push(ch);
                    }
                    kb.result_focus = 0;
                }
            }
        }

        // Режим покоя выходит любой кнопкой, и это нажатие не
        // должно заодно запустить игру / открыть диалог.
        if self.screensaver_active
            && (!navs.is_empty() || !pressed.is_empty() || ctx.input(|i| i.pointer.any_click()))
        {
            self.screensaver_active = false;
            self.screensaver_since = None;
            self.last_input = Instant::now();
            navs.clear();
            key_navs.clear();
            direct_actions.clear();
        }
        // Анимация запуска пропускается любой кнопкой, и это нажатие
        // не должно заодно запустить игру / открыть диалог.
        if self.boot_active()
            && (!navs.is_empty() || !pressed.is_empty() || ctx.input(|i| i.pointer.any_click()))
        {
            self.boot_done = true;
            navs.clear();
            key_navs.clear();
            direct_actions.clear();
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
            // Лаги копят очередь событий ввода: кадр после
            // паузы >300 мс не должен обрабатывать накопленное
            // как серию команд (листание + Confirm открывали
            // игры подряд). Сбрасываем очередь, кроме Back.
            if perf_interval_ms > 300.0 && (!navs.is_empty() || !key_navs.is_empty()) {
                crate::log::warn(format!(
                    "ввод: кадр после паузы {perf_interval_ms:.0} мс, сбрасываем накопленную очередь ({} событий), чтобы лаги не открывали игры подряд",
                    navs.len() + key_navs.len()
                ));
                navs.retain(|nav| *nav == Nav::Back);
                key_navs.retain(|nav| *nav == Nav::Back);
                direct_actions.clear();
            }
            // Защёлка запуска: ввод запуска мёртв, пока все
            // кнопки подтверждения не отпущены И запуск не осел
            // (минимум 1,5 с анимации и guard больше не занят:
            // игра найдена/завершилась или истёк кулдаун).
            // Раньше защёлка снималась первым же кадром с
            // отпущенной кнопкой, и остаточный Confirm из
            // очереди во время анимации запуска Steam открывал
            // вторую игру.
            if let Some(latched_at) = self.confirm_launch_latched {
                let confirm_button = bound_button(self.lib.settings(), "confirm");
                let pad_held =
                    confirm_button.is_some_and(|button| self.pads.pressed_any.contains(&button));
                let enter_held = ctx.input(|i| i.keys_down.contains(&egui::Key::Enter));
                let mouse_held = ctx.input(|i| i.pointer.primary_down());
                let now_ms = self.started.elapsed().as_millis() as u64;
                let settled = latched_at.elapsed() > Duration::from_millis(1500)
                    && !self.launch_guard.is_busy(now_ms);
                if !pad_held && !enter_held && !mouse_held && settled {
                    self.confirm_launch_latched = None;
                    // Очередь, накопленная за время защёлки, не
                    // доигрывает после её снятия.
                    self.pads.drain_events();
                    navs.retain(|nav| *nav != Nav::Confirm);
                    key_navs.retain(|nav| *nav != Nav::Confirm);
                    crate::log::info("ввод: кнопки отпущены и запуск осел, защёлка запуска снята");
                } else {
                    let dropped = navs
                        .iter()
                        .chain(key_navs.iter())
                        .filter(|nav| **nav == Nav::Confirm)
                        .count();
                    if dropped > 0 {
                        crate::log::warn(format!(
                            "ввод: {dropped} Confirm во время запуска игры проигнорировано (защёлка активна)"
                        ));
                    }
                    navs.retain(|nav| *nav != Nav::Confirm);
                    key_navs.retain(|nav| *nav != Nav::Confirm);
                    direct_actions.clear();
                }
            }
            // Санитайзер очереди кадра: не больше одного Confirm
            // и без дублей направлений подряд.
            let mut seen_confirm = false;
            let mut sanitized: Vec<Nav> = Vec::with_capacity(navs.len() + key_navs.len());
            for nav in navs.into_iter().chain(key_navs) {
                if nav == Nav::Confirm {
                    if seen_confirm {
                        continue;
                    }
                    seen_confirm = true;
                }
                if sanitized.last() == Some(&nav)
                    && matches!(nav, Nav::Left | Nav::Right | Nav::Up | Nav::Down)
                {
                    continue;
                }
                sanitized.push(nav);
            }
            for nav in sanitized {
                if nav == Nav::Confirm {
                    self.pending_launch_cause = "confirm (геймпад/клавиатура)";
                }
                self.handle_nav(nav, ctx);
            }
            for action in direct_actions {
                self.execute_direct(action);
            }
        }

        // Удержание подтверждения полного удаления: Enter или
        // кнопка confirm геймпада удерживается 1.2 с на кнопке
        // «Удалить всё» (по умолчанию фокус на «Отмена»).
        if matches!(self.dialog, Some(Dialog::Uninstall))
            && self.dialog_yes
            && self.lib.settings().hold_mode == "hold"
        {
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

        // Dev-замер листания: PLAYDECK_PERF_SCROLL=1 листает ряд
        // вправо каждые 120 мс (темп повтора геймпада).
        #[cfg(any(debug_assertions, feature = "dev-hooks"))]
        if std::env::var_os("PLAYDECK_PERF_SCROLL").is_some()
            && self.last_pad_nav.elapsed() >= Duration::from_millis(120)
        {
            self.last_pad_nav = Instant::now();
            self.last_input = Instant::now();
            self.handle_nav(Nav::Right, ctx);
        }
        let perf_input_end = Instant::now();
        // Сцену библиотеки не рисуем под непрозрачными оверлеями:
        // у них свой фон (градиент/блюр), а ряды под ними — лишняя
        // работа кадра.
        // Диалоги/меню тоже рисуют собственную непрозрачную
        // сцену: библиотека под ними не видна, рисовать её —
        // двойная сцена каждый кадр.
        let opaque_overlay = self.hub.is_some()
            || self.game_screen.is_some()
            || self.all_games.is_some()
            || self.profile_picker.is_some()
            || self.show_settings
            || self.keyboard.is_some()
            || self.onboarding.is_some()
            || self.dialog.is_some()
            || self.context_menu.is_some()
            || self.power_menu.is_some()
            || self.collection_picker.is_some()
            || self.show_browser_form
            || self.boot_active();
        if !opaque_overlay {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(self.theme.bg))
                .show(ctx, |ui| {
                    self.draw(ui, ctx, dt);
                });
        } else {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(self.theme.bg))
                .show(ctx, |_ui| {});
        }

        if self.hub.is_some() {
            self.draw_hub(ctx);
        }
        if self.all_games.is_some() && self.game_screen.is_none() && self.hub.is_none() {
            self.draw_all_games(ctx, dt);
        }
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
        if self.collection_picker.is_some() {
            self.draw_collection_picker(ctx);
        }
        if self.power_menu.is_some() {
            self.draw_power_menu(ctx);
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
        if self.screensaver_active {
            self.draw_screensaver(ctx);
        }
        self.draw_close_veil(ctx);
        if self.boot_active() {
            self.draw_boot(ctx);
        }
        // Курсор: скрыт при старте до первого реального движения
        // мыши (mouse_seen), дальше — обычное скрытие после 3.5 с
        // бездействия; движение возвращает его в том же кадре.
        // При подключённом геймпаде (настройка включена) курсор
        // скрыт всегда, пока мышь реально не двинется: последнее
        // использование геймпада прячет его сразу, неподвижная
        // мышь — через те же 3.5 с. Без геймпада — как раньше.
        // Ставится последним, чтобы виджеты не перекрыли иконку.
        let pad_cursor_hidden = self.lib.settings().hide_cursor_with_pad
            && self.pads.connected_count > 0
            && self.last_input_kind == InputKind::Pad;
        if !self.mouse_seen
            || pad_cursor_hidden
            || self.last_mouse_move.elapsed() > Duration::from_millis(3500)
        {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }
        // Профилировщик кадра: фазы подготовка/ввод/отрисовка.
        let perf_end = Instant::now();
        let ms = |a: Instant, b: Instant| b.duration_since(a).as_secs_f32() * 1000.0;
        self.perf.record(crate::perf::FrameSample {
            interval_ms: perf_interval_ms,
            cpu_ms: ms(perf_frame_start, perf_end),
            pre_ms: ms(perf_frame_start, perf_pre_end),
            input_ms: ms(perf_pre_end, perf_input_end),
            draw_ms: ms(perf_input_end, perf_end),
            total_ms: frame.info().cpu_usage.unwrap_or(0.0) * 1000.0,
        });
        // Dev-замеры: PLAYDECK_PERF=1 — сводка в лог каждые 5 с.
        // После 8 с прогрева кольцо сбрасывается один раз: старт,
        // декод обложек и загрузка текстур не загрязняют p95
        // установившегося кадра.
        #[cfg(any(debug_assertions, feature = "dev-hooks"))]
        if std::env::var_os("PLAYDECK_PERF").is_some() {
            if !self.perf_warmed && self.started.elapsed() >= Duration::from_secs(8) {
                self.perf_warmed = true;
                self.perf.reset_samples();
                crate::log::info("perf: прогрев завершён, образцы сброшены");
            }
            if self.perf_log_at.elapsed() >= Duration::from_secs(5) {
                self.perf_log_at = Instant::now();
                crate::log::info(format!("perf: {}", self.perf.summary_line()));
            }
        }
    }
}
