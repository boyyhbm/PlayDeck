use super::*;

impl PlayDeck {
    pub fn new() -> Self {
        let (library, library_warning) = Library::load_with_warning();
        let (mut settings, settings_warning) = Settings::load_with_warning();
        sanitize_bindings(&mut settings);
        let (cover_dl_tx, cover_dl_rx) = channel();
        let (cover_img_tx, cover_img_rx) = channel();
        let (backdrop_tx, backdrop_rx) = channel();
        let (scan_tx, scan_rx) = channel();
        let (icon_tx, icon_rx) = channel();
        let (update_tx, update_rx) = channel();
        // Фокус восстанавливается на последней выбранной игре.
        let selected = settings
            .selected_game_id
            .as_ref()
            .and_then(|id| library.games.iter().position(|g| &g.id == id))
            .unwrap_or(0);
        let settings_mode = match std::env::var("PLAYDECK_SETTINGS_MODE").as_deref() {
            Ok("deadzone") => SettingsMode::Deadzone,
            Ok("tester") => SettingsMode::Tester,
            _ => SettingsMode::List,
        };
        let mut app = Self {
            counts: library.counts(),
            monitors: install::list_monitors(),
            pending_monitor_frames: None,
            last_sound: Instant::now() - Duration::from_secs(1),
            last_vibrate: Instant::now() - Duration::from_secs(1),
            last_mouse_move: Instant::now() - Duration::from_secs(10),
            library,
            selected,
            pads: Gamepads::new(),
            textures: HashMap::new(),
            cover_img_pending: HashSet::new(),
            cover_img_failed: HashSet::new(),
            cover_img_queue: VecDeque::new(),
            cover_img_rx,
            cover_img_tx,
            cover_dl_queue: VecDeque::new(),
            cover_dl_queued: HashSet::new(),
            cover_dl_active: 0,
            cover_dl_rx,
            cover_dl_tx,
            backdrops: HashMap::new(),
            backdrop_queue: VecDeque::new(),
            backdrop_pending: HashSet::new(),
            backdrop_active: 0,
            backdrop_rx,
            backdrop_tx,
            scan_pending: false,
            scan_rx,
            scan_tx,
            icon_rx,
            icon_tx,
            icon_pending: HashSet::new(),
            update_rx,
            update_tx,
            update_info: None,
            update_checking: false,
            last_scan: Instant::now(),
            was_focused: true,
            shown_game: None,
            frame_idx: 0,
            frame_since: Instant::now(),
            fading: None,
            parallax: (0.0, Instant::now()),
            rows: Vec::new(),
            row_focus: 0,
            row_cols: HashMap::new(),
            row_scrolls: HashMap::new(),
            rows_scroll: 0.0,
            card_anim: HashMap::new(),
            context_menu: None,
            keyboard: None,
            toast: None,
            settings,
            settings_dirty_since: None,
            show_settings: std::env::var_os("PLAYDECK_OPEN_SETTINGS").is_some()
                || settings_mode != SettingsMode::List,
            settings_mode,
            settings_focus: 0,
            settings_scroll_pending: false,
            remap_error: None,
            dialog: if std::env::var_os("PLAYDECK_OPEN_POWER").is_some() {
                Some(Dialog::Power)
            } else {
                None
            },
            dialog_yes: false,
            focus_zone: FocusZone::Library,
            top_focus: 1,
            empty_focus: 0,
            boot_icon: None,
            fullscreen_forced: false,
            boot_done: false,
            show_browser_form: false,
            form_title: String::new(),
            form_url: String::new(),
            last_click: None,
            running: None,
            launch_guard: LaunchGuard::new(),
            started: Instant::now(),
            last_input: Instant::now(),
            last_pad_nav: Instant::now() - Duration::from_secs(10),
            last_mouse_pos: None,
            mouse_moved: false,
            keyboard_repeater: DirectionRepeater::new(),
            deadzone_repeater: DirectionRepeater::new(),
            hero_cache: None,
            clock_cache: None,
            evict_pending: false,
        };
        app.rebuild_rows();
        // Восстанавливаем ряд и игру прошлого запуска.
        if let Some(row_id) = app.settings.selected_row.clone() {
            if let Some(pos) = app
                .rows
                .iter()
                .position(|r| Some(r.kind) == RowKind::from_id(&row_id))
            {
                app.row_focus = pos;
                app.rows_scroll = pos as f32;
            }
        }
        app.sync_row_to_selected();
        app.sanitize_covers();
        app.queue_missing_covers();
        app.queue_missing_icons();
        // Тихая проверка обновлений при старте: тост только если
        // реально есть версия новее.
        app.queue_update_check(false);
        // Хуки для скриншотов/отладки.
        if std::env::var_os("PLAYDECK_OPEN_SEARCH").is_some() {
            app.open_search();
            if let Some(query) = std::env::var_os("PLAYDECK_SEARCH_QUERY") {
                if let Some(kb) = &mut app.keyboard {
                    kb.buffer = query.to_string_lossy().into_owned();
                }
            }
        }
        if std::env::var_os("PLAYDECK_OPEN_CONTEXT").is_some() {
            app.open_context();
        }
        // Скан Steam в фоне при каждом старте: новые игры подхватываются,
        // удалённые убираются, скрытые не воскресают. UI не висит.
        app.queue_scan(false);
        if let Some(msg) = install::maybe_self_install() {
            app.toast(msg);
        }
        if let Some(warning) = library_warning.or(settings_warning) {
            app.toast(warning);
        }
        app
    }

    pub(super) fn toast(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
    }

    pub(super) fn lang(&self) -> Lang {
        Lang::from_settings(&self.settings.language)
    }

    pub(super) fn t(&self, key: &'static str) -> &'static str {
        tr(self.lang(), key)
    }

    /// Звук интерфейса + лёгкая вибрация при смене фокуса,
    /// с троттлингом и учётом настроек отключения.
    pub(super) fn feedback(&mut self, sound: UiSound) {
        if self.settings.sound {
            let throttle = if sound == UiSound::Move { 45 } else { 0 };
            if self.last_sound.elapsed() > Duration::from_millis(throttle) {
                sound::play(sound);
                self.last_sound = Instant::now();
            }
        }
        if sound == UiSound::Move
            && self.settings.vibration
            && self.last_vibrate.elapsed() > Duration::from_millis(80)
        {
            self.pads.vibrate_light();
            self.last_vibrate = Instant::now();
        }
    }

    /// Пересобрать ряды после изменения библиотеки.
    pub(super) fn rebuild_rows(&mut self) {
        self.rows = build_rows(&self.library.games);
        if self.row_focus >= self.rows.len() {
            self.row_focus = self.rows.len().saturating_sub(1);
        }
    }

    pub(super) fn refresh_library_meta(&mut self) {
        self.counts = self.library.counts();
        self.rebuild_rows();
        self.hero_cache = None;
    }

    /// Синхронизировать фокус ряда с выбранной игрой: предпочитаем
    /// текущий ряд, если игра в нём есть.
    pub(super) fn sync_row_to_selected(&mut self) {
        if self.rows.is_empty() {
            return;
        }
        let current = self.row_focus.min(self.rows.len() - 1);
        let target = if self.rows[current].indices.contains(&self.selected) {
            Some(current)
        } else {
            self.rows
                .iter()
                .position(|row| row.indices.contains(&self.selected))
        };
        if let Some(row_idx) = target {
            self.row_focus = row_idx;
            if let Some(col) = self.rows[row_idx]
                .indices
                .iter()
                .position(|&i| i == self.selected)
            {
                self.row_cols
                    .insert(self.rows[row_idx].kind.id().to_string(), col);
            }
        }
    }

    /// Перемещение внутри ряда (шаг 1 или прыжок триггерами).
    pub(super) fn move_in_row(&mut self, delta: isize) {
        let Some(row) = self.rows.get(self.row_focus) else {
            return;
        };
        if row.indices.is_empty() {
            return;
        }
        let col = row
            .indices
            .iter()
            .position(|&i| i == self.selected)
            .unwrap_or(0);
        let new_col = moved_col(col, delta, row.indices.len());
        let game_idx = row.indices[new_col];
        self.row_cols.insert(row.kind.id().to_string(), new_col);
        self.set_selected(game_idx);
    }

    /// Переход между рядами: колонка запоминается для каждого ряда.
    pub(super) fn move_row(&mut self, delta: isize) {
        if self.rows.is_empty() {
            return;
        }
        let new_row = moved_col(self.row_focus, delta, self.rows.len());
        if new_row == self.row_focus {
            return;
        }
        self.row_focus = new_row;
        let row = &self.rows[new_row];
        let col = remembered_col(self.row_cols.get(row.kind.id()).copied(), row.indices.len());
        if let Some(&game_idx) = row.indices.get(col) {
            self.settings.selected_row = Some(row.kind.id().to_string());
            self.set_selected(game_idx);
            self.mark_settings_dirty();
        }
    }

    pub(super) fn queue_update_check(&mut self, manual: bool) {
        if self.update_checking {
            return;
        }
        self.update_checking = true;
        let tx = self.update_tx.clone();
        std::thread::spawn(move || {
            let info = crate::updates::check_for_update();
            let _ = tx.send((info, manual));
        });
        if manual {
            self.toast(match self.lang() {
                Lang::Ru => "Проверяем обновления…",
                Lang::En => "Checking for updates…",
            });
        }
    }

    /// Иконки локальных игр из exe (Windows; на других платформах
    /// извлечение честно возвращает None и очередь не строится).
    pub(super) fn queue_missing_icons(&mut self) {
        #[cfg(windows)]
        {
            for game in &self.library.games {
                if game.cover.is_some() || game.custom_cover {
                    continue;
                }
                if !matches!(
                    game.source,
                    Source::Local
                        | Source::Epic
                        | Source::Gog
                        | Source::Xbox
                        | Source::SteamShortcut
                ) {
                    continue;
                }
                let Some(target) = &game.target else { continue };
                if !target.to_lowercase().ends_with(".exe") {
                    continue;
                }
                if !self.icon_pending.insert(game.id.clone()) {
                    continue;
                }
                let tx = self.icon_tx.clone();
                let game_id = game.id.clone();
                let exe = PathBuf::from(target);
                std::thread::spawn(move || {
                    let icon = exe_icon::extract_exe_icon(&game_id, &exe);
                    let _ = tx.send((game_id, icon));
                });
            }
        }
    }

    pub(super) fn mark_settings_dirty(&mut self) {
        if self.settings_dirty_since.is_none() {
            self.settings_dirty_since = Some(Instant::now());
        }
    }

    pub(super) fn save_settings_now(&mut self) {
        self.settings.save();
        self.settings_dirty_since = None;
    }

    pub(super) fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        self.settings.fullscreen = !self.settings.fullscreen;
        if !self.settings.fullscreen {
            // Выход из fullscreen выключает режим «приставка».
            self.settings.kiosk = false;
        }
        self.save_settings_now();
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.settings.fullscreen));
        ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(
            !self.settings.fullscreen,
        ));
        self.toast(if self.settings.fullscreen {
            "Полноэкранный режим включён"
        } else {
            "Оконный режим"
        });
    }

    pub(super) fn boot_active(&self) -> bool {
        self.settings.boot_animation
            && !self.boot_done
            && self.started.elapsed().as_secs_f32() < 3.4
    }

    pub(super) fn selected_id(&self) -> Option<String> {
        self.library.games.get(self.selected).map(|g| g.id.clone())
    }

    /// Смена выбранной игры с запоминанием между запусками.
    pub(super) fn set_selected(&mut self, idx: usize) {
        if self.library.games.is_empty() {
            self.selected = 0;
            return;
        }
        let idx = idx.min(self.library.games.len() - 1);
        if idx != self.selected {
            self.selected = idx;
            self.hero_cache = None;
            self.evict_pending = true;
            self.settings.selected_game_id = self.selected_id();
            if let Some(row) = self.rows.get(self.row_focus) {
                self.settings.selected_row = Some(row.kind.id().to_string());
            }
            self.mark_settings_dirty();
            self.feedback(UiSound::Move);
        }
    }

    /// После пересортировки/обновления библиотеки фокус остаётся
    /// на той же игре, а не прыгает по индексу.
    pub(super) fn restore_selection(&mut self, id: Option<String>) {
        self.rebuild_rows();
        if let Some(id) = id {
            if let Some(pos) = self.library.games.iter().position(|g| g.id == id) {
                self.selected = pos;
                self.hero_cache = None;
                self.evict_pending = true;
                self.sync_row_to_selected();
                return;
            }
        }
        self.selected = self
            .selected
            .min(self.library.games.len().saturating_sub(1));
        self.hero_cache = None;
        self.evict_pending = true;
        self.sync_row_to_selected();
    }

    // --- Фоновые задачи: обложки, фоны, скан Steam ---------------------

    pub(super) fn queue_missing_covers(&mut self) {
        for game in &self.library.games {
            if game.cover.is_none() {
                if let Some(appid) = game.appid {
                    if self.cover_dl_queued.insert(game.id.clone()) {
                        self.cover_dl_queue.push_back((game.id.clone(), appid));
                    }
                }
            }
        }
        self.pump_cover_downloads();
    }

    pub(super) fn pump_cover_downloads(&mut self) {
        while self.cover_dl_active < MAX_COVER_DOWNLOADS {
            let Some((game_id, appid)) = self.cover_dl_queue.pop_front() else {
                break;
            };
            self.cover_dl_active += 1;
            spawn_cover_download(self.cover_dl_tx.clone(), game_id, appid);
        }
    }

    pub(super) fn sanitize_covers(&mut self) {
        for game in &mut self.library.games {
            // Пользовательская обложка валидна только по хэшу своей игры.
            if game.custom_cover {
                let valid = game
                    .cover
                    .as_ref()
                    .map(|cover| exe_icon::validate_custom_cover_path(cover, &game.id))
                    .unwrap_or(false);
                if !valid {
                    game.cover = None;
                    game.custom_cover = false;
                    self.textures.remove(&game.id);
                }
                continue;
            }
            if let (Some(appid), Some(cover)) = (game.appid, &game.cover) {
                if !steam::validate_cover_path(cover, appid) {
                    game.cover = None;
                    self.textures.remove(&game.id);
                }
            }
        }
    }

    /// Фоновая загрузка фона игры (hero-арт + скриншоты из Steam),
    /// с лимитом параллельных загрузок; выбранная игра — в приоритете.
    pub(super) fn ensure_backdrop(&mut self, game_id: &str, appid: u32, priority: bool) {
        if self.backdrops.contains_key(game_id) || self.backdrop_pending.contains(game_id) {
            return;
        }
        self.backdrop_pending.insert(game_id.to_string());
        if priority {
            self.backdrop_queue.push_front((game_id.to_string(), appid));
        } else {
            self.backdrop_queue.push_back((game_id.to_string(), appid));
        }
        self.pump_backdrops();
    }

    pub(super) fn pump_backdrops(&mut self) {
        while self.backdrop_active < MAX_BACKDROP_FETCHES {
            let Some((game_id, appid)) = self.backdrop_queue.pop_front() else {
                break;
            };
            self.backdrop_active += 1;
            let tx = self.backdrop_tx.clone();
            std::thread::spawn(move || {
                let data = backdrop::fetch(appid);
                let _ = tx.send((game_id, data));
            });
        }
    }

    /// LRU-выгрузка: в VRAM остаются фоны выбранной игры и соседей,
    /// обложки — в окне вокруг выбранной. Остальное освобождается.
    pub(super) fn evict_far_textures(&mut self) {
        let mut keep_backdrop: HashSet<String> = HashSet::new();
        if let Some(row) = self.rows.get(self.row_focus) {
            let col = row
                .indices
                .iter()
                .position(|&i| i == self.selected)
                .unwrap_or(0);
            for offset in [-1isize, 0, 1] {
                let idx = col as isize + offset;
                if idx >= 0 {
                    if let Some(&game_idx) = row.indices.get(idx as usize) {
                        if let Some(game) = self.library.games.get(game_idx) {
                            keep_backdrop.insert(game.id.clone());
                        }
                    }
                }
            }
        }
        self.backdrops.retain(|id, _| keep_backdrop.contains(id));
        // Обложки: окно вокруг выбранной в её ряду + видимые начала
        // соседних рядов; остальное освобождается.
        let mut keep_covers: HashSet<String> = HashSet::new();
        for (row_idx, row) in self.rows.iter().enumerate() {
            if row_idx.abs_diff(self.row_focus) > 1 {
                continue;
            }
            let col = row
                .indices
                .iter()
                .position(|&i| i == self.selected)
                .unwrap_or_else(|| self.row_cols.get(row.kind.id()).copied().unwrap_or(0));
            for &game_idx in row.indices.iter().skip(col.saturating_sub(8)).take(17) {
                if let Some(game) = self.library.games.get(game_idx) {
                    keep_covers.insert(game.id.clone());
                }
            }
        }
        if !keep_covers.is_empty() {
            self.textures.retain(|id, _| keep_covers.contains(id));
        }
    }
}
