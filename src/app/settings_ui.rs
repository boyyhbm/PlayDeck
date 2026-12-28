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
                                        // Фиксированная зона описания:
                                        // строки не прыгают при фокусе.
                                        self.settings_description_zone(ui, list_w);
                                        let scroll_h = (body_h - 62.0 - 68.0).max(160.0);
                                        self.settings_list_scrolled(ui, ctx, list_w, scroll_h);
                                    });
                                });
                            }
                            SettingsMode::Rows => self.settings_library_rows(ui),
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

    /// Фиксированная зона описания фокусного пункта под поиском:
    /// описание всегда в одном месте, список под ним не прыгает.
    fn settings_description_zone(&mut self, ui: &mut egui::Ui, list_w: f32) {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(list_w, 56.0), Sense::hover());
        let painter = ui.painter().clone();
        painter.rect_filled(rect, CornerRadius::same(14), alpha(self.theme.ink, 10));
        painter.rect_stroke(
            rect,
            CornerRadius::same(14),
            Stroke::new(1.0_f32, self.theme.border),
            egui::StrokeKind::Inside,
        );
        let rows = self.settings_rows();
        let text = if self.settings_focus_sections && self.settings_query.is_empty() {
            self.t("settings_sections_hint").to_string()
        } else if let Some(row) = rows.get(self.settings_focus) {
            self.t(Self::settings_row_description(*row)).to_string()
        } else {
            String::new()
        };
        let galley = painter.layout(
            text,
            font(type_scale::CAPTION),
            self.theme.muted,
            list_w - 40.0,
        );
        let lines = galley.rows.len().min(2);
        let height = galley.size().y / galley.rows.len().max(1) as f32 * lines as f32;
        let clip = painter.with_clip_rect(Rect::from_min_size(
            Pos2::new(rect.left() + 20.0, rect.center().y - height / 2.0),
            Vec2::new(list_w - 40.0, height + 4.0),
        ));
        clip.galley(
            Pos2::new(rect.left() + 20.0, rect.center().y - height / 2.0),
            galley,
            self.theme.muted,
        );
        ui.add_space(12.0);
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
        // Нижняя полоса зарезервирована под «листай ниже»:
        // плашка не перекрывает строку настроек.
        let list_h = (scroll_h - 32.0).max(120.0);
        let view = Rect::from_min_size(ui.cursor().min, Vec2::new(list_w, list_h));
        let out = egui::ScrollArea::vertical()
            .max_height(list_h)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                // Справа оставляем желоб под индикатор.
                ui.set_width(list_w - 20.0);
                self.settings_list(ui, ctx);
            });
        let content_h = out.content_size.y;
        if content_h <= list_h + 4.0 {
            return;
        }
        let painter = ui.painter().clone();
        let offset = out.state.offset.y.clamp(0.0, (content_h - list_h).max(0.0));
        // Полоса и ползунок.
        let track = Rect::from_min_size(
            Pos2::new(view.right() - 7.0, view.top() + 4.0),
            Vec2::new(5.0, list_h - 8.0),
        );
        painter.rect_filled(track, CornerRadius::same(3), alpha(self.theme.ink, 30));
        let thumb_h = (list_h * list_h / content_h).max(44.0);
        let thumb_y = track.top() + (track.height() - thumb_h) * offset / (content_h - list_h);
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
        if offset + list_h < content_h - 6.0 {
            fade(&painter, view.bottom(), false);
            painter.text(
                Pos2::new(view.center().x, view.bottom() + 16.0),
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
            if resp.hovered() && self.hover_select() {
                // Ховер сразу переключает раздел, и фокус — на
                // колонке разделов: геймпад/клавиатура после мыши
                // продолжают с этого раздела, а не из списка.
                clicked = Some(section);
                self.settings_focus_sections = true;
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
        // Поиск — кнопка без фокусного слота (открывается
        // Nav::Search/кликом): ховер только подсвечивает.
        let hovered = resp.hovered() && self.hover_highlight();
        painter.rect_filled(
            rect,
            CornerRadius::same(14),
            alpha(self.theme.ink, if hovered { 28 } else { 16 }),
        );
        painter.rect_stroke(
            rect,
            CornerRadius::same(14),
            Stroke::new(
                1.2_f32,
                if !self.settings_query.is_empty() || hovered {
                    self.theme.accent
                } else {
                    alpha(self.theme.ink, 40)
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
                    .font(extrabold(type_scale::TITLE_SMALL))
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
            SettingsMode::Rows => self.t("set_library_rows"),
            SettingsMode::Deadzone => self.t("mode_deadzone"),
            SettingsMode::Tester => self.t("mode_tester"),
            SettingsMode::Remap(_) => self.t("mode_remap"),
            SettingsMode::Diagnostics => self.t("mode_diagnostics"),
            SettingsMode::About => self.t("section_about"),
        };
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(title)
                    .font(extrabold(type_scale::TITLE))
                    .color(self.theme.ink),
            );
            ui.label(
                egui::RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                    .color(self.theme.muted)
                    .size(type_scale::CAPTION),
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
                .size(type_scale::BODY_SMALL),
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
            SettingsMode::Rows => [
                ("confirm", self.t("rows_toggle_hint"), "Enter"),
                ("back", self.t("settings_back_hint"), "Esc"),
            ],
            _ => [
                ("confirm", "—", "Enter"),
                ("back", self.t("settings_back_hint"), "Esc"),
            ],
        };
        // В отдельных режимах Confirm не работает — показываем только Back.
        let show: &[(&str, &str, &str)] =
            if matches!(self.settings_mode, SettingsMode::List | SettingsMode::Rows) {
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
                .layout_no_wrap(
                    label.to_string(),
                    font(type_scale::CAPTION),
                    self.theme.muted,
                )
                .size()
                .x;
            painter.text(
                Pos2::new(x + bw + 9.0, y),
                Align2::LEFT_CENTER,
                *label,
                font(type_scale::CAPTION),
                self.theme.muted,
            );
            x += bw + 9.0 + label_w + 32.0;
        }
        if self.settings_mode == SettingsMode::Rows {
            painter.text(
                Pos2::new(x, y),
                Align2::LEFT_CENTER,
                self.t("rows_move_hint"),
                font(type_scale::CAPTION),
                self.theme.muted,
            );
        }
        if self.settings_mode == SettingsMode::List {
            painter.text(
                Pos2::new(x, y),
                Align2::LEFT_CENTER,
                self.t("settings_nav_hint"),
                font(type_scale::CAPTION),
                self.theme.muted,
            );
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
            // Одинаковая высота всех строк: описание живёт в
            // фиксированной зоне над списком, список не прыгает.
            let height = 56.0;
            let (base_rect, resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
            let rect = if focused {
                base_rect.translate(self.edge_bump_offset())
            } else {
                base_rect
            };
            // Виртуализация: строки вне видимой области списка не
            // рисуем (подписи, ellipsize, формы) — только занимаем
            // место. Фокусная строка со скроллом к ней рисуется
            // всегда, иначе scroll_to_me не сработает.
            if !ui.clip_rect().intersects(base_rect) && !(focused && self.settings_scroll_pending) {
                ui.add_space(6.0);
                continue;
            }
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
            let label_y = rect.center().y;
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
                    semibold(type_scale::BODY),
                    label_color,
                    rect.width() - 260.0,
                ),
                semibold(type_scale::BODY),
                label_color,
            );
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
                    semibold(type_scale::SUBHEADING),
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
            if resp.hovered() && self.hover_select() {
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
}
