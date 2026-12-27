//! Верхняя панель: логотип, геймпад, дата/часы, кнопки.
use super::super::*;
use super::widgets::*;
use crate::theme::radius;

impl PlayDeck {
    pub(in crate::app) fn clock_strings(&mut self) -> (String, String) {
        let minute = now_unix() / 60;
        if let Some((cached_minute, date, clock)) = &self.clock_cache {
            if *cached_minute == minute {
                return (date.clone(), clock.clone());
            }
        }
        let now = chrono::Local::now();
        const WEEKDAYS_EN: [&str; 7] = [
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
            "Sunday",
        ];
        const MONTHS_EN: [&str; 12] = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ];
        const WEEKDAYS: [&str; 7] = [
            "понедельник",
            "вторник",
            "среда",
            "четверг",
            "пятница",
            "суббота",
            "воскресенье",
        ];
        const MONTHS: [&str; 12] = [
            "января",
            "февраля",
            "марта",
            "апреля",
            "мая",
            "июня",
            "июля",
            "августа",
            "сентября",
            "октября",
            "ноября",
            "декабря",
        ];
        let date = if self.lang() == Lang::En {
            format!(
                "{}, {} {}",
                WEEKDAYS_EN[now.weekday().num_days_from_monday() as usize],
                MONTHS_EN[(now.month() - 1) as usize],
                now.day()
            )
        } else {
            format!(
                "{}, {} {}",
                WEEKDAYS[now.weekday().num_days_from_monday() as usize],
                now.day(),
                MONTHS[(now.month() - 1) as usize]
            )
        };
        let clock = format!("{:02}:{:02}", now.hour(), now.minute());
        self.clock_cache = Some((minute, date.clone(), clock.clone()));
        (date, clock)
    }

    /// Верхняя панель по колонке контента: слева логотип и тихий
    /// статус геймпада, справа дата (вторичная), часы (главные) и
    /// стеклянные иконки. Иерархия одна: часы > дата/статус.
    /// С геймпада сюда попадают стрелкой вверх из библиотеки.
    pub(in crate::app) fn draw_top_bar(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let painter = ui.painter().clone();
        let content = content_rect(rect);
        let y = rect.top() + 48.0;
        // Единый знак PlayDeck: акцентный квадрат с Play.
        let logo_rect =
            Rect::from_center_size(Pos2::new(content.left() + 19.0, y), Vec2::splat(38.0));
        soft_shadow(&painter, logo_rect, 10.0, self.theme, 0.7);
        painter.rect_filled(logo_rect, radius::corner(10.0), self.theme.accent);
        if let Some(tex) = self.ensure_mono_logo(ui.ctx()) {
            painter.image(
                tex.id(),
                logo_rect.shrink(3.0),
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                self.theme.on_accent,
            );
        }
        let wordmark_x = content.left() + 52.0;
        painter.text(
            Pos2::new(wordmark_x, y),
            Align2::LEFT_CENTER,
            "P L A Y D E C K",
            extrabold(19.0),
            self.theme.ink,
        );
        let wordmark_w = painter
            .layout_no_wrap(
                "P L A Y D E C K".to_string(),
                extrabold(19.0),
                self.theme.ink,
            )
            .size()
            .x;

        let (date, clock) = self.clock_strings();
        let pad_label = match self.pads.kind {
            PadKind::None => self.t("pad_none").to_string(),
            _ => {
                let name = self.pads.name.clone().unwrap_or_else(|| "Gamepad".into());
                let mut label = if self.pads.connected_count > 1 {
                    format!("{name} +{}", self.pads.connected_count - 1)
                } else {
                    name
                };
                // Заряд/тип подключения — только если gilrs знает;
                // Unknown честно не показываем.
                if let Some(power) = self.pads.power {
                    label.push_str(&format!(" · {}", power.label(self.lang() == Lang::Ru)));
                }
                label
            }
        };
        // Статус геймпада тихим текстом после логотипа: точка
        // состояния + подпись, без отдельной пилюли-спора с часами.
        let status_x = wordmark_x + wordmark_w + 30.0;
        let status_max = (content.width() * 0.30).min(380.0);
        if content.width() > 980.0 {
            painter.circle_filled(
                Pos2::new(status_x, y),
                4.5,
                if self.pads.kind == PadKind::None {
                    alpha(self.theme.muted, 160)
                } else {
                    self.theme.success
                },
            );
            let label = ellipsize(
                &painter,
                &pad_label,
                font(type_scale::BODY_SMALL),
                self.theme.muted,
                status_max,
            );
            painter.text(
                Pos2::new(status_x + 14.0, y),
                Align2::LEFT_CENTER,
                label,
                font(type_scale::BODY_SMALL),
                alpha(self.theme.muted, 225),
            );
        }

        // Кнопки поиска, профиля, настроек и питания справа по
        // краю колонки контента.
        let power_center = Pos2::new(content.right() - 26.0, y);
        let gear_center = Pos2::new(content.right() - 90.0, y);
        let profile_center = Pos2::new(content.right() - 154.0, y);
        let search_center = Pos2::new(content.right() - 218.0, y);
        for (idx, center) in [
            (0usize, search_center),
            (1usize, profile_center),
            (2usize, gear_center),
            (3usize, power_center),
        ] {
            let btn = Rect::from_center_size(center, Vec2::splat(52.0));
            let resp = ui.interact(btn, egui::Id::new(("topbar", idx)), Sense::click());
            let focused = self.focus_zone == FocusZone::TopBar && self.top_focus == idx;
            // Стеклянная подложка: иконка читается на любом арте.
            soft_shadow(&painter, btn.shrink(1.0), 25.0, self.theme, 0.5);
            painter.circle_filled(
                center,
                25.0,
                alpha(
                    self.theme.surface,
                    if focused {
                        225
                    } else if resp.hovered() {
                        195
                    } else {
                        150
                    },
                ),
            );
            painter.circle_stroke(center, 24.5, Stroke::new(1.0_f32, self.theme.border));
            if focused {
                focus_ring(&painter, btn.shrink(1.0), 25, self.theme);
            }
            let glyph = if focused {
                self.theme.accent
            } else {
                self.theme.ink
            };
            match idx {
                3 => draw_power_glyph(&painter, center, 11.0, glyph),
                2 => {
                    painter.text(center, Align2::CENTER_CENTER, "⚙", semibold(21.0), glyph);
                }
                1 => {
                    // Аватар активного профиля: цвет + инициалы.
                    let profile = self.lib.profile();
                    super::super::profiles_ui::draw_avatar(
                        &painter,
                        center,
                        21.0,
                        &profile.name.clone(),
                        profile.color_index,
                    );
                }
                _ => {
                    // Лупа: окружность + ручка.
                    painter.circle_stroke(
                        center + Vec2::new(-3.0, -3.0),
                        8.0,
                        Stroke::new(2.4_f32, glyph),
                    );
                    painter.line_segment(
                        [center + Vec2::new(3.0, 3.0), center + Vec2::new(10.0, 10.0)],
                        Stroke::new(2.8_f32, glyph),
                    );
                }
            }
            if resp.hovered() && self.mouse_moved && self.last_input_kind == InputKind::Mouse {
                self.focus_zone = FocusZone::TopBar;
                self.top_focus = idx;
            }
            if resp.clicked() {
                match idx {
                    0 => self.open_search(),
                    1 => self.open_profile_picker(),
                    2 => self.open_settings(),
                    _ => self.open_dialog(Dialog::Power),
                }
            }
        }

        // Дата и часы одной стеклянной пилюлей слева от иконок:
        // дата вторичная мелким muted, часы главные табличными
        // цифрами в поле фиксированной ширины — не прыгают.
        let clock_w = 86.0;
        let show_date = content.width() > 1240.0;
        let date_w = if show_date {
            painter
                .layout_no_wrap(date.clone(), font(type_scale::BODY_SMALL), self.theme.muted)
                .size()
                .x
        } else {
            0.0
        };
        let pill_w = clock_w + if show_date { date_w + 34.0 } else { 0.0 } + 36.0;
        let pill = Rect::from_min_size(
            Pos2::new(search_center.x - 44.0 - pill_w, y - 24.0),
            Vec2::new(pill_w, 48.0),
        );
        text_backdrop(&painter, pill, self.theme, 150);
        painter.text(
            Pos2::new(pill.right() - 18.0, y),
            Align2::RIGHT_CENTER,
            clock,
            tabular(27.0),
            self.theme.ink,
        );
        if show_date {
            painter.text(
                Pos2::new(pill.right() - 18.0 - clock_w - 16.0, y),
                Align2::RIGHT_CENTER,
                date,
                font(type_scale::BODY_SMALL),
                alpha(self.theme.muted, 235),
            );
        }
    }
}
