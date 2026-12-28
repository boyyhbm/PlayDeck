//! Режимы настроек: мёртвая зона, тестер, переназначение,
//! диагностика, форма браузерной игры (разрезано из settings_ui.rs).

use super::*;

impl PlayDeck {
    pub(super) fn settings_deadzone(&mut self, ui: &mut egui::Ui) {
        ui.label(
            egui::RichText::new(self.t("deadzone_help"))
                .color(self.theme.muted)
                .size(type_scale::BODY),
        );
        // Пока стики не побывали в центре после подключения,
        // навигация их не видит — говорим об этом прямо, а не
        // показываем неподвижную точку без объяснений.
        if self.pads.connected_count > 0 && !self.pads.sticks_calibrated {
            ui.add_space(10.0);
            ui.label(
                egui::RichText::new(self.t("stick_calibrating"))
                    .color(self.theme.accent)
                    .size(type_scale::BODY),
            );
        }
        ui.add_space(28.0);
        let lang = self.lang();
        let dz = self.lib.settings().deadzone;
        ui.horizontal(|ui| {
            ui.add_space(40.0);
            stick_visualizer(
                ui,
                self.t("stick_left"),
                &format_stick(lang, self.pads.left_stick, dz),
                self.pads.left_stick,
                self.pads.raw_left_stick,
                dz,
                self.theme,
            );
            ui.add_space(64.0);
            stick_visualizer(
                ui,
                self.t("stick_right"),
                &format_stick(lang, self.pads.right_stick, dz),
                self.pads.right_stick,
                self.pads.raw_right_stick,
                dz,
                self.theme,
            );
            ui.add_space(64.0);
            ui.vertical(|ui| {
                ui.set_width(340.0);
                ui.label(
                    egui::RichText::new(self.t("deadzone_label"))
                        .size(type_scale::SUBHEADING)
                        .color(self.theme.ink),
                );
                // Значение крупно процентами, а не «0.18».
                ui.label(
                    egui::RichText::new(format_percent(dz))
                        .font(extrabold(type_scale::HERO_SMALL))
                        .color(self.theme.accent),
                );
                ui.add_space(8.0);
                // Слайдер процентами: широкий, шаг 1%, читаемый.
                let mut dz_percent = (dz * 100.0).round();
                ui.spacing_mut().slider_width = 320.0;
                if ui
                    .add(
                        egui::Slider::new(&mut dz_percent, 2.0..=60.0)
                            .step_by(1.0)
                            .show_value(false),
                    )
                    .changed()
                {
                    self.lib.settings_mut().deadzone = dz_percent / 100.0;
                    self.mark_settings_dirty();
                }
                ui.add_space(18.0);
                // Триггеры процентами с полосами.
                for (label, value) in [("LT", self.pads.triggers.0), ("RT", self.pads.triggers.1)] {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(label)
                                .font(semibold(type_scale::BODY))
                                .color(self.theme.ink),
                        );
                        let (bar, _) =
                            ui.allocate_exact_size(Vec2::new(200.0, 12.0), Sense::hover());
                        let painter = ui.painter();
                        painter.rect_filled(bar, CornerRadius::same(6), alpha(self.theme.ink, 36));
                        painter.rect_filled(
                            Rect::from_min_size(
                                bar.min,
                                Vec2::new(bar.width() * value.clamp(0.0, 1.0), 12.0),
                            ),
                            CornerRadius::same(6),
                            self.theme.accent,
                        );
                        ui.label(
                            egui::RichText::new(format_percent(value))
                                .font(tabular(type_scale::BODY))
                                .color(self.theme.muted),
                        );
                    });
                    ui.add_space(6.0);
                }
                ui.add_space(12.0);
                ui.label(
                    egui::RichText::new(self.t("deadzone_keys"))
                        .color(self.theme.muted)
                        .size(type_scale::BODY_SMALL),
                );
            });
        });
    }

    /// Тестер кнопок раскладкой настоящего геймпада: LT/LB слева
    /// сверху, RB/RT справа, крестовина слева, ABXY ромбом справа,
    /// View/Menu/Guide по центру, стики внизу слева и справа.
    pub(super) fn settings_tester(&mut self, ui: &mut egui::Ui) {
        ui.label(
            egui::RichText::new(self.t("tester_help"))
                .color(self.theme.muted)
                .size(type_scale::BODY),
        );
        ui.add_space(20.0);
        let width = ui.available_width().min(1120.0);
        let height = (ui.available_height() - 8.0).clamp(420.0, 620.0);
        let (area, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        let painter = ui.painter().clone();
        // Корпус геймпада — мягкая подложка, чтобы раскладка читалась.
        painter.rect_filled(area, CornerRadius::same(48), alpha(self.theme.ink, 12));
        painter.rect_stroke(
            area,
            CornerRadius::same(48),
            Stroke::new(1.0_f32, alpha(self.theme.ink, 36)),
            egui::StrokeKind::Inside,
        );
        let kind = if self.pads.kind == PadKind::None {
            PadKind::Xbox
        } else {
            self.pads.kind
        };
        let pressed = |button: Button| self.pads.pressed.contains(&button);
        // Чип кнопки: нажатая — акцентная заливка.
        let chip = |center: Pos2, size: Vec2, button: Button, label: &str| {
            let rect = Rect::from_center_size(center, size);
            let is_pressed = pressed(button);
            if is_pressed {
                painter.rect_filled(
                    rect.translate(Vec2::new(0.0, 5.0)),
                    CornerRadius::same(16),
                    alpha(self.theme.accent, 90),
                );
            }
            painter.rect_filled(
                rect,
                CornerRadius::same(16),
                if is_pressed {
                    self.theme.accent
                } else {
                    alpha(self.theme.ink, 22)
                },
            );
            painter.rect_stroke(
                rect,
                CornerRadius::same(16),
                Stroke::new(
                    1.0_f32,
                    alpha(self.theme.ink, if is_pressed { 0 } else { 52 }),
                ),
                egui::StrokeKind::Inside,
            );
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                label,
                semibold(type_scale::BODY),
                if is_pressed {
                    self.theme.on_accent
                } else {
                    self.theme.ink
                },
            );
        };
        let left = area.left();
        let right = area.right();
        let top = area.top();
        // Плечи: LT над LB слева, RT над RB справа.
        chip(
            Pos2::new(left + 150.0, top + 52.0),
            Vec2::new(190.0, 54.0),
            Button::LeftTrigger2,
            button_label(kind, Button::LeftTrigger2),
        );
        chip(
            Pos2::new(left + 150.0, top + 122.0),
            Vec2::new(190.0, 54.0),
            Button::LeftTrigger,
            button_label(kind, Button::LeftTrigger),
        );
        chip(
            Pos2::new(right - 150.0, top + 52.0),
            Vec2::new(190.0, 54.0),
            Button::RightTrigger2,
            button_label(kind, Button::RightTrigger2),
        );
        chip(
            Pos2::new(right - 150.0, top + 122.0),
            Vec2::new(190.0, 54.0),
            Button::RightTrigger,
            button_label(kind, Button::RightTrigger),
        );
        // Триггеры процентами под плечами.
        for (x, label, value) in [
            (left + 150.0, "LT", self.pads.triggers.0),
            (right - 150.0, "RT", self.pads.triggers.1),
        ] {
            painter.text(
                Pos2::new(x, top + 168.0),
                Align2::CENTER_CENTER,
                format!("{label} {}", format_percent(value)),
                tabular(type_scale::BODY_SMALL),
                self.theme.muted,
            );
        }
        // Крестовина слева крестом.
        let dpad = Pos2::new(left + 210.0, top + height * 0.52);
        for (dx, dy, button, arrow) in [
            (0.0, -62.0, Button::DPadUp, "↑"),
            (0.0, 62.0, Button::DPadDown, "↓"),
            (-62.0, 0.0, Button::DPadLeft, "←"),
            (62.0, 0.0, Button::DPadRight, "→"),
        ] {
            chip(dpad + Vec2::new(dx, dy), Vec2::splat(58.0), button, arrow);
        }
        painter.circle_filled(dpad, 26.0, alpha(self.theme.ink, 18));
        // ABXY ромбом справа: Y сверху, X слева, B справа, A снизу.
        let face = Pos2::new(right - 210.0, top + height * 0.52);
        for (dx, dy, button) in [
            (0.0, -66.0, Button::North),
            (-66.0, 0.0, Button::West),
            (66.0, 0.0, Button::East),
            (0.0, 66.0, Button::South),
        ] {
            let center = face + Vec2::new(dx, dy);
            if pressed(button) {
                painter.circle_filled(center, 36.0, alpha(self.theme.accent, 110));
            }
            painter.circle_filled(
                center,
                31.0,
                if pressed(button) {
                    self.theme.accent
                } else {
                    alpha(self.theme.ink, 22)
                },
            );
            draw_button_badge(
                &painter,
                center,
                24.0,
                kind,
                Some(button),
                button_label(kind, button),
                self.theme,
            );
        }
        // View / Guide / Menu по центру.
        for (dx, button) in [
            (-150.0, Button::Select),
            (0.0, Button::Mode),
            (150.0, Button::Start),
        ] {
            chip(
                Pos2::new(area.center().x + dx, top + height * 0.40),
                Vec2::new(128.0, 52.0),
                button,
                button_label(kind, button),
            );
        }
        // Стики внизу слева и справа: круг, точка, L3/R3, подпись.
        let lang = self.lang();
        for (center, value, raw, thumb, title) in [
            (
                Pos2::new(left + 230.0, area.bottom() - 118.0),
                self.pads.left_stick,
                self.pads.raw_left_stick,
                Button::LeftThumb,
                self.t("stick_left"),
            ),
            (
                Pos2::new(right - 230.0, area.bottom() - 118.0),
                self.pads.right_stick,
                self.pads.raw_right_stick,
                Button::RightThumb,
                self.t("stick_right"),
            ),
        ] {
            let radius = 74.0;
            painter.circle_filled(center, radius, alpha(self.theme.ink, 16));
            painter.circle_stroke(
                center,
                radius,
                Stroke::new(
                    if pressed(thumb) { 3.0_f32 } else { 1.2_f32 },
                    if pressed(thumb) {
                        self.theme.accent
                    } else {
                        alpha(self.theme.ink, 70)
                    },
                ),
            );
            let dz = self.lib.settings().deadzone;
            painter.circle_filled(
                center,
                radius * dz.clamp(0.0, 1.0),
                alpha(self.theme.accent, 30),
            );
            painter.circle_stroke(
                center,
                radius * dz.clamp(0.0, 1.0),
                Stroke::new(2.5_f32, alpha(self.theme.accent, 220)),
            );
            // Сырое значение — бледная точка: калибровка центра
            // не должна прятать дрейф стика от тестера.
            if (raw.0 - value.0).abs() > 0.01 || (raw.1 - value.1).abs() > 0.01 {
                let raw_dot = Pos2::new(
                    center.x + raw.0.clamp(-1.0, 1.0) * radius,
                    center.y - raw.1.clamp(-1.0, 1.0) * radius,
                );
                painter.circle_filled(raw_dot, 8.0, alpha(self.theme.ink, 70));
            }
            let dot = Pos2::new(
                center.x + value.0.clamp(-1.0, 1.0) * radius,
                center.y - value.1.clamp(-1.0, 1.0) * radius,
            );
            painter.circle_filled(dot, 17.0, alpha(self.theme.ink, 60));
            painter.circle_filled(dot, 13.0, self.theme.surface2);
            painter.text(
                dot,
                Align2::CENTER_CENTER,
                button_label(kind, thumb),
                semibold(type_scale::MICRO),
                self.theme.ink,
            );
            painter.text(
                Pos2::new(center.x, center.y + radius + 20.0),
                Align2::CENTER_CENTER,
                format!("{title} · {}", format_stick(lang, value, dz)),
                font(type_scale::BODY_SMALL),
                self.theme.muted,
            );
        }
    }

    pub(super) fn settings_remap(&mut self, ui: &mut egui::Ui, action: &str) {
        let label = tr(self.lang(), action_label_key(action));
        ui.add_space(50.0);
        ui.vertical_centered(|ui| {
            ui.label(
                egui::RichText::new(self.tf("remap_action", &[("action", label)]))
                    .font(extrabold(type_scale::HEADING))
                    .color(self.theme.ink),
            );
            ui.add_space(14.0);
            ui.label(
                egui::RichText::new(self.t("remap_press"))
                    .size(type_scale::BODY)
                    .color(self.theme.muted),
            );
            ui.add_space(10.0);
            ui.label(
                egui::RichText::new(self.t("remap_note2"))
                    .size(type_scale::CAPTION)
                    .color(self.theme.muted),
            );
            if let Some(error) = &self.remap_error {
                ui.add_space(16.0);
                ui.label(
                    egui::RichText::new(error.clone())
                        .size(type_scale::BODY_SMALL)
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
            format!("{}: {}", self.t("diag_version_label"), diag.version),
            self.tf(
                "diag_profile",
                &[
                    ("name", &profile.name),
                    ("id", &profile.id),
                    ("games", &profile_stats.games.to_string()),
                    (
                        "hours",
                        &format_hours_value(self.lang(), profile_stats.hours()),
                    ),
                    ("launches", &profile_stats.total_launches.to_string()),
                    ("genre", &genre),
                ],
            ),
            format!(
                "{}: {}",
                self.t("diag_data_folder"),
                diag.config_dir.display()
            ),
            format!(
                "{}: {}",
                self.t("diag_profiles_file"),
                diag.profiles_path.display()
            ),
            format!("{}: {}", self.t("diag_log"), diag.log_path.display()),
            format!(
                "{}: {}",
                self.t("diag_crash_log"),
                diag.crash_log_path.display()
            ),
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
            format_size_mb(self.lang(), self.lib.settings().art_cache_limit_mb)
        };
        lines.push(self.tf(
            "diag_cache",
            &[
                (
                    "size",
                    &format_size_or_empty(self.lang(), crate::cache::art_cache_size()),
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
        if self.pads.name.is_none() {
            lines.push(self.t("diag_pad_hint").to_string());
        }
        {
            // «Кнопка PS»: вооружён ли фоновый возврат, какая игра
            // и когда последний раз срабатывал — чтобы по этой
            // строке и playdeck.log было видно, где цепочка рвётся.
            let status = self.home_watcher.status();
            let fired = match status.last_fired {
                Some(at) => self.tf(
                    "diag_home_ago",
                    &[("secs", &at.elapsed().as_secs().to_string())],
                ),
                None => self.t("diag_home_never").to_string(),
            };
            let state = if status.armed {
                let game = self
                    .home_armed_game
                    .as_ref()
                    .map(|(_, title, _)| title.clone())
                    .unwrap_or_else(|| "—".to_string());
                self.tf(
                    "diag_home_armed",
                    &[
                        ("combo", status.combo.map(|c| c.code()).unwrap_or("—")),
                        ("game", &game),
                        ("pads", &status.pads.to_string()),
                        ("fired", &fired),
                    ],
                )
            } else {
                self.tf("diag_home_disarmed", &[("fired", &fired)])
            };
            lines.push(self.tf("diag_home_return", &[("state", &state)]));
        }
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
        lines.push(format!(
            "{}: {}",
            self.t("diag_perf_label"),
            self.perf.summary_line()
        ));
        lines.push(self.tf("diag_repaint", &[("mode", self.repaint_mode.label())]));
        // Сколько игр нашёл последний скан по каждому источнику:
        // «игра из Epic не появилась» проверяется этой строкой.
        lines.push(match self.scan.last_summary() {
            Some(summary) => self.tf("diag_scan", &[("summary", summary)]),
            None => self.t("diag_scan_none").to_string(),
        });
        lines.push(String::new());
        lines.push(self.t("diag_recent_errors").to_string());
        if diag.recent_errors.is_empty() {
            lines.push(self.t("diag_no_errors").to_string());
        } else {
            lines.extend(
                diag.recent_errors
                    .iter()
                    .map(|e| format!("  {}", humanize_log_line(e))),
            );
        }
        lines
    }

    pub(super) fn settings_diagnostics(&mut self, ui: &mut egui::Ui) {
        // Сначала человеческое предупреждение: это экран для
        // поддержки, сырые пути и логи — ниже, отдельной панелью.
        egui::Frame::NONE
            .fill(alpha(self.theme.warning, 26))
            .corner_radius(CornerRadius::same(18))
            .inner_margin(egui::Margin::same(20))
            .stroke(Stroke::new(1.0_f32, alpha(self.theme.warning, 110)))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(format!("⚠  {}", self.t("diag_warning_title")))
                        .font(semibold(type_scale::SUBHEADING))
                        .color(self.theme.ink),
                );
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(self.t("diag_warning_sub"))
                        .size(type_scale::BODY)
                        .color(self.theme.muted),
                );
            });
        ui.add_space(18.0);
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
        let height = (ui.available_height() - 8.0).max(200.0);
        egui::Frame::NONE
            .fill(alpha(self.theme.ink, 12))
            .corner_radius(CornerRadius::same(18))
            .inner_margin(egui::Margin::same(20))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(height - 40.0)
                    .show(ui, |ui| {
                        for line in &lines {
                            ui.label(
                                egui::RichText::new(line)
                                    .font(tabular(type_scale::BODY_SMALL))
                                    .color(self.theme.muted),
                            );
                        }
                    });
            });
    }

    pub(super) fn draw_browser_form(&mut self, ctx: &egui::Context) {
        let screen = ctx.screen_rect();
        // Полноэкранная сцена, как остальные экраны пакета C.
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Background,
            egui::Id::new("form_dim"),
        ));
        painter.rect_filled(screen, CornerRadius::ZERO, self.theme.bg);
        self.draw_overlay_backdrop(&painter, screen, ScreenKind::Dialog, 205);

        egui::Window::new(self.t("form_browser_title"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                egui::Frame::NONE
                    .fill(self.theme.surface)
                    .corner_radius(CornerRadius::same(26))
                    .inner_margin(egui::Margin::same(34))
                    .stroke(Stroke::new(1.0_f32, alpha(self.theme.ink, 44))),
            )
            .show(ctx, |ui| {
                ui.set_width(620.0);
                ui.label(
                    egui::RichText::new(self.t("form_browser_title"))
                        .font(extrabold(type_scale::TITLE_SMALL))
                        .color(self.theme.ink),
                );
                ui.add_space(18.0);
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
                        if url.is_empty() {
                            self.toast_error(self.t("form_url_empty"));
                            self.feedback_error();
                        } else {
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
                                Err(e) => self.toast_backend_error(&e),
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

/// Строка лога «[unix] LEVEL текст» -> «[27.12 20:41:03] LEVEL текст»
/// только для показа в диагностике; формат файла лога не меняется.
fn humanize_log_line(line: &str) -> String {
    use chrono::TimeZone as _;
    let Some(rest) = line.strip_prefix('[') else {
        return line.to_string();
    };
    let Some((stamp, tail)) = rest.split_once(']') else {
        return line.to_string();
    };
    let Ok(unix) = stamp.trim().parse::<i64>() else {
        return line.to_string();
    };
    match chrono::Local.timestamp_opt(unix, 0).single() {
        Some(at) => format!("[{}]{}", at.format("%d.%m %H:%M:%S"), tail),
        None => line.to_string(),
    }
}
