//! Hero-блок выбранной игры: название, описание, чипы.
use super::super::*;
use super::widgets::*;
use crate::theme::radius;

impl PlayDeck {
    pub(in crate::app) fn hero_cache(&mut self) -> Option<&HeroCache> {
        let game = self.lib.library().games.get(self.selected)?;
        let game_id = game.id.clone();
        if self
            .hero_cache
            .as_ref()
            .map(|c| c.game_id != game_id)
            .unwrap_or(true)
        {
            let backdrop = self.art.backdrop(&game_id);
            let mut badge_parts = vec![source_label(self.lang(), &game.source).to_string()];
            if game.favorite {
                badge_parts.push("★".to_string());
            }
            if let Some(b) = backdrop {
                badge_parts.extend(b.genres.iter().cloned());
            }
            let title_size = if game.title.chars().count() > 26 {
                type_scale::HERO_SMALL
            } else if game.title.chars().count() > 16 {
                type_scale::HERO_MEDIUM
            } else {
                type_scale::HERO
            };
            let lang = self.lang();
            // Источник уже в бейдже над названием — чип «Источник:
            // Steam» был дублем. Чипы по приоритету: важное слева,
            // хвост отрезается при нехватке ширины.
            // Чипы по приоритету, максимум три: остальное —
            // на экране игры, hero не превращается в таблицу.
            let mut chips: Vec<String> = Vec::new();
            if let Some(bytes) = game.extra.update_bytes {
                chips.push(trf(
                    lang,
                    "chip_update",
                    &[("size", &format_size(lang, bytes))],
                ));
            } else if game.extra.install_incomplete {
                chips.push(tr(lang, "chip_install_incomplete").to_string());
            }
            if let (Some(done), Some(total)) = (
                game.extra.achievements_unlocked,
                game.extra.achievements_total,
            ) {
                let percent = game.extra.achievements_percent().unwrap_or(0);
                chips.push(trf(
                    lang,
                    "chip_achievements",
                    &[
                        ("done", &done.to_string()),
                        ("total", &total.to_string()),
                        ("pct", &percent.to_string()),
                    ],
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
            if let Some(size) = game.size_on_disk {
                let gb = size as f64 / 1_073_741_824.0;
                let shown = if gb >= 10.0 {
                    format!("{gb:.0}")
                } else {
                    format!("{gb:.1}")
                };
                chips.push(format!(
                    "{}: {} {}",
                    tr(lang, "size"),
                    shown,
                    tr(lang, "gb")
                ));
            }
            if let Some(friends) = game.extra.friends_online.filter(|&n| n > 0) {
                chips.push(trf(lang, "chip_friends", &[("n", &friends.to_string())]));
            }
            if let Some(sync) = game.extra.cloud_last_sync {
                chips.push(trf(
                    lang,
                    "chip_cloud",
                    &[("when", &format_last_played(lang, sync))],
                ));
            }
            chips.truncate(3);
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

    pub(in crate::app) fn draw_hero(&mut self, ui: &mut egui::Ui, rect: Rect, accent: Color32) {
        let painter = ui.painter().clone();
        // Hero живёт в колонке контента и в фиксированных слотах
        // над рядами: смена игры не дёргает кнопки, а два ряда
        // ниже всегда видны целиком (см. library_layout).
        let layout = library_layout(rect);
        let content = layout.content;
        let x = content.left();
        let unit = ((layout.rows_top - rect.top()) / 405.0).clamp(0.55, 1.12);
        let at = |offset: f32| rect.top() + offset * unit;
        let Some(hero) = self.hero_cache() else {
            return;
        };
        // Копируем только строки hero-блока (кэш), а не всю игру/библиотеку.
        let badge = hero.badge.clone();
        let title = hero.title.clone();
        let title_size = hero.title_size * unit;
        let description = hero.description.clone();
        let chips = hero.chips.clone();

        // Мягкая вуаль под hero-текстом без жёстких краёв панели:
        // плотная слева, растворяется к арту справа.
        // В акцентном режиме и без арта hero-текст лежит на
        // спокойном фоне темы: вуаль нужна лишь лёгкая, на
        // случай длинного названия поверх края акцентной зоны.
        let calm_bg = self.lib.settings().backdrop_style != "full";
        let panel_alpha = if calm_bg {
            44
        } else {
            match self.current_frame_brightness() {
                Some(b) => (self.theme.backdrop_shade_alpha(b) / 2 + 34).min(175),
                None => 84,
            }
        };
        gradient_rect(
            &painter,
            Rect::from_min_max(
                Pos2::new(rect.left(), at(88.0)),
                Pos2::new(x + content.width() * 0.78, layout.rows_top - 4.0),
            ),
            // Углы [левый-верх, правый-верх, правый-низ,
            // левый-низ]: плотная слева, растворяется справа
            // без диагонального шва.
            [
                alpha(self.theme.scrim, panel_alpha),
                alpha(self.theme.scrim, 0),
                alpha(self.theme.scrim, 0),
                alpha(self.theme.scrim, panel_alpha * 3 / 4),
            ],
        );

        // Без арта правая половина hero — не пустота: стеклянная
        // панель с монограммой, паттерном по хэшу названия и
        // статистикой игры.
        if self.current_frame().is_none() || self.lib.settings().backdrop_style == "none" {
            if let Some(game) = self.lib.library().games.get(self.selected) {
                let panel = Rect::from_min_max(
                    Pos2::new(content.right() - content.width() * 0.34, at(96.0)),
                    Pos2::new(content.right(), layout.rows_top - 18.0),
                );
                if panel.width() > 280.0 && panel.height() > 180.0 {
                    let hash = title_hash(&game.title);
                    let (deep, glow, acc) = palette_for(&game.title);
                    let (deep, glow) = if self.theme.light {
                        (self.theme.surface2, mix(glow, self.theme.bg, 0.72))
                    } else {
                        (deep, glow)
                    };
                    soft_shadow(&painter, panel, radius::PANEL, self.theme, 0.9);
                    gradient_rect(&painter, panel, [glow, deep, deep, mix(deep, glow, 0.45)]);
                    painter.rect_stroke(
                        panel,
                        radius::corner(radius::PANEL),
                        Stroke::new(1.0_f32, self.theme.border),
                        egui::StrokeKind::Inside,
                    );
                    let clipped = painter.with_clip_rect(panel.shrink(18.0));
                    // Паттерн точек по хэшу: у каждой игры свой сдвиг.
                    let step = 42.0;
                    let shift = (hash % 21) as f32;
                    let mut y = panel.top() + 34.0 + shift;
                    while y < panel.bottom() - 24.0 {
                        let mut x = panel.left() + 34.0 + shift;
                        while x < panel.right() - 24.0 {
                            clipped.circle_filled(Pos2::new(x, y), 2.4, alpha(acc, 70));
                            x += step;
                        }
                        y += step;
                    }
                    clipped.circle_stroke(
                        Pos2::new(panel.center().x, panel.top() + panel.height() * 0.36),
                        panel.width() * 0.20,
                        Stroke::new(1.5_f32, alpha(acc, 150)),
                    );
                    clipped.text(
                        Pos2::new(panel.center().x, panel.top() + panel.height() * 0.36),
                        Align2::CENTER_CENTER,
                        cover_monogram(&game.title),
                        extrabold(type_scale::DISPLAY),
                        if self.theme.light {
                            self.theme.ink
                        } else {
                            Color32::WHITE
                        },
                    );
                    // Статистика внизу панели табличными цифрами.
                    let stats = [
                        format!(
                            "{}: {}",
                            self.t("playtime"),
                            format_playtime(self.lang(), game.playtime_secs)
                        ),
                        self.tf("game_launches", &[("n", &game.launch_count.to_string())]),
                    ];
                    for (i, line) in stats.iter().enumerate() {
                        clipped.text(
                            Pos2::new(panel.center().x, panel.bottom() - 58.0 + i as f32 * 28.0),
                            Align2::CENTER_CENTER,
                            line,
                            tabular(type_scale::BODY_SMALL),
                            alpha(
                                if self.theme.light {
                                    self.theme.ink
                                } else {
                                    Color32::WHITE
                                },
                                225,
                            ),
                        );
                    }
                }
            }
        }

        // Бейдж источника и жанров: стекло поверхности, акцентная
        // точка, волосяная обводка.
        let badge_font = semibold(type_scale::MICRO * unit.max(0.85));
        let badge_text_w = painter
            .layout_no_wrap(badge.clone(), badge_font.clone(), self.theme.ink)
            .size()
            .x;
        let badge_rect = Rect::from_min_size(
            Pos2::new(x, at(102.0)),
            Vec2::new(badge_text_w + 54.0, 34.0 * unit.max(0.72)),
        );
        soft_shadow(&painter, badge_rect, radius::CHIP, self.theme, 0.5);
        painter.rect_filled(
            badge_rect,
            radius::pill(badge_rect.height()),
            alpha(self.theme.surface, 172),
        );
        painter.rect_stroke(
            badge_rect,
            radius::pill(badge_rect.height()),
            Stroke::new(1.0_f32, self.theme.border),
            egui::StrokeKind::Inside,
        );
        painter.circle_filled(
            Pos2::new(badge_rect.left() + 19.0, badge_rect.center().y),
            4.5,
            accent,
        );
        painter.text(
            Pos2::new(badge_rect.left() + 32.0, badge_rect.center().y),
            Align2::LEFT_CENTER,
            badge,
            badge_font,
            self.theme.ink,
        );

        // Длинные названия не уезжают за край: шрифт ужимается под
        // ширину колонки, в пределе — многоточие.
        let title_y = at(188.0);
        let max_title_w = content.width() * 0.82;
        let mut fitted_size = title_size;
        let mut fitted_title = title.clone();
        loop {
            let w = painter
                .layout_no_wrap(fitted_title.clone(), display(fitted_size), self.theme.ink)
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
        // Тень заголовка для читаемости поверх арта (тёмная тема).
        if !self.theme.light {
            painter.text(
                Pos2::new(x + 2.0, title_y + 3.0),
                Align2::LEFT_CENTER,
                &fitted_title,
                display(fitted_size),
                alpha(Color32::BLACK, 150),
            );
        }
        painter.text(
            Pos2::new(x - 2.0, title_y),
            Align2::LEFT_CENTER,
            &fitted_title,
            display(fitted_size),
            self.theme.ink,
        );

        // Описание широкое — использует правую часть hero, а не
        // жмётся узкой колонкой слева; максимум две строки.
        if let Some(desc) = description {
            let wrap = (content.width() * 0.62).min(1120.0);
            let desc_font = font(type_scale::SUBHEADING * unit.max(0.85));
            let galley = painter.layout(desc, desc_font, alpha(self.theme.muted, 248), wrap);
            let lines = galley.rows.len().min(2);
            let height = galley.size().y / galley.rows.len().max(1) as f32 * lines as f32;
            let clipped = painter.with_clip_rect(Rect::from_min_size(
                Pos2::new(x, at(228.0)),
                Vec2::new(wrap, height + 4.0),
            ));
            clipped.galley(
                Pos2::new(x, at(228.0)),
                galley,
                alpha(self.theme.muted, 248),
            );
        }

        // Чипы метаданных одним рядом крупным текстом; хвост по
        // приоритету отрезается, дублей источника здесь нет.
        let chip_h = 38.0 * unit.max(0.72);
        let chip_y = at(300.0) - chip_h / 2.0;
        let mut chip_x = x;
        for chip in &chips {
            let w = painter
                .layout_no_wrap(
                    chip.clone(),
                    tabular(type_scale::BODY_SMALL),
                    self.theme.ink,
                )
                .size()
                .x
                + 36.0;
            if chip_x + w > x + content.width() * 0.88 {
                break;
            }
            let chip_rect = Rect::from_min_size(Pos2::new(chip_x, chip_y), Vec2::new(w, chip_h));
            soft_shadow(&painter, chip_rect, radius::CHIP, self.theme, 0.4);
            painter.rect_filled(
                chip_rect,
                radius::pill(chip_h),
                alpha(self.theme.surface, 158),
            );
            painter.rect_stroke(
                chip_rect,
                radius::pill(chip_h),
                Stroke::new(1.0_f32, self.theme.border),
                egui::StrokeKind::Inside,
            );
            painter.text(
                chip_rect.center(),
                Align2::CENTER_CENTER,
                chip,
                tabular(type_scale::BODY_SMALL),
                alpha(self.theme.ink, 242),
            );
            chip_x += w + 10.0;
        }

        // Кнопка «Играть» в стиле PS5: залитая пилюля с ▶ и
        // подписью по центру. Бейджа Enter внутри нет — это
        // выглядело второй кнопкой; подсказки живут в нижней
        // панели. Фокус — общее кольцо акцентом.
        let btn_h = 56.0 * unit.max(0.72);
        let play_rect = Rect::from_min_size(Pos2::new(x, at(330.0)), Vec2::new(252.0, btn_h));
        let resp = ui.interact(play_rect, egui::Id::new("play"), Sense::click());
        soft_shadow(&painter, play_rect, btn_h / 2.0, self.theme, 1.0);
        // Один фокус: кольцо только на карточке ряда, кнопка
        // «Играть» — действие A, а не второй фокус.
        painter.rect_filled(
            play_rect,
            radius::pill(btn_h),
            if resp.hovered() && self.hover_highlight() {
                accent
            } else {
                self.theme.focus_fill
            },
        );
        let play_color = if resp.hovered() && self.hover_highlight() {
            self.theme.on_accent
        } else {
            self.theme.on_focus
        };
        let label = self.t("play");
        let label_w = painter
            .layout_no_wrap(
                label.to_string(),
                semibold(type_scale::SUBHEADING),
                play_color,
            )
            .size()
            .x;
        let group_x = play_rect.center().x - (20.0 + 10.0 + label_w) / 2.0;
        painter.text(
            Pos2::new(group_x, play_rect.center().y),
            Align2::LEFT_CENTER,
            "▶",
            semibold(type_scale::BODY),
            play_color,
        );
        painter.text(
            Pos2::new(group_x + 30.0, play_rect.center().y),
            Align2::LEFT_CENTER,
            label,
            semibold(type_scale::SUBHEADING),
            play_color,
        );
        if resp.clicked() {
            self.pending_launch_cause = "клик мыши";
            self.launch_selected();
        }
        // Кнопка «Подробнее» — экран игры: стекло, как чипы.
        let details_rect = Rect::from_min_size(
            Pos2::new(play_rect.right() + 16.0, play_rect.top()),
            Vec2::new(212.0, btn_h),
        );
        let details_resp = ui.interact(details_rect, egui::Id::new("details"), Sense::click());
        soft_shadow(&painter, details_rect, btn_h / 2.0, self.theme, 0.7);
        painter.rect_filled(
            details_rect,
            radius::pill(btn_h),
            alpha(
                self.theme.surface,
                if details_resp.hovered() && self.hover_highlight() {
                    205
                } else {
                    158
                },
            ),
        );
        painter.rect_stroke(
            details_rect,
            radius::pill(btn_h),
            Stroke::new(1.0_f32, self.theme.border),
            egui::StrokeKind::Inside,
        );
        painter.text(
            details_rect.center(),
            Align2::CENTER_CENTER,
            self.t("hint_details"),
            semibold(type_scale::BODY),
            self.theme.ink,
        );
        if details_resp.clicked() {
            self.open_game_screen();
        }
    }
}
