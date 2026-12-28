//! Пустая библиотека, подсказки управления и тосты.
use super::super::*;
use super::widgets::*;
use crate::theme::radius;

impl PlayDeck {
    /// Пустая библиотека полностью управляется с геймпада: фокус на
    /// действиях, крестовина/стик — выбор, Confirm — выполнить.
    pub(in crate::app) fn draw_empty(&mut self, ui: &mut egui::Ui, rect: Rect, accent: Color32) {
        let painter = ui.painter().clone();
        let cx = rect.center().x;
        let cy = rect.center().y - 150.0;
        for (r, a) in [(150.0, 16u8), (122.0, 24), (100.0, 36)] {
            painter.circle_filled(Pos2::new(cx, cy - 110.0), r, alpha(accent, a));
        }
        painter.circle_stroke(
            Pos2::new(cx, cy - 110.0),
            100.0,
            Stroke::new(1.5_f32, alpha(accent, 110)),
        );
        painter.text(
            Pos2::new(cx, cy - 110.0),
            Align2::CENTER_CENTER,
            "▶",
            extrabold(type_scale::DISPLAY * 0.85),
            self.theme.ink,
        );
        painter.text(
            Pos2::new(cx, cy),
            Align2::CENTER_CENTER,
            self.t("empty_title"),
            extrabold(type_scale::TITLE),
            self.theme.ink,
        );
        painter.text(
            Pos2::new(cx, cy + 52.0),
            Align2::CENTER_CENTER,
            if self.scan.is_pending() {
                self.t("empty_scanning")
            } else {
                self.t("empty_subtitle")
            },
            font(type_scale::BODY),
            self.theme.muted,
        );
        if self.scan.is_pending() {
            // Скелетоны карточек, пока библиотеки сканируются.
            for i in 0..5 {
                let card = Rect::from_min_size(
                    Pos2::new(cx - 430.0 + i as f32 * 176.0, cy + 84.0),
                    Vec2::new(156.0, 234.0),
                );
                let pulse = if self.lib.settings().reduce_motion {
                    34
                } else {
                    (34.0
                        + 22.0
                            * (self.started.elapsed().as_secs_f32() * 3.2 + i as f32 * 0.7).sin())
                        as u8
                };
                painter.rect_filled(
                    card,
                    radius::corner(radius::CARD),
                    alpha(self.theme.ink, pulse),
                );
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(card.left() + 14.0, card.bottom() - 42.0),
                        Vec2::new(card.width() * 0.6, 13.0),
                    ),
                    CornerRadius::same(6),
                    alpha(self.theme.ink, pulse + 24),
                );
            }
        }
        let actions = [
            self.t("empty_import"),
            self.t("empty_add_local"),
            self.t("empty_add_browser"),
            self.t("settings"),
        ];
        for (i, label) in actions.iter().enumerate() {
            let btn = Rect::from_center_size(
                Pos2::new(
                    cx,
                    cy + if self.scan.is_pending() { 372.0 } else { 122.0 } + i as f32 * 72.0,
                ),
                Vec2::new(460.0, 58.0),
            );
            let resp = ui.interact(btn, egui::Id::new(("empty", i)), Sense::click());
            let focused = self.empty_focus == i;
            if resp.hovered() && self.hover_select() {
                self.empty_focus = i;
            }
            soft_shadow(&painter, btn, btn.height() / 2.0, self.theme, 0.9);
            if focused {
                focus_ring(&painter, btn, (btn.height() / 2.0) as u8, self.theme);
            }
            painter.rect_filled(
                btn,
                radius::pill(btn.height()),
                if focused {
                    self.theme.focus_fill
                } else {
                    alpha(self.theme.surface, 165)
                },
            );
            if !focused {
                painter.rect_stroke(
                    btn,
                    radius::pill(btn.height()),
                    Stroke::new(1.0_f32, self.theme.border),
                    egui::StrokeKind::Inside,
                );
            }
            painter.text(
                btn.center(),
                Align2::CENTER_CENTER,
                *label,
                semibold(type_scale::BODY),
                if focused {
                    self.theme.on_focus
                } else {
                    self.theme.ink
                },
            );
            if resp.clicked() {
                self.empty_focus = i;
                self.handle_empty_nav(Nav::Confirm);
            }
        }
    }

    /// Баннер состояния: скан идёт / нет сети (кэш) / ошибка скана
    /// с кнопкой «повторить». Только когда состояние реально есть.
    pub(in crate::app) fn draw_state_banner(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let (label, retry) = if self.scan.is_pending() {
            (self.t("state_scanning").to_string(), false)
        } else if self.scan_failed {
            (self.t("state_scan_failed").to_string(), true)
        } else if self.offline {
            (self.t("state_offline_cache").to_string(), true)
        } else if self.partial_scan {
            // Частичный скан — тихий статус, не ошибка.
            (self.t("state_partial_scan").to_string(), true)
        } else {
            return;
        };
        let painter = ui.painter().clone();
        // Геометрия по измеренному содержимому, а не константами:
        // раньше под кнопку резервировалось 150 при её ширине 168,
        // и кнопка с бейджем Enter перекрывала хвост текста
        // («…библиотеку» под Enter). Теперь ширина пилюли =
        // отступ + текст + зазор + кнопка (бейдж + подпись) +
        // отступ, для любого текста, языка и вида бейджа.
        let kind = if self.last_input_kind == InputKind::Keyboard {
            PadKind::None
        } else {
            self.pads.kind
        };
        let confirm_button = bound_button(self.lib.settings(), "confirm");
        // Ширина бейджа как в draw_button_badge: клавиатурная
        // пилюля Enter широкая, глиф геймпада — круг 2*radius.
        let badge_w = if kind == PadKind::None || confirm_button.is_none() {
            ("Enter".chars().count() as f32 * 8.0 + 18.0).max(24.0)
        } else {
            24.0
        };
        let retry_label = self.t("hint_retry").to_string();
        let retry_text_w = painter
            .layout_no_wrap(
                retry_label.clone(),
                semibold(type_scale::CAPTION),
                self.theme.ink,
            )
            .size()
            .x;
        let btn_w = 14.0 + badge_w + 10.0 + retry_text_w + 16.0;
        let retry_part_w = if retry { 18.0 + btn_w + 12.0 } else { 24.0 };
        // Внутри колонки контента: на ultrawide не уезжает в поле;
        // длинный текст ужимается обрезкой, а не перекрытием кнопки.
        let content = content_rect(rect);
        let max_label_w = (content.width() - 40.0 - retry_part_w).max(80.0);
        let mut label = label;
        while painter
            .layout_no_wrap(
                label.clone(),
                semibold(type_scale::BODY_SMALL),
                self.theme.ink,
            )
            .size()
            .x
            > max_label_w
            && label.chars().count() > 8
        {
            label = truncate(&label, label.chars().count() - 1);
        }
        let label_w = painter
            .layout_no_wrap(
                label.clone(),
                semibold(type_scale::BODY_SMALL),
                self.theme.ink,
            )
            .size()
            .x;
        // Тихий индикатор статуса внизу справа над панелью
        // подсказок, не баннер поверх заголовков/hero. Если тост
        // виден, баннер встаёт над ним стеком.
        let toast_visible = self
            .toast
            .as_ref()
            .map(|(_, at)| at.elapsed().as_secs_f32() < 6.0)
            .unwrap_or(false);
        let pill_w = 40.0 + label_w + retry_part_w;
        let pill = Rect::from_center_size(
            Pos2::new(
                content.right() - pill_w / 2.0,
                rect.bottom() - 112.0 - if toast_visible { 52.0 } else { 0.0 },
            ),
            Vec2::new(pill_w, 44.0),
        );
        let banner_focused = self.focus_zone == FocusZone::Banner && retry;
        if banner_focused {
            focus_ring(&painter, pill, 22, self.theme);
        }
        soft_shadow(&painter, pill, pill.height() / 2.0, self.theme, 0.9);
        painter.rect_filled(
            pill,
            radius::pill(pill.height()),
            alpha(self.theme.surface, 242),
        );
        painter.rect_stroke(
            pill,
            radius::pill(pill.height()),
            Stroke::new(
                1.2_f32,
                if retry {
                    self.theme.warning
                } else {
                    self.theme.accent
                },
            ),
            egui::StrokeKind::Inside,
        );
        painter.circle_filled(
            Pos2::new(pill.left() + 24.0, pill.center().y),
            5.0,
            if retry {
                self.theme.warning
            } else {
                self.theme.accent
            },
        );
        painter.text(
            Pos2::new(pill.left() + 40.0, pill.center().y),
            Align2::LEFT_CENTER,
            label,
            semibold(type_scale::BODY_SMALL),
            self.theme.ink,
        );
        if retry {
            let btn = Rect::from_min_size(
                Pos2::new(pill.right() - 12.0 - btn_w, pill.center().y - 17.0),
                Vec2::new(btn_w, 34.0),
            );
            let resp = ui.interact(btn, egui::Id::new("state_retry"), Sense::click());
            if resp.hovered() && self.hover_select() {
                self.focus_zone = FocusZone::Banner;
            }
            painter.rect_filled(
                btn,
                radius::corner(radius::CARD),
                if (resp.hovered() && self.hover_highlight()) || banner_focused {
                    self.theme.accent
                } else {
                    alpha(self.theme.accent, 70)
                },
            );
            // Подсказка с глифом: повтор доступен с геймпада
            // (↓ из последнего ряда → баннер → A). Бейдж целиком
            // внутри кнопки, подпись — после него с зазором.
            draw_button_badge(
                &painter,
                Pos2::new(btn.left() + 14.0 + badge_w / 2.0, btn.center().y),
                12.0,
                kind,
                confirm_button,
                "Enter",
                self.theme,
            );
            painter.text(
                Pos2::new(btn.left() + 14.0 + badge_w + 10.0, btn.center().y),
                Align2::LEFT_CENTER,
                retry_label,
                semibold(type_scale::CAPTION),
                if (resp.hovered() && self.hover_highlight()) || banner_focused {
                    self.theme.on_accent
                } else {
                    self.theme.ink
                },
            );
            if resp.clicked() {
                self.retry_from_banner();
            }
        }
    }

    /// Панель подсказок внизу: только доступные сейчас действия,
    /// по последнему вводу (геймпад — бейджи, клавиатура — клавиши,
    /// мышь — текстовые подсказки кликов).
    pub(in crate::app) fn draw_hints(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let painter = ui.painter().clone();
        // Панель по колонке контента: на ultrawide центрирована
        // вместе с рядами, а не растянута от края до края.
        let content = content_rect(rect);
        let panel = Rect::from_min_max(
            Pos2::new(content.left(), rect.bottom() - 78.0),
            Pos2::new(content.right(), rect.bottom() - 18.0),
        );
        soft_shadow(&painter, panel, radius::PANEL, self.theme, 1.0);
        painter.rect_filled(
            panel,
            radius::corner(radius::PANEL),
            alpha(self.theme.surface, 244),
        );
        painter.rect_stroke(
            panel,
            radius::corner(radius::PANEL),
            Stroke::new(1.0_f32, self.theme.border),
            egui::StrokeKind::Inside,
        );
        // Акцентная риска сверху слева: панель следует за темой.
        painter.rect_filled(
            Rect::from_min_size(
                Pos2::new(panel.left() + 28.0, panel.top()),
                Vec2::new(44.0, 3.0),
            ),
            radius::corner(1.5),
            self.theme.accent,
        );

        let empty = self.lib.library().games.is_empty();
        // Доступные действия зависят от зоны фокуса и библиотеки.
        // A — играть, Y — детали, X/RB — избранное, удержание/M —
        // меню, LB — поиск.
        let hints: Vec<(&str, &str, &str)> = if empty {
            vec![
                ("confirm", "hint_choose", "Enter"),
                ("alt", "hint_refresh", "F5"),
                ("menu", "hint_settings", "F2"),
                ("back", "hint_power", "Esc"),
            ]
        } else if self.focus_zone == FocusZone::TopBar {
            vec![
                ("confirm", "hint_choose", "Enter"),
                ("back", "hint_back", "Esc"),
                ("search", "hint_search", "/"),
                ("menu", "hint_settings", "F2"),
            ]
        } else if self.focus_zone == FocusZone::Banner {
            vec![
                ("confirm", "hint_retry", "Enter"),
                ("back", "hint_back", "Esc"),
            ]
        } else if self.focus_zone == FocusZone::Actions {
            vec![
                ("confirm", "hint_choose", "Enter"),
                ("back", "hint_back", "Esc"),
            ]
        } else {
            vec![
                ("confirm", "hint_play", "Enter"),
                ("context", "hint_details", "I"),
                ("alt", "hint_favorite", "F"),
                ("search", "hint_search", "/"),
                ("menu", "hint_settings", "F2"),
                ("back", "hint_power", "Esc"),
            ]
        };
        let y = panel.center().y;
        let mut x = panel.left() + 28.0;
        if self.last_input_kind == InputKind::Mouse {
            let text = if empty {
                self.t("hint_choose").to_string()
            } else {
                format!(
                    "{} · {} · {}",
                    self.t("hint_play"),
                    self.t("hint_details"),
                    self.t("hint_menu")
                )
            };
            painter.text(
                Pos2::new(x, y),
                Align2::LEFT_CENTER,
                text,
                font(type_scale::BODY_SMALL),
                alpha(self.theme.ink, 215),
            );
        } else {
            let kind = if self.last_input_kind == InputKind::Keyboard {
                PadKind::None
            } else {
                self.pads.kind
            };
            for (action, label_key, key) in hints {
                let label = self.t(label_key);
                let r = 15.0;
                let bw = badge_width(kind, key, r);
                draw_button_badge(
                    &painter,
                    Pos2::new(x + bw / 2.0, y),
                    r,
                    kind,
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
                    Pos2::new(x + bw + 10.0, y),
                    Align2::LEFT_CENTER,
                    label,
                    font(type_scale::CAPTION),
                    alpha(self.theme.ink, 215),
                );
                x += bw + 10.0 + label_w + 26.0;
            }
        }

        // Действия справа: все игры / + игра / + браузерная.
        // Доступны и с геймпада (↓ из последнего ряда → зона
        // действий), и мышью.
        let mut rx = panel.right() - 20.0;
        for (index, id, label) in [
            (2usize, "add_browser", self.t("add_browser")),
            (1usize, "add_game", self.t("add_game")),
            (0usize, "all_games", self.t("all_games_title")),
        ] {
            let label_w = painter
                .layout_no_wrap(
                    label.to_string(),
                    semibold(type_scale::CAPTION),
                    self.theme.ink,
                )
                .size()
                .x;
            let w = label_w + 34.0;
            rx -= w;
            let btn = Rect::from_min_size(Pos2::new(rx, y - 19.0), Vec2::new(w, 38.0));
            let resp = ui.interact(btn, egui::Id::new(id), Sense::click());
            let focused = self.focus_zone == FocusZone::Actions && self.actions_focus == index;
            if focused {
                focus_ring(&painter, btn, 19, self.theme);
            }
            painter.rect_filled(
                btn,
                radius::pill(btn.height()),
                if focused {
                    self.theme.focus_fill
                } else {
                    alpha(
                        self.theme.ink,
                        if resp.hovered() && self.hover_highlight() {
                            52
                        } else {
                            24
                        },
                    )
                },
            );
            painter.text(
                btn.center(),
                Align2::CENTER_CENTER,
                label,
                semibold(type_scale::CAPTION),
                if focused {
                    self.theme.on_focus
                } else {
                    self.theme.ink
                },
            );
            if resp.hovered() && self.hover_select() {
                self.focus_zone = FocusZone::Actions;
                self.actions_focus = index;
            }
            if resp.clicked() {
                match id {
                    "add_browser" => self.show_browser_form = true,
                    "add_game" => self.add_game_dialog(),
                    _ => self.open_all_games(),
                }
            }
            rx -= 10.0;
        }
    }

    /// Тихий индикатор статуса: компактная пилюля внизу справа
    /// над панелью подсказок. Не перекрывает заголовки, контент
    /// и диалоги (рисуется до диалогов в update.rs). Ошибка —
    /// иконка «!» и показ дольше, детали — в логе/диагностике.
    pub(in crate::app) fn draw_toast(&self, painter: &egui::Painter, rect: Rect) {
        let Some((text, at)) = &self.toast else {
            return;
        };
        let error = self.toast_kind == ToastKind::Error;
        let ttl = if error { 6.0 } else { 3.6 };
        let age = at.elapsed().as_secs_f32();
        if age >= ttl {
            return;
        }
        let a = if age > ttl - 0.6 {
            ((ttl - age) / 0.6 * 255.0) as u8
        } else {
            255
        };
        let font = semibold(type_scale::BODY_SMALL);
        let content = content_rect(rect);
        let max_text_w = (content.width() * 0.45).min(520.0) - 64.0;
        let mut shown = text.clone();
        while painter
            .layout_no_wrap(shown.clone(), font.clone(), self.theme.ink)
            .size()
            .x
            > max_text_w
            && shown.chars().count() > 8
        {
            shown = truncate(&shown, shown.chars().count() - 1);
        }
        let text_w = painter
            .layout_no_wrap(shown.clone(), font.clone(), self.theme.ink)
            .size()
            .x;
        let pill_w = text_w + 64.0;
        // Внутри колонки контента (ultrawide: не в поле).
        let pill = Rect::from_center_size(
            Pos2::new(content.right() - pill_w / 2.0, rect.bottom() - 112.0),
            Vec2::new(pill_w, 42.0),
        );
        soft_shadow(
            painter,
            pill,
            pill.height() / 2.0,
            self.theme,
            a as f32 / 255.0,
        );
        painter.rect_filled(
            pill,
            radius::pill(pill.height()),
            alpha(self.theme.surface, a),
        );
        painter.rect_stroke(
            pill,
            radius::pill(pill.height()),
            Stroke::new(1.0_f32, alpha(self.theme.border, a)),
            egui::StrokeKind::Inside,
        );
        let dot = Pos2::new(pill.left() + 22.0, pill.center().y);
        if error {
            painter.circle_filled(dot, 9.0, alpha(self.theme.danger, a));
            painter.text(
                dot,
                Align2::CENTER_CENTER,
                "!",
                extrabold(type_scale::MICRO),
                alpha(Color32::WHITE, a),
            );
        } else {
            painter.circle_filled(dot, 5.0, alpha(self.theme.accent, a));
        }
        painter.text(
            Pos2::new(pill.left() + 40.0, pill.center().y),
            Align2::LEFT_CENTER,
            shown,
            font,
            alpha(self.theme.ink, a),
        );
    }
}
