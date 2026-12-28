//! Онбординг первого запуска: приветствие, найденные библиотеки,
//! живая проверка геймпада, тема/акцент. Пропускается, повторно
//! показывается из настроек (Общие → «Показать приветствие ещё раз»).

use super::*;

pub(super) const ONBOARDING_STEPS: usize = 5;

impl PlayDeck {
    pub(super) fn open_onboarding(&mut self) {
        self.onboarding = Some(Onboarding { step: 0, focus: 0 });
        let origin = self.screen_rect.center();
        self.start_transition(ScreenKind::Onboarding, origin);
        self.feedback(UiSound::Enter);
    }

    fn finish_onboarding(&mut self) {
        self.onboarding = None;
        self.lib.settings_mut().onboarded = true;
        self.save_settings_now();
        self.start_close_veil();
        self.feedback(UiSound::Confirm);
    }

    /// Кнопки шага: (ключ подписи, действие). Фокус ходит по ним.
    fn onboarding_buttons(&self, step: usize) -> Vec<(&'static str, &'static str)> {
        let mut buttons = Vec::new();
        if step > 0 {
            buttons.push(("ob_back", "back"));
        }
        if step == 1 && !self.scan.is_pending() && self.lib.library().games.is_empty() {
            buttons.push(("ob_retry_scan", "retry"));
        }
        if step + 1 < ONBOARDING_STEPS {
            buttons.push(("ob_next", "next"));
            buttons.push(("ob_skip", "skip"));
        } else {
            buttons.push(("ob_finish", "finish"));
        }
        buttons
    }

    pub(super) fn handle_onboarding_nav(&mut self, nav: Nav) {
        let Some(ob) = &self.onboarding else {
            return;
        };
        let (step, focus) = (ob.step, ob.focus);
        let buttons = self.onboarding_buttons(step);
        match nav {
            Nav::Left | Nav::Right => {
                // На шаге внешнего вида ←/→ меняют тему (фокус 0)
                // или акцент (фокус на кнопках — листаем кнопки).
                if step == 3 && focus == 0 {
                    self.cycle_theme(if nav == Nav::Right { 1 } else { -1 });
                    return;
                }
                if step == 3 && focus == 1 {
                    self.cycle_accent(if nav == Nav::Right { 1 } else { -1 });
                    return;
                }
                let delta: isize = if nav == Nav::Right { 1 } else { -1 };
                let total = buttons.len() + if step == 3 { 2 } else { 0 };
                if let Some(ob) = &mut self.onboarding {
                    ob.focus = (focus as isize + delta).clamp(0, total.saturating_sub(1) as isize)
                        as usize;
                }
                self.feedback(UiSound::Move);
            }
            Nav::Up | Nav::Down => {
                let total = buttons.len() + if step == 3 { 2 } else { 0 };
                let delta: isize = if nav == Nav::Down { 1 } else { -1 };
                if let Some(ob) = &mut self.onboarding {
                    ob.focus = (focus as isize + delta).clamp(0, total.saturating_sub(1) as isize)
                        as usize;
                }
                self.feedback(UiSound::Move);
            }
            Nav::Confirm => {
                if step == 3 && focus == 0 {
                    self.cycle_theme(1);
                    return;
                }
                if step == 3 && focus == 1 {
                    self.cycle_accent(1);
                    return;
                }
                let offset = if step == 3 { 2 } else { 0 };
                let Some((_, action)) = buttons.get(focus.saturating_sub(offset)) else {
                    return;
                };
                match *action {
                    "back" => {
                        if let Some(ob) = &mut self.onboarding {
                            ob.step = step.saturating_sub(1);
                            ob.focus = 1;
                        }
                        self.feedback(UiSound::Back);
                    }
                    "retry" => {
                        self.queue_scan(true);
                        self.feedback(UiSound::Confirm);
                    }
                    "next" => {
                        if let Some(ob) = &mut self.onboarding {
                            ob.step = (step + 1).min(ONBOARDING_STEPS - 1);
                            ob.focus = if ob.step == 3 { 0 } else { 1 };
                        }
                        self.feedback(UiSound::Confirm);
                    }
                    _ => self.finish_onboarding(),
                }
            }
            Nav::Back => {
                if step > 0 {
                    if let Some(ob) = &mut self.onboarding {
                        ob.step = step - 1;
                        ob.focus = 1;
                    }
                    self.feedback(UiSound::Back);
                } else {
                    // Пропуск с первого шага — тоже завершение.
                    self.finish_onboarding();
                }
            }
            _ => {}
        }
    }

    pub(super) fn cycle_theme(&mut self, delta: isize) {
        let mode = ThemeMode::from_settings(&self.lib.settings().theme_mode);
        let next = if delta >= 0 { mode.next() } else { mode.prev() };
        self.lib.settings_mut().theme_mode = next.code().to_string();
        self.save_settings_now();
        self.refresh_theme();
        self.feedback(UiSound::Move);
    }

    pub(super) fn cycle_backdrop_style(&mut self, delta: isize) {
        const STYLES: [&str; 3] = ["accent", "full", "none"];
        let current = STYLES
            .iter()
            .position(|s| *s == self.lib.settings().backdrop_style)
            .unwrap_or(0);
        let next = (current as isize + delta).rem_euclid(STYLES.len() as isize) as usize;
        self.lib.settings_mut().backdrop_style = STYLES[next].to_string();
        self.save_settings_now();
        self.feedback(UiSound::Move);
    }

    pub(super) fn cycle_accent(&mut self, delta: isize) {
        let index = crate::theme::accent_index(&self.lib.settings().accent);
        let next = (index as isize + delta).rem_euclid(crate::theme::ACCENTS.len() as isize);
        self.lib.settings_mut().accent = crate::theme::accent_code(next as usize).to_string();
        self.save_settings_now();
        self.refresh_theme();
        self.feedback(UiSound::Move);
    }

    pub(super) fn draw_onboarding(&mut self, ctx: &egui::Context) {
        let Some(ob) = &self.onboarding else {
            return;
        };
        let (step, focus) = (ob.step, ob.focus);
        let screen = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("onboarding"),
        ));
        // Полноэкранная сцена приставки: непрозрачный фон, живой
        // кадр под вуалью, контент колонкой по центру с воздухом.
        painter.rect_filled(screen, CornerRadius::ZERO, self.theme.bg);
        self.draw_overlay_backdrop(&painter, screen, ScreenKind::Onboarding, 212);
        radial_glow(
            &painter,
            Pos2::new(screen.center().x, screen.height() * 0.38),
            620.0,
            self.theme.accent,
            48,
        );
        let progress = self.transition_progress(ScreenKind::Onboarding);
        let slide = (1.0 - progress) * 36.0;
        let card_w = 1120.0_f32.min(screen.width() - 96.0).max(560.0);
        let card = Rect::from_min_size(
            Pos2::new(
                screen.center().x - card_w / 2.0,
                screen.top() + 56.0 + slide,
            ),
            Vec2::new(card_w, (screen.height() - 112.0).max(480.0)),
        );

        // Точки шагов и подпись шага.
        let dots_y = card.top() + 24.0;
        for i in 0..ONBOARDING_STEPS {
            let x = card.center().x + (i as f32 - (ONBOARDING_STEPS - 1) as f32 / 2.0) * 26.0;
            painter.circle_filled(
                Pos2::new(x, dots_y),
                if i == step { 6.0 } else { 4.0 },
                if i == step {
                    self.theme.accent
                } else {
                    alpha(self.theme.ink, 70)
                },
            );
        }
        painter.text(
            Pos2::new(card.center().x, dots_y + 30.0),
            Align2::CENTER_CENTER,
            self.tf(
                "ob_step",
                &[
                    ("n", &(step + 1).to_string()),
                    ("total", &ONBOARDING_STEPS.to_string()),
                ],
            ),
            font(type_scale::CAPTION),
            self.theme.muted,
        );

        let (title_key, sub_key) = match step {
            0 => ("ob_welcome_title", "ob_welcome_sub"),
            1 => ("ob_libraries_title", "ob_libraries_sub"),
            2 => ("ob_gamepad_title", "ob_gamepad_sub"),
            3 => ("ob_appearance_title", "ob_appearance_sub"),
            _ => ("ob_done_title", "ob_done_sub"),
        };
        let mut y = card.top() + 128.0;
        if step == 0 || step == 4 {
            if let Some(tex) = self.ensure_logo(ctx) {
                let logo = Rect::from_center_size(
                    Pos2::new(card.center().x, y + 16.0),
                    Vec2::splat(144.0),
                );
                painter.image(
                    tex.id(),
                    logo,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
                y += 112.0;
            }
        }
        painter.text(
            Pos2::new(card.center().x, y),
            Align2::CENTER_CENTER,
            self.t(title_key),
            extrabold(type_scale::HERO_SMALL),
            self.theme.ink,
        );
        let mut sub_job = egui::text::LayoutJob::simple(
            self.t(sub_key).to_string(),
            font(type_scale::SUBHEADING),
            self.theme.muted,
            (card_w - 180.0).min(840.0),
        );
        sub_job.halign = egui::Align::Center;
        let sub = painter.fonts(|fonts| fonts.layout_job(sub_job));
        let sub_h = sub.size().y;
        painter.galley(Pos2::new(card.center().x, y + 42.0), sub, self.theme.muted);
        let content_y = y + 42.0 + sub_h + 36.0;

        match step {
            1 => self.onboarding_libraries(&painter, card, content_y),
            2 => self.onboarding_gamepad(&painter, card, content_y),
            3 => self.onboarding_appearance(&painter, card, content_y, focus),
            // Первый и финальный шаги заполнены карточками
            // возможностей, а не пустой серединой.
            _ => self.onboarding_features(&painter, card, content_y),
        }

        // Кнопки шага внизу карточки.
        let buttons = self.onboarding_buttons(step);
        let offset = if step == 3 { 2 } else { 0 };
        let btn_w = 240.0;
        let total_w = buttons.len() as f32 * btn_w + (buttons.len() - 1) as f32 * 16.0;
        let mut x = card.center().x - total_w / 2.0;
        let btn_y = card.bottom() - 76.0;
        let mut clicked: Option<usize> = None;
        for (i, (label_key, _)) in buttons.iter().enumerate() {
            let btn =
                Rect::from_center_size(Pos2::new(x + btn_w / 2.0, btn_y), Vec2::new(btn_w, 62.0));
            let focused = focus == i + offset;
            let (hovered, click) = ctx.input(|input| {
                let hovered = input
                    .pointer
                    .latest_pos()
                    .map(|pos| btn.contains(pos))
                    .unwrap_or(false);
                (hovered, hovered && input.pointer.primary_clicked())
            });
            if hovered && self.hover_select() {
                if let Some(ob) = &mut self.onboarding {
                    ob.focus = i + offset;
                }
            }
            if click {
                clicked = Some(i + offset);
            }
            if focused {
                painter.rect_filled(
                    btn.translate(Vec2::new(0.0, 6.0)),
                    CornerRadius::same(31),
                    alpha(Color32::BLACK, 110),
                );
                focus_ring(&painter, btn, 31, self.theme);
            }
            painter.rect_filled(
                btn,
                CornerRadius::same(31),
                if focused {
                    self.theme.focus_fill
                } else {
                    alpha(self.theme.ink, 24)
                },
            );
            painter.text(
                btn.center(),
                Align2::CENTER_CENTER,
                self.t(label_key),
                semibold(type_scale::BODY),
                if focused {
                    self.theme.on_focus
                } else {
                    self.theme.ink
                },
            );
            x += btn_w + 16.0;
        }
        {
            let hint_y = card.bottom() - 22.0;
            let label = self.t("ob_hint");
            let label_w = painter
                .layout_no_wrap(
                    label.to_string(),
                    font(type_scale::CAPTION),
                    self.theme.muted,
                )
                .size()
                .x;
            draw_button_badge(
                &painter,
                Pos2::new(card.center().x - label_w / 2.0 - 26.0, hint_y),
                11.0,
                self.pads.kind,
                bound_button(self.lib.settings(), "confirm"),
                "Enter",
                self.theme,
            );
            painter.text(
                Pos2::new(card.center().x - label_w / 2.0, hint_y),
                Align2::LEFT_CENTER,
                label,
                font(type_scale::CAPTION),
                self.theme.muted,
            );
        }
        if let Some(index) = clicked {
            if let Some(ob) = &mut self.onboarding {
                ob.focus = index;
            }
            self.handle_onboarding_nav(Nav::Confirm);
        }
    }

    fn onboarding_libraries(&self, painter: &egui::Painter, card: Rect, y: f32) {
        if self.scan.is_pending() {
            painter.text(
                Pos2::new(card.center().x, y + 20.0),
                Align2::CENTER_CENTER,
                self.t("ob_scanning"),
                semibold(type_scale::SUBHEADING),
                self.theme.ink,
            );
            // Скелетоны строк библиотек, пока идёт скан.
            for i in 0..4 {
                let rect = Rect::from_center_size(
                    Pos2::new(card.center().x, y + 76.0 + i as f32 * 52.0),
                    Vec2::new(520.0, 38.0),
                );
                let pulse = if self.lib.settings().reduce_motion {
                    40
                } else {
                    (40.0 + 26.0 * (self.started.elapsed().as_secs_f32() * 3.0 + i as f32).sin())
                        as u8
                };
                painter.rect_filled(rect, CornerRadius::same(12), alpha(self.theme.ink, pulse));
            }
            return;
        }
        let counts = self.lib.counts();
        let rows: [(&str, usize); 6] = [
            ("Steam", counts.steam),
            ("Epic Games", counts.epic),
            ("GOG", counts.gog),
            ("Xbox", counts.xbox),
            (self.t("row_local"), counts.local),
            (self.t("row_browser"), counts.browser),
        ];
        let found: Vec<_> = rows.iter().filter(|(_, n)| *n > 0).collect();
        if found.is_empty() {
            painter.text(
                Pos2::new(card.center().x, y + 30.0),
                Align2::CENTER_CENTER,
                self.t("onboarding_no_libraries"),
                font(type_scale::BODY),
                self.theme.muted,
            );
            return;
        }
        for (i, (name, n)) in found.iter().enumerate() {
            let rect = Rect::from_center_size(
                Pos2::new(card.center().x, y + 30.0 + i as f32 * 56.0),
                Vec2::new(560.0, 46.0),
            );
            painter.rect_filled(rect, CornerRadius::same(14), alpha(self.theme.ink, 16));
            painter.text(
                Pos2::new(rect.left() + 24.0, rect.center().y),
                Align2::LEFT_CENTER,
                *name,
                semibold(type_scale::BODY),
                self.theme.ink,
            );
            painter.text(
                Pos2::new(rect.right() - 24.0, rect.center().y),
                Align2::RIGHT_CENTER,
                self.tf("ob_games_found", &[("n", &n.to_string())]),
                tabular(type_scale::BODY_SMALL),
                self.theme.muted,
            );
        }
    }

    fn onboarding_gamepad(&self, painter: &egui::Painter, card: Rect, y: f32) {
        match &self.pads.name {
            None => {
                painter.text(
                    Pos2::new(card.center().x, y + 40.0),
                    Align2::CENTER_CENTER,
                    self.t("ob_gamepad_none"),
                    font(type_scale::BODY),
                    self.theme.muted,
                );
                painter.text(
                    Pos2::new(card.center().x, y + 84.0),
                    Align2::CENTER_CENTER,
                    self.t("onboarding_keyboard_hint"),
                    semibold(type_scale::BODY_SMALL),
                    self.theme.ink,
                );
            }
            Some(name) => {
                let mut label = name.clone();
                if let Some(power) = self.pads.power {
                    label.push_str(&format!(" · {}", power.label(self.lang() == Lang::Ru)));
                }
                painter.text(
                    Pos2::new(card.center().x, y + 10.0),
                    Align2::CENTER_CENTER,
                    label,
                    extrabold(type_scale::HEADING),
                    self.theme.ink,
                );
                // Живые бейджи кнопок: нажатые подсвечены акцентом.
                let buttons = [
                    Button::South,
                    Button::East,
                    Button::West,
                    Button::North,
                    Button::LeftTrigger,
                    Button::RightTrigger,
                ];
                let mut x = card.center().x - (buttons.len() as f32 * 64.0) / 2.0 + 32.0;
                for button in buttons {
                    let pressed = self.pads.pressed.contains(&button);
                    if pressed {
                        painter.circle_filled(
                            Pos2::new(x, y + 84.0),
                            30.0,
                            alpha(self.theme.accent, 90),
                        );
                    }
                    draw_button_badge(
                        painter,
                        Pos2::new(x, y + 84.0),
                        24.0,
                        if self.pads.kind == PadKind::None {
                            PadKind::Xbox
                        } else {
                            self.pads.kind
                        },
                        Some(button),
                        "—",
                        self.theme,
                    );
                    x += 64.0;
                }
                painter.text(
                    Pos2::new(card.center().x, y + 150.0),
                    Align2::CENTER_CENTER,
                    self.t("ob_gamepad_press"),
                    font(type_scale::BODY_SMALL),
                    self.theme.muted,
                );
            }
        }
    }

    fn onboarding_appearance(&self, painter: &egui::Painter, card: Rect, y: f32, focus: usize) {
        // Тема: три варианта пилюлями.
        let mode = ThemeMode::from_settings(&self.lib.settings().theme_mode);
        let modes = [
            (ThemeMode::Dark, "theme_dark"),
            (ThemeMode::Light, "theme_light"),
            (ThemeMode::Auto, "theme_auto"),
        ];
        let mut x = card.center().x - 330.0;
        for (m, key) in modes {
            let btn =
                Rect::from_center_size(Pos2::new(x + 105.0, y + 30.0), Vec2::new(210.0, 56.0));
            let selected = m == mode;
            if focus == 0 && selected {
                focus_ring(painter, btn, 28, self.theme);
            }
            painter.rect_filled(
                btn,
                CornerRadius::same(28),
                if selected {
                    self.theme.accent
                } else {
                    alpha(self.theme.ink, 20)
                },
            );
            painter.text(
                btn.center(),
                Align2::CENTER_CENTER,
                self.t(key),
                semibold(type_scale::BODY),
                if selected {
                    self.theme.on_accent
                } else {
                    self.theme.ink
                },
            );
            x += 225.0;
        }
        // Акцент: цветные кружки.
        let current = crate::theme::accent_index(&self.lib.settings().accent);
        let mut x = card.center().x - (crate::theme::ACCENTS.len() as f32 * 72.0) / 2.0 + 36.0;
        for (i, (_, dark, light)) in crate::theme::ACCENTS.iter().enumerate() {
            let (r, g, b) = if self.theme.light { *light } else { *dark };
            let center = Pos2::new(x, y + 118.0);
            if i == current {
                painter.circle_stroke(center, 30.0, Stroke::new(3.0_f32, self.theme.ink));
            }
            if focus == 1 && i == current {
                painter.circle_stroke(center, 36.0, Stroke::new(2.0_f32, self.theme.accent));
            }
            painter.circle_filled(center, 24.0, Color32::from_rgb(r, g, b));
            x += 72.0;
        }
        painter.text(
            Pos2::new(card.center().x, y + 172.0),
            Align2::CENTER_CENTER,
            format!(
                "{} · {}",
                self.t("set_theme"),
                self.t(match mode {
                    ThemeMode::Dark => "theme_dark",
                    ThemeMode::Light => "theme_light",
                    ThemeMode::Auto => "theme_auto",
                })
            ),
            font(type_scale::CAPTION),
            self.theme.muted,
        );
    }

    fn onboarding_features(&self, painter: &egui::Painter, card: Rect, y: f32) {
        let features = [
            "onboarding_feature_library",
            "onboarding_feature_pad",
            "onboarding_feature_profiles",
        ];
        let gap = 20.0;
        let w = ((card.width() - 120.0 - gap * 2.0) / 3.0).max(180.0);
        let x0 = card.center().x - (w * 3.0 + gap * 2.0) / 2.0;
        for (i, key) in features.iter().enumerate() {
            let rect = Rect::from_min_size(
                Pos2::new(x0 + i as f32 * (w + gap), y + 8.0),
                Vec2::new(w, 152.0),
            );
            painter.rect_filled(rect, CornerRadius::same(20), alpha(self.theme.ink, 18));
            painter.rect_stroke(
                rect,
                CornerRadius::same(20),
                Stroke::new(1.0_f32, alpha(self.theme.ink, 36)),
                egui::StrokeKind::Inside,
            );
            painter.circle_filled(
                Pos2::new(rect.center().x, rect.top() + 38.0),
                17.0,
                alpha(self.theme.accent, 70),
            );
            painter.text(
                Pos2::new(rect.center().x, rect.top() + 38.0),
                Align2::CENTER_CENTER,
                format!("{}", i + 1),
                semibold(type_scale::BODY),
                self.theme.ink,
            );
            let job = egui::text::LayoutJob::simple(
                self.t(key).to_string(),
                font(type_scale::BODY_SMALL),
                self.theme.muted,
                w - 36.0,
            );
            let mut job = job;
            job.halign = egui::Align::Center;
            let galley = painter.fonts(|fonts| fonts.layout_job(job));
            painter.galley(
                Pos2::new(rect.center().x, rect.top() + 68.0),
                galley,
                self.theme.muted,
            );
        }
    }
}
