//! Подписи пунктов настроек (разрезано из settings_ui.rs).

use super::*;

impl PlayDeck {
    pub(super) fn settings_row_label(&self, row: SettingsRow) -> (String, String) {
        // (подпись, значение справа)
        let on_off = |value: bool| {
            if value {
                self.t("on").to_string()
            } else {
                self.t("off").to_string()
            }
        };
        match row {
            SettingsRow::Profile => {
                let profile = self.lib.profile();
                let stats = crate::profiles::profile_stats(&profile.library, |_| Vec::new());
                (
                    self.t("profile_label").to_string(),
                    self.tf(
                        "profile_value",
                        &[
                            ("name", &profile.name),
                            ("games", &stats.games.to_string()),
                            ("hours", &format_hours_value(self.lang(), stats.hours())),
                        ],
                    ),
                )
            }
            SettingsRow::Diagnostics => (self.t("mode_diagnostics").to_string(), "›".into()),
            SettingsRow::Fullscreen => (
                self.t("set_fullscreen").into(),
                on_off(self.lib.settings().fullscreen),
            ),
            SettingsRow::Monitor => {
                let value = if self.lib.settings().monitor_index == 0 {
                    self.t("monitor_auto").to_string()
                } else if let Some(&(x, y, w, h)) =
                    self.monitors.get(self.lib.settings().monitor_index - 1)
                {
                    let _ = (x, y);
                    format!("{} · {w}×{h}", self.lib.settings().monitor_index)
                } else {
                    format!("{}", self.lib.settings().monitor_index)
                };
                (self.t("set_monitor").into(), format!("{value}  ›"))
            }
            SettingsRow::Autostart => (
                self.t("set_autostart").into(),
                on_off(self.lib.settings().autostart),
            ),
            SettingsRow::Kiosk => (
                self.t("set_kiosk").into(),
                on_off(self.lib.settings().kiosk),
            ),
            SettingsRow::BootAnimation => (
                self.t("set_boot").into(),
                on_off(self.lib.settings().boot_animation),
            ),
            SettingsRow::Shortcuts => (self.t("set_shortcuts").into(), "›".into()),
            SettingsRow::Unhide => (
                self.t("set_unhide").into(),
                format!(
                    "{}: {}",
                    self.t("hidden_count"),
                    self.lib.library().hidden_ids.len()
                ),
            ),
            SettingsRow::UiScale => (
                self.t("set_ui_scale").into(),
                format!(
                    "{}%  ›",
                    (self.lib.settings().ui_scale * 100.0).round() as i32
                ),
            ),
            SettingsRow::ReduceMotion => (
                self.t("set_reduce_motion").into(),
                on_off(self.lib.settings().reduce_motion),
            ),
            SettingsRow::HighContrast => (
                self.t("set_high_contrast").into(),
                on_off(self.lib.settings().high_contrast),
            ),
            SettingsRow::HoldMode => (
                self.t("set_hold_mode").into(),
                format!(
                    "{}  ›",
                    self.t(match self.lib.settings().hold_mode.as_str() {
                        "double" => "hold_double",
                        "confirm" => "hold_confirm",
                        _ => "hold_hold",
                    })
                ),
            ),
            SettingsRow::Language => (
                self.t("set_language").into(),
                match self.lang() {
                    Lang::Ru => "Русский  ›".into(),
                    Lang::En => "English  ›".into(),
                },
            ),
            SettingsRow::Sound => (
                self.t("set_sound").into(),
                on_off(self.lib.settings().sound),
            ),
            SettingsRow::Vibration => (
                self.t("set_vibration").into(),
                on_off(self.lib.settings().vibration),
            ),
            SettingsRow::Remap(i) => (
                tr(self.lang(), action_label_key(ACTIONS[i].0)).into(),
                "›".into(),
            ),
            SettingsRow::ResetBindings => (self.t("set_reset_bindings").into(), "›".into()),
            SettingsRow::Deadzone => (
                self.t("set_deadzone").into(),
                format!("{}  ›", format_percent(self.lib.settings().deadzone)),
            ),
            SettingsRow::Tester => (self.t("set_tester").into(), "›".into()),
            SettingsRow::Vibrate => (self.t("set_vibrate").into(), "›".into()),
            SettingsRow::RepeatSpeed => {
                let presets = Self::repeat_presets();
                let (_, _, key) = presets[self.repeat_preset_index()];
                (
                    self.t("set_repeat_speed").into(),
                    format!("{}  ›", self.t(key)),
                )
            }
            SettingsRow::InvertStickX => (
                self.t("set_invert_x").into(),
                on_off(self.lib.settings().invert_stick_x),
            ),
            SettingsRow::InvertStickY => (
                self.t("set_invert_y").into(),
                on_off(self.lib.settings().invert_stick_y),
            ),
            SettingsRow::SwapPadAxes => (
                self.t("set_swap_axes").into(),
                on_off(self.lib.settings().swap_pad_axes),
            ),
            SettingsRow::HomeButton => (
                self.t("set_home_button").into(),
                on_off(self.lib.settings().home_button),
            ),
            SettingsRow::HomeCombo => (
                self.t("set_home_combo").into(),
                format!(
                    "{}  ›",
                    self.t(match self.lib.settings().home_combo.as_str() {
                        "guide" => "home_combo_guide",
                        "select_start" => "home_combo_select_start",
                        _ => "home_combo_both",
                    })
                ),
            ),
            SettingsRow::HomeAction => (
                self.t("set_home_action").into(),
                format!(
                    "{}  ›",
                    self.t(match self.lib.settings().home_action.as_str() {
                        "confirm" => "home_action_confirm",
                        _ => "home_action_close",
                    })
                ),
            ),
            SettingsRow::HideCursorPad => (
                self.t("set_hide_cursor_pad").into(),
                on_off(self.lib.settings().hide_cursor_with_pad),
            ),
            SettingsRow::CacheLimit => {
                let limit = self.lib.settings().art_cache_limit_mb;
                (
                    self.t("set_cache_limit").into(),
                    if limit == 0 {
                        format!("{}  ›", self.t("cache_unlimited"))
                    } else {
                        format!("{}  ›", format_size_mb(self.lang(), limit))
                    },
                )
            }
            SettingsRow::ClearCache => (
                self.t("set_clear_cache").into(),
                format!(
                    "{}  ›",
                    format_size_or_empty(self.lang(), self.cache_size_bytes)
                ),
            ),
            SettingsRow::SelfUpdate => {
                let value = match self.updates.self_update_state() {
                    SelfUpdateState::Downloading { done, total } => match total {
                        Some(total) if total > 0 => {
                            format!("{}%  ›", done.saturating_mul(100) / total)
                        }
                        _ => format!("{}  ›", format_size(self.lang(), done)),
                    },
                    SelfUpdateState::Installed { version, .. } => {
                        self.tf("update_installed_restart", &[("v", &version)])
                    }
                    SelfUpdateState::Failed(_) => self.t("update_failed_retry").to_string(),
                    SelfUpdateState::Idle => match self.updates.info() {
                        Some(info) if info.is_newer => {
                            format!("{}  ›", info.latest)
                        }
                        _ => "›".into(),
                    },
                };
                (self.t("set_self_update").into(), value)
            }
            SettingsRow::UpdateCheck => {
                let value = if self.updates.is_checking() {
                    "…".to_string()
                } else if let Some(info) = self.updates.info().filter(|info| info.is_newer) {
                    self.tf("update_available_value", &[("v", &info.latest)])
                } else if self.updates.last_error().is_some() {
                    // Последняя проверка не удалась: причина была в
                    // тосте и логе, здесь — честный след, а не «›»,
                    // как будто обновлений просто нет.
                    format!("{}  ›", self.t("update_check_failed_value"))
                } else {
                    "›".into()
                };
                (self.t("set_update").into(), value)
            }
            SettingsRow::Version => (
                self.t("set_version").into(),
                format!(
                    "{}  ›",
                    crate::updates::current_build().display(self.lang() == Lang::Ru)
                ),
            ),
            SettingsRow::Theme => (
                self.t("set_theme").into(),
                format!(
                    "{}  ›",
                    self.t(
                        match ThemeMode::from_settings(&self.lib.settings().theme_mode) {
                            ThemeMode::Dark => "theme_dark",
                            ThemeMode::Light => "theme_light",
                            ThemeMode::Auto => "theme_auto",
                        }
                    )
                ),
            ),
            SettingsRow::Accent => (
                self.t("set_accent").into(),
                format!(
                    "{}  ›",
                    self.t(match self.lib.settings().accent.as_str() {
                        "violet" => "accent_violet",
                        "teal" => "accent_teal",
                        "orange" => "accent_orange",
                        "pink" => "accent_pink",
                        "green" => "accent_green",
                        _ => "accent_blue",
                    })
                ),
            ),
            SettingsRow::BackdropStyle => (
                self.t("set_backdrop_style").into(),
                format!(
                    "{}  ›",
                    self.t(match self.lib.settings().backdrop_style.as_str() {
                        "full" => "backdrop_full",
                        "none" => "backdrop_none",
                        _ => "backdrop_accent",
                    })
                ),
            ),
            SettingsRow::Volume => (
                self.t("set_volume").into(),
                format!(
                    "{}%  ›",
                    (self.lib.settings().sound_volume * 100.0).round() as i32
                ),
            ),
            SettingsRow::Ambient => (
                self.t("set_ambient").into(),
                on_off(self.lib.settings().ambient),
            ),
            SettingsRow::LibraryRows => (
                self.t("set_library_rows").into(),
                format!(
                    "{}  ›",
                    self.tf(
                        "rows_enabled_value",
                        &[("n", &self.lib.settings().library_rows.len().to_string())]
                    )
                ),
            ),
            SettingsRow::Onboarding => (self.t("set_onboarding").into(), "›".into()),
            SettingsRow::Rescan => (self.t("set_rescan").into(), "›".into()),
            SettingsRow::AddGame => (self.t("set_add_game").into(), "›".into()),
            SettingsRow::AddBrowser => (self.t("set_add_browser").into(), "›".into()),
            SettingsRow::OpenData => (self.t("set_open_data").into(), "›".into()),
            SettingsRow::About => (self.t("set_about").into(), "›".into()),
            SettingsRow::Uninstall => (self.t("set_uninstall").into(), "›".into()),
            SettingsRow::Power => (self.t("set_power").into(), "›".into()),
            SettingsRow::Hub => (self.t("set_hub").into(), "›".into()),
            SettingsRow::Screensaver => (
                self.t("set_screensaver").into(),
                if self.lib.settings().screensaver_minutes == 0 {
                    self.t("screensaver_off").into()
                } else {
                    self.tf(
                        "power_timer_min",
                        &[("n", &self.lib.settings().screensaver_minutes.to_string())],
                    )
                },
            ),
            SettingsRow::Close => (self.t("set_close").into(), "›".into()),
        }
    }

    /// Значение булевой настройки, если строка — переключатель.
    pub(super) fn settings_row_bool(&self, row: SettingsRow) -> Option<bool> {
        let settings = self.lib.settings();
        Some(match row {
            SettingsRow::Fullscreen => settings.fullscreen,
            SettingsRow::Autostart => settings.autostart,
            SettingsRow::Kiosk => settings.kiosk,
            SettingsRow::BootAnimation => settings.boot_animation,
            SettingsRow::ReduceMotion => settings.reduce_motion,
            SettingsRow::HighContrast => settings.high_contrast,
            SettingsRow::Sound => settings.sound,
            SettingsRow::Vibration => settings.vibration,
            SettingsRow::Ambient => settings.ambient,
            SettingsRow::InvertStickX => settings.invert_stick_x,
            SettingsRow::InvertStickY => settings.invert_stick_y,
            SettingsRow::SwapPadAxes => settings.swap_pad_axes,
            SettingsRow::HomeButton => settings.home_button,
            SettingsRow::HideCursorPad => settings.hide_cursor_with_pad,
            _ => return None,
        })
    }

    /// Настоящий переключатель: пилюля с knob вместо текста
    /// «Включено/Выключено». Включено — акцентная заливка, knob
    /// справа; выключено — приглушённая, knob слева.
    pub(super) fn draw_toggle(&self, painter: &egui::Painter, right: f32, center_y: f32, on: bool) {
        let pill = Rect::from_center_size(Pos2::new(right - 31.0, center_y), Vec2::new(62.0, 34.0));
        painter.rect_filled(
            pill,
            CornerRadius::same(17),
            if on {
                self.theme.accent
            } else {
                alpha(self.theme.ink, 44)
            },
        );
        let knob_x = if on {
            pill.right() - 18.0
        } else {
            pill.left() + 18.0
        };
        painter.circle_filled(
            Pos2::new(knob_x, center_y + 1.5),
            13.0,
            alpha(Color32::BLACK, 70),
        );
        painter.circle_filled(
            Pos2::new(knob_x, center_y),
            13.0,
            if on {
                self.theme.on_accent
            } else {
                alpha(self.theme.ink, 190)
            },
        );
    }
}
