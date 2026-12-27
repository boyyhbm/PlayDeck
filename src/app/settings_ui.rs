use super::*;

impl PlayDeck {
    // вверх/вниз — фокус, влево/вправо — переключатели, Confirm — действие,
    // Back — закрыть. Проверка мёртвых зон, тестер и переназначение —
    // отдельные режимы с явным входом и выходом кнопкой «назад».

    pub(super) fn draw_settings(&mut self, ctx: &egui::Context) {
        let screen = ctx.screen_rect();
        ctx.layer_painter(egui::LayerId::new(
            egui::Order::Background,
            egui::Id::new("settings_dim"),
        ))
        .rect_filled(screen, CornerRadius::ZERO, alpha(Color32::BLACK, 176));

        // Окно влезает в маленькие экраны: размер от экрана, список
        // прокручивается, ширина строк — от доступной ширины.
        let window_w = 1060.0_f32.min(screen.width() - 32.0).max(560.0);
        let window_h = if self.settings_mode == SettingsMode::List {
            (screen.height() * 0.92).min(screen.height() - 24.0)
        } else {
            640.0_f32.min(screen.height() - 24.0)
        };
        egui::Window::new(self.t("settings"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(window_w, window_h))
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgb(13, 17, 29))
                    .corner_radius(CornerRadius::same(24))
                    .inner_margin(egui::Margin::same(30))
                    .stroke(Stroke::new(1.0_f32, alpha(INK, 44))),
            )
            .show(ctx, |ui| {
                ui.set_width(window_w - 60.0);
                self.settings_header(ui);
                match self.settings_mode.clone() {
                    SettingsMode::List => {
                        egui::ScrollArea::vertical()
                            .max_height((window_h - 190.0).max(200.0))
                            .show(ui, |ui| {
                                ui.set_width(window_w - 88.0);
                                self.settings_list(ui, ctx);
                            });
                    }
                    SettingsMode::Deadzone => self.settings_deadzone(ui),
                    SettingsMode::Tester => self.settings_tester(ui),
                    SettingsMode::Remap(action) => self.settings_remap(ui, &action),
                }
                self.settings_footer(ui);
            });
    }

    pub(super) fn settings_header(&mut self, ui: &mut egui::Ui) {
        let title = match &self.settings_mode {
            SettingsMode::List => self.t("settings"),
            SettingsMode::Deadzone => match self.lang() {
                Lang::Ru => "Мёртвые зоны стиков",
                Lang::En => "Stick deadzones",
            },
            SettingsMode::Tester => match self.lang() {
                Lang::Ru => "Проверка кнопок",
                Lang::En => "Button test",
            },
            SettingsMode::Remap(_) => match self.lang() {
                Lang::Ru => "Переназначение кнопки",
                Lang::En => "Remap button",
            },
        };
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(title).font(extrabold(32.0)).color(INK));
            ui.label(
                egui::RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                    .color(MUTED)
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
                "{}: {name}{} · {}: {}",
                match self.lang() {
                    Lang::Ru => "Геймпад",
                    Lang::En => "Gamepad",
                },
                if self.pads.connected_count > 1 {
                    format!(" (+{})", self.pads.connected_count - 1)
                } else {
                    String::new()
                },
                match self.lang() {
                    Lang::Ru => "вибрация",
                    Lang::En => "vibration",
                },
                if self.pads.ff_supported {
                    match self.lang() {
                        Lang::Ru => "поддерживается",
                        Lang::En => "supported",
                    }
                } else {
                    match self.lang() {
                        Lang::Ru => "не поддерживается",
                        Lang::En => "not supported",
                    }
                }
            ),
            None => match self.lang() {
                Lang::Ru => "Геймпад не подключён — подключи Xbox или DualSense".into(),
                Lang::En => "No gamepad connected — connect an Xbox or DualSense".into(),
            },
        };
        ui.label(egui::RichText::new(pad_status).color(MUTED).size(15.5));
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
                bound_button(&self.settings, action),
                key,
            );
            let label_w = painter
                .layout_no_wrap(label.to_string(), font(14.5), MUTED)
                .size()
                .x;
            painter.text(
                Pos2::new(x + bw + 9.0, y),
                Align2::LEFT_CENTER,
                *label,
                font(14.5),
                MUTED,
            );
            x += bw + 9.0 + label_w + 32.0;
        }
        if self.settings_mode == SettingsMode::List {
            painter.text(
                Pos2::new(x, y),
                Align2::LEFT_CENTER,
                self.t("settings_nav_hint"),
                font(14.5),
                MUTED,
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
            SettingsRow::Fullscreen => (
                self.t("set_fullscreen").into(),
                on_off(self.settings.fullscreen),
            ),
            SettingsRow::Monitor => {
                let value = if self.settings.monitor_index == 0 {
                    self.t("monitor_auto").to_string()
                } else if let Some(&(x, y, w, h)) =
                    self.monitors.get(self.settings.monitor_index - 1)
                {
                    let _ = (x, y);
                    format!("{} · {w}×{h}", self.settings.monitor_index)
                } else {
                    format!("{}", self.settings.monitor_index)
                };
                (self.t("set_monitor").into(), format!("{value}  ›"))
            }
            SettingsRow::Autostart => (
                self.t("set_autostart").into(),
                on_off(self.settings.autostart),
            ),
            SettingsRow::Kiosk => (self.t("set_kiosk").into(), on_off(self.settings.kiosk)),
            SettingsRow::BootAnimation => (
                self.t("set_boot").into(),
                on_off(self.settings.boot_animation),
            ),
            SettingsRow::Shortcuts => (self.t("set_shortcuts").into(), "›".into()),
            SettingsRow::Unhide => (
                self.t("set_unhide").into(),
                format!(
                    "{}: {}",
                    self.t("hidden_count"),
                    self.library.hidden_ids.len()
                ),
            ),
            SettingsRow::UiScale => (
                self.t("set_ui_scale").into(),
                format!("{}%  ›", (self.settings.ui_scale * 100.0).round() as i32),
            ),
            SettingsRow::ReduceMotion => (
                self.t("set_reduce_motion").into(),
                on_off(self.settings.reduce_motion),
            ),
            SettingsRow::Language => (
                self.t("set_language").into(),
                match self.lang() {
                    Lang::Ru => "Русский  ›".into(),
                    Lang::En => "English  ›".into(),
                },
            ),
            SettingsRow::Sound => (self.t("set_sound").into(), on_off(self.settings.sound)),
            SettingsRow::Vibration => (
                self.t("set_vibration").into(),
                on_off(self.settings.vibration),
            ),
            SettingsRow::Remap(i) => (
                tr(self.lang(), action_label_key(ACTIONS[i].0)).into(),
                "›".into(),
            ),
            SettingsRow::ResetBindings => (self.t("set_reset_bindings").into(), "›".into()),
            SettingsRow::Deadzone => (
                self.t("set_deadzone").into(),
                format!("{:.2}  ›", self.settings.deadzone),
            ),
            SettingsRow::Tester => (self.t("set_tester").into(), "›".into()),
            SettingsRow::Vibrate => (self.t("set_vibrate").into(), "›".into()),
            SettingsRow::UpdateCheck => {
                let value = if self.update_checking {
                    "…".to_string()
                } else if let Some(info) = &self.update_info {
                    if info.is_newer {
                        match self.lang() {
                            Lang::Ru => format!("доступна {}  ›", info.latest),
                            Lang::En => format!("{} available  ›", info.latest),
                        }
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
            SettingsRow::Power => (self.t("set_power").into(), "›".into()),
            SettingsRow::Close => (self.t("set_close").into(), "›".into()),
        }
    }

    pub(super) fn settings_list(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let rows = self.settings_rows();
        let mut activate: Option<SettingsRow> = None;
        let mut section = "";
        for (i, row) in rows.iter().enumerate() {
            let row_section = match row {
                SettingsRow::Fullscreen
                | SettingsRow::Monitor
                | SettingsRow::Autostart
                | SettingsRow::Kiosk
                | SettingsRow::BootAnimation
                | SettingsRow::Shortcuts
                | SettingsRow::Unhide => self.t("section_general"),
                SettingsRow::UiScale | SettingsRow::ReduceMotion | SettingsRow::Language => {
                    self.t("section_appearance")
                }
                SettingsRow::Sound | SettingsRow::Vibration => self.t("section_sound"),
                SettingsRow::Remap(_) | SettingsRow::ResetBindings => self.t("section_remap"),
                SettingsRow::Deadzone | SettingsRow::Tester | SettingsRow::Vibrate => {
                    self.t("section_pad_check")
                }
                SettingsRow::UpdateCheck
                | SettingsRow::Version
                | SettingsRow::Power
                | SettingsRow::Close => self.t("section_app"),
            };
            if row_section != section {
                section = row_section;
                ui.add_space(if i == 0 { 2.0 } else { 16.0 });
                ui.label(
                    egui::RichText::new(section)
                        .font(extrabold(19.0))
                        .color(INK),
                );
                if section == self.t("section_remap") {
                    ui.label(
                        egui::RichText::new(self.t("remap_note"))
                            .color(MUTED)
                            .size(14.0),
                    );
                }
                ui.add_space(6.0);
            }

            let focused = self.settings_focus == i;
            let (rect, resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 54.0), Sense::click());
            let painter = ui.painter().clone();
            if focused {
                painter.rect_filled(
                    rect.translate(Vec2::new(0.0, 4.0)),
                    CornerRadius::same(16),
                    alpha(Color32::BLACK, 120),
                );
                painter.rect_filled(rect, CornerRadius::same(16), alpha(ACCENT, 46));
                painter.rect_stroke(
                    rect,
                    CornerRadius::same(16),
                    Stroke::new(2.0_f32, INK),
                    egui::StrokeKind::Inside,
                );
                if self.settings_scroll_pending {
                    resp.scroll_to_me(Some(egui::Align::Center));
                    self.settings_scroll_pending = false;
                }
            } else {
                painter.rect_filled(rect, CornerRadius::same(16), alpha(INK, 14));
            }
            let (label, value) = self.settings_row_label(*row);
            painter.text(
                Pos2::new(rect.left() + 22.0, rect.center().y),
                Align2::LEFT_CENTER,
                label,
                semibold(16.5),
                INK,
            );
            // Справа: значение; для переназначения — цветной бейдж кнопки.
            if let SettingsRow::Remap(action_idx) = row {
                let action = ACTIONS[*action_idx].0;
                draw_button_badge(
                    &painter,
                    Pos2::new(rect.right() - 52.0, rect.center().y),
                    16.0,
                    if self.pads.kind == PadKind::None {
                        PadKind::Xbox
                    } else {
                        self.pads.kind
                    },
                    bound_button(&self.settings, action),
                    "—",
                );
                painter.text(
                    Pos2::new(rect.right() - 22.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    "›",
                    semibold(20.0),
                    MUTED,
                );
            } else {
                painter.text(
                    Pos2::new(rect.right() - 22.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    value,
                    semibold(15.5),
                    if focused { INK } else { MUTED },
                );
            }
            if resp.hovered() && self.mouse_moved {
                self.settings_focus = i;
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
            egui::RichText::new(
                "Точка — положение стика, кольцо — мёртвая зона. Двигай стики: \
                 навигация в этом режиме не срабатывает. Если точка в покое уходит \
                 из центра, увеличь мёртвую зону крестовиной ← → или слайдером.",
            )
            .color(MUTED)
            .size(15.0),
        );
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.add_space(60.0);
            stick_visualizer(
                ui,
                "Левый стик",
                self.pads.left_stick,
                self.settings.deadzone,
            );
            ui.add_space(70.0);
            stick_visualizer(
                ui,
                "Правый стик",
                self.pads.right_stick,
                self.settings.deadzone,
            );
            ui.add_space(70.0);
            ui.vertical(|ui| {
                ui.label(egui::RichText::new("Мёртвая зона").size(17.0).color(INK));
                ui.add_space(6.0);
                let mut dz = self.settings.deadzone;
                if ui
                    .add(
                        egui::Slider::new(&mut dz, 0.02..=0.60)
                            .text("")
                            .fixed_decimals(2),
                    )
                    .changed()
                {
                    self.settings.deadzone = dz;
                    self.mark_settings_dirty();
                }
                ui.label(
                    egui::RichText::new(format!("Значение: {:.2}", self.settings.deadzone))
                        .color(MUTED)
                        .size(15.0),
                );
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new(format!(
                        "Триггеры: LT {:.2} · RT {:.2}",
                        self.pads.triggers.0, self.pads.triggers.1
                    ))
                    .color(MUTED)
                    .size(15.0),
                );
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new("Крестовина ← → — изменить\nB / ○ — назад")
                        .color(MUTED)
                        .size(15.0),
                );
            });
        });
    }

    pub(super) fn settings_tester(&mut self, ui: &mut egui::Ui) {
        ui.label(
            egui::RichText::new(
                "Нажимай кнопки и триггеры — нажатые подсвечиваются. \
                 Навигация в этом режиме не срабатывает; B / ○ — выход из тестера.",
            )
            .color(MUTED)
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
                    if pressed { ACCENT } else { alpha(INK, 20) },
                );
                painter.rect_stroke(
                    rect,
                    CornerRadius::same(14),
                    Stroke::new(1.0_f32, alpha(INK, if pressed { 0 } else { 52 })),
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
                    );
                    painter.text(
                        Pos2::new(rect.left() + 62.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        semibold(16.0),
                        if pressed {
                            Color32::from_rgb(6, 10, 18)
                        } else {
                            INK
                        },
                    );
                } else {
                    painter.text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        label,
                        semibold(15.5),
                        if pressed {
                            Color32::from_rgb(6, 10, 18)
                        } else {
                            INK
                        },
                    );
                }
            }
        });
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            stick_visualizer(
                ui,
                "Левый стик",
                self.pads.left_stick,
                self.settings.deadzone,
            );
            ui.add_space(40.0);
            stick_visualizer(
                ui,
                "Правый стик",
                self.pads.right_stick,
                self.settings.deadzone,
            );
            ui.add_space(40.0);
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "Триггеры: LT {:.2} · RT {:.2}",
                        self.pads.triggers.0, self.pads.triggers.1
                    ))
                    .color(MUTED)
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
                egui::RichText::new(format!("Действие: {label}"))
                    .font(extrabold(26.0))
                    .color(INK),
            );
            ui.add_space(14.0);
            ui.label(
                egui::RichText::new("Нажми кнопку на геймпаде…")
                    .size(19.0)
                    .color(MUTED),
            );
            ui.add_space(10.0);
            ui.label(
                egui::RichText::new(
                    "Крестовину и Guide назначить нельзя. B / ○ — отмена, \
                     Menu / Options всегда открывает настройки.",
                )
                .size(15.0)
                .color(MUTED),
            );
            if let Some(error) = &self.remap_error {
                ui.add_space(16.0);
                ui.label(
                    egui::RichText::new(error.clone())
                        .size(16.0)
                        .color(Color32::from_rgb(255, 130, 130)),
                );
            }
        });
        ui.add_space(50.0);
    }

    pub(super) fn draw_browser_form(&mut self, ctx: &egui::Context) {
        let screen = ctx.screen_rect();
        ctx.layer_painter(egui::LayerId::new(
            egui::Order::Background,
            egui::Id::new("form_dim"),
        ))
        .rect_filled(screen, CornerRadius::ZERO, alpha(Color32::BLACK, 150));

        egui::Window::new("Браузерная игра")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgb(16, 20, 32))
                    .corner_radius(CornerRadius::same(22))
                    .inner_margin(egui::Margin::same(26))
                    .stroke(Stroke::new(1.0_f32, alpha(INK, 44))),
            )
            .show(ctx, |ui| {
                ui.set_width(460.0);
                ui.label(egui::RichText::new("Название игры").color(MUTED));
                ui.add(
                    egui::TextEdit::singleline(&mut self.form_title)
                        .hint_text("Например, Krunker")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(12.0);
                ui.label(egui::RichText::new("Ссылка на игру").color(MUTED));
                ui.add(
                    egui::TextEdit::singleline(&mut self.form_url)
                        .hint_text("https://…")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(20.0);
                ui.horizontal(|ui| {
                    if ui.button("  Добавить в библиотеку  ").clicked() {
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
                                    let game = Game::browser(url, title);
                                    let id = game.id.clone();
                                    self.library.upsert(game);
                                    self.library.sort_console();
                                    self.restore_selection(Some(id));
                                    self.refresh_library_meta();
                                    self.sync_row_to_selected();
                                    self.library.save();
                                    self.form_title.clear();
                                    self.form_url.clear();
                                    self.show_browser_form = false;
                                    self.toast("Браузерная игра добавлена");
                                }
                                Err(e) => self.toast(e),
                            }
                        }
                    }
                    if ui.button("  Отмена  ").clicked() {
                        self.show_browser_form = false;
                    }
                });
            });
    }
}
