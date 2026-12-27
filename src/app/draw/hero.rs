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
                54.0
            } else if game.title.chars().count() > 16 {
                68.0
            } else {
                84.0
            };
            let lang = self.lang();
            // Источник уже в бейдже над названием — чип «Источник:
            // Steam» был дублем. Чипы по приоритету: важное слева,
            // хвост отрезается при нехватке ширины.
            let mut chips: Vec<String> = Vec::new();
            // Данные источника из локальных файлов (этап 2):
            // достижения, обновление, друзья в игре, облако.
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
            if let Some(bytes) = game.extra.update_bytes {
                chips.push(trf(
                    lang,
                    "chip_update",
                    &[("size", &format_size(lang, bytes))],
                ));
            } else if game.extra.install_incomplete {
                chips.push(tr(lang, "chip_install_incomplete").to_string());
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
            if let Some(size) = game.size_on_disk {
                // Человеческие числа: «37 ГБ», а не «37.3 ГБ»;
                // десятые только у маленьких игр.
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
        let panel_alpha = match self.current_frame_brightness() {
            Some(b) => (self.theme.backdrop_shade_alpha(b) / 2 + 34).min(175),
            None => 84,
        };
        gradient_rect(
            &painter,
            Rect::from_min_max(
                Pos2::new(rect.left(), at(88.0)),
                Pos2::new(x + content.width() * 0.78, layout.rows_top - 4.0),
            ),
            [
                alpha(self.theme.scrim, panel_alpha),
                alpha(self.theme.scrim, 0),
                alpha(self.theme.scrim, panel_alpha * 3 / 4),
                alpha(self.theme.scrim, 0),
            ],
        );

        // Бейдж источника и жанров: стекло поверхности, акцентная
        // точка, волосяная обводка.
        let badge_font = semibold(14.0 * unit.max(0.72));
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
                .layout_no_wrap(fitted_title.clone(), extrabold(fitted_size), self.theme.ink)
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
                extrabold(fitted_size),
                alpha(Color32::BLACK, 150),
            );
        }
        painter.text(
            Pos2::new(x - 2.0, title_y),
            Align2::LEFT_CENTER,
            &fitted_title,
            extrabold(fitted_size),
            self.theme.ink,
        );

        // Описание широкое — использует правую часть hero, а не
        // жмётся узкой колонкой слева; максимум две строки.
        if let Some(desc) = description {
            let wrap = (content.width() * 0.62).min(1120.0);
            let desc_font = font(19.0 * unit.max(0.72));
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
                .layout_no_wrap(chip.clone(), semibold(15.5), self.theme.ink)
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
                semibold(15.5),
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
        if self.focus_zone == FocusZone::Library {
            focus_ring(&painter, play_rect, (btn_h / 2.0) as u8, self.theme);
        }
        painter.rect_filled(
            play_rect,
            radius::pill(btn_h),
            if resp.hovered() {
                accent
            } else {
                self.theme.focus_fill
            },
        );
        let play_color = if resp.hovered() {
            self.theme.on_accent
        } else {
            self.theme.on_focus
        };
        let label = self.t("play");
        let label_w = painter
            .layout_no_wrap(label.to_string(), semibold(20.0), play_color)
            .size()
            .x;
        let group_x = play_rect.center().x - (20.0 + 10.0 + label_w) / 2.0;
        painter.text(
            Pos2::new(group_x, play_rect.center().y),
            Align2::LEFT_CENTER,
            "▶",
            semibold(17.0),
            play_color,
        );
        painter.text(
            Pos2::new(group_x + 30.0, play_rect.center().y),
            Align2::LEFT_CENTER,
            label,
            semibold(20.0),
            play_color,
        );
        if resp.clicked() {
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
                if details_resp.hovered() { 205 } else { 158 },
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
            semibold(18.0),
            self.theme.ink,
        );
        if details_resp.clicked() {
            self.open_game_screen();
        }
    }
}
