use super::*;

impl PlayDeck {
    pub(super) fn open_dialog(&mut self, dialog: Dialog) {
        self.dialog = Some(dialog);
        self.dialog_yes = false; // безопасный выбор по умолчанию — «Нет»
    }

    pub(super) fn power_off(&mut self, ctx: &egui::Context) {
        self.save_settings_now();
        self.library.save();
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    // --- Навигация ------------------------------------------------------

    pub(super) fn settings_rows(&self) -> Vec<SettingsRow> {
        let mut rows = vec![
            SettingsRow::Fullscreen,
            SettingsRow::Monitor,
            SettingsRow::Autostart,
            SettingsRow::Kiosk,
            SettingsRow::BootAnimation,
            SettingsRow::Shortcuts,
            SettingsRow::Unhide,
            SettingsRow::UiScale,
            SettingsRow::ReduceMotion,
            SettingsRow::Language,
            SettingsRow::Sound,
            SettingsRow::Vibration,
        ];
        rows.extend((0..ACTIONS.len()).map(SettingsRow::Remap));
        rows.extend([
            SettingsRow::ResetBindings,
            SettingsRow::Deadzone,
            SettingsRow::Tester,
            SettingsRow::Vibrate,
            SettingsRow::UpdateCheck,
            SettingsRow::Version,
            SettingsRow::Power,
            SettingsRow::Close,
        ]);
        rows
    }

    pub(super) fn open_settings(&mut self) {
        self.monitors = install::list_monitors();
        self.show_settings = true;
        self.settings_mode = SettingsMode::List;
        self.remap_error = None;
        self.pads.last_pressed = None;
    }

    pub(super) fn close_settings(&mut self) {
        if self.show_settings {
            self.feedback(UiSound::Back);
        }
        self.show_settings = false;
        self.settings_mode = SettingsMode::List;
        self.remap_error = None;
        self.save_settings_now();
    }

    pub(super) fn set_autostart_setting(&mut self, enabled: bool) {
        match install::set_autostart(enabled) {
            Ok(()) => {
                self.settings.autostart = enabled;
                self.save_settings_now();
            }
            Err(e) => self.toast(format!("Автозапуск: {e}")),
        }
    }

    pub(super) fn set_kiosk(&mut self, enabled: bool, ctx: &egui::Context) {
        self.settings.kiosk = enabled;
        if enabled {
            // Режим «приставка»: fullscreen + автозапуск + курсор
            // прячется при простое (см. update).
            self.settings.fullscreen = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(false));
            self.set_autostart_setting(true);
            self.toast(match self.lang() {
                Lang::Ru => "Режим «приставка» включён: полный экран и автозапуск",
                Lang::En => "Console mode on: fullscreen and autostart",
            });
        }
        self.save_settings_now();
    }

    /// Переместить окно на выбранный монитор и развернуть там:
    /// egui/winit не выбирает монитор для fullscreen напрямую,
    /// поэтому сначала выходим из fullscreen, двигаем окно и
    /// входим обратно через несколько кадров.
    pub(super) fn apply_monitor(&mut self, ctx: &egui::Context) {
        let index = self.settings.monitor_index;
        if index == 0 {
            return;
        }
        let Some(&(x, y, _w, _h)) = self.monitors.get(index - 1) else {
            self.toast(match self.lang() {
                Lang::Ru => "Выбранный монитор не найден",
                Lang::En => "Selected monitor not found",
            });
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
        if self.settings.fullscreen || self.settings.kiosk {
            self.pending_monitor_frames = Some(8);
        }
    }

    pub(super) fn activate_settings_row(&mut self, row: SettingsRow, ctx: &egui::Context) {
        match row {
            SettingsRow::Fullscreen => self.toggle_fullscreen(ctx),
            SettingsRow::Monitor => {
                let total = self.monitors.len() + 1;
                self.settings.monitor_index = (self.settings.monitor_index + 1) % total;
                self.save_settings_now();
                self.apply_monitor(ctx);
            }
            SettingsRow::Autostart => {
                let enabled = !self.settings.autostart;
                self.set_autostart_setting(enabled);
            }
            SettingsRow::Kiosk => {
                let enabled = !self.settings.kiosk;
                self.set_kiosk(enabled, ctx);
            }
            SettingsRow::BootAnimation => {
                self.settings.boot_animation = !self.settings.boot_animation;
                self.save_settings_now();
            }
            SettingsRow::UiScale => {
                const STEPS: [f32; 6] = [0.85, 0.92, 1.0, 1.08, 1.16, 1.25];
                let next = STEPS
                    .iter()
                    .find(|&&step| step > self.settings.ui_scale + 0.001)
                    .copied()
                    .unwrap_or(STEPS[0]);
                self.settings.ui_scale = next;
                self.save_settings_now();
            }
            SettingsRow::ReduceMotion => {
                self.settings.reduce_motion = !self.settings.reduce_motion;
                self.save_settings_now();
            }
            SettingsRow::Language => {
                let lang = self.lang().toggled();
                self.settings.language = lang.code().to_string();
                self.hero_cache = None;
                self.clock_cache = None;
                self.save_settings_now();
            }
            SettingsRow::Sound => {
                self.settings.sound = !self.settings.sound;
                self.save_settings_now();
                if self.settings.sound {
                    self.feedback(UiSound::Confirm);
                }
            }
            SettingsRow::Vibration => {
                self.settings.vibration = !self.settings.vibration;
                self.save_settings_now();
                if self.settings.vibration {
                    self.pads.vibrate_light();
                }
            }
            SettingsRow::Shortcuts => match install::install_now() {
                Ok(msg) => self.toast(msg),
                Err(e) => self.toast(e),
            },
            SettingsRow::Unhide => {
                let n = self.library.unhide_all();
                if n > 0 {
                    self.library.save();
                    self.queue_scan(true);
                    self.toast(format!("Скрытых игр возвращено: {n}"));
                } else {
                    self.toast("Скрытых игр нет");
                }
            }
            SettingsRow::Remap(i) => {
                self.settings_mode = SettingsMode::Remap(ACTIONS[i].0.to_string());
                self.remap_error = None;
                self.pads.last_pressed = None;
            }
            SettingsRow::ResetBindings => {
                self.settings.bindings.clear();
                self.save_settings_now();
                self.toast("Кнопки сброшены к стандартным");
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
                Ok(msg) => self.toast(msg),
                Err(e) => self.toast(e),
            },
            SettingsRow::UpdateCheck => self.queue_update_check(true),
            SettingsRow::Version => {
                let url = self
                    .update_info
                    .as_ref()
                    .map(|info| info.url.clone())
                    .unwrap_or_else(|| {
                        format!("https://github.com/{}/releases", crate::updates::REPO)
                    });
                let _ = crate::launch::open_url(&url);
            }
            SettingsRow::Power => {
                self.close_settings();
                self.open_dialog(Dialog::Power);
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

    pub(super) fn adjust_settings_row(&mut self, row: SettingsRow, dir: Nav, ctx: &egui::Context) {
        let on = dir == Nav::Right;
        match row {
            SettingsRow::Fullscreen if self.settings.fullscreen != on => {
                self.toggle_fullscreen(ctx)
            }
            SettingsRow::BootAnimation if self.settings.boot_animation != on => {
                self.settings.boot_animation = on;
                self.save_settings_now();
            }
            SettingsRow::Autostart if self.settings.autostart != on => {
                self.set_autostart_setting(on)
            }
            SettingsRow::Kiosk if self.settings.kiosk != on => self.set_kiosk(on, ctx),
            SettingsRow::ReduceMotion if self.settings.reduce_motion != on => {
                self.settings.reduce_motion = on;
                self.save_settings_now();
            }
            SettingsRow::Sound if self.settings.sound != on => {
                self.settings.sound = on;
                self.save_settings_now();
            }
            SettingsRow::Vibration if self.settings.vibration != on => {
                self.settings.vibration = on;
                self.save_settings_now();
            }
            SettingsRow::UiScale => {
                let delta = if on { 0.04 } else { -0.04 };
                self.settings.ui_scale = (self.settings.ui_scale + delta).clamp(0.8, 1.3);
                self.save_settings_now();
            }
            SettingsRow::Monitor => {
                let total = self.monitors.len() + 1;
                self.settings.monitor_index = if on {
                    (self.settings.monitor_index + 1) % total
                } else {
                    (self.settings.monitor_index + total - 1) % total
                };
                self.save_settings_now();
                self.apply_monitor(ctx);
            }
            SettingsRow::Language => {
                self.activate_settings_row(row, ctx);
            }
            _ => {}
        }
    }
}

impl PlayDeck {
    pub(super) fn adjust_deadzone(&mut self, dir: Nav) {
        let delta = if dir == Nav::Right { 0.01 } else { -0.01 };
        self.settings.deadzone = (self.settings.deadzone + delta).clamp(0.02, 0.60);
        self.mark_settings_dirty();
        self.last_input = Instant::now();
    }
}
