use super::*;

impl PlayDeck {
    // вверх/вниз — фокус, влево/вправо — переключатели, Confirm — действие,
    // Back — закрыть. Проверка мёртвых зон, тестер и переназначение —
    // отдельные режимы с явным входом и выходом кнопкой «назад».

    pub(super) fn draw_settings(&mut self, ctx: &egui::Context) {
        let screen = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Background,
            egui::Id::new("settings_dim"),
        ));
        // Размытый фон игры под настройками + вуаль темы.
        self.draw_overlay_backdrop(&painter, screen, ScreenKind::Settings, 190);

        let window_w = 1240.0_f32.min(screen.width() - 32.0).max(680.0);
        let window_h = if self.settings_mode == SettingsMode::List {
            (screen.height() * 0.92).min(screen.height() - 24.0)
        } else {
            680.0_f32.min(screen.height() - 24.0)
        };
        let progress = self.transition_progress(ScreenKind::Settings);
        let slide = (1.0 - progress) * 36.0;
        egui::Window::new(self.t("settings"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::new(0.0, slide))
            .fixed_size(Vec2::new(window_w, window_h))
            .frame(
                egui::Frame::NONE
                    .fill(self.theme.surface)
                    .corner_radius(CornerRadius::same(26))
                    .inner_margin(egui::Margin::same(30))
                    .stroke(Stroke::new(1.0_f32, alpha(self.theme.ink, 44))),
            )
            .show(ctx, |ui| {
                ui.set_width(window_w - 60.0);
                self.settings_header(ui);
                match self.settings_mode.clone() {
                    SettingsMode::List => {
                        ui.horizontal_top(|ui| {
                            // Разделы слева.
                            ui.vertical(|ui| {
                                ui.set_width(248.0);
                                self.settings_sections(ui);
                            });
                            ui.add_space(18.0);
                            ui.vertical(|ui| {
                                ui.set_width(window_w - 60.0 - 248.0 - 18.0);
                                self.settings_search_bar(ui);
                                egui::ScrollArea::vertical()
                                    .max_height((window_h - 250.0).max(200.0))
                                    .show(ui, |ui| {
                                        ui.set_width(window_w - 60.0 - 248.0 - 46.0);
                                        self.settings_list(ui, ctx);
                                    });
                            });
                        });
                    }
                    SettingsMode::Deadzone => self.settings_deadzone(ui),
                    SettingsMode::Tester => self.settings_tester(ui),
                    SettingsMode::Remap(action) => self.settings_remap(ui, &action),
                    SettingsMode::Diagnostics => self.settings_diagnostics(ui),
                    SettingsMode::About => self.settings_about(ui, ctx),
                }
                self.settings_footer(ui);
            });
    }

    /// Колонка разделов слева: фокус геймпадом (влево из списка /
    /// LT-RT / Tab), мышью — клик.
    fn settings_sections(&mut self, ui: &mut egui::Ui) {
        let mut clicked: Option<SettingsSection> = None;
        for section in SettingsSection::ALL {
            let active = section == self.settings_section && self.settings_query.is_empty();
            let focused = self.settings_focus_sections && section == self.settings_section;
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(248.0, 56.0), Sense::click());
            let painter = ui.painter().clone();
            if active {
                painter.rect_filled(rect, CornerRadius::same(16), alpha(self.theme.accent, 52));
            }
            if focused {
                painter.rect_stroke(
                    rect.expand(2.5),
                    CornerRadius::same(18),
                    Stroke::new(2.5_f32, self.theme.ink),
                    egui::StrokeKind::Outside,
                );
            }
            if active {
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(rect.left(), rect.top() + 12.0),
                        Vec2::new(4.0, rect.height() - 24.0),
                    ),
                    CornerRadius::same(2),
                    self.theme.accent,
                );
            }
            painter.text(
                Pos2::new(rect.left() + 22.0, rect.center().y),
                Align2::LEFT_CENTER,
                self.t(section.title_key()),
                semibold(type_scale::BODY),
                if active {
                    self.theme.ink
                } else {
                    self.theme.muted
                },
            );
            if resp.hovered() && self.mouse_moved {
                // Мышь только подсвечивает при реальном движении.
                if self.last_input_kind == InputKind::Mouse {
                    clicked = Some(section);
                }
            }
            if resp.clicked() {
                clicked = Some(section);
                self.settings_focus_sections = false;
            }
            ui.add_space(6.0);
        }
        if let Some(section) = clicked {
            if section != self.settings_section {
                self.settings_section = section;
                self.settings_focus = 0;
                self.settings_query.clear();
                self.feedback(UiSound::Move);
            }
        }
        ui.add_space(10.0);
        ui.label(
            egui::RichText::new(self.t("settings_sections_hint"))
                .color(self.theme.muted)
                .size(type_scale::MICRO),
        );
    }

    /// Поиск по настройкам: поле-кнопка открывает экранную
    /// клавиатуру, запрос фильтрует все разделы.
    fn settings_search_bar(&mut self, ui: &mut egui::Ui) {
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.0), Sense::click());
        let painter = ui.painter().clone();
        painter.rect_filled(rect, CornerRadius::same(14), alpha(self.theme.ink, 16));
        painter.rect_stroke(
            rect,
            CornerRadius::same(14),
            Stroke::new(
                1.2_f32,
                if self.settings_query.is_empty() {
                    alpha(self.theme.ink, 40)
                } else {
                    self.theme.accent
                },
            ),
            egui::StrokeKind::Inside,
        );
        // Лупа.
        let center = Pos2::new(rect.left() + 28.0, rect.center().y);
        painter.circle_stroke(
            center + Vec2::new(-3.0, -3.0),
            8.0,
            Stroke::new(2.2_f32, self.theme.muted),
        );
        painter.line_segment(
            [center + Vec2::new(3.0, 3.0), center + Vec2::new(10.0, 10.0)],
            Stroke::new(2.6_f32, self.theme.muted),
        );
        let text = if self.settings_query.is_empty() {
            self.t("settings_search").to_string()
        } else {
            self.settings_query.clone()
        };
        painter.text(
            Pos2::new(rect.left() + 52.0, rect.center().y),
            Align2::LEFT_CENTER,
            ellipsize(
                &painter,
                &text,
                font(type_scale::BODY_SMALL),
                self.theme.muted,
                rect.width() - 80.0,
            ),
            font(type_scale::BODY_SMALL),
            if self.settings_query.is_empty() {
                self.theme.muted
            } else {
                self.theme.ink
            },
        );
        if resp.clicked() {
            self.open_settings_search();
        }
        ui.add_space(12.0);
    }

    /// «О программе»: логотип, версия, описание, лицензия.
    fn settings_about(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.vertical_centered(|ui| {
            ui.add_space(24.0);
            if let Some(tex) = self.ensure_logo(ctx) {
                ui.image(egui::load::SizedTexture::new(tex.id(), Vec2::splat(150.0)));
            }
            ui.add_space(14.0);
            ui.label(
                egui::RichText::new("P L A Y D E C K")
                    .font(extrabold(34.0))
                    .color(self.theme.ink),
            );
            ui.label(
                egui::RichText::new(self.tf("about_version", &[("v", env!("CARGO_PKG_VERSION"))]))
                    .font(tabular(type_scale::BODY))
                    .color(self.theme.muted),
            );
            ui.add_space(16.0);
            ui.label(
                egui::RichText::new(self.t("about_text"))
                    .size(type_scale::BODY)
                    .color(self.theme.muted),
            );
            ui.add_space(12.0);
            ui.label(
                egui::RichText::new(self.t("about_license"))
                    .size(type_scale::CAPTION)
                    .color(self.theme.muted),
            );
        });
    }

    pub(super) fn settings_header(&mut self, ui: &mut egui::Ui) {
        let title = match &self.settings_mode {
            SettingsMode::List => self.t("settings"),
            SettingsMode::Deadzone => self.t("mode_deadzone"),
            SettingsMode::Tester => self.t("mode_tester"),
            SettingsMode::Remap(_) => self.t("mode_remap"),
            SettingsMode::Diagnostics => self.t("mode_diagnostics"),
            SettingsMode::About => self.t("section_about"),
        };
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(title)
                    .font(extrabold(32.0))
                    .color(self.theme.ink),
            );
            ui.label(
                egui::RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                    .color(self.theme.muted)
                    .size(15.0),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(format!("  {}  ", self.t("close"))).clicked() {
                    self.close_settings();
                }
            });
        });
        let pad_status = match &self.pads.name {
            Some(name) => format!(
                "{}: {name}{}{} · {}: {}",
                self.t("pad_status"),
                if self.pads.connected_count > 1 {
                    format!(" (+{})", self.pads.connected_count - 1)
                } else {
                    String::new()
                },
                self.pads
                    .power
                    .map(|power| format!(" · {}", power.label(self.lang() == Lang::Ru)))
                    .unwrap_or_default(),
                self.t("pad_vibration"),
                if self.pads.ff_supported {
                    self.t("pad_supported")
                } else {
                    self.t("pad_not_supported")
                }
            ),
            None => self.t("pad_none_hint").to_string(),
        };
        ui.label(
            egui::RichText::new(pad_status)
                .color(self.theme.muted)
                .size(15.5),
        );
        ui.add_space(12.0);
    }

    pub(super) fn settings_footer(&mut self, ui: &mut egui::Ui) {
        ui.add_space(10.0);
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::hover());
        let painter = ui.painter().clone();
        let y = rect.center().y;
        let mut x = rect.left() + 4.0;
        let items: [(&str, &str, &str); 2] = match self.settings_mode {
            SettingsMode::List => [
                ("confirm", self.t("settings_choose"), "Enter"),
                ("back", self.t("settings_close_hint"), "Esc"),
            ],
            _ => [
                ("confirm", "—", "Enter"),
                ("back", self.t("settings_back_hint"), "Esc"),
            ],
        };
        // В отдельных режимах Confirm не работает — показываем только Back.
        let show: &[(&str, &str, &str)] = if self.settings_mode == SettingsMode::List {
            &items
        } else {
            &items[1..]
        };
        for (action, label, key) in show {
            let bw = badge_width(self.pads.kind, key, 13.0);
            draw_button_badge(
                &painter,
                Pos2::new(x + bw / 2.0, y),
                13.0,
                self.pads.kind,
                bound_button(self.lib.settings(), action),
                key,
                self.theme,
            );
            let label_w = painter
                .layout_no_wrap(label.to_string(), font(14.5), self.theme.muted)
                .size()
                .x;
            painter.text(
                Pos2::new(x + bw + 9.0, y),
                Align2::LEFT_CENTER,
                *label,
                font(14.5),
                self.theme.muted,
            );
            x += bw + 9.0 + label_w + 32.0;
        }
        if self.settings_mode == SettingsMode::List {
            painter.text(
                Pos2::new(x, y),
                Align2::LEFT_CENTER,
                self.t("settings_nav_hint"),
                font(14.5),
                self.theme.muted,
            );
        }
    }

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
                            ("hours", &format!("{:.1}", stats.hours())),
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
                format!("{:.2}  ›", self.lib.settings().deadzone),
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
            SettingsRow::CacheLimit => {
                let limit = self.lib.settings().art_cache_limit_mb;
                (
                    self.t("set_cache_limit").into(),
                    if limit == 0 {
                        format!("{}  ›", self.t("cache_unlimited"))
                    } else {
                        self.tf("cache_mb", &[("n", &limit.to_string())])
                    },
                )
            }
            SettingsRow::ClearCache => (
                self.t("set_clear_cache").into(),
                format!("{}  ›", crate::cache::format_bytes(self.cache_size_bytes)),
            ),
            SettingsRow::SelfUpdate => {
                let value = match self.updates.self_update_state() {
                    SelfUpdateState::Downloading { done, total } => match total {
                        Some(total) if total > 0 => {
                            format!("{}%  ›", done.saturating_mul(100) / total)
                        }
                        _ => format!("{}  ›", crate::cache::format_bytes(done)),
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
                } else if let Some(info) = self.updates.info() {
                    if info.is_newer {
                        self.tf("update_available_value", &[("v", &info.latest)])
                    } else {
                        "›".into()
                    }
                } else {
                    "›".into()
                };
                (self.t("set_update").into(), value)
            }
            SettingsRow::Version => (
                self.t("set_version").into(),
                format!("{}  ›", env!("CARGO_PKG_VERSION")),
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
            SettingsRow::Onboarding => (self.t("set_onboarding").into(), "›".into()),
            SettingsRow::Rescan => (self.t("set_rescan").into(), "›".into()),
            SettingsRow::AddGame => (self.t("set_add_game").into(), "›".into()),
            SettingsRow::AddBrowser => (self.t("set_add_browser").into(), "›".into()),
            SettingsRow::OpenData => (self.t("set_open_data").into(), "›".into()),
            SettingsRow::About => (self.t("set_about").into(), "›".into()),
            SettingsRow::Uninstall => (self.t("set_uninstall").into(), "›".into()),
            SettingsRow::Power => (self.t("set_power").into(), "›".into()),
            SettingsRow::Close => (self.t("set_close").into(), "›".into()),
        }
    }

    pub(super) fn settings_list(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let rows = self.settings_rows();
        if rows.is_empty() {
            ui.add_space(24.0);
            ui.label(
                egui::RichText::new(self.tf(
                    "settings_search_empty",
                    &[("q", &self.settings_query.clone())],
                ))
                .color(self.theme.muted)
                .size(type_scale::BODY),
            );
            return;
        }
        let mut activate: Option<SettingsRow> = None;
        for (i, row) in rows.iter().enumerate() {
            let focused = self.settings_focus == i && !self.settings_focus_sections;
            // Фокусный пункт выше: под подписью описание.
            let height = if focused { 82.0 } else { 54.0 };
            let (rect, resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
            let painter = ui.painter().clone();
            let danger = *row == SettingsRow::Uninstall;
            if focused {
                painter.rect_filled(
                    rect.translate(Vec2::new(0.0, 4.0)),
                    CornerRadius::same(16),
                    alpha(Color32::BLACK, 110),
                );
                painter.rect_filled(
                    rect,
                    CornerRadius::same(16),
                    alpha(
                        if danger {
                            self.theme.danger
                        } else {
                            self.theme.accent
                        },
                        44,
                    ),
                );
                painter.rect_stroke(
                    rect,
                    CornerRadius::same(16),
                    Stroke::new(2.0_f32, self.theme.ink),
                    egui::StrokeKind::Inside,
                );
                if self.settings_scroll_pending {
                    resp.scroll_to_me(Some(egui::Align::Center));
                    self.settings_scroll_pending = false;
                }
            } else {
                painter.rect_filled(rect, CornerRadius::same(16), alpha(self.theme.ink, 13));
            }
            let (label, value) = self.settings_row_label(*row);
            let label_y = if focused {
                rect.top() + 26.0
            } else {
                rect.center().y
            };
            let label_color = if danger {
                self.theme.danger
            } else {
                self.theme.ink
            };
            painter.text(
                Pos2::new(rect.left() + 22.0, label_y),
                Align2::LEFT_CENTER,
                ellipsize(
                    &painter,
                    &label,
                    semibold(type_scale::BODY_SMALL + 1.0),
                    label_color,
                    rect.width() - 260.0,
                ),
                semibold(type_scale::BODY_SMALL + 1.0),
                label_color,
            );
            if focused {
                painter.text(
                    Pos2::new(rect.left() + 22.0, rect.top() + 56.0),
                    Align2::LEFT_CENTER,
                    ellipsize(
                        &painter,
                        self.t(Self::settings_row_description(*row)),
                        font(type_scale::CAPTION),
                        self.theme.muted,
                        rect.width() - 44.0,
                    ),
                    font(type_scale::CAPTION),
                    self.theme.muted,
                );
            }
            // Справа: значение; для переназначения — бейдж кнопки,
            // для акцента — цветной кружок.
            if let SettingsRow::Remap(action_idx) = row {
                let action = ACTIONS[*action_idx].0;
                draw_button_badge(
                    &painter,
                    Pos2::new(rect.right() - 52.0, label_y),
                    16.0,
                    if self.pads.kind == PadKind::None {
                        PadKind::Xbox
                    } else {
                        self.pads.kind
                    },
                    bound_button(self.lib.settings(), action),
                    "—",
                    self.theme,
                );
                painter.text(
                    Pos2::new(rect.right() - 22.0, label_y),
                    Align2::RIGHT_CENTER,
                    "›",
                    semibold(20.0),
                    self.theme.muted,
                );
            } else {
                if *row == SettingsRow::Accent {
                    painter.circle_filled(
                        Pos2::new(rect.right() - 150.0, label_y),
                        11.0,
                        self.theme.accent,
                    );
                }
                if *row == SettingsRow::Volume {
                    // Мини-полоса громкости.
                    let bar = Rect::from_min_size(
                        Pos2::new(rect.right() - 230.0, label_y - 4.0),
                        Vec2::new(110.0, 8.0),
                    );
                    painter.rect_filled(bar, CornerRadius::same(4), alpha(self.theme.ink, 36));
                    painter.rect_filled(
                        Rect::from_min_size(
                            bar.min,
                            Vec2::new(110.0 * self.lib.settings().sound_volume, 8.0),
                        ),
                        CornerRadius::same(4),
                        self.theme.accent,
                    );
                }
                painter.text(
                    Pos2::new(rect.right() - 22.0, label_y),
                    Align2::RIGHT_CENTER,
                    value,
                    tabular(type_scale::BODY_SMALL),
                    if focused {
                        self.theme.ink
                    } else {
                        self.theme.muted
                    },
                );
            }
            if resp.hovered() && self.mouse_moved && self.last_input_kind == InputKind::Mouse {
                self.settings_focus = i;
                self.settings_focus_sections = false;
            }
            if resp.clicked() {
                self.settings_focus = i;
                activate = Some(*row);
            }
            ui.add_space(6.0);
        }
        if let Some(row) = activate {
            self.activate_settings_row(row, ctx);
        }
    }

    pub(super) fn settings_deadzone(&mut self, ui: &mut egui::Ui) {
        ui.label(
            egui::RichText::new(self.t("deadzone_help"))
                .color(self.theme.muted)
                .size(15.0),
        );
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.add_space(60.0);
            stick_visualizer(
                ui,
                self.t("stick_left"),
                self.pads.left_stick,
                self.lib.settings().deadzone,
                self.theme,
            );
            ui.add_space(70.0);
            stick_visualizer(
                ui,
                self.t("stick_right"),
                self.pads.right_stick,
                self.lib.settings().deadzone,
                self.theme,
            );
            ui.add_space(70.0);
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new(self.t("deadzone_label"))
                        .size(17.0)
                        .color(self.theme.ink),
                );
                ui.add_space(6.0);
                let mut dz = self.lib.settings().deadzone;
                if ui
                    .add(
                        egui::Slider::new(&mut dz, 0.02..=0.60)
                            .text("")
                            .fixed_decimals(2),
                    )
                    .changed()
                {
                    self.lib.settings_mut().deadzone = dz;
                    self.mark_settings_dirty();
                }
                ui.label(
                    egui::RichText::new(self.tf(
                        "deadzone_value",
                        &[("v", &format!("{:.2}", self.lib.settings().deadzone))],
                    ))
                    .color(self.theme.muted)
                    .size(15.0),
                );
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new(self.tf(
                        "triggers_label",
                        &[
                            ("lt", &format!("{:.2}", self.pads.triggers.0)),
                            ("rt", &format!("{:.2}", self.pads.triggers.1)),
                        ],
                    ))
                    .color(self.theme.muted)
                    .size(15.0),
                );
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new(self.t("deadzone_keys"))
                        .color(self.theme.muted)
                        .size(15.0),
                );
            });
        });
    }

    pub(super) fn settings_tester(&mut self, ui: &mut egui::Ui) {
        ui.label(
            egui::RichText::new(self.t("tester_help"))
                .color(self.theme.muted)
                .size(15.0),
        );
        ui.add_space(16.0);
        ui.horizontal_wrapped(|ui| {
            for button in TEST_BUTTONS {
                let pressed = self.pads.pressed.contains(&button);
                let label = button_label(self.pads.kind, button);
                let card_w = ((ui.available_width() - 40.0) / 6.0).clamp(110.0, 150.0);
                let (rect, _) = ui.allocate_exact_size(Vec2::new(card_w, 64.0), Sense::hover());
                let painter = ui.painter().clone();
                painter.rect_filled(
                    rect,
                    CornerRadius::same(14),
                    if pressed {
                        self.theme.accent
                    } else {
                        alpha(self.theme.ink, 20)
                    },
                );
                painter.rect_stroke(
                    rect,
                    CornerRadius::same(14),
                    Stroke::new(1.0_f32, alpha(self.theme.ink, if pressed { 0 } else { 52 })),
                    egui::StrokeKind::Inside,
                );
                if matches!(
                    button,
                    Button::South | Button::East | Button::North | Button::West
                ) {
                    draw_button_badge(
                        &painter,
                        Pos2::new(rect.left() + 34.0, rect.center().y),
                        17.0,
                        if self.pads.kind == PadKind::None {
                            PadKind::Xbox
                        } else {
                            self.pads.kind
                        },
                        Some(button),
                        label,
                        self.theme,
                    );
                    painter.text(
                        Pos2::new(rect.left() + 62.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        semibold(16.0),
                        if pressed {
                            self.theme.on_accent
                        } else {
                            self.theme.ink
                        },
                    );
                } else {
                    painter.text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        label,
                        semibold(15.5),
                        if pressed {
                            self.theme.on_accent
                        } else {
                            self.theme.ink
                        },
                    );
                }
            }
        });
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            stick_visualizer(
                ui,
                self.t("stick_left"),
                self.pads.left_stick,
                self.lib.settings().deadzone,
                self.theme,
            );
            ui.add_space(40.0);
            stick_visualizer(
                ui,
                self.t("stick_right"),
                self.pads.right_stick,
                self.lib.settings().deadzone,
                self.theme,
            );
            ui.add_space(40.0);
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new(self.tf(
                        "triggers_label",
                        &[
                            ("lt", &format!("{:.2}", self.pads.triggers.0)),
                            ("rt", &format!("{:.2}", self.pads.triggers.1)),
                        ],
                    ))
                    .color(self.theme.muted)
                    .size(15.5),
                );
            });
        });
    }

    pub(super) fn settings_remap(&mut self, ui: &mut egui::Ui, action: &str) {
        let label = tr(self.lang(), action_label_key(action));
        ui.add_space(50.0);
        ui.vertical_centered(|ui| {
            ui.label(
                egui::RichText::new(self.tf("remap_action", &[("action", label)]))
                    .font(extrabold(26.0))
                    .color(self.theme.ink),
            );
            ui.add_space(14.0);
            ui.label(
                egui::RichText::new(self.t("remap_press"))
                    .size(19.0)
                    .color(self.theme.muted),
            );
            ui.add_space(10.0);
            ui.label(
                egui::RichText::new(self.t("remap_note2"))
                    .size(15.0)
                    .color(self.theme.muted),
            );
            if let Some(error) = &self.remap_error {
                ui.add_space(16.0);
                ui.label(
                    egui::RichText::new(error.clone())
                        .size(16.0)
                        .color(self.theme.danger),
                );
            }
        });
        ui.add_space(50.0);
    }

    /// Минимальный экран диагностики: версия, пути данных, состояние
    /// пула задач и последние ошибки из лога. Полный дизайн — этап 3.
    fn diagnostics_lines(&mut self) -> Vec<String> {
        let diag = crate::log::diagnostics();
        let stats = self.tasks.stats();
        let profile = self.lib.profile().clone();
        let profile_stats = self.lib.stats_for(&profile);
        let genre = profile_stats
            .favorite_genre
            .clone()
            .unwrap_or_else(|| self.t("diag_genre_unknown").to_string());
        let mut lines: Vec<String> = vec![
            format!("PlayDeck {}", diag.version),
            self.tf(
                "diag_profile",
                &[
                    ("name", &profile.name),
                    ("id", &profile.id),
                    ("games", &profile_stats.games.to_string()),
                    ("hours", &format!("{:.1}", profile_stats.hours())),
                    ("launches", &profile_stats.total_launches.to_string()),
                    ("genre", &genre),
                ],
            ),
            format!(
                "{}: {}",
                self.t("diag_data_folder"),
                diag.config_dir.display()
            ),
            format!("profiles.json: {}", diag.profiles_path.display()),
            format!("{}: {}", self.t("diag_log"), diag.log_path.display()),
            format!("crash.log: {}", diag.crash_log_path.display()),
            self.tf(
                "diag_tasks",
                &[
                    ("queued", &stats.queued.to_string()),
                    ("running", &stats.running.to_string()),
                    ("done", &stats.completed.to_string()),
                    ("failed", &stats.failed.to_string()),
                    ("cancelled", &stats.cancelled.to_string()),
                ],
            ),
        ];
        let limit = if self.lib.settings().art_cache_limit_mb == 0 {
            self.t("diag_cache_unlimited").to_string()
        } else {
            self.tf(
                "diag_cache_mb",
                &[("n", &self.lib.settings().art_cache_limit_mb.to_string())],
            )
        };
        lines.push(self.tf(
            "diag_cache",
            &[
                (
                    "size",
                    &crate::cache::format_bytes(crate::cache::art_cache_size()),
                ),
                ("limit", &limit),
            ],
        ));
        lines.push(match &self.pads.name {
            Some(name) => {
                let power = self
                    .pads
                    .power
                    .map(|power| format!(" · {}", power.label(self.lang() == Lang::Ru)))
                    .unwrap_or_else(|| self.t("diag_battery_unknown").to_string());
                self.tf("diag_pad", &[("name", name), ("power", &power)])
            }
            None => self.t("diag_pad_none").to_string(),
        });
        if let SelfUpdateState::Installed {
            version,
            hash_verified,
        } = self.updates.self_update_state()
        {
            lines.push(self.tf(
                "diag_self_update",
                &[
                    ("v", &version),
                    (
                        "hash",
                        self.t(if hash_verified { "diag_yes" } else { "diag_no" }),
                    ),
                ],
            ));
        }
        lines.push(String::new());
        lines.push(self.t("diag_recent_errors").to_string());
        if diag.recent_errors.is_empty() {
            lines.push(self.t("diag_no_errors").to_string());
        } else {
            lines.extend(diag.recent_errors.iter().map(|e| format!("  {e}")));
        }
        lines
    }

    pub(super) fn settings_diagnostics(&mut self, ui: &mut egui::Ui) {
        let stale = self
            .diagnostics_cache
            .as_ref()
            .map(|(at, _)| at.elapsed() > Duration::from_secs(1))
            .unwrap_or(true);
        if stale {
            let lines = self.diagnostics_lines();
            self.diagnostics_cache = Some((Instant::now(), lines));
        }
        let lines = self
            .diagnostics_cache
            .as_ref()
            .map(|(_, lines)| lines.clone())
            .unwrap_or_default();
        egui::ScrollArea::vertical()
            .max_height(440.0)
            .show(ui, |ui| {
                for line in &lines {
                    ui.label(egui::RichText::new(line).color(self.theme.muted).size(15.0));
                }
            });
    }

    pub(super) fn draw_browser_form(&mut self, ctx: &egui::Context) {
        let screen = ctx.screen_rect();
        ctx.layer_painter(egui::LayerId::new(
            egui::Order::Background,
            egui::Id::new("form_dim"),
        ))
        .rect_filled(screen, CornerRadius::ZERO, alpha(self.theme.scrim, 160));

        egui::Window::new(self.t("form_browser_title"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                egui::Frame::NONE
                    .fill(self.theme.surface)
                    .corner_radius(CornerRadius::same(22))
                    .inner_margin(egui::Margin::same(26))
                    .stroke(Stroke::new(1.0_f32, alpha(self.theme.ink, 44))),
            )
            .show(ctx, |ui| {
                ui.set_width(460.0);
                ui.label(egui::RichText::new(self.t("form_game_title")).color(self.theme.muted));
                ui.add(
                    egui::TextEdit::singleline(&mut self.form_title)
                        .hint_text("Krunker")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(12.0);
                ui.label(egui::RichText::new(self.t("form_game_url")).color(self.theme.muted));
                ui.add(
                    egui::TextEdit::singleline(&mut self.form_url)
                        .hint_text("https://…")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(20.0);
                ui.horizontal(|ui| {
                    if ui.button(format!("  {}  ", self.t("form_add"))).clicked() {
                        let url = self.form_url.trim().to_string();
                        if !url.is_empty() {
                            let url = if url.starts_with("http") {
                                url
                            } else {
                                format!("https://{url}")
                            };
                            match validate_web_url(&url) {
                                Ok(()) => {
                                    let title = if self.form_title.trim().is_empty() {
                                        None
                                    } else {
                                        Some(self.form_title.trim().to_string())
                                    };
                                    let id = self.lib.add_browser_game(url, title);
                                    self.restore_selection(Some(id));
                                    self.refresh_library_meta();
                                    self.sync_row_to_selected();
                                    self.form_title.clear();
                                    self.form_url.clear();
                                    self.show_browser_form = false;
                                    self.toast(self.t("toast_browser_added"));
                                }
                                Err(e) => self.toast(self.t(&e).to_string()),
                            }
                        }
                    }
                    if ui
                        .button(format!("  {}  ", self.t("form_cancel")))
                        .clicked()
                    {
                        self.show_browser_form = false;
                    }
                });
            });
    }
}
