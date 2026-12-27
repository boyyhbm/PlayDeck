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
        self.draw_overlay_backdrop(&painter, screen, ScreenKind::Dialog, 185);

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
            Dialog::Uninstall => unreachable!("отдельный диалог выше"),
        };

        let card_h: f32 = match dialog {
            Dialog::Power | Dialog::Remove => 380.0,
            _ => 440.0,
        };
        let card = self.transition_rect(
            ScreenKind::Dialog,
            Rect::from_center_size(
                screen.center(),
                Vec2::new(
                    680.0_f32.min(screen.width() - 48.0),
                    card_h.min(screen.height() - 48.0),
                ),
            ),
        );
        painter.rect_filled(
            card.translate(Vec2::new(0.0, 14.0)),
            CornerRadius::same(28),
            alpha(Color32::BLACK, 150),
        );
        painter.rect_filled(card, CornerRadius::same(28), self.theme.surface);
        painter.rect_stroke(
            card,
            CornerRadius::same(28),
            Stroke::new(1.0_f32, alpha(self.theme.ink, 44)),
            egui::StrokeKind::Inside,
        );

        if dialog == Dialog::Power {
            let center = Pos2::new(card.center().x, card.top() + 78.0);
            painter.circle_filled(center, 38.0, alpha(self.theme.danger, 36));
            painter.circle_stroke(
                center,
                38.0,
                Stroke::new(1.5_f32, alpha(self.theme.danger, 170)),
            );
            draw_power_glyph(&painter, center, 17.0, self.theme.danger);
        }
        painter.text(
            Pos2::new(
                card.center().x,
                card.top() + if dialog == Dialog::Power { 152.0 } else { 84.0 },
            ),
            Align2::CENTER_CENTER,
            ellipsize(
                &painter,
                &title,
                extrabold(type_scale::HEADING + 4.0),
                self.theme.ink,
                card.width() - 80.0,
            ),
            extrabold(type_scale::HEADING + 4.0),
            self.theme.ink,
        );
        let galley = painter.layout(
            subtitle,
            font(type_scale::BODY_SMALL + 1.0),
            self.theme.muted,
            card.width() - 110.0,
        );
        painter.galley(
            Pos2::new(
                card.center().x - galley.size().x / 2.0,
                card.top()
                    + if dialog == Dialog::Power {
                        186.0
                    } else {
                        118.0
                    },
            ),
            galley,
            self.theme.muted,
        );

        self.draw_dialog_buttons(ctx, &painter, card, self.t("yes"), self.t("no"));

        // Подсказка внизу карточки.
        let hint_y = card.bottom() - 32.0;
        draw_button_badge(
            &painter,
            Pos2::new(card.center().x - 118.0, hint_y),
            11.0,
            self.pads.kind,
            bound_button(self.lib.settings(), "back"),
            "Esc",
            self.theme,
        );
        painter.text(
            Pos2::new(card.center().x - 98.0, hint_y),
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
    ) {
        let btn_y = card.bottom() - 86.0;
        for (yes, label, cx) in [
            (true, yes_label, card.center().x - 140.0),
            (false, no_label, card.center().x + 140.0),
        ] {
            let btn = Rect::from_center_size(Pos2::new(cx, btn_y), Vec2::new(244.0, 60.0));
            let focused = self.dialog_yes == yes;
            let (hovered, clicked) = ctx.input(|i| {
                let hovered = i
                    .pointer
                    .latest_pos()
                    .map(|pos| btn.contains(pos))
                    .unwrap_or(false);
                (hovered, hovered && i.pointer.primary_clicked())
            });
            if hovered && self.mouse_moved && self.last_input_kind == InputKind::Mouse {
                self.dialog_yes = yes;
            }
            if focused {
                painter.rect_stroke(
                    btn.expand(3.5),
                    CornerRadius::same(33),
                    Stroke::new(2.5_f32, self.theme.accent),
                    egui::StrokeKind::Outside,
                );
            }
            painter.rect_filled(
                btn,
                CornerRadius::same(30),
                if focused {
                    self.theme.focus_fill
                } else {
                    alpha(self.theme.ink, 26)
                },
            );
            painter.text(
                btn.center() + Vec2::new(-14.0, 0.0),
                Align2::CENTER_CENTER,
                label,
                semibold(19.0),
                if focused {
                    self.theme.on_focus
                } else {
                    self.theme.ink
                },
            );
            if focused {
                draw_button_badge_styled(
                    painter,
                    Pos2::new(btn.right() - 38.0, btn.center().y),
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
        self.draw_overlay_backdrop(&painter, screen, ScreenKind::Dialog, 200);
        let items: Vec<String> = self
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
                        self.tf(key, &[("path", &item.target)])
                    })
                    .collect()
            })
            .unwrap_or_default();
        let card_h = (430.0 + items.len() as f32 * 30.0).min(screen.height() - 48.0);
        let card = self.transition_rect(
            ScreenKind::Dialog,
            Rect::from_center_size(
                screen.center(),
                Vec2::new(860.0_f32.min(screen.width() - 48.0), card_h),
            ),
        );
        painter.rect_filled(
            card.translate(Vec2::new(0.0, 14.0)),
            CornerRadius::same(28),
            alpha(Color32::BLACK, 160),
        );
        painter.rect_filled(card, CornerRadius::same(28), self.theme.surface);
        painter.rect_stroke(
            card,
            CornerRadius::same(28),
            Stroke::new(1.5_f32, alpha(self.theme.danger, 160)),
            egui::StrokeKind::Inside,
        );
        painter.text(
            Pos2::new(card.center().x, card.top() + 56.0),
            Align2::CENTER_CENTER,
            self.t("uninstall_title"),
            extrabold(type_scale::HEADING + 4.0),
            self.theme.danger,
        );
        painter.text(
            Pos2::new(card.left() + 44.0, card.top() + 104.0),
            Align2::LEFT_CENTER,
            self.t("uninstall_intro"),
            semibold(type_scale::BODY),
            self.theme.ink,
        );
        let mut y = card.top() + 140.0;
        for item in &items {
            painter.circle_filled(Pos2::new(card.left() + 54.0, y), 3.5, self.theme.danger);
            painter.text(
                Pos2::new(card.left() + 70.0, y),
                Align2::LEFT_CENTER,
                ellipsize(
                    &painter,
                    item,
                    font(type_scale::BODY_SMALL),
                    self.theme.muted,
                    card.width() - 114.0,
                ),
                font(type_scale::BODY_SMALL),
                self.theme.muted,
            );
            y += 30.0;
        }
        let note = painter.layout(
            self.t("uninstall_deferred").to_string(),
            font(type_scale::CAPTION + 1.0),
            self.theme.muted,
            card.width() - 88.0,
        );
        painter.galley(
            Pos2::new(card.left() + 44.0, y + 8.0),
            note,
            self.theme.muted,
        );

        // Кнопки: «Удалить всё» слева, «Отмена» справа и по умолчанию.
        self.draw_dialog_buttons(
            ctx,
            &painter,
            card,
            self.t("uninstall_confirm"),
            self.t("form_cancel"),
        );
        // Прогресс удержания под кнопкой удаления.
        if self.dialog_yes {
            let held = self
                .uninstall_hold_since
                .map(|since| (since.elapsed().as_secs_f32() / 1.2).clamp(0.0, 1.0))
                .unwrap_or(0.0);
            let bar = Rect::from_center_size(
                Pos2::new(card.center().x - 140.0, card.bottom() - 44.0),
                Vec2::new(244.0, 8.0),
            );
            painter.rect_filled(bar, CornerRadius::same(4), alpha(self.theme.ink, 36));
            painter.rect_filled(
                Rect::from_min_size(bar.min, Vec2::new(bar.width() * held, 8.0)),
                CornerRadius::same(4),
                self.theme.danger,
            );
            painter.text(
                Pos2::new(card.center().x + 140.0, card.bottom() - 44.0),
                Align2::CENTER_CENTER,
                self.t("uninstall_hold"),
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
