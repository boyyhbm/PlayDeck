use super::*;

/// Картинка «cover» на весь прямоугольник с Ken Burns и параллаксом
/// (parallax — сдвиг центра в UV, см. parallax_offset).
pub(super) fn draw_cover_image(
    painter: &egui::Painter,
    rect: Rect,
    tex: &TextureHandle,
    alpha_u8: u8,
    phase: f32,
    dir: f32,
    parallax: f32,
) {
    let img = tex.size_vec2();
    if img.x <= 0.0 || img.y <= 0.0 {
        return;
    }
    let rect_aspect = rect.width() / rect.height();
    let img_aspect = img.x / img.y;
    let (mut uv_w, mut uv_h) = if img_aspect > rect_aspect {
        (rect_aspect / img_aspect, 1.0)
    } else {
        (1.0, img_aspect / rect_aspect)
    };
    let zoom = ken_burns_zoom(phase, dir);
    uv_w /= zoom;
    uv_h /= zoom;
    let pan = ken_burns_pan(phase, dir);
    let cx = (0.5 + pan + parallax).clamp(uv_w / 2.0, 1.0 - uv_w / 2.0);
    let cy = (0.46 + pan * 0.4).clamp(uv_h / 2.0, 1.0 - uv_h / 2.0);
    let uv = Rect::from_center_size(Pos2::new(cx, cy), Vec2::new(uv_w, uv_h));
    let color = Color32::from_rgba_unmultiplied(255, 255, 255, alpha_u8);
    let mut mesh = egui::epaint::Mesh::with_texture(tex.id());
    for (pos, uv_pos) in [
        (rect.left_top(), uv.left_top()),
        (rect.right_top(), uv.right_top()),
        (rect.right_bottom(), uv.right_bottom()),
        (rect.left_bottom(), uv.left_bottom()),
    ] {
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv: uv_pos,
            color,
        });
    }
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(Shape::mesh(mesh));
}

pub(super) fn gradient_rect(painter: &egui::Painter, rect: Rect, corners: [Color32; 4]) {
    let mut mesh = egui::epaint::Mesh::default();
    for (pos, color) in [
        (rect.left_top(), corners[0]),
        (rect.right_top(), corners[1]),
        (rect.right_bottom(), corners[2]),
        (rect.left_bottom(), corners[3]),
    ] {
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv: Pos2::ZERO,
            color,
        });
    }
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(Shape::mesh(mesh));
}

pub(super) fn draw_rounded_image(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    tex: &TextureHandle,
    tint: Color32,
) {
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let corners = [
        (Pos2::new(rect.right() - r, rect.top() + r), -90.0f32),
        (Pos2::new(rect.right() - r, rect.bottom() - r), 0.0),
        (Pos2::new(rect.left() + r, rect.bottom() - r), 90.0),
        (Pos2::new(rect.left() + r, rect.top() + r), 180.0),
    ];
    let mut mesh = egui::epaint::Mesh::with_texture(tex.id());
    let uv_of = |pos: Pos2| {
        Pos2::new(
            (pos.x - rect.left()) / rect.width(),
            (pos.y - rect.top()) / rect.height(),
        )
    };
    mesh.vertices.push(egui::epaint::Vertex {
        pos: rect.center(),
        uv: Pos2::new(0.5, 0.5),
        color: tint,
    });
    let steps = 6;
    for (center, start_deg) in corners {
        for s in 0..=steps {
            let ang = (start_deg + 90.0 * s as f32 / steps as f32).to_radians();
            let pos = Pos2::new(center.x + r * ang.cos(), center.y + r * ang.sin());
            mesh.vertices.push(egui::epaint::Vertex {
                pos,
                uv: uv_of(pos),
                color: tint,
            });
        }
    }
    let n = mesh.vertices.len() as u32;
    for i in 1..n {
        let next = if i + 1 < n { i + 1 } else { 1 };
        mesh.indices.extend_from_slice(&[0, i, next]);
    }
    painter.add(Shape::mesh(mesh));
}

/// Круглый цветной бейдж кнопки геймпада (Xbox A/B/X/Y или символы
/// DualSense ✕○□△ в фирменных цветах). Без геймпада — нейтральный
/// бейдж с клавишей клавиатуры.
pub(super) fn draw_button_badge(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    kind: PadKind,
    button: Option<Button>,
    keyboard_label: &str,
) {
    draw_button_badge_styled(painter, center, radius, kind, button, keyboard_label, false)
}

/// `on_light` — бейдж на белой кнопке: клавиатурная пилюля тёмная,
/// иначе белый Enter на белом не читается.
pub(super) fn draw_button_badge_styled(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    kind: PadKind,
    button: Option<Button>,
    keyboard_label: &str,
    on_light: bool,
) {
    match (kind, button) {
        (PadKind::None, _) | (_, None) => {
            // Клавиша клавиатуры: широкая пилюля вместо круга.
            let w = (keyboard_label.chars().count() as f32 * 8.0 + 18.0).max(radius * 2.0);
            let rect = Rect::from_center_size(center, Vec2::new(w, radius * 2.0));
            let (fill, stroke, text) = if on_light {
                (
                    Color32::from_rgb(24, 30, 46),
                    alpha(Color32::BLACK, 90),
                    INK,
                )
            } else {
                (alpha(INK, 30), alpha(INK, 140), INK)
            };
            painter.rect_filled(rect, CornerRadius::same(radius as u8), fill);
            painter.rect_stroke(
                rect,
                CornerRadius::same(radius as u8),
                Stroke::new(1.2_f32, stroke),
                egui::StrokeKind::Inside,
            );
            painter.text(
                center,
                Align2::CENTER_CENTER,
                keyboard_label,
                semibold(12.5),
                text,
            );
        }
        (kind, Some(button)) => {
            let (r, g, b) = button_color(kind, button);
            let fill = Color32::from_rgb(r, g, b);
            // Тень и объём: тёмная подложка со сдвигом, блик сверху.
            painter.circle_filled(
                center + Vec2::new(0.0, 2.5),
                radius,
                alpha(Color32::BLACK, 140),
            );
            painter.circle_filled(center, radius, fill);
            painter.circle_filled(
                center + Vec2::new(-radius * 0.32, -radius * 0.38),
                radius * 0.42,
                alpha(Color32::WHITE, 52),
            );
            painter.circle_stroke(
                center,
                radius,
                Stroke::new(1.0_f32, alpha(Color32::WHITE, 90)),
            );
            let glyph = button_label(kind, button);
            // Жёлтая Y и розовая □ — тёмный глиф для контраста.
            let glyph_color = if matches!(button, Button::North) && kind != PadKind::DualSense {
                Color32::from_rgb(40, 30, 0)
            } else {
                Color32::WHITE
            };
            painter.text(
                center + Vec2::new(0.0, 0.5),
                Align2::CENTER_CENTER,
                glyph,
                extrabold(if glyph.chars().count() > 1 {
                    radius * 0.72
                } else {
                    radius * 1.05
                }),
                glyph_color,
            );
        }
    }
}

/// Ширина бейджа (для раскладки подсказок).
pub(super) fn badge_width(kind: PadKind, keyboard_label: &str, radius: f32) -> f32 {
    if kind == PadKind::None {
        (keyboard_label.chars().count() as f32 * 8.0 + 18.0).max(radius * 2.0)
    } else {
        radius * 2.0
    }
}

impl PlayDeck {
    pub(super) fn draw(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, dt: f32) {
        let rect = ui.max_rect();
        let painter = ui.painter().clone();
        let (deep, glow, accent) = self
            .library
            .games
            .get(self.selected)
            .map(|g| palette_for(&g.title))
            .unwrap_or((BG, Color32::from_rgb(24, 44, 86), ACCENT));

        self.draw_background(&painter, rect, deep, glow);
        self.draw_top_bar(ui, rect);

        if self.library.games.is_empty() {
            self.draw_empty(ui, rect, accent);
        } else {
            self.draw_hero(ui, rect, accent);
            self.draw_rows(ui, rect, accent, dt);
        }

        self.draw_frame_dots(&painter, rect);
        self.draw_hints(ui, rect);
        self.draw_toast(&painter, rect);
        let _ = ctx;
    }

    pub(super) fn draw_background(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        deep: Color32,
        glow: Color32,
    ) {
        let t = self.started.elapsed().as_secs_f32();
        for i in 0..48 {
            let f = i as f32 / 47.0;
            let color = mix(mix(deep, BG, 0.25), BG, f.powf(1.4));
            let y0 = rect.top() + rect.height() * f;
            let y1 = rect.top() + rect.height() * (f + 1.0 / 48.0) + 1.0;
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(rect.left(), y0), Pos2::new(rect.right(), y1)),
                CornerRadius::ZERO,
                color,
            );
        }
        let drift = if self.settings.reduce_motion {
            0.0
        } else {
            (t * 0.07).sin() * 26.0
        };
        for (cx, cy, r, a) in [
            (0.82, 0.16, 420.0, 52u8),
            (0.94, 0.42, 300.0, 36),
            (0.68, 0.05, 240.0, 30),
        ] {
            for step in 0..14 {
                let f = step as f32 / 14.0;
                painter.circle_filled(
                    Pos2::new(
                        rect.left() + rect.width() * cx + drift,
                        rect.top() + rect.height() * cy,
                    ),
                    r * (1.0 - f * 0.55),
                    alpha(glow, (a as f32 * 0.16) as u8),
                );
            }
        }
        let fade_elapsed = self.frame_since.elapsed().as_secs_f32();
        let fade_t = if self.settings.reduce_motion {
            1.0
        } else {
            smoothstep(fade_elapsed / FADE_SECS)
        };
        let parallax = if self.settings.reduce_motion {
            0.0
        } else {
            parallax_offset(self.parallax.0, self.parallax.1.elapsed().as_secs_f32())
        };
        if let Some(fading) = &self.fading {
            if fade_t < 1.0 {
                // Уходящий кадр не замирает: его Ken Burns продолжается
                // весь кроссфейд, параллакс у него вдвое слабее — слои
                // расходятся, как в кино.
                let phase = fading.phase + fade_elapsed / FRAME_SECS;
                draw_cover_image(
                    painter,
                    rect,
                    &fading.tex,
                    255,
                    phase,
                    fading.dir,
                    parallax * 0.5,
                );
            }
        }
        if let Some(tex) = self.current_frame() {
            // Один кадр (только hero, без скриншотов) движется
            // туда-обратно и не замирает; несколько — по очереди.
            let frame_count = self
                .selected_id()
                .and_then(|id| self.backdrops.get(&id).map(|b| b.frames.len()))
                .unwrap_or(1);
            let phase = if self.settings.reduce_motion {
                0.5
            } else {
                ken_burns_phase(fade_elapsed, FRAME_SECS, frame_count <= 1)
            };
            let a = if self.fading.is_some() {
                (fade_t * 255.0) as u8
            } else {
                255
            };
            draw_cover_image(painter, rect, &tex, a, phase, self.frame_dir(), parallax);
        }
        let shade = Color32::from_rgb(4, 6, 11);
        gradient_rect(
            painter,
            rect,
            [
                alpha(shade, 205),
                alpha(shade, 30),
                alpha(shade, 30),
                alpha(shade, 205),
            ],
        );
        gradient_rect(
            painter,
            Rect::from_min_max(
                Pos2::new(rect.left(), rect.bottom() - rect.height() * 0.52),
                rect.right_bottom(),
            ),
            [
                alpha(shade, 0),
                alpha(shade, 0),
                alpha(shade, 235),
                alpha(shade, 235),
            ],
        );
        gradient_rect(
            painter,
            Rect::from_min_max(rect.left_top(), Pos2::new(rect.right(), rect.top() + 130.0)),
            [
                alpha(shade, 150),
                alpha(shade, 150),
                alpha(shade, 0),
                alpha(shade, 0),
            ],
        );
    }

    pub(super) fn clock_strings(&mut self) -> (String, String) {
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
    pub(super) fn draw_top_bar(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let painter = ui.painter().clone();
        let y = rect.top() + 46.0;
        painter.text(
            Pos2::new(rect.left() + 64.0, y),
            Align2::LEFT_CENTER,
            "▶",
            semibold(20.0),
            INK,
        );
        painter.text(
            Pos2::new(rect.left() + 94.0, y),
            Align2::LEFT_CENTER,
            "P L A Y D E C K",
            extrabold(19.0),
            INK,
        );

        let (date, clock) = self.clock_strings();
        let pad_label = match self.pads.kind {
            PadKind::None => self.t("pad_none").to_string(),
            _ => {
                let name = self.pads.name.clone().unwrap_or_else(|| "Gamepad".into());
                if self.pads.connected_count > 1 {
                    format!("{name} +{}", self.pads.connected_count - 1)
                } else {
                    name
                }
            }
        };

        // Кнопки поиска, настроек и питания справа.
        let power_center = Pos2::new(rect.right() - 64.0, y);
        let gear_center = Pos2::new(rect.right() - 128.0, y);
        let search_center = Pos2::new(rect.right() - 192.0, y);
        for (idx, center) in [
            (0usize, search_center),
            (1usize, gear_center),
            (2usize, power_center),
        ] {
            let btn = Rect::from_center_size(center, Vec2::splat(52.0));
            let resp = ui.interact(btn, egui::Id::new(("topbar", idx)), Sense::click());
            let focused = self.focus_zone == FocusZone::TopBar && self.top_focus == idx;
            if focused {
                painter.circle_filled(center, 30.0, alpha(ACCENT, 70));
                painter.circle_stroke(center, 30.0, Stroke::new(2.5_f32, INK));
            }
            painter.circle_filled(
                center,
                24.0,
                alpha(INK, if resp.hovered() || focused { 52 } else { 26 }),
            );
            painter.circle_stroke(center, 24.0, Stroke::new(1.2_f32, alpha(INK, 110)));
            match idx {
                2 => draw_power_glyph(&painter, center, 11.0, INK),
                1 => {
                    painter.text(center, Align2::CENTER_CENTER, "⚙", semibold(21.0), INK);
                }
                _ => {
                    // Лупа: окружность + ручка.
                    painter.circle_stroke(
                        center + Vec2::new(-3.0, -3.0),
                        8.0,
                        Stroke::new(2.4_f32, INK),
                    );
                    painter.line_segment(
                        [center + Vec2::new(3.0, 3.0), center + Vec2::new(10.0, 10.0)],
                        Stroke::new(2.8_f32, INK),
                    );
                }
            }
            if resp.hovered() && self.mouse_moved {
                self.focus_zone = FocusZone::TopBar;
                self.top_focus = idx;
            }
            if resp.clicked() {
                match idx {
                    0 => self.open_search(),
                    1 => self.open_settings(),
                    _ => self.open_dialog(Dialog::Power),
                }
            }
        }

        let clock_w = painter
            .layout_no_wrap(clock.clone(), extrabold(24.0), INK)
            .size()
            .x;
        let clock_right = search_center.x - 44.0;
        painter.text(
            Pos2::new(clock_right, y),
            Align2::RIGHT_CENTER,
            clock,
            extrabold(24.0),
            INK,
        );
        // Статус геймпада и дата не должны уезжать под логотип.
        let status = format!("{pad_label}   ·   {date}");
        let status_max = (clock_right - clock_w - 28.0) - (rect.left() + 330.0);
        if status_max > 120.0 {
            let clipped = painter.with_clip_rect(Rect::from_min_max(
                Pos2::new(clock_right - clock_w - 28.0 - status_max, y - 16.0),
                Pos2::new(clock_right - clock_w - 28.0, y + 16.0),
            ));
            clipped.text(
                Pos2::new(clock_right - clock_w - 28.0, y),
                Align2::RIGHT_CENTER,
                status,
                font(16.0),
                alpha(MUTED, 230),
            );
        }
    }

    pub(super) fn hero_cache(&mut self) -> Option<&HeroCache> {
        let game = self.library.games.get(self.selected)?;
        let game_id = game.id.clone();
        if self
            .hero_cache
            .as_ref()
            .map(|c| c.game_id != game_id)
            .unwrap_or(true)
        {
            let backdrop = self.backdrops.get(&game_id);
            let mut badge_parts = vec![source_label(self.lang(), &game.source).to_string()];
            if game.favorite {
                badge_parts.push("★".to_string());
            }
            if let Some(b) = backdrop {
                badge_parts.extend(b.genres.iter().cloned());
            }
            let title_size = if game.title.chars().count() > 26 {
                46.0
            } else if game.title.chars().count() > 16 {
                58.0
            } else {
                76.0
            };
            let lang = self.lang();
            let mut chips: Vec<String> = vec![format!(
                "{}: {}",
                tr(lang, "source"),
                source_label(lang, &game.source)
            )];
            if let Some(size) = game.size_on_disk {
                chips.push(format!(
                    "{}: {:.1} {}",
                    tr(lang, "size"),
                    size as f64 / 1_073_741_824.0,
                    tr(lang, "gb")
                ));
            }
            if game.playtime_secs > 60 {
                chips.push(format!(
                    "{}: {}",
                    tr(lang, "playtime"),
                    format_playtime(lang, game.playtime_secs)
                ));
            }
            if let Some(last) = game.last_played {
                chips.push(format!(
                    "{}: {}",
                    tr(lang, "last_launch"),
                    format_last_played(lang, last)
                ));
            } else {
                chips.push(tr(lang, "never_played").into());
            }
            if let Some(appid) = game.appid {
                chips.push(format!("Steam AppID: {appid}"));
            }
            self.hero_cache = Some(HeroCache {
                game_id,
                badge: badge_parts.join("  ·  "),
                title: game.title.clone(),
                title_size,
                description: backdrop.and_then(|b| b.description.clone()),
                chips,
            });
        }
        self.hero_cache.as_ref()
    }

    pub(super) fn draw_hero(&mut self, ui: &mut egui::Ui, rect: Rect, accent: Color32) {
        let painter = ui.painter().clone();
        let x = rect.left() + 72.0;
        let title_y = rect.top() + rect.height() * 0.255;
        let Some(hero) = self.hero_cache() else {
            return;
        };
        // Копируем только строки hero-блока (кэш), а не всю игру/библиотеку.
        let badge = hero.badge.clone();
        let title = hero.title.clone();
        let title_size = hero.title_size;
        let description = hero.description.clone();
        let chips = hero.chips.clone();

        let badge_font = semibold(13.5);
        let badge_text_w = painter
            .layout_no_wrap(badge.clone(), badge_font.clone(), INK)
            .size()
            .x;
        let badge_rect = Rect::from_min_size(
            Pos2::new(x, title_y - 104.0),
            Vec2::new(badge_text_w + 34.0, 32.0),
        );
        painter.rect_filled(
            badge_rect,
            CornerRadius::same(16),
            alpha(Color32::BLACK, 110),
        );
        painter.rect_stroke(
            badge_rect,
            CornerRadius::same(16),
            Stroke::new(1.0_f32, alpha(accent, 190)),
            egui::StrokeKind::Inside,
        );
        painter.text(
            badge_rect.center(),
            Align2::CENTER_CENTER,
            badge,
            badge_font,
            INK,
        );

        // Длинные названия не уезжают за край: шрифт ужимается под
        // ширину экрана, в пределе — многоточие.
        let max_title_w = rect.width() - 144.0;
        let mut fitted_size = title_size;
        let mut fitted_title = title.clone();
        loop {
            let w = painter
                .layout_no_wrap(fitted_title.clone(), extrabold(fitted_size), INK)
                .size()
                .x;
            if w <= max_title_w {
                break;
            }
            if fitted_size > 30.0 {
                fitted_size *= (max_title_w / w).clamp(0.7, 0.97);
            } else {
                fitted_title = truncate(&fitted_title, fitted_title.chars().count() - 1);
                if fitted_title.chars().count() <= 4 {
                    break;
                }
            }
        }
        // Тень заголовка для читаемости поверх арта.
        painter.text(
            Pos2::new(x, title_y + 3.0),
            Align2::LEFT_CENTER,
            &fitted_title,
            extrabold(fitted_size),
            alpha(Color32::BLACK, 160),
        );
        painter.text(
            Pos2::new(x - 2.0, title_y),
            Align2::LEFT_CENTER,
            &fitted_title,
            extrabold(fitted_size),
            INK,
        );

        let mut cursor_y = title_y + fitted_size * 0.62 + 14.0;
        if let Some(desc) = description {
            let wrap = (rect.width() * 0.44).min(760.0);
            let galley = painter.layout(desc, font(18.5), alpha(MUTED, 245), wrap);
            let lines = galley.rows.len().min(2);
            let height = galley.size().y / galley.rows.len().max(1) as f32 * lines as f32;
            let clipped = painter.with_clip_rect(Rect::from_min_size(
                Pos2::new(x, cursor_y),
                Vec2::new(wrap, height + 4.0),
            ));
            clipped.galley(Pos2::new(x, cursor_y), galley, alpha(MUTED, 245));
            cursor_y += height + 18.0;
        }

        let mut chip_x = x;
        let chip_y = cursor_y + 12.0;
        for chip in &chips {
            let w = painter
                .layout_no_wrap(chip.clone(), semibold(14.5), INK)
                .size()
                .x
                + 30.0;
            if chip_x + w > rect.left() + rect.width() * 0.72 {
                break;
            }
            let chip_rect = Rect::from_min_size(Pos2::new(chip_x, chip_y), Vec2::new(w, 34.0));
            painter.rect_filled(
                chip_rect,
                CornerRadius::same(17),
                alpha(Color32::BLACK, 105),
            );
            painter.rect_stroke(
                chip_rect,
                CornerRadius::same(17),
                Stroke::new(1.0_f32, alpha(INK, 52)),
                egui::StrokeKind::Inside,
            );
            painter.text(
                chip_rect.center(),
                Align2::CENTER_CENTER,
                chip,
                semibold(14.5),
                alpha(INK, 238),
            );
            chip_x += w + 10.0;
        }
        cursor_y = chip_y + 34.0;

        // Кнопка «Играть» в стиле PS5: белая пилюля с цветным бейджем.
        let play_rect = Rect::from_min_size(Pos2::new(x, cursor_y + 26.0), Vec2::new(258.0, 58.0));
        let resp = ui.interact(play_rect, egui::Id::new("play"), Sense::click());
        painter.rect_filled(
            play_rect.translate(Vec2::new(0.0, 8.0)),
            CornerRadius::same(29),
            alpha(Color32::BLACK, 120),
        );
        if self.focus_zone == FocusZone::Library {
            painter.rect_stroke(
                play_rect.expand(3.0),
                CornerRadius::same(32),
                Stroke::new(2.0_f32, alpha(INK, 200)),
                egui::StrokeKind::Outside,
            );
        }
        painter.rect_filled(
            play_rect,
            CornerRadius::same(29),
            if resp.hovered() {
                Color32::WHITE
            } else {
                Color32::from_rgb(238, 241, 248)
            },
        );
        painter.text(
            Pos2::new(play_rect.left() + 34.0, play_rect.center().y),
            Align2::LEFT_CENTER,
            self.t("play"),
            semibold(20.0),
            Color32::from_rgb(8, 11, 18),
        );
        draw_button_badge_styled(
            &painter,
            Pos2::new(play_rect.right() - 38.0, play_rect.center().y),
            16.0,
            self.pads.kind,
            bound_button(&self.settings, "confirm"),
            "Enter",
            true,
        );
        if resp.clicked() {
            self.launch_selected();
        }
    }

    /// Ряды как на PS5: «Продолжить», «Избранное», источники.
    /// Фокусный ряд — крупные карточки, соседние выглядывают сверху
    /// и снизу; вертикальная прокрутка анимируется за фокусом.
    pub(super) fn draw_rows(&mut self, ui: &mut egui::Ui, rect: Rect, accent: Color32, dt: f32) {
        let painter = ui.painter().clone();
        let left = rect.left() + 72.0;
        let rows_top = rect.top() + rect.height() * 0.50;
        let rows_bottom = rect.bottom() - 92.0;
        const CARD_W: f32 = 156.0;
        const CARD_H: f32 = 234.0;
        const GAP: f32 = 20.0;
        const TITLE_H: f32 = 40.0;
        const BLOCK_H: f32 = TITLE_H + CARD_H + 34.0;

        // Анимация вертикальной прокрутки к фокусному ряду.
        let target = self.row_focus as f32;
        let speed = if self.settings.reduce_motion {
            1.0
        } else {
            1.0 - (-dt * 8.0).exp()
        };
        self.rows_scroll += (target - self.rows_scroll) * speed;
        if (target - self.rows_scroll).abs() < 0.002 {
            self.rows_scroll = target;
        }

        // Сводка библиотеки справа от заголовка фокусного ряда.
        let summary = {
            let mut parts = vec![format!("Steam: {}", self.counts.steam)];
            if self.counts.epic > 0 {
                parts.push(format!("Epic: {}", self.counts.epic));
            }
            if self.counts.gog > 0 {
                parts.push(format!("GOG: {}", self.counts.gog));
            }
            if self.counts.xbox > 0 {
                parts.push(format!("Xbox: {}", self.counts.xbox));
            }
            parts.push(format!("{}: {}", self.t("row_local"), self.counts.local));
            parts.push(format!(
                "{}: {}",
                self.t("row_browser"),
                self.counts.browser
            ));
            parts.join("  ·  ")
        };
        painter.text(
            Pos2::new(rect.right() - 72.0, rows_top + 8.0),
            Align2::RIGHT_CENTER,
            summary,
            semibold(14.5),
            alpha(MUTED, 205),
        );

        let hover_select_allowed =
            self.mouse_moved && self.last_pad_nav.elapsed() > Duration::from_millis(600);
        let clip = painter.with_clip_rect(Rect::from_min_max(
            Pos2::new(rect.left(), rows_top - 6.0),
            Pos2::new(rect.right(), rows_bottom),
        ));

        for row_idx in 0..self.rows.len() {
            let row = self.rows[row_idx].clone();
            let block_y = rows_top + (row_idx as f32 - self.rows_scroll) * BLOCK_H;
            if block_y + BLOCK_H < rows_top - 10.0 || block_y > rows_bottom {
                continue;
            }
            let focused_row = row_idx == self.row_focus;
            let title_alpha = if focused_row { 255 } else { 150 };
            clip.text(
                Pos2::new(left, block_y + 14.0),
                Align2::LEFT_CENTER,
                self.t(row.kind.title_key()),
                extrabold(if focused_row { 23.0 } else { 19.0 }),
                alpha(INK, title_alpha),
            );
            if focused_row {
                let col = row
                    .indices
                    .iter()
                    .position(|&i| i == self.selected)
                    .unwrap_or(0);
                clip.text(
                    Pos2::new(
                        left + clip
                            .layout_no_wrap(
                                self.t(row.kind.title_key()).to_string(),
                                extrabold(23.0),
                                INK,
                            )
                            .size()
                            .x
                            + 18.0,
                        block_y + 15.0,
                    ),
                    Align2::LEFT_CENTER,
                    format!("{} {} {}", col + 1, self.t("of"), row.indices.len()),
                    semibold(14.5),
                    alpha(MUTED, 215),
                );
            }

            // Горизонтальная прокрутка ряда за выбранной карточкой.
            let col = row
                .indices
                .iter()
                .position(|&i| i == self.selected)
                .unwrap_or_else(|| self.row_cols.get(row.kind.id()).copied().unwrap_or(0));
            let total_w = row.indices.len() as f32 * (CARD_W + GAP) - GAP;
            let max_scroll = (total_w - (rect.width() - left * 2.0 + rect.left() * 2.0)).max(0.0);
            let target_scroll = (col as f32 * (CARD_W + GAP)
                - (rect.width() - 144.0 - CARD_W) * 0.36)
                .clamp(0.0, max_scroll);
            let scroll_entry = self
                .row_scrolls
                .entry(row.kind.id().to_string())
                .or_insert(target_scroll);
            *scroll_entry += (target_scroll - *scroll_entry) * speed;
            if (target_scroll - *scroll_entry).abs() < 0.5 {
                *scroll_entry = target_scroll;
            }
            let scroll = *scroll_entry;

            let cards_y = block_y + TITLE_H;
            for (col_idx, &game_idx) in row.indices.iter().enumerate() {
                let x = left + col_idx as f32 * (CARD_W + GAP) - scroll;
                if x + CARD_W < rect.left() - 40.0 || x > rect.right() + 40.0 {
                    continue;
                }
                let is_selected = focused_row && game_idx == self.selected;
                // Анимация подъёма выбранной карточки.
                let game_id = self.library.games[game_idx].id.clone();
                // Анимация по (ряд, игра): одна игра в нескольких рядах
                // не должна дёргать карточку в соседнем ряду.
                let anim_key = format!("{}:{game_id}", row.kind.id());
                let anim_entry = self.card_anim.entry(anim_key).or_insert(0.0);
                let anim_target = if is_selected { 1.0 } else { 0.0 };
                *anim_entry += (anim_target - *anim_entry)
                    * if self.settings.reduce_motion {
                        1.0
                    } else {
                        1.0 - (-dt * 11.0).exp()
                    };
                let a = smoothstep(*anim_entry);
                let scale = 1.0 + a * 0.13;
                let w = CARD_W * scale;
                let h = CARD_H * scale;
                let card = Rect::from_min_size(
                    Pos2::new(x - (w - CARD_W) / 2.0, cards_y - a * 7.0),
                    Vec2::new(w, h),
                );
                self.draw_card(
                    ui,
                    &clip,
                    card,
                    game_idx,
                    a,
                    accent,
                    hover_select_allowed,
                    row_idx,
                );
            }
        }
    }

    /// Одна карточка игры в ряду.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_card(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        card: Rect,
        game_idx: usize,
        a: f32,
        accent: Color32,
        hover_select_allowed: bool,
        row_idx: usize,
    ) {
        let radius = 17.0 + a * 4.0;
        let rounding = CornerRadius::same(radius as u8);
        painter.rect_filled(
            card.translate(Vec2::new(0.0, 14.0 + a * 10.0)),
            rounding,
            alpha(Color32::BLACK, 130),
        );
        if a > 0.02 {
            painter.rect_filled(
                card.expand(11.0 * a),
                CornerRadius::same(25),
                alpha(accent, (52.0 * a) as u8),
            );
        }
        let dim = (165.0 + 90.0 * a) as u8;
        let (game_id, cover, title, source, favorite) = {
            let game = &self.library.games[game_idx];
            (
                game.id.clone(),
                game.cover.clone(),
                game.title.clone(),
                game.source.clone(),
                game.favorite,
            )
        };
        let tex = self.texture_for(&game_id, cover.as_ref());
        match tex {
            Some(tex) => {
                draw_rounded_image(
                    painter,
                    card,
                    radius,
                    &tex,
                    Color32::from_rgb(dim, dim, dim),
                );
            }
            None => {
                let (deep, glow, acc) = palette_for(&title);
                let clipped = painter.with_clip_rect(card);
                for step in 0..24 {
                    let f = step as f32 / 23.0;
                    let c = mix(glow, deep, f);
                    let y0 = card.top() + card.height() * f;
                    let y1 = card.top() + card.height() * (f + 1.0 / 24.0) + 1.0;
                    clipped.rect_filled(
                        Rect::from_min_max(Pos2::new(card.left(), y0), Pos2::new(card.right(), y1)),
                        CornerRadius::ZERO,
                        c,
                    );
                }
                clipped.circle_filled(
                    Pos2::new(card.right() - 16.0, card.top() + 32.0),
                    48.0,
                    alpha(acc, 70),
                );
                let initial = title
                    .chars()
                    .next()
                    .unwrap_or('▶')
                    .to_uppercase()
                    .to_string();
                clipped.text(
                    Pos2::new(card.center().x, card.center().y - 14.0),
                    Align2::CENTER_CENTER,
                    initial,
                    extrabold(76.0),
                    alpha(INK, 235),
                );
            }
        }
        gradient_rect(
            &painter.with_clip_rect(card),
            Rect::from_min_max(
                Pos2::new(card.left(), card.bottom() - 88.0),
                card.right_bottom(),
            ),
            [alpha(BG, 0), alpha(BG, 0), alpha(BG, 218), alpha(BG, 218)],
        );
        let clipped = painter.with_clip_rect(card);
        // Название ужимается по ширине карточки, а не по числу букв.
        let mut shown_title = title.clone();
        while painter
            .layout_no_wrap(shown_title.clone(), semibold(14.5), INK)
            .size()
            .x
            > card.width() - 26.0
            && shown_title.chars().count() > 4
        {
            shown_title = truncate(&shown_title, shown_title.chars().count() - 1);
        }
        clipped.text(
            Pos2::new(card.left() + 14.0, card.bottom() - 27.0),
            Align2::LEFT_CENTER,
            shown_title,
            semibold(14.5),
            INK,
        );
        clipped.text(
            Pos2::new(card.left() + 14.0, card.bottom() - 50.0),
            Align2::LEFT_CENTER,
            source_label(self.lang(), &source),
            font(12.0),
            alpha(MUTED, 225),
        );
        if favorite {
            painter.circle_filled(
                Pos2::new(card.right() - 20.0, card.top() + 20.0),
                13.0,
                alpha(Color32::BLACK, 130),
            );
            painter.text(
                Pos2::new(card.right() - 20.0, card.top() + 20.5),
                Align2::CENTER_CENTER,
                "★",
                semibold(14.0),
                Color32::from_rgb(255, 201, 64),
            );
        }
        if a > 0.02 {
            painter.rect_stroke(
                card.expand(2.5 * a),
                CornerRadius::same((radius + 2.0) as u8),
                Stroke::new(2.5_f32, alpha(INK, (255.0 * a) as u8)),
                egui::StrokeKind::Inside,
            );
        }
        let resp = ui.interact(
            card,
            egui::Id::new(("card", row_idx, game_idx)),
            Sense::click(),
        );
        if resp.secondary_clicked() {
            self.row_focus = row_idx;
            self.set_selected(game_idx);
            self.focus_zone = FocusZone::Library;
            self.open_context();
        } else if resp.clicked() {
            let now = Instant::now();
            let double = matches!(self.last_click, Some((idx, at)) if idx == game_idx && now.duration_since(at).as_millis() < 450);
            self.row_focus = row_idx;
            self.set_selected(game_idx);
            self.focus_zone = FocusZone::Library;
            self.last_click = Some((game_idx, now));
            if double {
                self.launch_selected();
            }
        }
        if resp.hovered()
            && hover_select_allowed
            && (self.selected != game_idx || self.row_focus != row_idx)
        {
            self.row_focus = row_idx;
            self.set_selected(game_idx);
            self.focus_zone = FocusZone::Library;
        }
    }

    /// Пустая библиотека полностью управляется с геймпада: фокус на
    /// действиях, крестовина/стик — выбор, Confirm — выполнить.
    pub(super) fn draw_empty(&mut self, ui: &mut egui::Ui, rect: Rect, accent: Color32) {
        let painter = ui.painter().clone();
        let cx = rect.center().x;
        let cy = rect.center().y - 150.0;
        painter.circle_filled(Pos2::new(cx, cy - 110.0), 104.0, alpha(accent, 36));
        painter.text(
            Pos2::new(cx, cy - 110.0),
            Align2::CENTER_CENTER,
            "▶",
            extrabold(64.0),
            INK,
        );
        painter.text(
            Pos2::new(cx, cy),
            Align2::CENTER_CENTER,
            self.t("empty_title"),
            extrabold(46.0),
            INK,
        );
        painter.text(
            Pos2::new(cx, cy + 52.0),
            Align2::CENTER_CENTER,
            if self.scan_pending {
                self.t("empty_scanning")
            } else {
                self.t("empty_subtitle")
            },
            font(18.5),
            MUTED,
        );
        let actions = [
            self.t("empty_import"),
            self.t("empty_add_local"),
            self.t("empty_add_browser"),
            self.t("settings"),
        ];
        for (i, label) in actions.iter().enumerate() {
            let btn = Rect::from_center_size(
                Pos2::new(cx, cy + 122.0 + i as f32 * 72.0),
                Vec2::new(460.0, 58.0),
            );
            let resp = ui.interact(btn, egui::Id::new(("empty", i)), Sense::click());
            let focused = self.empty_focus == i;
            if resp.hovered() && self.mouse_moved {
                self.empty_focus = i;
            }
            painter.rect_filled(
                btn.translate(Vec2::new(0.0, 7.0)),
                CornerRadius::same(29),
                alpha(Color32::BLACK, 110),
            );
            if focused {
                painter.rect_stroke(
                    btn.expand(3.5),
                    CornerRadius::same(32),
                    Stroke::new(2.5_f32, INK),
                    egui::StrokeKind::Outside,
                );
            }
            painter.rect_filled(
                btn,
                CornerRadius::same(29),
                if focused {
                    Color32::WHITE
                } else {
                    alpha(INK, 30)
                },
            );
            painter.text(
                btn.center(),
                Align2::CENTER_CENTER,
                *label,
                semibold(18.5),
                if focused {
                    Color32::from_rgb(8, 11, 18)
                } else {
                    INK
                },
            );
            if focused {
                draw_button_badge_styled(
                    &painter,
                    Pos2::new(btn.right() - 40.0, btn.center().y),
                    15.0,
                    self.pads.kind,
                    bound_button(&self.settings, "confirm"),
                    "Enter",
                    true,
                );
            }
            if resp.clicked() {
                self.empty_focus = i;
                self.handle_empty_nav(Nav::Confirm);
            }
        }
    }

    /// Панель подсказок внизу: круглые цветные бейджи кнопок с учётом
    /// переназначения + действия мышью справа.
    pub(super) fn draw_hints(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let painter = ui.painter().clone();
        let panel = Rect::from_min_max(
            Pos2::new(rect.left() + 48.0, rect.bottom() - 78.0),
            Pos2::new(rect.right() - 48.0, rect.bottom() - 18.0),
        );
        painter.rect_filled(
            panel.translate(Vec2::new(0.0, 6.0)),
            CornerRadius::same(30),
            alpha(Color32::BLACK, 110),
        );
        painter.rect_filled(
            panel,
            CornerRadius::same(30),
            alpha(Color32::from_rgb(10, 13, 22), 196),
        );
        painter.rect_stroke(
            panel,
            CornerRadius::same(30),
            Stroke::new(1.0_f32, alpha(INK, 42)),
            egui::StrokeKind::Inside,
        );

        let empty = self.library.games.is_empty();
        let hints: [(&str, &str, &str); 6] = [
            (
                "confirm",
                if empty {
                    self.t("hint_choose")
                } else {
                    self.t("hint_play")
                },
                "Enter",
            ),
            ("context", self.t("hint_menu"), "M"),
            ("search", self.t("hint_search"), "/"),
            ("alt", self.t("hint_refresh"), "F5"),
            ("menu", self.t("hint_settings"), "F2"),
            ("back", self.t("hint_power"), "Esc"),
        ];
        let y = panel.center().y;
        let mut x = panel.left() + 28.0;
        for (action, label, key) in hints {
            if empty && (action == "context" || action == "search") {
                continue;
            }
            let r = 15.0;
            let bw = badge_width(self.pads.kind, key, r);
            draw_button_badge(
                &painter,
                Pos2::new(x + bw / 2.0, y),
                r,
                self.pads.kind,
                bound_button(&self.settings, action),
                key,
            );
            let label_w = painter
                .layout_no_wrap(label.to_string(), font(15.0), MUTED)
                .size()
                .x;
            painter.text(
                Pos2::new(x + bw + 10.0, y),
                Align2::LEFT_CENTER,
                label,
                font(15.0),
                MUTED,
            );
            x += bw + 10.0 + label_w + 30.0;
        }

        // Действия мышью справа.
        let mut rx = panel.right() - 20.0;
        for (id, label) in [
            ("add_browser", self.t("add_browser")),
            ("add_game", self.t("add_game")),
        ] {
            let label_w = painter
                .layout_no_wrap(label.to_string(), semibold(14.5), INK)
                .size()
                .x;
            let w = label_w + 34.0;
            rx -= w;
            let btn = Rect::from_min_size(Pos2::new(rx, y - 19.0), Vec2::new(w, 38.0));
            let resp = ui.interact(btn, egui::Id::new(id), Sense::click());
            painter.rect_filled(
                btn,
                CornerRadius::same(19),
                alpha(INK, if resp.hovered() { 52 } else { 24 }),
            );
            painter.text(
                btn.center(),
                Align2::CENTER_CENTER,
                label,
                semibold(14.5),
                INK,
            );
            if resp.clicked() {
                match id {
                    "add_browser" => self.show_browser_form = true,
                    "add_game" => self.add_game_dialog(),
                    _ => {}
                }
            }
            rx -= 10.0;
        }
    }

    pub(super) fn draw_toast(&self, painter: &egui::Painter, rect: Rect) {
        if let Some((text, at)) = &self.toast {
            let age = at.elapsed().as_secs_f32();
            if age < 3.6 {
                let a = if age > 3.0 {
                    ((3.6 - age) / 0.6 * 255.0) as u8
                } else {
                    255
                };
                let mut shown = text.clone();
                while painter
                    .layout_no_wrap(shown.clone(), semibold(16.0), INK)
                    .size()
                    .x
                    > rect.width() - 180.0
                    && shown.chars().count() > 8
                {
                    shown = truncate(&shown, shown.chars().count() - 1);
                }
                let text_w = painter
                    .layout_no_wrap(shown.clone(), semibold(16.0), INK)
                    .size()
                    .x;
                let pill = Rect::from_center_size(
                    Pos2::new(rect.center().x, rect.bottom() - 122.0),
                    Vec2::new(text_w + 56.0, 46.0),
                );
                painter.rect_filled(
                    pill.translate(Vec2::new(0.0, 5.0)),
                    CornerRadius::same(23),
                    alpha(Color32::BLACK, a / 2),
                );
                painter.rect_filled(
                    pill,
                    CornerRadius::same(23),
                    alpha(Color32::from_rgb(16, 20, 32), a),
                );
                painter.rect_stroke(
                    pill,
                    CornerRadius::same(23),
                    Stroke::new(1.0_f32, alpha(INK, a / 3)),
                    egui::StrokeKind::Inside,
                );
                painter.text(
                    pill.center(),
                    Align2::CENTER_CENTER,
                    shown,
                    semibold(16.0),
                    alpha(INK, a),
                );
            }
        }
    }

    pub(super) fn draw_frame_dots(&self, painter: &egui::Painter, rect: Rect) {
        if self.settings.reduce_motion {
            return;
        }
        let Some(game) = self.library.games.get(self.selected) else {
            return;
        };
        let Some(loaded) = self.backdrops.get(&game.id) else {
            return;
        };
        if loaded.frames.len() < 2 {
            return;
        }
        let n = loaded.frames.len();
        let total_w = n as f32 * 18.0;
        let mut x = rect.center().x - total_w / 2.0 + 9.0;
        let y = rect.bottom() - 98.0;
        for i in 0..n {
            let active = i == self.frame_idx % n;
            painter.circle_filled(
                Pos2::new(x, y),
                if active { 4.5 } else { 3.0 },
                alpha(INK, if active { 255 } else { 90 }),
            );
            x += 18.0;
        }
    }
}
