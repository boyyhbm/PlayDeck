use super::*;

impl PlayDeck {
    pub fn new(instance_guard: Option<crate::single_instance::Guard>) -> Self {
        let (lib, warning) = LibraryService::load();
        Self::from_lib(lib, warning, instance_guard, true)
    }

    /// Приложение для сценарных тестов навигации: библиотека и
    /// настройки в памяти, без файлов, сканов и тяжёлой инициализации.
    #[cfg(test)]
    pub fn for_test(games: Vec<Game>) -> Self {
        let mut library = crate::model::Library {
            games,
            hidden_ids: Vec::new(),
        };
        library.sort_console();
        let profiles = crate::profiles::ProfilesFile::in_memory(
            library,
            crate::model::Settings {
                boot_animation: false,
                sound: false,
                vibration: false,
                onboarded: true,
                ..Default::default()
            },
        );
        Self::from_lib(LibraryService::from_profiles(profiles), None, None, false)
    }

    fn from_lib(
        mut lib: LibraryService,
        warning: Option<String>,
        instance_guard: Option<crate::single_instance::Guard>,
        interactive_hooks: bool,
    ) -> Self {
        sanitize_bindings(lib.settings_mut());
        // Фокус восстанавливается на последней выбранной игре.
        let selected = lib
            .settings()
            .selected_game_id
            .as_ref()
            .and_then(|id| lib.library().games.iter().position(|g| &g.id == id))
            .unwrap_or(0);
        let settings_mode = match if interactive_hooks {
            std::env::var("PLAYDECK_SETTINGS_MODE").ok()
        } else {
            None
        }
        .as_deref()
        {
            Some("deadzone") => SettingsMode::Deadzone,
            Some("tester") => SettingsMode::Tester,
            Some("diagnostics") => SettingsMode::Diagnostics,
            Some("about") => SettingsMode::About,
            _ => SettingsMode::List,
        };
        // «Кто играет?»: при нескольких профилях выбор показывается
        // при старте (после анимации запуска); с одним профилем
        // поведение как в v0.3 — сразу библиотека.
        let profile_picker = if lib.profiles().len() > 1
            || (interactive_hooks && std::env::var_os("PLAYDECK_OPEN_PROFILES").is_some())
        {
            Some(ProfilePicker::new(&lib))
        } else {
            None
        };
        let mut app = Self {
            lib,
            art: ArtService::new(),
            scan: ScanService::new(),
            updates: UpdateService::new(),
            tasks: TaskPool::new(TASK_WORKERS),
            selected,
            pads: Gamepads::new(),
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
            profile_picker,
            toast: None,
            toast_kind: ToastKind::Info,
            settings_dirty_since: None,
            show_settings: (interactive_hooks
                && std::env::var_os("PLAYDECK_OPEN_SETTINGS").is_some())
                || settings_mode != SettingsMode::List,
            settings_mode,
            settings_focus: 0,
            settings_scroll_pending: false,
            remap_error: None,
            dialog: if interactive_hooks && std::env::var_os("PLAYDECK_OPEN_POWER").is_some() {
                Some(Dialog::Power)
            } else {
                None
            },
            dialog_yes: false,
            focus_zone: FocusZone::Library,
            top_focus: 2,
            empty_focus: 0,
            boot_icon: None,
            mono_logo: None,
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
            mouse_seen: false,
            keyboard_repeater: DirectionRepeater::new(),
            deadzone_repeater: DirectionRepeater::new(),
            monitors: if interactive_hooks {
                install::list_monitors()
            } else {
                Vec::new()
            },
            pending_monitor_frames: None,
            last_sound: Instant::now() - Duration::from_secs(1),
            last_vibrate: Instant::now() - Duration::from_secs(1),
            last_mouse_move: Instant::now() - Duration::from_secs(10),
            hero_cache: None,
            clock_cache: None,
            evict_pending: false,
            pending_fullscreen: None,
            diagnostics_cache: None,
            instance_guard,
            deferred_done: !interactive_hooks,
            first_frame_logged: false,
            last_frame_at: Instant::now(),
            last_window_check: Instant::now(),
            detached_watch: None,
            cache_size_bytes: 0,
            theme: Theme::resolve(ThemeMode::Dark, "blue", 0),
            transition: None,
            close_veil: None,
            onboarding: None,
            game_screen: None,
            settings_section: SettingsSection::General,
            settings_focus_sections: false,
            settings_query: String::new(),
            last_input_kind: InputKind::Pad,
            pending_vibrations: Vec::new(),
            ambient_restart_at: None,
            ambient_volume_applied: None,
            offline: false,
            scan_failed: false,
            uninstall_plan: None,
            uninstall_hold_since: None,
            uninstalling: false,
            screen_rect: Rect::from_min_size(Pos2::ZERO, Vec2::new(1920.0, 1080.0)),
        };
        app.refresh_theme();
        // Онбординг первого запуска (или принудительно для скриншотов).
        if interactive_hooks
            && (!app.lib.settings().onboarded
                || std::env::var_os("PLAYDECK_OPEN_ONBOARDING").is_some())
        {
            app.onboarding = Some(Onboarding { step: 0, focus: 0 });
            app.profile_picker = None;
        }
        app.rebuild_rows();
        // Восстанавливаем ряд и игру прошлого запуска.
        if let Some(row_id) = app.lib.settings().selected_row.clone() {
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
        // Быстрый старт: ряды уже собраны из кэша профилей и первый
        // кадр рисуется сразу. Тяжёлое (обложки, иконки, скан
        // источников, проверка обновлений, само-установка ярлыков,
        // чистка кэша) — в deferred_init() после первого кадра.
        if interactive_hooks {
            // Хуки других экранов не должны спорить с выбором
            // профиля при старте (иначе кадры накладываются).
            let other_screen_hook = [
                "PLAYDECK_OPEN_SEARCH",
                "PLAYDECK_OPEN_CONTEXT",
                "PLAYDECK_OPEN_GAME",
                "PLAYDECK_OPEN_UNINSTALL",
                "PLAYDECK_OPEN_SETTINGS",
                "PLAYDECK_OPEN_POWER",
                "PLAYDECK_SETTINGS_SECTION",
                "PLAYDECK_SETTINGS_MODE",
                "PLAYDECK_NO_PROFILE_PICKER",
            ]
            .iter()
            .any(|name| std::env::var_os(name).is_some());
            if other_screen_hook && std::env::var_os("PLAYDECK_OPEN_PROFILES").is_none() {
                app.profile_picker = None;
            }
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
            if std::env::var_os("PLAYDECK_OPEN_GAME").is_some() {
                app.open_game_screen();
            }
            if std::env::var_os("PLAYDECK_OPEN_UNINSTALL").is_some() {
                app.open_uninstall_dialog();
            }
            if let Ok(section) = std::env::var("PLAYDECK_SETTINGS_SECTION") {
                app.settings_section = match section.as_str() {
                    "gamepad" => SettingsSection::Gamepad,
                    "appearance" => SettingsSection::Appearance,
                    "libraries" => SettingsSection::Libraries,
                    "diagnostics" => SettingsSection::Diagnostics,
                    "about" => SettingsSection::About,
                    _ => SettingsSection::General,
                };
                app.show_settings = true;
            }
        }
        if let Some(warning) = warning {
            crate::log::warn(format!("загрузка данных: {warning}"));
            app.toast_error(warning);
        }
        app
    }

    /// Тяжёлая инициализация после первого кадра: интерфейс уже
    /// виден и отзывчив, фоновая работа идёт через пул задач.
    pub(super) fn deferred_init(&mut self) {
        if self.deferred_done {
            return;
        }
        self.deferred_done = true;
        let started = Instant::now();
        self.queue_missing_covers();
        self.queue_missing_icons();
        // Тихая проверка обновлений: тост только если есть новее.
        self.queue_update_check(false);
        // Скан источников в фоне: новые игры подхватываются,
        // удалённые убираются, скрытые не воскресают.
        self.queue_scan(false);
        self.queue_cache_prune();
        if let Some(msg) = install::maybe_self_install() {
            self.toast(msg);
        }
        crate::log::info(format!(
            "старт: отложенная инициализация поставлена за {} мс",
            started.elapsed().as_millis()
        ));
    }

    /// LRU-чистка кэша арта по лимиту из настроек, в фоне.
    pub(super) fn queue_cache_prune(&mut self) {
        let limit_mb = self.lib.settings().art_cache_limit_mb;
        if limit_mb == 0 {
            return;
        }
        let library = self.lib.library().clone();
        let selected_id = self.selected_id();
        self.tasks.submit(
            crate::tasks::TaskKind::Maintenance,
            crate::tasks::Priority::Low,
            Some("cache-prune".to_string()),
            move |_token| {
                let report =
                    crate::cache::prune_art_cache(limit_mb, &library, selected_id.as_deref());
                if report.removed_units > 0 {
                    crate::log::info(format!(
                        "кэш арта: удалено единиц {}, освобождено {}, осталось {} (лимит {} МБ)",
                        report.removed_units,
                        crate::cache::format_bytes(report.freed_bytes),
                        crate::cache::format_bytes(report.remaining_bytes),
                        limit_mb
                    ));
                }
                Ok(())
            },
        );
    }

    /// Перезапуск после самообновления: отпускаем guard одного
    /// экземпляра, запускаем новый exe и закрываемся.
    pub(super) fn restart_after_update(&mut self, ctx: &egui::Context) {
        self.save_settings_now();
        let _ = self.lib.save(); // ошибка уже залогирована
                                 // Guard отпускаем до спауна, иначе новая версия решит,
                                 // что PlayDeck уже запущен, и сразу завершится.
        self.instance_guard = None;
        match std::env::current_exe() {
            Ok(exe) => match std::process::Command::new(&exe).spawn() {
                Ok(_) => {
                    crate::log::info("самообновление: перезапуск в новую версию");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Err(e) => {
                    crate::log::error(format!("самообновление: перезапуск не удался: {e}"));
                    self.toast_error(self.tf("toast_restart_failed", &[("error", &e.to_string())]));
                }
            },
            Err(e) => {
                crate::log::error(format!("самообновление: путь exe не определён: {e}"));
                self.toast_error(self.tf("toast_exe_path_failed", &[("error", &e.to_string())]));
            }
        }
    }

    /// Тихий статус-тост (пилюля внизу справа, см. ToastKind).
    pub(super) fn toast(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
        self.toast_kind = ToastKind::Info;
    }

    /// Ошибка тем же тихим индикатором, но с иконкой ошибки.
    /// В лог пишет вызывающий (здесь не дублируем): ошибка не
    /// должна глотаться молча ни в логе, ни на экране.
    pub(super) fn toast_error(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
        self.toast_kind = ToastKind::Error;
    }

    pub(super) fn lang(&self) -> Lang {
        Lang::from_settings(&self.lib.settings().language)
    }

    pub(super) fn t<'a>(&self, key: &'a str) -> &'a str {
        tr(self.lang(), key)
    }

    pub(super) fn tf(&self, key: &'static str, args: &[(&str, &str)]) -> String {
        trf(self.lang(), key, args)
    }

    /// Тема текущего кадра из настроек (+ отладочные env-хуки
    /// скриншотов PLAYDECK_THEME/PLAYDECK_ACCENT).
    pub(super) fn refresh_theme(&mut self) {
        let mode_code = std::env::var("PLAYDECK_THEME")
            .unwrap_or_else(|_| self.lib.settings().theme_mode.clone());
        let accent =
            std::env::var("PLAYDECK_ACCENT").unwrap_or_else(|_| self.lib.settings().accent.clone());
        let hour = chrono::Local::now().hour();
        self.theme = Theme::resolve(ThemeMode::from_settings(&mode_code), &accent, hour);
    }

    /// Логотип-текстура (boot, онбординг, «О программе» — один знак).
    pub(super) fn ensure_logo(&mut self, ctx: &egui::Context) -> Option<TextureHandle> {
        if self.boot_icon.is_none() {
            let rgba = crate::icon::render(256);
            let image = egui::ColorImage::from_rgba_unmultiplied([256, 256], &rgba);
            self.boot_icon = Some(ctx.load_texture("boot-icon", image, TextureOptions::LINEAR));
        }
        self.boot_icon.clone()
    }

    /// Монохромный знак PlayDeck (топбар): белый силуэт,
    /// цвет задаётся tint-ом под акцент темы.
    pub(super) fn ensure_mono_logo(&mut self, ctx: &egui::Context) -> Option<TextureHandle> {
        if self.mono_logo.is_none() {
            let rgba = crate::icon::render_mono(128, [255, 255, 255]);
            let image = egui::ColorImage::from_rgba_unmultiplied([128, 128], &rgba);
            self.mono_logo = Some(ctx.load_texture("mono-logo", image, TextureOptions::LINEAR));
        }
        self.mono_logo.clone()
    }

    /// Звук интерфейса с громкостью из настроек + паттерн вибрации
    /// по событию. Троттлинг перемещения, настройки отключения
    /// звука/вибрации уважаются.
    pub(super) fn feedback(&mut self, sound: UiSound) {
        if self.lib.settings().sound {
            // Минимум 30 мс между тиками фокуса: при быстром
            // листании (повтор ~120 мс, ручные нажатия чаще) звук
            // идёт в такт движению, а не отстаёт и не спамит.
            let throttle = if sound == UiSound::Move { 30 } else { 0 };
            if self.last_sound.elapsed() > Duration::from_millis(throttle) {
                sound::play_volume(sound, self.lib.settings().sound_volume);
                self.last_sound = Instant::now();
                // Windows: один аудиоканал, UI-звук прерывает амбиент —
                // перезапустим его после короткой паузы.
                if self.ambient_volume_applied.is_some() {
                    self.ambient_restart_at = Some(Instant::now() + Duration::from_millis(900));
                }
            }
        }
        let pattern = match sound {
            UiSound::Move => Some(VibratePattern::Focus),
            UiSound::Confirm | UiSound::Enter => Some(VibratePattern::Confirm),
            UiSound::Error => Some(VibratePattern::Error),
            UiSound::Launch => Some(VibratePattern::Launch),
            UiSound::Back | UiSound::Exit => None,
        };
        if let Some(pattern) = pattern {
            self.vibrate_pattern(pattern);
        }
    }

    /// Ошибка/недоступное действие: звук + паттерн вибрации.
    pub(super) fn feedback_error(&mut self) {
        self.feedback(UiSound::Error);
    }

    /// Паттерн вибрации в очередь шагов (отыгрывается в update).
    pub(super) fn vibrate_pattern(&mut self, pattern: VibratePattern) {
        if !self.lib.settings().vibration {
            return;
        }
        // 35 мс вместо прежних 80: вибрация фокуса в такт
        // быстрому листанию, без спама эффектами gilrs.
        if pattern == VibratePattern::Focus
            && self.last_vibrate.elapsed() <= Duration::from_millis(35)
        {
            return;
        }
        self.last_vibrate = Instant::now();
        let now = Instant::now();
        for &(magnitude, ms, delay) in pattern_steps(pattern) {
            self.pending_vibrations.push((
                now + Duration::from_millis(delay as u64),
                magnitude,
                ms,
            ));
        }
    }

    /// Амбиент меню по настройкам: включён только в меню (не в
    /// игре), громкость следует за слайдером.
    pub(super) fn ensure_ambient(&mut self) {
        let want = self.lib.settings().ambient
            && self.lib.settings().sound
            && self.running.is_none()
            && !self.uninstalling;
        let volume = self.lib.settings().sound_volume * 0.7;
        if let Some(at) = self.ambient_restart_at {
            if Instant::now() >= at {
                self.ambient_restart_at = None;
                if want {
                    sound::set_ambient(false, volume);
                    sound::set_ambient(true, volume);
                    self.ambient_volume_applied = Some(volume);
                    return;
                }
            }
        }
        match (want, self.ambient_volume_applied) {
            (true, None) => {
                sound::set_ambient(true, volume);
                self.ambient_volume_applied = Some(volume);
            }
            (true, Some(applied)) if (applied - volume).abs() > 0.05 => {
                sound::set_ambient(false, volume);
                sound::set_ambient(true, volume);
                self.ambient_volume_applied = Some(volume);
            }
            (false, Some(_)) => {
                sound::set_ambient(false, volume);
                self.ambient_volume_applied = None;
            }
            _ => {}
        }
    }

    /// Пересобрать ряды после изменения библиотеки.
    pub(super) fn rebuild_rows(&mut self) {
        self.rows = build_rows(&self.lib.library().games);
        if self.row_focus >= self.rows.len() {
            self.row_focus = self.rows.len().saturating_sub(1);
        }
    }

    pub(super) fn refresh_library_meta(&mut self) {
        self.lib.refresh_counts();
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
        if new_col == col && delta.abs() == 1 {
            // Граница ряда: глухой упор вибрацией, фокус не дёргается.
            self.vibrate_pattern(VibratePattern::RowEdge);
            return;
        }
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
            self.vibrate_pattern(VibratePattern::RowEdge);
            return;
        }
        self.row_focus = new_row;
        let row = &self.rows[new_row];
        let col = remembered_col(self.row_cols.get(row.kind.id()).copied(), row.indices.len());
        if let Some(&game_idx) = row.indices.get(col) {
            self.lib.settings_mut().selected_row = Some(row.kind.id().to_string());
            self.set_selected(game_idx);
            self.mark_settings_dirty();
        }
    }

    pub(super) fn queue_update_check(&mut self, manual: bool) {
        if self.updates.queue(manual, &self.tasks) && manual {
            self.toast(self.t("checking_updates"));
        }
    }

    pub(super) fn queue_missing_icons(&mut self) {
        self.art
            .queue_missing_icons(self.lib.library(), &self.tasks);
    }

    pub(super) fn queue_missing_covers(&mut self) {
        let priority = self.selected_id();
        self.art
            .queue_missing_covers(self.lib.library(), priority.as_deref(), &self.tasks);
    }

    pub(super) fn sanitize_covers(&mut self) {
        self.art.sanitize_covers(self.lib.library_mut());
    }

    /// Фон выбранной игры и соседей — в ArtService через пул задач.
    pub(super) fn ensure_backdrop(&mut self, game_id: &str, appid: u32, priority: bool) {
        self.art
            .ensure_backdrop(game_id, appid, priority, &self.tasks);
    }

    pub(super) fn mark_settings_dirty(&mut self) {
        if self.settings_dirty_since.is_none() {
            self.settings_dirty_since = Some(Instant::now());
        }
    }

    pub(super) fn save_settings_now(&mut self) {
        if let Err(error) = self.lib.save() {
            // Ошибка сохранения не глотается: лог уже в profiles,
            // пользователю — тихий тост-ошибка.
            self.toast_error(self.tf("toast_save_failed", &[("error", &error)]));
        }
        self.settings_dirty_since = None;
    }

    pub(super) fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        self.lib.settings_mut().fullscreen = !self.lib.settings().fullscreen;
        if !self.lib.settings().fullscreen {
            // Выход из fullscreen выключает режим «приставка».
            self.lib.settings_mut().kiosk = false;
        }
        self.save_settings_now();
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(
            self.lib.settings().fullscreen,
        ));
        ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(
            !self.lib.settings().fullscreen,
        ));
        self.toast(self.t(if self.lib.settings().fullscreen {
            "toast_fullscreen_on"
        } else {
            "toast_windowed"
        }));
    }

    pub(super) fn boot_active(&self) -> bool {
        self.lib.settings().boot_animation
            && !self.boot_done
            && self.started.elapsed().as_secs_f32() < 3.4
    }

    pub(super) fn selected_id(&self) -> Option<String> {
        self.lib
            .library()
            .games
            .get(self.selected)
            .map(|g| g.id.clone())
    }

    /// Смена выбранной игры с запоминанием между запусками.
    pub(super) fn set_selected(&mut self, idx: usize) {
        if self.lib.library().games.is_empty() {
            self.selected = 0;
            return;
        }
        let idx = idx.min(self.lib.library().games.len() - 1);
        if idx != self.selected {
            self.selected = idx;
            self.hero_cache = None;
            self.evict_pending = true;
            self.lib.settings_mut().selected_game_id = self.selected_id();
            if let Some(row) = self.rows.get(self.row_focus) {
                self.lib.settings_mut().selected_row = Some(row.kind.id().to_string());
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
            if let Some(pos) = self.lib.library().games.iter().position(|g| g.id == id) {
                self.selected = pos;
                self.hero_cache = None;
                self.evict_pending = true;
                self.sync_row_to_selected();
                return;
            }
        }
        self.selected = self
            .selected
            .min(self.lib.library().games.len().saturating_sub(1));
        self.hero_cache = None;
        self.evict_pending = true;
        self.sync_row_to_selected();
    }

    /// LRU-выгрузка: в VRAM остаются фоны выбранной игры и соседей,
    /// обложки — в окне вокруг выбранной. Устаревшие задачи арта
    /// далёких игр отменяются в пуле, а не доделываются впустую.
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
                        if let Some(game) = self.lib.library().games.get(game_idx) {
                            keep_backdrop.insert(game.id.clone());
                        }
                    }
                }
            }
        }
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
                if let Some(game) = self.lib.library().games.get(game_idx) {
                    keep_covers.insert(game.id.clone());
                }
            }
        }
        self.art
            .cancel_stale(&keep_backdrop, &keep_covers, &self.tasks);
        self.art.evict(&keep_backdrop, &keep_covers);
    }
}
