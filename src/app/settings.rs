use super::*;

impl PlayDeck {
    pub(super) fn open_dialog(&mut self, dialog: Dialog) {
        // Родительский контроль: удаление игры — только после PIN.
        if matches!(dialog, Dialog::Remove) && !self.parental_gate() {
            return;
        }
        self.dialog = Some(dialog);
        self.dialog_yes = false; // безопасный выбор по умолчанию — «Нет»/«Отмена»
        let origin = self.screen_rect.center();
        self.start_transition(ScreenKind::Dialog, origin);
    }

    /// Открыть диалог полного удаления с построенным планом.
    pub(super) fn open_uninstall_dialog(&mut self) {
        match crate::uninstall::build_plan(crate::uninstall::current_paths()) {
            Ok(plan) => {
                self.uninstall_plan = Some(plan);
                self.open_dialog(Dialog::Uninstall);
                self.feedback(UiSound::Enter);
            }
            Err(error) => {
                crate::log::error(format!("план удаления: {error}"));
                let text = localize_error(self.lang(), &error, "toast_generic_error");
                self.toast_error(self.tf("uninstall_plan_error", &[("error", &text)]));
                self.feedback_error();
            }
        }
    }

    /// Исполнить удаление после удержания подтверждения и закрыть
    /// приложение. Ошибки немедленной части показываем и остаёмся.
    pub(super) fn execute_uninstall(&mut self, ctx: &egui::Context) {
        let Some(plan) = self.uninstall_plan.take() else {
            return;
        };
        self.dialog = None;
        // Амбиент и звуки выключить до удаления папок.
        sound::set_ambient(false, 0.0);
        self.ambient_volume_applied = None;
        crate::log::warn("полное удаление PlayDeck по запросу пользователя");
        let errors = crate::uninstall::execute(&plan, true);
        if errors.is_empty() {
            self.uninstalling = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else {
            crate::log::error(format!("удаление: {}", errors.join("; ")));
            let text = localize_error(self.lang(), &errors.join("; "), "toast_generic_error");
            self.toast_error(self.tf("uninstall_failed", &[("errors", &text)]));
            self.feedback_error();
        }
    }

    pub(super) fn power_off(&mut self, ctx: &egui::Context) {
        self.save_settings_now();
        // Выход — save_sync, debounce не должен потерять данные.
        let _ = self.lib.save_sync();
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    // --- Навигация ------------------------------------------------------

    /// Строки раздела настроек.
    pub(super) fn settings_rows_for(&self, section: SettingsSection) -> Vec<SettingsRow> {
        match section {
            SettingsSection::General => vec![
                SettingsRow::Hub,
                SettingsRow::Profile,
                SettingsRow::Fullscreen,
                SettingsRow::Monitor,
                SettingsRow::Autostart,
                SettingsRow::Kiosk,
                SettingsRow::BootAnimation,
                SettingsRow::Shortcuts,
                SettingsRow::Onboarding,
                SettingsRow::Power,
                SettingsRow::Close,
            ],
            SettingsSection::Gamepad => {
                let mut rows: Vec<SettingsRow> =
                    (0..ACTIONS.len()).map(SettingsRow::Remap).collect();
                rows.extend([
                    SettingsRow::ResetBindings,
                    SettingsRow::Deadzone,
                    SettingsRow::Tester,
                    SettingsRow::Vibrate,
                    SettingsRow::Vibration,
                    SettingsRow::RepeatSpeed,
                    SettingsRow::InvertStickX,
                    SettingsRow::InvertStickY,
                    SettingsRow::SwapPadAxes,
                    SettingsRow::HomeButton,
                    SettingsRow::HomeCombo,
                    SettingsRow::HomeAction,
                    SettingsRow::HideCursorPad,
                ]);
                rows
            }
            SettingsSection::Appearance => vec![
                SettingsRow::Theme,
                SettingsRow::Accent,
                SettingsRow::BackdropStyle,
                SettingsRow::UiScale,
                SettingsRow::ReduceMotion,
                SettingsRow::Screensaver,
                SettingsRow::HighContrast,
                SettingsRow::HoldMode,
                SettingsRow::Language,
                SettingsRow::Sound,
                SettingsRow::Volume,
                SettingsRow::Ambient,
            ],
            SettingsSection::Libraries => vec![
                SettingsRow::LibraryRows,
                SettingsRow::Rescan,
                SettingsRow::Unhide,
                SettingsRow::AddGame,
                SettingsRow::AddBrowser,
                SettingsRow::CacheLimit,
                SettingsRow::ClearCache,
            ],
            SettingsSection::Diagnostics => vec![
                SettingsRow::Diagnostics,
                SettingsRow::OpenData,
                SettingsRow::UpdateCheck,
                SettingsRow::SelfUpdate,
            ],
            SettingsSection::About => vec![
                SettingsRow::About,
                SettingsRow::Version,
                SettingsRow::Uninstall,
                SettingsRow::Close,
            ],
        }
    }

    /// Видимые строки: раздел или результат поиска по всем разделам
    /// (по подписи и описанию на текущем языке).
    pub(super) fn settings_rows(&self) -> Vec<SettingsRow> {
        if self.settings_query.trim().is_empty() {
            return self.settings_rows_for(self.settings_section);
        }
        let query = self.settings_query.trim().to_lowercase();
        let mut rows = Vec::new();
        for section in SettingsSection::ALL {
            for row in self.settings_rows_for(section) {
                if rows.contains(&row) {
                    continue;
                }
                let (label, _) = self.settings_row_label(row);
                let desc = self.t(Self::settings_row_description(row));
                if label.to_lowercase().contains(&query) || desc.to_lowercase().contains(&query) {
                    rows.push(row);
                }
            }
        }
        rows
    }

    /// Ключ описания пункта (под фокусным пунктом в списке).
    pub(super) fn settings_row_description(row: SettingsRow) -> &'static str {
        match row {
            SettingsRow::Profile => "desc_profile",
            SettingsRow::Fullscreen => "desc_fullscreen",
            SettingsRow::Monitor => "desc_monitor",
            SettingsRow::Autostart => "desc_autostart",
            SettingsRow::Kiosk => "desc_kiosk",
            SettingsRow::BootAnimation => "desc_boot",
            SettingsRow::Shortcuts => "desc_shortcuts",
            SettingsRow::Onboarding => "desc_onboarding",
            SettingsRow::Hub => "desc_hub",
            SettingsRow::Screensaver => "desc_screensaver",
            SettingsRow::Theme => "desc_theme",
            SettingsRow::Accent => "desc_accent",
            SettingsRow::BackdropStyle => "desc_backdrop_style",
            SettingsRow::UiScale => "desc_ui_scale",
            SettingsRow::ReduceMotion => "desc_reduce_motion",
            SettingsRow::HighContrast => "desc_high_contrast",
            SettingsRow::HoldMode => "desc_hold_mode",
            SettingsRow::Language => "desc_language",
            SettingsRow::Sound => "desc_sound",
            SettingsRow::Volume => "desc_volume",
            SettingsRow::Ambient => "desc_ambient",
            SettingsRow::Vibration => "desc_vibration",
            SettingsRow::Remap(_) => "desc_remap",
            SettingsRow::ResetBindings => "desc_reset_bindings",
            SettingsRow::Deadzone => "desc_deadzone",
            SettingsRow::Tester => "desc_tester",
            SettingsRow::Vibrate => "desc_vibrate",
            SettingsRow::RepeatSpeed => "desc_repeat_speed",
            SettingsRow::InvertStickX | SettingsRow::InvertStickY => "desc_invert",
            SettingsRow::SwapPadAxes => "desc_swap_axes",
            SettingsRow::HomeButton => "desc_home_button",
            SettingsRow::HomeCombo => "desc_home_combo",
            SettingsRow::HomeAction => "desc_home_action",
            SettingsRow::HideCursorPad => "desc_hide_cursor_pad",
            SettingsRow::LibraryRows => "desc_library_rows",
            SettingsRow::Unhide => "desc_unhide",
            SettingsRow::Rescan => "desc_rescan",
            SettingsRow::AddGame => "desc_add_game",
            SettingsRow::AddBrowser => "desc_add_browser",
            SettingsRow::CacheLimit => "desc_cache_limit",
            SettingsRow::ClearCache => "desc_clear_cache",
            SettingsRow::Diagnostics => "desc_diagnostics",
            SettingsRow::OpenData => "desc_open_data",
            SettingsRow::UpdateCheck => "desc_update",
            SettingsRow::SelfUpdate => "desc_self_update",
            SettingsRow::About => "desc_about",
            SettingsRow::Version => "desc_version",
            SettingsRow::Power => "desc_power",
            SettingsRow::Close => "desc_close",
            SettingsRow::Uninstall => "desc_uninstall",
        }
    }

    /// Пункт регулируется влево/вправо (иначе влево — к разделам).
    pub(super) fn settings_row_adjustable(row: SettingsRow) -> bool {
        matches!(
            row,
            SettingsRow::Fullscreen
                | SettingsRow::Monitor
                | SettingsRow::Autostart
                | SettingsRow::Kiosk
                | SettingsRow::BootAnimation
                | SettingsRow::Theme
                | SettingsRow::Accent
                | SettingsRow::BackdropStyle
                | SettingsRow::UiScale
                | SettingsRow::ReduceMotion
                | SettingsRow::HighContrast
                | SettingsRow::HoldMode
                | SettingsRow::Language
                | SettingsRow::Sound
                | SettingsRow::Volume
                | SettingsRow::Ambient
                | SettingsRow::Vibration
                | SettingsRow::RepeatSpeed
                | SettingsRow::InvertStickX
                | SettingsRow::InvertStickY
                | SettingsRow::SwapPadAxes
                | SettingsRow::HomeButton
                | SettingsRow::HomeCombo
                | SettingsRow::HomeAction
                | SettingsRow::HideCursorPad
                | SettingsRow::CacheLimit
                | SettingsRow::Screensaver
        )
    }

    /// Значение пункта уже на левом крае: ← отсюда ведёт в
    /// разделы, а не меняет значение впустую. Циклические
    /// пункты (тема/акцент/язык/монитор) левого края не имеют —
    /// ← всегда меняет значение, в разделы — по B.
    pub(super) fn settings_row_at_left_edge(&self, row: SettingsRow) -> bool {
        let settings = self.lib.settings();
        match row {
            SettingsRow::Fullscreen => !settings.fullscreen,
            SettingsRow::Autostart => !settings.autostart,
            SettingsRow::Kiosk => !settings.kiosk,
            SettingsRow::BootAnimation => !settings.boot_animation,
            SettingsRow::ReduceMotion => !settings.reduce_motion,
            SettingsRow::HighContrast => !settings.high_contrast,
            SettingsRow::Sound => !settings.sound,
            SettingsRow::Vibration => !settings.vibration,
            SettingsRow::Ambient => !settings.ambient,
            SettingsRow::InvertStickX => !settings.invert_stick_x,
            SettingsRow::InvertStickY => !settings.invert_stick_y,
            SettingsRow::SwapPadAxes => !settings.swap_pad_axes,
            SettingsRow::HomeButton => !settings.home_button,
            SettingsRow::HomeCombo => settings.home_combo == "guide_or_select_start",
            SettingsRow::HomeAction => settings.home_action == "close",
            SettingsRow::HideCursorPad => !settings.hide_cursor_with_pad,
            SettingsRow::UiScale => settings.ui_scale <= 0.801,
            SettingsRow::Volume => settings.sound_volume <= 0.001,
            SettingsRow::HoldMode => settings.hold_mode == "hold",
            SettingsRow::RepeatSpeed => self.repeat_preset_index() == 0,
            SettingsRow::CacheLimit => settings.art_cache_limit_mb == 256,
            SettingsRow::Screensaver => settings.screensaver_minutes == 0,
            _ => false,
        }
    }

    fn cycle_hold_mode(&mut self, delta: isize) {
        const MODES: [&str; 3] = ["hold", "double", "confirm"];
        let current = MODES
            .iter()
            .position(|mode| *mode == self.lib.settings().hold_mode)
            .unwrap_or(0);
        let next = (current as isize + delta).clamp(0, MODES.len() as isize - 1) as usize;
        self.lib.settings_mut().hold_mode = MODES[next].to_string();
        self.save_settings_now();
    }

    fn cycle_home_combo(&mut self, delta: isize) {
        let all = HomeCombo::ALL;
        let current = all
            .iter()
            .position(|c| c.code() == self.lib.settings().home_combo)
            .unwrap_or(0);
        let next = (current as isize + delta).clamp(0, all.len() as isize - 1) as usize;
        self.lib.settings_mut().home_combo = all[next].code().to_string();
        self.save_settings_now();
    }

    fn cycle_home_action(&mut self, delta: isize) {
        const ACTIONS: [&str; 2] = ["close", "confirm"];
        let current = ACTIONS
            .iter()
            .position(|a| *a == self.lib.settings().home_action)
            .unwrap_or(0);
        let next = (current as isize + delta).clamp(0, ACTIONS.len() as isize - 1) as usize;
        self.lib.settings_mut().home_action = ACTIONS[next].to_string();
        self.save_settings_now();
    }

    pub(super) fn switch_settings_section(&mut self, delta: isize) {
        self.settings_section = self.settings_section.shifted(delta);
        self.settings_focus = 0;
        self.settings_scroll_pending = true;
        self.feedback(UiSound::Move);
    }

    pub(super) fn open_settings_search(&mut self) {
        self.keyboard = Some(KeyboardState {
            mode: KbMode::SettingsSearch,
            buffer: self.settings_query.clone(),
            layout_ru: self.lang() == Lang::Ru,
            // Стартовый фокус — первая буква, цифры рядом выше.
            focus_row: 1,
            focus_col: 0,
            in_results: false,
            result_focus: 0,
            result_cols: 7,
        });
        let origin = Pos2::new(self.screen_rect.right() - 256.0, 46.0);
        self.start_transition(ScreenKind::Search, origin);
        self.feedback(UiSound::Enter);
    }

    pub(super) fn open_settings(&mut self) {
        // Родительский контроль: настройки — только после PIN.
        if !self.parental_gate() {
            return;
        }
        self.monitors = install::list_monitors();
        self.cache_size_bytes = crate::cache::art_cache_size();
        self.show_settings = true;
        self.settings_mode = SettingsMode::List;
        self.remap_error = None;
        self.pads.last_pressed = None;
        // Точка вызова — кнопка настроек в верхней панели.
        let origin = Pos2::new(self.screen_rect.right() - 128.0, 46.0);
        self.start_transition(ScreenKind::Settings, origin);
        self.feedback(UiSound::Enter);
    }

    pub(super) fn close_settings(&mut self) {
        if self.show_settings {
            self.feedback(UiSound::Exit);
            self.start_close_veil();
        }
        self.show_settings = false;
        self.settings_mode = SettingsMode::List;
        self.remap_error = None;
        self.save_settings_now();
    }

    pub(super) fn set_autostart_setting(&mut self, enabled: bool) {
        match install::set_autostart(enabled) {
            Ok(()) => {
                self.lib.settings_mut().autostart = enabled;
                self.save_settings_now();
            }
            Err(e) => {
                crate::log::error(format!("автозапуск: {e}"));
                let text = localize_error(self.lang(), &e, "toast_generic_error");
                self.toast_error(self.tf("autostart_error", &[("error", &text)]));
            }
        }
    }

    pub(super) fn set_kiosk(&mut self, enabled: bool, ctx: &egui::Context) {
        self.lib.settings_mut().kiosk = enabled;
        if enabled {
            // Режим «приставка»: fullscreen + автозапуск + курсор
            // прячется при простое (см. update).
            self.lib.settings_mut().fullscreen = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(false));
            self.set_autostart_setting(true);
            self.toast(self.t("toast_kiosk_on"));
        }
        self.save_settings_now();
    }

    /// Переместить окно на выбранный монитор и развернуть там:
    /// egui/winit не выбирает монитор для fullscreen напрямую,
    /// поэтому сначала выходим из fullscreen, двигаем окно и
    /// входим обратно через несколько кадров.
    pub(super) fn apply_monitor(&mut self, ctx: &egui::Context) {
        let index = self.lib.settings().monitor_index;
        if index == 0 {
            return;
        }
        let Some(&(x, y, _w, _h)) = self.monitors.get(index - 1) else {
            self.toast_error(self.t("toast_monitor_missing"));
            return;
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        // EnumDisplayMonitors даёт физические пиксели, egui/winit
        // ждёт логические точки: делим на native DPI-масштаб.
        let dpi = ctx.native_pixels_per_point().unwrap_or(1.0).max(0.5);
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(Pos2::new(
            x as f32 / dpi + 20.0,
            y as f32 / dpi + 20.0,
        )));
        if self.lib.settings().fullscreen || self.lib.settings().kiosk {
            self.pending_monitor_frames = Some(8);
        }
    }

    pub(super) fn activate_settings_row(&mut self, row: SettingsRow, ctx: &egui::Context) {
        match row {
            SettingsRow::Profile => {
                self.close_settings();
                self.open_profile_picker();
            }
            SettingsRow::Diagnostics => {
                self.settings_mode = SettingsMode::Diagnostics;
                self.pads.last_pressed = None;
            }
            SettingsRow::LibraryRows => {
                self.settings_mode = SettingsMode::Rows;
                self.rows_focus = 0;
                self.rows_scroll_pending = true;
                self.pads.last_pressed = None;
            }
            SettingsRow::Fullscreen => self.toggle_fullscreen(ctx),
            SettingsRow::Monitor => {
                let total = self.monitors.len() + 1;
                self.lib.settings_mut().monitor_index =
                    (self.lib.settings().monitor_index + 1) % total;
                self.save_settings_now();
                self.apply_monitor(ctx);
            }
            SettingsRow::Autostart => {
                let enabled = !self.lib.settings().autostart;
                self.set_autostart_setting(enabled);
            }
            SettingsRow::Kiosk => {
                let enabled = !self.lib.settings().kiosk;
                self.set_kiosk(enabled, ctx);
            }
            SettingsRow::BootAnimation => {
                self.lib.settings_mut().boot_animation = !self.lib.settings().boot_animation;
                self.save_settings_now();
            }
            SettingsRow::UiScale => {
                const STEPS: [f32; 8] = [0.85, 0.92, 1.0, 1.08, 1.16, 1.25, 1.35, 1.5];
                let next = STEPS
                    .iter()
                    .find(|&&step| step > self.lib.settings().ui_scale + 0.001)
                    .copied()
                    .unwrap_or(STEPS[0]);
                self.lib.settings_mut().ui_scale = next;
                self.save_settings_now();
            }
            SettingsRow::ReduceMotion => {
                self.lib.settings_mut().reduce_motion = !self.lib.settings().reduce_motion;
                self.save_settings_now();
            }
            SettingsRow::HighContrast => {
                self.lib.settings_mut().high_contrast = !self.lib.settings().high_contrast;
                self.save_settings_now();
                self.refresh_theme();
            }
            SettingsRow::HoldMode => self.cycle_hold_mode(1),
            SettingsRow::Language => {
                let lang = self.lang().toggled();
                self.lib.settings_mut().language = lang.code().to_string();
                self.hero_cache = None;
                self.clock_cache = None;
                self.save_settings_now();
            }
            SettingsRow::Sound => {
                self.lib.settings_mut().sound = !self.lib.settings().sound;
                self.save_settings_now();
                if self.lib.settings().sound {
                    self.feedback(UiSound::Confirm);
                }
            }
            SettingsRow::Vibration => {
                self.lib.settings_mut().vibration = !self.lib.settings().vibration;
                self.save_settings_now();
                if self.lib.settings().vibration {
                    self.pads.vibrate_light();
                }
            }
            SettingsRow::Shortcuts => match install::install_now() {
                Ok(msg) => {
                    let text = localize_error(self.lang(), &msg, "toast_self_install_done");
                    self.toast(text);
                }
                Err(e) => {
                    crate::log::error(format!("ярлыки: {e}"));
                    self.toast_backend_error(&e);
                }
            },
            SettingsRow::Unhide => {
                let n = self.lib.unhide_all();
                if n > 0 {
                    self.queue_scan(true);
                    self.toast(self.tf("toast_unhidden", &[("n", &n.to_string())]));
                } else {
                    self.toast(self.t("toast_no_hidden"));
                }
            }
            SettingsRow::Remap(i) => {
                self.settings_mode = SettingsMode::Remap(ACTIONS[i].0.to_string());
                self.remap_error = None;
                self.pads.last_pressed = None;
            }
            SettingsRow::ResetBindings => {
                self.lib.settings_mut().bindings.clear();
                self.save_settings_now();
                self.toast(self.t("toast_bindings_reset"));
            }
            SettingsRow::Deadzone => {
                self.settings_mode = SettingsMode::Deadzone;
                self.pads.last_pressed = None;
                self.deadzone_repeater.reset();
            }
            SettingsRow::Tester => {
                self.settings_mode = SettingsMode::Tester;
                self.pads.last_pressed = None;
            }
            SettingsRow::Vibrate => match self.pads.vibrate() {
                Ok(msg) => {
                    let text = localize_error(self.lang(), &msg, "toast_generic_error");
                    self.toast(text);
                }
                Err(e) => self.toast_backend_error(&e),
            },
            SettingsRow::RepeatSpeed => self.cycle_repeat_speed(1),
            SettingsRow::InvertStickX => {
                self.lib.settings_mut().invert_stick_x = !self.lib.settings().invert_stick_x;
                self.save_settings_now();
            }
            SettingsRow::InvertStickY => {
                self.lib.settings_mut().invert_stick_y = !self.lib.settings().invert_stick_y;
                self.save_settings_now();
            }
            SettingsRow::SwapPadAxes => {
                self.lib.settings_mut().swap_pad_axes = !self.lib.settings().swap_pad_axes;
                self.save_settings_now();
            }
            SettingsRow::HomeButton => {
                self.lib.settings_mut().home_button = !self.lib.settings().home_button;
                self.save_settings_now();
            }
            SettingsRow::HomeCombo => self.cycle_home_combo(1),
            SettingsRow::HomeAction => self.cycle_home_action(1),
            SettingsRow::HideCursorPad => {
                self.lib.settings_mut().hide_cursor_with_pad =
                    !self.lib.settings().hide_cursor_with_pad;
                self.save_settings_now();
            }
            SettingsRow::CacheLimit => self.cycle_cache_limit(1),
            SettingsRow::ClearCache => {
                if self.cache_clear_rx.is_some() {
                    self.toast(self.t("toast_cache_clearing"));
                } else {
                    // Очистка в фоне: UI не замирает на удалении
                    // тысяч файлов; результат применит update
                    // (apply_cache_clear + сброс текстур/фонов).
                    self.cache_clear_rx = Some(crate::cache::clear_art_cache_async(
                        self.lib.library_clone(),
                        self.selected_id(),
                    ));
                    self.toast(self.t("toast_cache_clearing"));
                }
            }
            SettingsRow::UpdateCheck => self.queue_update_check(true),
            SettingsRow::SelfUpdate => match self.updates.self_update_state() {
                SelfUpdateState::Downloading { .. } => {
                    self.toast(self.t("toast_update_downloading"));
                }
                SelfUpdateState::Installed { .. } => {
                    self.dialog = Some(Dialog::RestartUpdate);
                    self.dialog_yes = false;
                }
                _ => {
                    if self
                        .updates
                        .info()
                        .map(|info| info.is_newer)
                        .unwrap_or(false)
                    {
                        self.dialog = Some(Dialog::SelfUpdate);
                        self.dialog_yes = false;
                    } else {
                        // Сначала узнаём, есть ли вообще новая версия.
                        self.queue_update_check(true);
                    }
                }
            },
            SettingsRow::Theme => self.cycle_theme(1),
            SettingsRow::Accent => self.cycle_accent(1),
            SettingsRow::BackdropStyle => self.cycle_backdrop_style(1),
            SettingsRow::Volume => {
                let next = self.lib.settings().sound_volume + 0.1;
                self.lib.settings_mut().sound_volume = if next > 1.001 { 0.0 } else { next };
                self.save_settings_now();
            }
            SettingsRow::Ambient => {
                self.lib.settings_mut().ambient = !self.lib.settings().ambient;
                self.save_settings_now();
            }
            SettingsRow::Onboarding => {
                self.close_settings();
                self.open_onboarding();
            }
            SettingsRow::Rescan => self.queue_scan(true),
            SettingsRow::AddGame => self.add_game_dialog(),
            SettingsRow::AddBrowser => {
                self.close_settings();
                self.show_browser_form = true;
            }
            SettingsRow::OpenData => {
                let dir = crate::model::Library::config_dir();
                if let Err(e) = std::fs::create_dir_all(&dir) {
                    crate::log::warn(format!("папка данных {}: {e}", dir.display()));
                }
                if let Err(e) = crate::launch::open_path(&dir) {
                    crate::log::warn(format!("папка данных: {e}"));
                    self.toast_backend_error(&e);
                    self.feedback_error();
                }
            }
            SettingsRow::About => {
                self.settings_mode = SettingsMode::About;
                self.pads.last_pressed = None;
            }
            SettingsRow::Uninstall => self.open_uninstall_dialog(),
            SettingsRow::Version => {
                let url = self
                    .updates
                    .info()
                    .map(|info| info.url.clone())
                    .unwrap_or_else(|| {
                        format!("https://github.com/{}/releases", crate::updates::REPO)
                    });
                if let Err(e) = crate::launch::open_url(&url) {
                    crate::log::warn(format!("страница релизов {url}: {e}"));
                    let text = localize_error(self.lang(), &e, "toast_generic_error");
                    self.toast_error(self.tf("toast_open_failed", &[("error", &text)]));
                    self.feedback_error();
                }
            }
            SettingsRow::Power => {
                self.close_settings();
                self.open_power_menu();
            }
            SettingsRow::Hub => {
                self.close_settings();
                self.open_hub(HubSection::Collections);
            }
            SettingsRow::Screensaver => {
                const STEPS: [u32; 8] = [0, 1, 3, 5, 10, 15, 30, 60];
                let current = STEPS
                    .iter()
                    .position(|s| *s == self.lib.settings().screensaver_minutes)
                    .unwrap_or(3);
                self.lib.settings_mut().screensaver_minutes = STEPS[(current + 1) % STEPS.len()];
                self.save_settings_now();
            }
            SettingsRow::Close => self.close_settings(),
        }
        if !matches!(
            row,
            SettingsRow::Sound | SettingsRow::Close | SettingsRow::Power
        ) {
            self.feedback(UiSound::Confirm);
        }
    }

    /// Изменить значение пункта ←/→. `false` — значение уже на
    /// краю в эту сторону (UI покажет упор).
    pub(super) fn adjust_settings_row(
        &mut self,
        row: SettingsRow,
        dir: Nav,
        ctx: &egui::Context,
    ) -> bool {
        let on = dir == Nav::Right;
        let before = format!(
            "{:?}",
            (
                self.lib.settings().ui_scale,
                self.lib.settings().sound_volume,
                self.lib.settings().hold_mode.clone(),
                self.lib.settings().fullscreen,
                self.lib.settings().theme_mode.clone(),
                self.lib.settings().accent.clone(),
                self.lib.settings().language.clone(),
                self.lib.settings().monitor_index,
                self.lib.settings().art_cache_limit_mb,
                self.lib.settings().repeat_delay_ms,
                self.lib.settings().home_combo.clone(),
                self.lib.settings().home_action.clone(),
            )
        );
        let bool_before = [
            self.lib.settings().boot_animation,
            self.lib.settings().autostart,
            self.lib.settings().kiosk,
            self.lib.settings().reduce_motion,
            self.lib.settings().high_contrast,
            self.lib.settings().sound,
            self.lib.settings().vibration,
            self.lib.settings().ambient,
            self.lib.settings().invert_stick_x,
            self.lib.settings().invert_stick_y,
            self.lib.settings().swap_pad_axes,
            self.lib.settings().home_button,
            self.lib.settings().hide_cursor_with_pad,
        ];
        match row {
            SettingsRow::Fullscreen if self.lib.settings().fullscreen != on => {
                self.toggle_fullscreen(ctx)
            }
            SettingsRow::BootAnimation if self.lib.settings().boot_animation != on => {
                self.lib.settings_mut().boot_animation = on;
                self.save_settings_now();
            }
            SettingsRow::Autostart if self.lib.settings().autostart != on => {
                self.set_autostart_setting(on)
            }
            SettingsRow::Kiosk if self.lib.settings().kiosk != on => self.set_kiosk(on, ctx),
            SettingsRow::ReduceMotion if self.lib.settings().reduce_motion != on => {
                self.lib.settings_mut().reduce_motion = on;
                self.save_settings_now();
            }
            SettingsRow::HighContrast if self.lib.settings().high_contrast != on => {
                self.lib.settings_mut().high_contrast = on;
                self.save_settings_now();
                self.refresh_theme();
            }
            SettingsRow::HoldMode => self.cycle_hold_mode(if on { 1 } else { -1 }),
            SettingsRow::Sound if self.lib.settings().sound != on => {
                self.lib.settings_mut().sound = on;
                self.save_settings_now();
            }
            SettingsRow::Vibration if self.lib.settings().vibration != on => {
                self.lib.settings_mut().vibration = on;
                self.save_settings_now();
            }
            SettingsRow::UiScale => {
                let delta = if on { 0.04 } else { -0.04 };
                self.lib.settings_mut().ui_scale =
                    (self.lib.settings().ui_scale + delta).clamp(0.8, 1.5);
                self.save_settings_now();
            }
            SettingsRow::Monitor => {
                let total = self.monitors.len() + 1;
                self.lib.settings_mut().monitor_index = if on {
                    (self.lib.settings().monitor_index + 1) % total
                } else {
                    (self.lib.settings().monitor_index + total - 1) % total
                };
                self.save_settings_now();
                self.apply_monitor(ctx);
            }
            SettingsRow::Language => {
                self.activate_settings_row(row, ctx);
            }
            SettingsRow::Theme => self.cycle_theme(if on { 1 } else { -1 }),
            SettingsRow::Accent => self.cycle_accent(if on { 1 } else { -1 }),
            SettingsRow::BackdropStyle => self.cycle_backdrop_style(if on { 1 } else { -1 }),
            SettingsRow::Volume => {
                let delta = if on { 0.05 } else { -0.05 };
                self.lib.settings_mut().sound_volume =
                    (self.lib.settings().sound_volume + delta).clamp(0.0, 1.0);
                self.save_settings_now();
            }
            SettingsRow::Ambient if self.lib.settings().ambient != on => {
                self.lib.settings_mut().ambient = on;
                self.save_settings_now();
            }
            SettingsRow::RepeatSpeed => self.cycle_repeat_speed(if on { 1 } else { -1 }),
            SettingsRow::CacheLimit => self.cycle_cache_limit(if on { 1 } else { -1 }),
            SettingsRow::InvertStickX if self.lib.settings().invert_stick_x != on => {
                self.lib.settings_mut().invert_stick_x = on;
                self.save_settings_now();
            }
            SettingsRow::InvertStickY if self.lib.settings().invert_stick_y != on => {
                self.lib.settings_mut().invert_stick_y = on;
                self.save_settings_now();
            }
            SettingsRow::SwapPadAxes if self.lib.settings().swap_pad_axes != on => {
                self.lib.settings_mut().swap_pad_axes = on;
                self.save_settings_now();
            }
            SettingsRow::HomeButton if self.lib.settings().home_button != on => {
                self.lib.settings_mut().home_button = on;
                self.save_settings_now();
            }
            SettingsRow::HomeCombo => self.cycle_home_combo(if on { 1 } else { -1 }),
            SettingsRow::HomeAction => self.cycle_home_action(if on { 1 } else { -1 }),
            SettingsRow::HideCursorPad if self.lib.settings().hide_cursor_with_pad != on => {
                self.lib.settings_mut().hide_cursor_with_pad = on;
                self.save_settings_now();
            }
            SettingsRow::Screensaver => {
                const STEPS: [u32; 8] = [0, 1, 3, 5, 10, 15, 30, 60];
                let current = STEPS
                    .iter()
                    .position(|s| *s == self.lib.settings().screensaver_minutes)
                    .unwrap_or(3);
                let next =
                    (current as isize + if on { 1 } else { -1 }).clamp(0, STEPS.len() as isize - 1);
                self.lib.settings_mut().screensaver_minutes = STEPS[next as usize];
                self.save_settings_now();
            }
            _ => {}
        }
        let after = format!(
            "{:?}",
            (
                self.lib.settings().ui_scale,
                self.lib.settings().sound_volume,
                self.lib.settings().hold_mode.clone(),
                self.lib.settings().fullscreen,
                self.lib.settings().theme_mode.clone(),
                self.lib.settings().accent.clone(),
                self.lib.settings().language.clone(),
                self.lib.settings().monitor_index,
                self.lib.settings().art_cache_limit_mb,
                self.lib.settings().repeat_delay_ms,
                self.lib.settings().home_combo.clone(),
                self.lib.settings().home_action.clone(),
            )
        );
        let bool_after = [
            self.lib.settings().boot_animation,
            self.lib.settings().autostart,
            self.lib.settings().kiosk,
            self.lib.settings().reduce_motion,
            self.lib.settings().high_contrast,
            self.lib.settings().sound,
            self.lib.settings().vibration,
            self.lib.settings().ambient,
            self.lib.settings().invert_stick_x,
            self.lib.settings().invert_stick_y,
            self.lib.settings().swap_pad_axes,
            self.lib.settings().home_button,
            self.lib.settings().hide_cursor_with_pad,
        ];
        before != after || bool_before != bool_after
    }

    /// Пресеты скорости повтора: (задержка мс, интервал мс, ключ подписи).
    pub(super) fn repeat_presets() -> [(u32, u32, &'static str); 4] {
        [
            (500, 200, "repeat_slow"),
            (350, 120, "repeat_normal"),
            (250, 90, "repeat_fast"),
            (180, 65, "repeat_very_fast"),
        ]
    }

    pub(super) fn repeat_preset_index(&self) -> usize {
        let delay = self.lib.settings().repeat_delay_ms;
        Self::repeat_presets()
            .iter()
            .enumerate()
            .min_by_key(|(_, (preset_delay, _, _))| preset_delay.abs_diff(delay))
            .map(|(index, _)| index)
            .unwrap_or(1)
    }

    fn cycle_repeat_speed(&mut self, delta: isize) {
        let presets = Self::repeat_presets();
        let index = (self.repeat_preset_index() as isize + delta).rem_euclid(presets.len() as isize)
            as usize;
        let (delay, interval, _) = presets[index];
        self.lib.settings_mut().repeat_delay_ms = delay;
        self.lib.settings_mut().repeat_interval_ms = interval;
        self.save_settings_now();
    }

    fn cycle_cache_limit(&mut self, delta: isize) {
        const STEPS_MB: [u64; 5] = [256, 512, 1024, 2048, 0];
        let current = self.lib.settings().art_cache_limit_mb;
        let index = STEPS_MB
            .iter()
            .position(|&step| step == current)
            .unwrap_or(2);
        let next = (index as isize + delta).rem_euclid(STEPS_MB.len() as isize) as usize;
        self.lib.settings_mut().art_cache_limit_mb = STEPS_MB[next];
        self.save_settings_now();
        // Новый лимит применяем сразу, а не при следующем старте.
        self.queue_cache_prune();
    }
}

impl PlayDeck {
    pub(super) fn adjust_deadzone(&mut self, dir: Nav) {
        let delta = if dir == Nav::Right { 0.01 } else { -0.01 };
        self.lib.settings_mut().deadzone = (self.lib.settings().deadzone + delta).clamp(0.02, 0.60);
        self.mark_settings_dirty();
        self.last_input = Instant::now();
    }
}
