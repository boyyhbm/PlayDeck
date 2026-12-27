//! Верхняя панель: логотип, геймпад, дата/часы, кнопки.
use super::super::*;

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

    /// Верхняя панель: логотип, статус геймпада, дата, часы и видимые
    /// кнопки настроек и питания (как на приставке). С геймпада сюда
    /// попадают стрелкой вверх из библиотеки.
    pub(in crate::app) fn draw_top_bar(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let painter = ui.painter().clone();
        let y = rect.top() + 46.0;
        // Единый знак PlayDeck: монохромный квадрат с Play.
        let logo_rect = Rect::from_center_size(Pos2::new(rect.left() + 76.0, y), Vec2::splat(34.0));
        painter.rect_filled(logo_rect, CornerRadius::same(9), self.theme.accent);
        if let Some(tex) = self.ensure_mono_logo(ui.ctx()) {
            painter.image(
                tex.id(),
                logo_rect.shrink(3.0),
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                self.theme.on_accent,
            );
        }
        painter.text(
            Pos2::new(rect.left() + 106.0, y),
            Align2::LEFT_CENTER,
            "P L A Y D E C K",
            extrabold(19.0),
            self.theme.ink,
        );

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

        // Кнопки поиска, профиля, настроек и питания справа.
        let power_center = Pos2::new(rect.right() - 64.0, y);
        let gear_center = Pos2::new(rect.right() - 128.0, y);
        let profile_center = Pos2::new(rect.right() - 192.0, y);
        let search_center = Pos2::new(rect.right() - 256.0, y);
        for (idx, center) in [
            (0usize, search_center),
            (1usize, profile_center),
            (2usize, gear_center),
            (3usize, power_center),
        ] {
            let btn = Rect::from_center_size(center, Vec2::splat(52.0));
            let resp = ui.interact(btn, egui::Id::new(("topbar", idx)), Sense::click());
            let focused = self.focus_zone == FocusZone::TopBar && self.top_focus == idx;
            if focused {
                painter.circle_filled(center, 30.0, alpha(self.theme.accent, 70));
                painter.circle_stroke(center, 30.0, Stroke::new(2.5_f32, self.theme.ink));
            }
            painter.circle_filled(
                center,
                24.0,
                alpha(
                    self.theme.ink,
                    if resp.hovered() || focused { 52 } else { 26 },
                ),
            );
            painter.circle_stroke(
                center,
                24.0,
                Stroke::new(1.2_f32, alpha(self.theme.ink, 110)),
            );
            match idx {
                3 => draw_power_glyph(&painter, center, 11.0, self.theme.ink),
                2 => {
                    painter.text(
                        center,
                        Align2::CENTER_CENTER,
                        "⚙",
                        semibold(21.0),
                        self.theme.ink,
                    );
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
                        Stroke::new(2.4_f32, self.theme.ink),
                    );
                    painter.line_segment(
                        [center + Vec2::new(3.0, 3.0), center + Vec2::new(10.0, 10.0)],
                        Stroke::new(2.8_f32, self.theme.ink),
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

        // Часы табличными цифрами в поле фиксированной ширины:
        // время не прыгает при смене минут.
        let clock_w = 92.0;
        let clock_right = search_center.x - 44.0;
        text_backdrop(
            &painter,
            Rect::from_min_size(
                Pos2::new(clock_right - clock_w - 14.0, y - 22.0),
                Vec2::new(clock_w + 28.0, 44.0),
            ),
            self.theme,
            100,
        );
        painter.text(
            Pos2::new(clock_right, y),
            Align2::RIGHT_CENTER,
            clock,
            tabular(26.0),
            self.theme.ink,
        );
        // Статус геймпада и дата не должны уезжать под логотип.
        let status = format!("{pad_label}   ·   {date}");
        let status_max = (clock_right - clock_w - 42.0) - (rect.left() + 340.0);
        if status_max > 120.0 {
            let status_w = painter
                .layout_no_wrap(status.clone(), font(16.0), self.theme.muted)
                .size()
                .x
                .min(status_max);
            text_backdrop(
                &painter,
                Rect::from_min_size(
                    Pos2::new(clock_right - clock_w - 42.0 - status_w - 16.0, y - 19.0),
                    Vec2::new(status_w + 32.0, 38.0),
                ),
                self.theme,
                100,
            );
            let clipped = painter.with_clip_rect(Rect::from_min_max(
                Pos2::new(clock_right - clock_w - 42.0 - status_max, y - 16.0),
                Pos2::new(clock_right - clock_w - 42.0, y + 16.0),
            ));
            clipped.text(
                Pos2::new(clock_right - clock_w - 42.0, y),
                Align2::RIGHT_CENTER,
                status,
                font(16.0),
                alpha(self.theme.muted, 230),
            );
        }
    }
}
