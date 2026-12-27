//! Hero-блок выбранной игры: название, описание, чипы.
use super::super::*;
use super::widgets::*;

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
                    &[("size", &crate::cache::format_bytes(bytes))],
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

    pub(in crate::app) fn draw_hero(&mut self, ui: &mut egui::Ui, rect: Rect, accent: Color32) {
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

        // Подложка под hero-текстом: читаемость на любом кадре,
        // плотность зависит от яркости фона.
        let hero_panel = Rect::from_min_size(
            Pos2::new(x - 28.0, title_y - 132.0),
            Vec2::new((rect.width() * 0.62).min(980.0), 430.0),
        );
        let panel_alpha = match self.current_frame_brightness() {
            Some(b) => (self.theme.backdrop_shade_alpha(b) / 2 + 40).min(190),
            None => 90,
        };
        painter.rect_filled(
            hero_panel,
            CornerRadius::same(30),
            alpha(self.theme.scrim, panel_alpha),
        );
        let badge_font = semibold(13.5);
        let badge_text_w = painter
            .layout_no_wrap(badge.clone(), badge_font.clone(), self.theme.ink)
            .size()
            .x;
        let badge_rect = Rect::from_min_size(
            Pos2::new(x, title_y - 104.0),
            Vec2::new(badge_text_w + 34.0, 32.0),
        );
        painter.rect_filled(
            badge_rect,
            CornerRadius::same(16),
            alpha(self.theme.scrim, 130),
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
            self.theme.ink,
        );

        // Длинные названия не уезжают за край: шрифт ужимается под
        // ширину экрана, в пределе — многоточие.
        let max_title_w = rect.width() - 144.0;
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
                Pos2::new(x, title_y + 3.0),
                Align2::LEFT_CENTER,
                &fitted_title,
                extrabold(fitted_size),
                alpha(Color32::BLACK, 160),
            );
        }
        painter.text(
            Pos2::new(x - 2.0, title_y),
            Align2::LEFT_CENTER,
            &fitted_title,
            extrabold(fitted_size),
            self.theme.ink,
        );

        let mut cursor_y = title_y + fitted_size * 0.62 + 14.0;
        if let Some(desc) = description {
            let wrap = (rect.width() * 0.44).min(760.0);
            let galley = painter.layout(desc, font(18.5), alpha(self.theme.muted, 245), wrap);
            let lines = galley.rows.len().min(2);
            let height = galley.size().y / galley.rows.len().max(1) as f32 * lines as f32;
            let clipped = painter.with_clip_rect(Rect::from_min_size(
                Pos2::new(x, cursor_y),
                Vec2::new(wrap, height + 4.0),
            ));
            clipped.galley(Pos2::new(x, cursor_y), galley, alpha(self.theme.muted, 245));
            cursor_y += height + 18.0;
        }

        let mut chip_x = x;
        let chip_y = cursor_y + 12.0;
        for chip in &chips {
            let w = painter
                .layout_no_wrap(chip.clone(), semibold(14.5), self.theme.ink)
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
                alpha(self.theme.scrim, 135),
            );
            painter.rect_stroke(
                chip_rect,
                CornerRadius::same(17),
                Stroke::new(1.0_f32, alpha(self.theme.ink, 52)),
                egui::StrokeKind::Inside,
            );
            painter.text(
                chip_rect.center(),
                Align2::CENTER_CENTER,
                chip,
                semibold(14.5),
                alpha(self.theme.ink, 238),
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
                Stroke::new(2.0_f32, alpha(self.theme.ink, 200)),
                egui::StrokeKind::Outside,
            );
        }
        painter.rect_filled(
            play_rect,
            CornerRadius::same(29),
            if resp.hovered() {
                self.theme.accent
            } else {
                self.theme.focus_fill
            },
        );
        painter.text(
            Pos2::new(play_rect.left() + 34.0, play_rect.center().y),
            Align2::LEFT_CENTER,
            self.t("play"),
            semibold(20.0),
            if resp.hovered() {
                self.theme.on_accent
            } else {
                self.theme.on_focus
            },
        );
        draw_button_badge_styled(
            &painter,
            Pos2::new(play_rect.right() - 38.0, play_rect.center().y),
            16.0,
            self.pads.kind,
            bound_button(self.lib.settings(), "confirm"),
            "Enter",
            true,
            self.theme,
        );
        if resp.clicked() {
            self.launch_selected();
        }
        // Кнопка «Подробнее» — экран игры.
        let details_rect = Rect::from_min_size(
            Pos2::new(play_rect.right() + 16.0, play_rect.top()),
            Vec2::new(210.0, 58.0),
        );
        let details_resp = ui.interact(details_rect, egui::Id::new("details"), Sense::click());
        painter.rect_filled(
            details_rect,
            CornerRadius::same(29),
            alpha(
                self.theme.scrim,
                if details_resp.hovered() { 190 } else { 140 },
            ),
        );
        painter.rect_stroke(
            details_rect,
            CornerRadius::same(29),
            Stroke::new(1.2_f32, alpha(self.theme.ink, 90)),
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
