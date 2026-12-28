use super::*;

/// Env-хуки скриншотов/отладки существуют только в debug-сборке
/// или с фичей dev-hooks: релизный exe не должен открывать
/// экраны по переменным окружения.
#[cfg(any(debug_assertions, feature = "dev-hooks"))]
pub(super) fn dev_env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

#[cfg(not(any(debug_assertions, feature = "dev-hooks")))]
pub(super) fn dev_env(_name: &str) -> Option<String> {
    None
}

pub(super) fn dev_env_present(name: &str) -> bool {
    dev_env(name).is_some()
}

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
            ..Default::default()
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
            dev_env("PLAYDECK_SETTINGS_MODE")
        } else {
            None
        }
        .as_deref()
        {
            Some("rows") => SettingsMode::Rows,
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
            || (interactive_hooks && dev_env_present("PLAYDECK_OPEN_PROFILES"))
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
            show_settings: (interactive_hooks && dev_env_present("PLAYDECK_OPEN_SETTINGS"))
                || settings_mode != SettingsMode::List,
            settings_mode,
            settings_focus: 0,
            settings_scroll_pending: false,
            rows_focus: 0,
            rows_scroll_pending: false,
            rows_candidates_cache: None,
            remap_error: None,
            dialog: if interactive_hooks && dev_env_present("PLAYDECK_OPEN_POWER") {
                Some(Dialog::Power)
            } else {
                None
            },
            dialog_yes: false,
            focus_zone: FocusZone::Library,
            top_focus: 3,
            empty_focus: 0,
            boot_icon: None,
            mono_logo: None,
            fullscreen_forced: false,
            boot_done: false,
            show_browser_form: false,
            form_title: String::new(),
            form_url: String::new(),
            last_click: None,
            child_watcher: crate::proc_watch::ChildWatcher::new(),
            detached_watcher: crate::proc_watch::DetachedWatcher::new(),
            home_watcher: HomeWatcher::new(),
            home_armed_game: None,
            home_close_rx: None,
            pending_return_restore: None,
            launch_guard: LaunchGuard::new(),
            started: Instant::now(),
            last_input: Instant::now(),
            last_pad_nav: Instant::now() - Duration::from_secs(10),
            mouse_tracker: MouseTracker::new(),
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
            selected_since: Instant::now(),
            clock_cache: None,
            evict_pending: false,
            pending_fullscreen: None,
            diagnostics_cache: None,
            perf: crate::perf::Perf::new(),
            #[cfg(any(debug_assertions, feature = "dev-hooks"))]
            perf_log_at: Instant::now(),
            repaint_floor: false,
            fast_frames: 0,
            repaint_mode: RepaintMode::Active,
            return_focus_pending_since: None,
            last_focus_reclaim: None,
            #[cfg(any(debug_assertions, feature = "dev-hooks"))]
            perf_warmed: false,
            instance_guard,
            deferred_done: !interactive_hooks,
            first_frame_logged: false,
            last_frame_at: Instant::now(),
            last_window_check: Instant::now(),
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
            all_games: None,
            actions_focus: 0,
            edge_bump: None,
            prev_pad_pressed: HashSet::new(),
            last_confirm_press: None,
            confirm_launch_latched: false,
            pending_launch_cause: "ui",
            uninstall_confirm_armed: None,
            library_revision: 0,
            hub_items_cache: None,
            search_cache: None,
            last_search_layout_ru: None,
            theme_cache_key: None,
            system_light_cache: None,
            theme_hour_cache: None,
            cache_clear_rx: None,
            cache_epoch_seen: crate::cache::cache_epoch(),
            texture_queue: VecDeque::new(),
            partial_scan: false,
            hub: None,
            power_menu: None,
            collection_picker: None,
            screensaver_active: false,
            screensaver_since: None,
            parental_unlocked: false,
            session_started: Instant::now(),
            session_warned: false,
            session_blocked_notified: false,
            remote_server: None,
            store_rx: None,
            store_quiet: false,
            achievement_snapshots: HashMap::new(),
            custom_backdrop_tex: None,
        };
        app.refresh_theme();
        // Онбординг первого запуска (или принудительно для скриншотов).
        if interactive_hooks
            && (!app.lib.settings().onboarded || dev_env_present("PLAYDECK_OPEN_ONBOARDING"))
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
                .position(|r| r.id == row_id || Some(r.kind) == RowKind::from_id(&row_id))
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
                "PLAYDECK_OPEN_ALL_GAMES",
                "PLAYDECK_OPEN_CONTEXT",
                "PLAYDECK_OPEN_GAME",
                "PLAYDECK_OPEN_UNINSTALL",
                "PLAYDECK_OPEN_SETTINGS",
                "PLAYDECK_OPEN_POWER",
                "PLAYDECK_SETTINGS_SECTION",
                "PLAYDECK_SETTINGS_MODE",
                "PLAYDECK_NO_PROFILE_PICKER",
                "PLAYDECK_OPEN_HUB",
                "PLAYDECK_OPEN_POWER_MENU",
                "PLAYDECK_OPEN_SCREENSAVER",
            ]
            .iter()
            .any(|name| dev_env_present(name));
            if other_screen_hook && std::env::var_os("PLAYDECK_OPEN_PROFILES").is_none() {
                app.profile_picker = None;
            }
            // Хуки для скриншотов/отладки.
            if dev_env_present("PLAYDECK_OPEN_SEARCH") {
                app.open_search();
                if let Some(query) = dev_env("PLAYDECK_SEARCH_QUERY") {
                    if let Some(kb) = &mut app.keyboard {
                        kb.buffer = query;
                    }
                }
            }
            if dev_env_present("PLAYDECK_OPEN_ALL_GAMES") {
                app.open_all_games();
            }
            if dev_env_present("PLAYDECK_OPEN_CONTEXT") {
                app.open_context();
            }
            if dev_env_present("PLAYDECK_OPEN_GAME") {
                app.open_game_screen();
            }
            if dev_env_present("PLAYDECK_OPEN_UNINSTALL") {
                app.open_uninstall_dialog();
            }
            if let Some(section) = dev_env("PLAYDECK_OPEN_HUB") {
                app.open_hub(match section.as_str() {
                    "apps" => HubSection::Apps,
                    "stats" => HubSection::Stats,
                    "gallery" => HubSection::Gallery,
                    "wishlist" => HubSection::Wishlist,
                    "notifications" => HubSection::Notifications,
                    "storage" => HubSection::Storage,
                    "system" => HubSection::System,
                    _ => HubSection::Collections,
                });
            }
            if dev_env_present("PLAYDECK_OPEN_POWER_MENU") {
                app.open_power_menu();
            }
            if dev_env_present("PLAYDECK_OPEN_SCREENSAVER") {
                app.screensaver_active = true;
                app.screensaver_since = Some(Instant::now());
            }
            if let Some(section) = dev_env("PLAYDECK_SETTINGS_SECTION") {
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
            let text = localize_error(app.lang(), &warning, "toast_generic_error");
            app.toast_error(text);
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
        // Телефон-пульт, если включён в настройках профиля.
        if self.lib.settings().remote_enabled && self.remote_server.is_none() {
            match crate::remote::start_remote() {
                Ok(server) => {
                    crate::log::info(format!("пульт: {} PIN {}", server.url, server.pin));
                    self.remote_server = Some(server);
                }
                Err(e) => crate::log::warn(format!("пульт не запустился: {e}")),
            }
        }
        // Цены вишлиста/Epic тихо обновляем при старте, если
        // вишлист не пуст (скидки попадут в уведомления).
        if !self.lib.library().wishlist.is_empty() {
            self.store_quiet = true;
            self.queue_store_refresh();
        }
        // Само-установка идёт в фоне; результат заберёт update
        // через take_self_install_message() и покажет тостом.
        let _ = install::maybe_self_install();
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
        // Перезапуск — save_sync: debounce-очередь не переживёт exit.
        let _ = self.lib.save_sync();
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

    /// Ошибка backend тостом без протекания русского в EN
    /// (детали вызывающий уже записал в лог).
    pub(super) fn toast_backend_error(&mut self, raw: &str) {
        let text = localize_error(self.lang(), raw, "toast_generic_error");
        self.toast_error(text);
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

    /// Тема текущего кадра из настроек. Кэшируется по ключу
    /// (режим/акцент/час/контраст/системная тема): env и реестр
    /// Windows не читаются каждый кадр. Авто-тема на Windows
    /// следует AppsUseLightTheme, иначе — времени суток.
    pub(super) fn refresh_theme(&mut self) {
        // Час — из кэша на 30 с: авто-тема переключается по
        // границе часа, точность до кадра ей не нужна.
        let hour = match self.theme_hour_cache {
            Some((at, hour)) if at.elapsed() < Duration::from_secs(30) => hour,
            _ => {
                let hour = chrono::Local::now().hour();
                self.theme_hour_cache = Some((Instant::now(), hour));
                hour
            }
        };
        let dev_mode = dev_env("PLAYDECK_THEME");
        let dev_accent = dev_env("PLAYDECK_ACCENT");
        let settings = self.lib.settings();
        let mode_code: &str = dev_mode.as_deref().unwrap_or(&settings.theme_mode);
        let accent: &str = dev_accent.as_deref().unwrap_or(&settings.accent);
        let high_contrast = settings.high_contrast;
        let system_light = if mode_code == "auto" {
            match self.system_light_cache {
                Some((at, value)) if at.elapsed() < Duration::from_secs(5) => value,
                _ => {
                    let value = crate::theme::system_prefers_light();
                    self.system_light_cache = Some((Instant::now(), value));
                    value
                }
            }
        } else {
            None
        };
        // Сравнение по заимствованным строкам: клоны режима и
        // акцента каждый кадр были чистой аллокацией.
        let unchanged = self.theme_cache_key.as_ref().is_some_and(|key| {
            key.0 == mode_code
                && key.1 == accent
                && key.2 == hour
                && key.3 == high_contrast
                && key.4 == system_light
        });
        if unchanged {
            return;
        }
        let key = (
            mode_code.to_string(),
            accent.to_string(),
            hour,
            high_contrast,
            system_light,
        );
        self.theme = Theme::resolve_with_options(
            ThemeMode::from_settings(&key.0),
            &key.1,
            key.2,
            key.3,
            key.4,
        );
        self.theme_cache_key = Some(key);
    }
    /// Баннер с повтором виден (ошибка скана / нет сети /
    /// частичный скан): управляется с геймпада, зона Banner.
    pub(super) fn banner_retry_visible(&self) -> bool {
        !self.scan.is_pending() && (self.scan_failed || self.offline || self.partial_scan)
    }

    /// Повтор по баннеру: перескан + проверка обновлений.
    pub(super) fn retry_from_banner(&mut self) {
        self.offline = false;
        self.scan_failed = false;
        self.partial_scan = false;
        self.focus_zone = FocusZone::Library;
        self.queue_scan(true);
        self.queue_update_check(true);
        self.feedback(UiSound::Confirm);
    }

    /// Какая-нибудь игра сейчас запущена/отслеживается.
    pub(super) fn any_game_running(&self) -> bool {
        !self.child_watcher.is_empty() || !self.detached_watcher.is_empty()
    }

    /// Визуальный упор в край навигации + вибрация: фокус слегка
    /// сдвигается в сторону упора и кольцо пульсирует (draw).
    pub(super) fn bump_edge(&mut self, dx: f32, dy: f32) {
        self.edge_bump = Some((dx, dy, Instant::now()));
        self.vibrate_pattern(VibratePattern::RowEdge);
    }

    /// Смещение фокуса от упора в край (затухает за ~220 мс).
    pub(super) fn edge_bump_offset(&self) -> Vec2 {
        if self.lib.settings().reduce_motion {
            return Vec2::ZERO;
        }
        match self.edge_bump {
            Some((dx, dy, at)) => {
                let t = at.elapsed().as_secs_f32() / 0.22;
                if t >= 1.0 {
                    Vec2::ZERO
                } else {
                    // Всплеск туда-обратно: sin даёт сдвиг и возврат.
                    let amount = (t * std::f32::consts::PI).sin() * 7.0;
                    Vec2::new(dx * amount, dy * amount)
                }
            }
            None => Vec2::ZERO,
        }
    }

    /// Сила пульса кольца фокуса при упоре (0..=1).
    pub(super) fn edge_bump_pulse(&self) -> f32 {
        match self.edge_bump {
            Some((_, _, at)) => {
                let t = at.elapsed().as_secs_f32() / 0.3;
                if t >= 1.0 {
                    0.0
                } else {
                    (t * std::f32::consts::PI).sin()
                }
            }
            None => 0.0,
        }
    }

    /// Результаты поиска с кэшем по запросу и ревизии библиотеки:
    /// транслит-варианты не считаются каждый кадр.
    pub(super) fn search_results(&mut self, query: &str) -> Vec<usize> {
        if let Some((cached_query, revision, results)) = &self.search_cache {
            if cached_query == query && *revision == self.library_revision {
                return results.clone();
            }
        }
        let results = search_indices(&self.lib.library().games, query);
        self.search_cache = Some((query.to_string(), self.library_revision, results.clone()));
        results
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
                // Windows: PlaySound — один канал, UI-звук прерывает
                // амбиент (настоящий микс без другого аудиодвижка
                // невозможен). Перезапуск — сразу после конца
                // UI-звука по его длительности, а не через 900 мс:
                // амбиент не пропадает надолго и не рывком поверх.
                if self.ambient_volume_applied.is_some() {
                    let delay_ms = match sound {
                        UiSound::Move => 700,
                        UiSound::Confirm | UiSound::Back => 320,
                        UiSound::Enter | UiSound::Exit => 380,
                        UiSound::Error => 450,
                        UiSound::Launch => 650,
                    };
                    self.ambient_restart_at =
                        Some(Instant::now() + Duration::from_millis(delay_ms));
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
        // 90 мс: создание gilrs-эффекта — COM/HID-вызов на
        // UI-потоке; на каждое перемещение (повтор 120 мс) это
        // спайк в кадре нажатия. Такт листания сохраняется.
        if pattern == VibratePattern::Focus
            && self.last_vibrate.elapsed() <= Duration::from_millis(90)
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
            && !self.any_game_running()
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

    /// Пересобрать ряды после изменения библиотеки или конфига
    /// рядов. Фокус остаётся на том же ряду (по id), если ряд
    /// ещё виден; иначе прижимается к последнему.
    pub(super) fn rebuild_rows(&mut self) {
        self.library_revision = self.library_revision.wrapping_add(1);
        // Id удалённых коллекций вычищаем из конфига рядов, чтобы
        // настройки не показывали призраков. Жанры не трогаем:
        // включённый жанр может временно опустеть и вернуться.
        let collection_ids: Vec<String> = self
            .lib
            .library()
            .collections
            .iter()
            .map(|c| c.id.clone())
            .collect();
        let before = self.lib.settings().library_rows.len();
        self.lib
            .settings_mut()
            .library_rows
            .retain(|id| match id.strip_prefix("collection:") {
                Some(collection_id) => collection_ids.iter().any(|c| c == collection_id),
                None => true,
            });
        if self.lib.settings().library_rows.len() != before {
            let cleaned = crate::rows::sanitize_library_rows(std::mem::take(
                &mut self.lib.settings_mut().library_rows,
            ));
            self.lib.settings_mut().library_rows = cleaned;
            self.mark_settings_dirty();
        }
        let focused_id = self.rows.get(self.row_focus).map(|row| row.id.clone());
        self.rows = crate::rows::build_rows_at(
            &self.lib.library().games,
            &self.lib.library().collections,
            now_unix(),
            &self.lib.settings().library_rows,
        );
        if let Some(pos) = focused_id
            .as_ref()
            .and_then(|id| self.rows.iter().position(|row| &row.id == id))
        {
            self.row_focus = pos;
        } else if self.row_focus >= self.rows.len() {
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
                self.row_cols.insert(self.rows[row_idx].id.clone(), col);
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
            // Граница ряда: визуальный упор + вибрация.
            self.bump_edge(delta.signum() as f32, 0.0);
            return;
        }
        let game_idx = row.indices[new_col];
        self.row_cols.insert(row.id.as_str().to_string(), new_col);
        self.set_selected(game_idx);
    }

    /// Переход между рядами: колонка запоминается для каждого ряда.
    pub(super) fn move_row(&mut self, delta: isize) {
        if self.rows.is_empty() {
            return;
        }
        let new_row = moved_col(self.row_focus, delta, self.rows.len());
        if new_row == self.row_focus {
            self.bump_edge(0.0, delta.signum() as f32);
            return;
        }
        self.row_focus = new_row;
        let row = &self.rows[new_row];
        let col = remembered_col(
            self.row_cols.get(row.id.as_str()).copied(),
            row.indices.len(),
        );
        if let Some(&game_idx) = row.indices.get(col) {
            self.lib.settings_mut().selected_row = Some(row.id.as_str().to_string());
            self.set_selected(game_idx);
            self.mark_settings_dirty();
        }
    }

    pub(super) fn queue_update_check(&mut self, manual: bool) {
        if self.updates.queue(manual, &self.tasks) && manual {
            self.toast(self.t("toast_checking_updates"));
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
    pub(super) fn ensure_backdrop(
        &mut self,
        game_id: &str,
        appid: u32,
        priority: bool,
        full: bool,
    ) {
        self.art
            .ensure_backdrop(game_id, appid, priority, full, &self.tasks);
    }

    pub(super) fn mark_settings_dirty(&mut self) {
        // Настоящий дебаунс: таймер сбрасывается на каждое
        // перемещение, запись — после паузы, а не каждые 0.8 с
        // посреди листания (клон всего файла профилей + fsync).
        self.settings_dirty_since = Some(Instant::now());
    }

    pub(super) fn save_settings_now(&mut self) {
        if let Err(error) = self.lib.save() {
            // Ошибка сохранения не глотается: лог уже в profiles,
            // пользователю — тихий тост-ошибка.
            let text = localize_error(self.lang(), &error, "toast_generic_error");
            self.toast_error(self.tf("toast_save_failed", &[("error", &text)]));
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
            self.selected_since = Instant::now();
            self.hero_cache = None;
            self.evict_pending = true;
            self.lib.settings_mut().selected_game_id = self.selected_id();
            if let Some(row) = self.rows.get(self.row_focus) {
                self.lib.settings_mut().selected_row = Some(row.id.as_str().to_string());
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
                .unwrap_or_else(|| self.row_cols.get(row.id.as_str()).copied().unwrap_or(0));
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
