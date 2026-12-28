use super::*;

impl PlayDeck {
    /// Диалог подтверждения как на приставке: по умолчанию
    /// «Нет»/«Отмена», навигация геймпадом, клавиатурой и мышью.
    /// Полное удаление — отдельный диалог с планом и удержанием.
    pub(super) fn draw_dialog(&mut self, ctx: &egui::Context, dialog: Dialog) {
        if dialog == Dialog::Uninstall {
            self.draw_uninstall_dialog(ctx);
            return;
        }
        let screen = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("dialog"),
        ));
        // Полноэкранная сцена приставки: непрозрачный фон, живой
        // кадр игры под вуалью, контент по центру с воздухом —
        // не маленькая карточка в пустоте поверх библиотеки.
        painter.rect_filled(screen, CornerRadius::ZERO, self.theme.bg);
        self.draw_overlay_backdrop(&painter, screen, ScreenKind::Dialog, 205);

        let (title, subtitle) = match &dialog {
            Dialog::Power => (
                self.t("power_title").to_string(),
                self.t("power_subtitle").to_string(),
            ),
            Dialog::LaunchConfirm { game_id, reason } => {
                let game = self.lib.library().games.iter().find(|g| &g.id == game_id);
                let (name, target) = game
                    .map(|g| {
                        (
                            g.title.clone(),
                            g.target
                                .clone()
                                .or_else(|| g.launch_uri.clone())
                                .unwrap_or_default(),
                        )
                    })
                    .unwrap_or_default();
                let (title_key, sub_key) = match reason {
                    LaunchConfirmReason::FirstLaunch => {
                        ("dlg_launch_first", "dlg_launch_first_sub")
                    }
                    LaunchConfirmReason::TempFolder => ("dlg_launch_temp", "dlg_launch_temp_sub"),
                };
                (
                    self.tf(title_key, &[("name", &name)]),
                    self.tf(sub_key, &[("target", &target)]),
                )
            }
            Dialog::SelfUpdate => {
                let info = self.updates.info().cloned();
                let (version, hash_note, has_exe) = match &info {
                    Some(info) => (
                        info.latest.clone(),
                        info.hash_will_be_verified(),
                        info.exe_asset().is_some(),
                    ),
                    None => (String::new(), false, false),
                };
                (
                    self.tf("dlg_update_title", &[("v", &version)]),
                    self.t(if !has_exe {
                        "dlg_update_no_exe"
                    } else if hash_note {
                        "dlg_update_hash"
                    } else {
                        "dlg_update_no_hash"
                    })
                    .to_string(),
                )
            }
            Dialog::RestartUpdate => {
                let version = match self.updates.self_update_state() {
                    SelfUpdateState::Installed { version, .. } => version,
                    _ => String::new(),
                };
                (
                    self.tf("dlg_restart_title", &[("v", &version)]),
                    self.t("dlg_restart_sub").to_string(),
                )
            }
            Dialog::Remove => {
                let game = self.lib.library().games.get(self.selected);
                let title = game
                    .map(|g| self.tf("dlg_remove_title", &[("name", &g.title)]))
                    .unwrap_or_else(|| self.t("dlg_remove_game").to_string());
                let subtitle = match game.map(|g| g.source.is_imported()) {
                    Some(true) => self.t("dlg_remove_imported").to_string(),
                    _ => self.t("dlg_remove_local").to_string(),
                };
                (title, subtitle)
            }
            Dialog::ProfileDelete(id) => {
                let name = self
                    .lib
                    .profiles()
                    .iter()
                    .find(|p| &p.id == id)
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                (
                    self.tf("profile_delete_title", &[("name", &name)]),
                    self.t("profile_delete_sub").to_string(),
                )
            }
            Dialog::Confirm {
                title, subtitle, ..
            } => (title.clone(), subtitle.clone()),
            // Полное удаление рисует draw_uninstall_dialog выше;
            // сюда не попадаем, но и паниковать нечем.
            Dialog::Uninstall => (String::new(), String::new()),
        };

        let danger = matches!(dialog, Dialog::Remove | Dialog::ProfileDelete(_))
            || matches!(
                dialog,
                Dialog::Confirm {
                    action: ConfirmAction::DeleteCollection(_)
                        | ConfirmAction::DeleteTag(_)
                        | ConfirmAction::SteamUninstall(_)
                        | ConfirmAction::DeleteApp(_)
                        | ConfirmAction::CloseGame { .. },
                    ..
                }
            );
        let progress = self.transition_progress(ScreenKind::Dialog);
        let slide = (1.0 - progress) * 36.0;
        let content_w = 920.0_f32.min(screen.width() - 96.0).max(520.0);
        let cx = screen.center().x;
        let mut y = screen.center().y - 230.0 + slide;
        if dialog == Dialog::Power {
            let center = Pos2::new(cx, y + 52.0);
            painter.circle_filled(center, 52.0, alpha(self.theme.danger, 36));
            painter.circle_stroke(
                center,
                52.0,
                Stroke::new(1.5_f32, alpha(self.theme.danger, 170)),
            );
            draw_power_glyph(&painter, center, 23.0, self.theme.danger);
            y += 140.0;
        }
        painter.text(
            Pos2::new(cx, y + 30.0),
            Align2::CENTER_CENTER,
            ellipsize(
                &painter,
                &title,
                extrabold(type_scale::HERO_SMALL),
                self.theme.ink,
                content_w,
            ),
            extrabold(type_scale::HERO_SMALL),
            if danger {
                self.theme.danger
            } else {
                self.theme.ink
            },
        );
        let mut sub_job = egui::text::LayoutJob::simple(
            subtitle,
            font(type_scale::SUBHEADING),
            self.theme.muted,
            content_w - 60.0,
        );
        sub_job.halign = egui::Align::Center;
        let galley = painter.fonts(|fonts| fonts.layout_job(sub_job));
        let sub_h = galley.size().y;
        // LayoutJob с halign::Center: позиция galley — центр
        // области, подзаголовок строго по центру диалога.
        painter.galley(Pos2::new(cx, y + 76.0), galley, self.theme.muted);
        // Кнопки ниже подзаголовка, с воздухом; подсказка под ними.
        let card = Rect::from_min_size(
            Pos2::new(cx - content_w / 2.0, y + 76.0 + sub_h + 56.0),
            Vec2::new(content_w, 170.0),
        );
        self.draw_dialog_buttons(ctx, &painter, card, self.t("yes"), self.t("no"), danger);

        // Подсказка под кнопками.
        let hint_y = card.top() + 116.0;
        draw_button_badge(
            &painter,
            Pos2::new(card.center().x - 92.0, hint_y),
            11.0,
            self.pads.kind,
            bound_button(self.lib.settings(), "back"),
            "Esc",
            self.theme,
        );
        painter.text(
            Pos2::new(card.center().x - 72.0, hint_y),
            Align2::LEFT_CENTER,
            self.t("cancel_hint"),
            font(type_scale::CAPTION),
            self.theme.muted,
        );
    }

    /// Кнопки Да/Нет (или Удалить/Отмена): фокус, мышь, бейдж.
    fn draw_dialog_buttons(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        card: Rect,
        yes_label: &str,
        no_label: &str,
        danger_yes: bool,
    ) {
        let btn_y = card.top() + 36.0;
        for (yes, label, cx) in [
            (true, yes_label, card.center().x - 162.0),
            (false, no_label, card.center().x + 162.0),
        ] {
            let btn = Rect::from_center_size(Pos2::new(cx, btn_y), Vec2::new(300.0, 68.0));
            let focused = self.dialog_yes == yes;
            let (hovered, clicked) = ctx.input(|i| {
                let hovered = i
                    .pointer
                    .latest_pos()
                    .map(|pos| btn.contains(pos))
                    .unwrap_or(false);
                (hovered, hovered && i.pointer.primary_clicked())
            });
            if hovered && self.hover_select() {
                self.dialog_yes = yes;
            }
            if focused {
                // Подъём тенью + единое акцентное кольцо 2 px.
                painter.rect_filled(
                    btn.translate(Vec2::new(0.0, 6.0)),
                    CornerRadius::same(34),
                    alpha(Color32::BLACK, 110),
                );
                focus_ring(painter, btn, 34, self.theme);
            }
            painter.rect_filled(
                btn,
                CornerRadius::same(34),
                if focused && yes && danger_yes {
                    self.theme.danger
                } else if focused {
                    self.theme.focus_fill
                } else {
                    alpha(self.theme.ink, 26)
                },
            );
            painter.text(
                btn.center() + Vec2::new(-14.0, 0.0),
                Align2::CENTER_CENTER,
                label,
                semibold(type_scale::BODY),
                if focused && yes && danger_yes {
                    Color32::WHITE
                } else if focused {
                    self.theme.on_focus
                } else {
                    self.theme.ink
                },
            );
            if focused {
                draw_button_badge_styled(
                    painter,
                    Pos2::new(btn.right() - 42.0, btn.center().y),
                    14.0,
                    self.pads.kind,
                    bound_button(self.lib.settings(), "confirm"),
                    "Enter",
                    true,
                    self.theme,
                );
            }
            if clicked {
                self.dialog_yes = yes;
                self.handle_nav(Nav::Confirm, ctx);
            }
        }
    }

    /// Полное удаление: явный список удаляемого из плана, по
    /// умолчанию «Отмена», подтверждение удержанием 1.2 с с
    /// прогрессом — случайное нажатие ничего не удаляет.
    fn draw_uninstall_dialog(&mut self, ctx: &egui::Context) {
        let screen = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("uninstall_dialog"),
        ));
        // Полноэкранная сцена: непрозрачный фон + вуаль, план по
        // центру читаемыми строками «что» / «где» в две линии.
        painter.rect_filled(screen, CornerRadius::ZERO, self.theme.bg);
        self.draw_overlay_backdrop(&painter, screen, ScreenKind::Dialog, 215);
        let items: Vec<(String, String)> = self
            .uninstall_plan
            .as_ref()
            .map(|plan| {
                plan.items
                    .iter()
                    .map(|item| {
                        let key = match item.kind {
                            crate::uninstall::PlanKind::DataDir => "uninstall_data",
                            crate::uninstall::PlanKind::InstallDir => "uninstall_install",
                            crate::uninstall::PlanKind::InstallerDir => "uninstall_installer",
                            crate::uninstall::PlanKind::Shortcut => "uninstall_shortcut",
                            crate::uninstall::PlanKind::AutostartFile => "uninstall_autostart",
                            crate::uninstall::PlanKind::Registry => "uninstall_registry",
                            crate::uninstall::PlanKind::CurrentExe => "uninstall_exe",
                        };
                        let line = self.tf(key, &[("path", &item.target)]);
                        // «Что удаляем: /путь» -> заголовок и путь отдельно.
                        match line.rsplit_once(": ") {
                            Some((head, path)) => (head.to_string(), path.to_string()),
                            None => (line, String::new()),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        let progress = self.transition_progress(ScreenKind::Dialog);
        let slide = (1.0 - progress) * 36.0;
        let content_w = 1040.0_f32.min(screen.width() - 96.0).max(560.0);
        let cx = screen.center().x;
        let row_h = 56.0;
        let panel_h = 64.0 + items.len() as f32 * row_h + 76.0;
        let total_h = 92.0 + panel_h + 190.0;
        let top = (screen.center().y - total_h / 2.0 + slide).max(screen.top() + 32.0);
        painter.text(
            Pos2::new(cx, top + 30.0),
            Align2::CENTER_CENTER,
            self.t("uninstall_title"),
            extrabold(type_scale::HERO_SMALL),
            self.theme.danger,
        );
        // Панель плана.
        let panel = Rect::from_min_size(
            Pos2::new(cx - content_w / 2.0, top + 92.0),
            Vec2::new(content_w, panel_h),
        );
        painter.rect_filled(
            panel.translate(Vec2::new(0.0, 12.0)),
            CornerRadius::same(26),
            alpha(Color32::BLACK, 130),
        );
        painter.rect_filled(
            panel,
            CornerRadius::same(26),
            alpha(self.theme.surface, 235),
        );
        painter.rect_stroke(
            panel,
            CornerRadius::same(26),
            Stroke::new(1.5_f32, alpha(self.theme.danger, 160)),
            egui::StrokeKind::Inside,
        );
        painter.text(
            Pos2::new(panel.left() + 36.0, panel.top() + 34.0),
            Align2::LEFT_CENTER,
            self.t("uninstall_intro"),
            semibold(type_scale::SUBHEADING),
            self.theme.ink,
        );
        let mut y = panel.top() + 64.0;
        for (head, path) in &items {
            painter.circle_filled(
                Pos2::new(panel.left() + 44.0, y + 16.0),
                4.0,
                self.theme.danger,
            );
            painter.text(
                Pos2::new(panel.left() + 64.0, y + 16.0),
                Align2::LEFT_CENTER,
                ellipsize(
                    &painter,
                    head,
                    semibold(type_scale::BODY),
                    self.theme.ink,
                    panel.width() - 100.0,
                ),
                semibold(type_scale::BODY),
                self.theme.ink,
            );
            if !path.is_empty() {
                painter.text(
                    Pos2::new(panel.left() + 64.0, y + 40.0),
                    Align2::LEFT_CENTER,
                    ellipsize(
                        &painter,
                        path,
                        tabular(type_scale::CAPTION),
                        self.theme.muted,
                        panel.width() - 100.0,
                    ),
                    tabular(type_scale::CAPTION),
                    self.theme.muted,
                );
            }
            y += row_h;
        }
        let note = painter.layout(
            self.t("uninstall_deferred").to_string(),
            font(type_scale::BODY_SMALL),
            self.theme.muted,
            panel.width() - 72.0,
        );
        painter.galley(
            Pos2::new(panel.left() + 36.0, y + 10.0),
            note,
            self.theme.muted,
        );

        // Кнопки: «Удалить всё» слева, «Отмена» справа и по умолчанию.
        // Удержание подтверждения 1.2 с сохраняется (update.rs).
        let card = Rect::from_min_size(
            Pos2::new(cx - content_w / 2.0, panel.bottom() + 36.0),
            Vec2::new(content_w, 170.0),
        );
        self.draw_dialog_buttons(
            ctx,
            &painter,
            card,
            self.t("uninstall_confirm"),
            self.t("form_cancel"),
            true,
        );
        // Прогресс удержания под кнопкой удаления + подсказка.
        if self.dialog_yes {
            let held = self
                .uninstall_hold_since
                .map(|since| (since.elapsed().as_secs_f32() / 1.2).clamp(0.0, 1.0))
                .unwrap_or(0.0);
            let bar = Rect::from_center_size(
                Pos2::new(card.center().x - 162.0, card.top() + 92.0),
                Vec2::new(300.0, 8.0),
            );
            painter.rect_filled(bar, CornerRadius::same(4), alpha(self.theme.ink, 36));
            painter.rect_filled(
                Rect::from_min_size(bar.min, Vec2::new(bar.width() * held, 8.0)),
                CornerRadius::same(4),
                self.theme.danger,
            );
            painter.text(
                Pos2::new(card.center().x, card.top() + 128.0),
                Align2::CENTER_CENTER,
                self.t(match self.lib.settings().hold_mode.as_str() {
                    "double" => "uninstall_double_hint",
                    "confirm" => "uninstall_confirm_hint",
                    _ => "uninstall_hold_hint",
                }),
                font(type_scale::CAPTION),
                self.theme.muted,
            );
        }
    }
}

/// Значок питания: дуга с разрывом сверху и вертикальная черта.
pub(super) fn draw_power_glyph(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    let stroke = Stroke::new((radius * 0.22).max(2.0), color);
    let steps = 28;
    let mut prev: Option<Pos2> = None;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let ang = (-50.0 + t * 280.0).to_radians();
        let pos = Pos2::new(center.x + radius * ang.cos(), center.y + radius * ang.sin());
        if let Some(prev) = prev {
            painter.line_segment([prev, pos], stroke);
        }
        prev = Some(pos);
    }
    painter.line_segment(
        [
            Pos2::new(center.x, center.y - radius * 1.25),
            Pos2::new(center.x, center.y - radius * 0.15),
        ],
        stroke,
    );
}
