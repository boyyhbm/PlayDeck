use super::*;

impl PlayDeck {
    // вверх/вниз — фокус, влево/вправо — переключатели, Confirm — действие,
    // Back — закрыть. Проверка мёртвых зон, тестер и переназначение —
    // отдельные режимы с явным входом и выходом кнопкой «назад».

    /// Настройки — полноэкранный экран приставки, а не модалка
    /// поверх библиотеки: непрозрачный фон на весь экран, контент
    /// колонкой по центру (на ultrawide не растягивается по краям),
    /// разделы слева не сжимаются на маленьком экране.
    pub(super) fn draw_settings(&mut self, ctx: &egui::Context) {
        let screen = ctx.screen_rect();
        // Фон — Background, контент-Area — Middle: иначе слой фона
        // перекрывает контент (порядок внутри одного Order не задан).
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Background,
            egui::Id::new("settings_screen_bg"),
        ));
        // Непрозрачная подложка: ряды библиотеки не просвечивают.
        painter.rect_filled(screen, CornerRadius::ZERO, self.theme.bg);
        // Живой фон игры под сильной вуалью — сцена, а не чёрный экран.
        self.draw_overlay_backdrop(&painter, screen, ScreenKind::Settings, 218);
        // Мягкое акцентное свечение сверху, как на главном экране.
        radial_glow(
            &painter,
            Pos2::new(screen.center().x, screen.top() - screen.height() * 0.35),
            screen.width() * 0.55,
            self.theme.accent,
            40,
        );

        let progress = self.transition_progress(ScreenKind::Settings);
        let slide = (1.0 - progress) * 36.0;
        let content_w = 1280.0_f32.min(screen.width() - 96.0).max(620.0);
        let content = Rect::from_min_size(
            Pos2::new(
                screen.center().x - content_w / 2.0,
                screen.top() + 40.0 + slide,
            ),
            Vec2::new(content_w, (screen.height() - 80.0).max(420.0)),
        );
        egui::Area::new(egui::Id::new("settings_screen"))
            .order(egui::Order::Middle)
            .fixed_pos(content.min)
            .show(ctx, |ui| {
                ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
                    self.settings_header(ui);
                    let body_h = (content.height() - 118.0 - 54.0).max(240.0);
                    let body = Rect::from_min_size(ui.cursor().min, Vec2::new(content_w, body_h));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                        match self.settings_mode.clone() {
                            SettingsMode::List => {
                                // Разделы не сжимаем: на узком экране
                                // колонка уже, но подпись влезает
                                // («Внешний вид и доступность»).
                                let sections_w = if content_w < 1060.0 { 244.0 } else { 296.0 };
                                let list_w = content_w - sections_w - 28.0;
                                ui.horizontal_top(|ui| {
                                    ui.vertical(|ui| {
                                        ui.set_width(sections_w);
                                        self.settings_sections(ui, sections_w);
                                    });
                                    ui.add_space(28.0);
                                    ui.vertical(|ui| {
                                        ui.set_width(list_w);
                                        self.settings_search_bar(ui);
                                        let scroll_h = (body_h - 62.0).max(180.0);
                                        self.settings_list_scrolled(ui, ctx, list_w, scroll_h);
                                    });
                                });
                            }
                            SettingsMode::Deadzone => self.settings_deadzone(ui),
                            SettingsMode::Tester => self.settings_tester(ui),
                            SettingsMode::Remap(action) => self.settings_remap(ui, &action),
                            SettingsMode::Diagnostics => self.settings_diagnostics(ui),
                            SettingsMode::About => self.settings_about(ui, ctx),
                        }
                    });
                    self.settings_footer(ui);
                });
            });
    }

    /// Список настроек с видимым индикатором прокрутки: полоса с
    /// ползунком справа, затухание и стрелка «листай ниже», когда
    /// внизу ещё есть пункты.
    fn settings_list_scrolled(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        list_w: f32,
        scroll_h: f32,
    ) {
        let view = Rect::from_min_size(ui.cursor().min, Vec2::new(list_w, scroll_h));
        let out = egui::ScrollArea::vertical()
            .max_height(scroll_h)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                // Справа оставляем желоб под индикатор.
                ui.set_width(list_w - 20.0);
                self.settings_list(ui, ctx);
            });
        let content_h = out.content_size.y;
        if content_h <= scroll_h + 4.0 {
            return;
        }
        let painter = ui.painter().clone();
        let offset = out
            .state
            .offset
            .y
            .clamp(0.0, (content_h - scroll_h).max(0.0));
        // Полоса и ползунок.
        let track = Rect::from_min_size(
            Pos2::new(view.right() - 7.0, view.top() + 4.0),
            Vec2::new(5.0, scroll_h - 8.0),
        );
        painter.rect_filled(track, CornerRadius::same(3), alpha(self.theme.ink, 30));
        let thumb_h = (scroll_h * scroll_h / content_h).max(44.0);
        let thumb_y = track.top() + (track.height() - thumb_h) * offset / (content_h - scroll_h);
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(track.left(), thumb_y), Vec2::new(5.0, thumb_h)),
            CornerRadius::same(3),
            alpha(self.theme.accent, 220),
        );
        // Затухание краёв + подсказка, что список продолжается.
        let fade = |painter: &egui::Painter, top: f32, down: bool| {
            for i in 0..10 {
                let f = i as f32 / 10.0;
                let y = if down {
                    top + f * 44.0
                } else {
                    top - f * 44.0 - 4.4
                };
                painter.rect_filled(
                    Rect::from_min_size(Pos2::new(view.left(), y), Vec2::new(list_w - 16.0, 4.4)),
                    CornerRadius::ZERO,
                    alpha(self.theme.bg, ((1.0 - f) * 190.0) as u8),
                );
            }
        };
        if offset > 6.0 {
            fade(&painter, view.top(), true);
        }
        if offset + scroll_h < content_h - 6.0 {
            fade(&painter, view.bottom(), false);
            painter.text(
                Pos2::new(view.center().x, view.bottom() - 14.0),
                Align2::CENTER_CENTER,
                format!("{}  ↓", self.t("settings_scroll_more")),
                semibold(type_scale::CAPTION),
                self.theme.muted,
            );
        }
    }

    /// Колонка разделов слева: фокус геймпадом (влево из списка /
    /// LT-RT / Tab), мышью — клик.
    fn settings_sections(&mut self, ui: &mut egui::Ui, width: f32) {
        let mut clicked: Option<SettingsSection> = None;
        for section in SettingsSection::ALL {
            let active = section == self.settings_section && self.settings_query.is_empty();
            let focused = self.settings_focus_sections && section == self.settings_section;
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 56.0), Sense::click());
            let painter = ui.painter().clone();
            if active {
                painter.rect_filled(rect, CornerRadius::same(16), alpha(self.theme.accent, 52));
            }
            if focused {
                focus_ring(&painter, rect, 16, self.theme);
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
                ellipsize(
                    &painter,
                    self.t(section.title_key()),
                    semibold(type_scale::BODY_SMALL),
                    self.theme.ink,
                    width - 32.0,
                ),
                semibold(type_scale::BODY_SMALL),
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
                    .font(extrabold(40.0))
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

    /// Значение булевой настройки, если строка — переключатель.
    fn settings_row_bool(&self, row: SettingsRow) -> Option<bool> {
        let settings = self.lib.settings();
        Some(match row {
            SettingsRow::Fullscreen => settings.fullscreen,
            SettingsRow::Autostart => settings.autostart,
            SettingsRow::Kiosk => settings.kiosk,
            SettingsRow::BootAnimation => settings.boot_animation,
            SettingsRow::ReduceMotion => settings.reduce_motion,
            SettingsRow::Sound => settings.sound,
            SettingsRow::Vibration => settings.vibration,
            SettingsRow::Ambient => settings.ambient,
            SettingsRow::InvertStickX => settings.invert_stick_x,
            SettingsRow::InvertStickY => settings.invert_stick_y,
            _ => return None,
        })
    }

    /// Настоящий переключатель: пилюля с knob вместо текста
    /// «Включено/Выключено». Включено — акцентная заливка, knob
    /// справа; выключено — приглушённая, knob слева.
    fn draw_toggle(&self, painter: &egui::Painter, right: f32, center_y: f32, on: bool) {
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
                focus_ring(&painter, rect, 16, self.theme);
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
            } else if let Some(on) = self.settings_row_bool(*row) {
                self.draw_toggle(&painter, rect.right() - 20.0, label_y, on);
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
                .size(type_scale::BODY),
        );
        ui.add_space(28.0);
        let lang = self.lang();
        let dz = self.lib.settings().deadzone;
        ui.horizontal(|ui| {
            ui.add_space(40.0);
            stick_visualizer(
                ui,
                lang,
                self.t("stick_left"),
                self.pads.left_stick,
                dz,
                self.theme,
                250.0,
            );
            ui.add_space(64.0);
            stick_visualizer(
                ui,
                lang,
                self.t("stick_right"),
                self.pads.right_stick,
                dz,
                self.theme,
                250.0,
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
                        .font(extrabold(52.0))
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
                semibold(17.0),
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
        for (center, value, thumb, title) in [
            (
                Pos2::new(left + 230.0, area.bottom() - 118.0),
                self.pads.left_stick,
                Button::LeftThumb,
                self.t("stick_left"),
            ),
            (
                Pos2::new(right - 230.0, area.bottom() - 118.0),
                self.pads.right_stick,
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
                semibold(11.0),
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
                        .font(extrabold(type_scale::HEADING + 6.0))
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
                                Err(e) => self.toast_error(self.t(&e).to_string()),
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
