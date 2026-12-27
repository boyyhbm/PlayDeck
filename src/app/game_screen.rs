//! Экран игры: достижения и процент, часы за неделю (честно, если
//! данных нет), «последний раз играли» по-человечески, друзья,
//! облако и обновление из локальных данных источника, действия
//! играть / избранное / меню / назад.

use super::*;

impl PlayDeck {
    pub(super) fn open_game_screen(&mut self) {
        let Some(game) = self.lib.library().games.get(self.selected) else {
            return;
        };
        let achievements = match (game.source.clone(), game.appid) {
            (Source::Steam, Some(appid)) => crate::steam::scan_achievement_details(appid),
            _ => Vec::new(),
        };
        self.game_screen = Some(GameScreen {
            game_id: game.id.clone(),
            focus: 0,
            achievements,
        });
        // Точка вызова — выбранная карточка слева внизу.
        let origin = Pos2::new(
            self.screen_rect.left() + 150.0,
            self.screen_rect.bottom() - 260.0,
        );
        self.start_transition(ScreenKind::Game, origin);
        self.feedback(UiSound::Enter);
    }

    pub(super) fn close_game_screen(&mut self) {
        if self.game_screen.take().is_some() {
            self.start_close_veil();
            self.feedback(UiSound::Exit);
        }
    }

    fn game_screen_actions(&self, game: &Game) -> Vec<(&'static str, &'static str)> {
        vec![
            ("ctx_play", "play"),
            (
                if game.favorite {
                    "game_favorite_remove"
                } else {
                    "game_favorite"
                },
                "favorite",
            ),
            ("game_menu", "menu"),
            ("game_back", "back"),
        ]
    }

    pub(super) fn handle_game_screen_nav(&mut self, nav: Nav) {
        let Some(screen) = &self.game_screen else {
            return;
        };
        let focus = screen.focus;
        match nav {
            Nav::Up | Nav::Left => {
                if focus > 0 {
                    if let Some(screen) = &mut self.game_screen {
                        screen.focus = focus - 1;
                    }
                    self.feedback(UiSound::Move);
                } else {
                    self.bump_edge(0.0, if focus == 0 { -1.0 } else { 1.0 });
                }
            }
            Nav::Down | Nav::Right => {
                if focus < 3 {
                    if let Some(screen) = &mut self.game_screen {
                        screen.focus = focus + 1;
                    }
                    self.feedback(UiSound::Move);
                } else {
                    self.bump_edge(0.0, if focus == 0 { -1.0 } else { 1.0 });
                }
            }
            Nav::Confirm => match focus {
                0 => {
                    self.game_screen = None;
                    self.launch_selected();
                }
                1 => {
                    self.toggle_favorite_selected();
                }
                2 => self.open_context(),
                _ => self.close_game_screen(),
            },
            Nav::Context => self.open_context(),
            Nav::Alt => self.toggle_favorite_selected(),
            Nav::Back => self.close_game_screen(),
            _ => {}
        }
    }

    pub(super) fn draw_game_screen(&mut self, ctx: &egui::Context) {
        let Some(screen_state) = &self.game_screen else {
            return;
        };
        let focus = screen_state.focus;
        let Some(game) = self
            .lib
            .library()
            .games
            .iter()
            .find(|g| g.id == screen_state.game_id)
            .cloned()
        else {
            self.game_screen = None;
            return;
        };
        let screen = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("game_screen"),
        ));
        // Полноэкранная сцена: непрозрачный фон перекрывает ряды
        // библиотеки — обложка не дублирует карточку ряда под ней,
        // ряды не просвечивают по краям.
        painter.rect_filled(screen, CornerRadius::ZERO, self.theme.bg);
        self.draw_overlay_backdrop(&painter, screen, ScreenKind::Game, 150);

        let progress = self.transition_progress(ScreenKind::Game);
        let slide = (1.0 - progress) * 60.0;
        // Контент по центру, на ultrawide не растягивается.
        let content_w = 1560.0_f32.min(screen.width() - 128.0).max(760.0);
        let left = screen.center().x - content_w / 2.0;
        let top = screen.top() + 84.0 + slide;
        let bottom = screen.bottom() - 64.0;

        // Обложка слева, под ней — действия колонкой.
        let cover_w = 320.0_f32.min(content_w * 0.26);
        let cover_rect =
            Rect::from_min_size(Pos2::new(left, top), Vec2::new(cover_w, cover_w * 1.5));
        painter.rect_filled(
            cover_rect.translate(Vec2::new(0.0, 16.0)),
            CornerRadius::same(22),
            alpha(Color32::BLACK, 150),
        );
        let tex = self.texture_for(&game.id, game.cover.as_ref());
        match tex {
            Some(tex) => draw_rounded_image(&painter, cover_rect, 22.0, &tex, Color32::WHITE),
            None => self.draw_cover_placeholder(&painter, cover_rect, &game, true),
        }
        draw_source_badge(
            &painter,
            Pos2::new(cover_rect.left() + 34.0, cover_rect.top() + 34.0),
            20.0,
            &game.source,
            self.theme,
        );
        if game.favorite {
            painter.circle_filled(
                Pos2::new(cover_rect.right() - 34.0, cover_rect.top() + 34.0),
                20.0,
                alpha(self.theme.scrim, 165),
            );
            painter.text(
                Pos2::new(cover_rect.right() - 34.0, cover_rect.top() + 35.0),
                Align2::CENTER_CENTER,
                "★",
                semibold(type_scale::SUBHEADING),
                self.theme.favorite,
            );
        }

        // Правая часть заполнена: название, мета, описание,
        // статистика карточками-сеткой, заметки источника.
        let x = left + cover_w + 56.0;
        let max_w = left + content_w - x;
        let mut y = top;
        let title = ellipsize(
            &painter,
            &game.title,
            extrabold(type_scale::HERO_SMALL),
            self.theme.ink,
            max_w,
        );
        painter.text(
            Pos2::new(x, y + 34.0),
            Align2::LEFT_CENTER,
            title,
            extrabold(type_scale::HERO_SMALL),
            self.theme.ink,
        );
        y += 84.0;
        let mut meta = vec![source_label(self.lang(), &game.source).to_string()];
        if let Some(genres) = self.art.backdrop(&game.id).map(|b| b.genres.clone()) {
            meta.extend(genres);
        }
        // Размер — один раз, в инфо-панели ниже.
        painter.text(
            Pos2::new(x, y),
            Align2::LEFT_CENTER,
            ellipsize(
                &painter,
                &meta.join("  ·  "),
                semibold(type_scale::BODY),
                self.theme.muted,
                max_w,
            ),
            semibold(type_scale::BODY),
            self.theme.muted,
        );
        y += 40.0;
        // Описание — до пяти строк, дальше многоточие клипом.
        if let Some(desc) = self
            .art
            .backdrop(&game.id)
            .and_then(|b| b.description.clone())
        {
            painter.text(
                Pos2::new(x, y),
                Align2::LEFT_CENTER,
                self.t("game_description"),
                semibold(type_scale::BODY_SMALL),
                self.theme.accent,
            );
            y += 28.0;
            let galley = painter.layout(desc, font(type_scale::BODY), self.theme.muted, max_w);
            let lines = galley.rows.len().min(5);
            let height = galley.size().y / galley.rows.len().max(1) as f32 * lines as f32;
            let clipped = painter.with_clip_rect(Rect::from_min_size(
                Pos2::new(x, y),
                Vec2::new(max_w, height + 4.0),
            ));
            clipped.galley(Pos2::new(x, y), galley, self.theme.muted);
            y += height + 30.0;
        }

        // Статистика сеткой карточек: подпись сверху, значение
        // крупно. Достижения — широкая карточка с полосой прогресса.
        let lang = self.lang();
        let gap = 16.0;
        let col_w = (max_w - gap * 2.0) / 3.0;
        let card_h = 104.0;
        let stat_card = |painter: &egui::Painter,
                         col: usize,
                         row_y: f32,
                         label: &str,
                         value: &str,
                         value_size: f32| {
            let rect = Rect::from_min_size(
                Pos2::new(x + col as f32 * (col_w + gap), row_y),
                Vec2::new(col_w, card_h),
            );
            painter.rect_filled(rect, CornerRadius::same(18), alpha(self.theme.surface, 205));
            painter.rect_stroke(
                rect,
                CornerRadius::same(18),
                Stroke::new(1.0_f32, alpha(self.theme.ink, 32)),
                egui::StrokeKind::Inside,
            );
            painter.text(
                Pos2::new(rect.left() + 20.0, rect.top() + 26.0),
                Align2::LEFT_CENTER,
                ellipsize(
                    painter,
                    label,
                    font(type_scale::CAPTION),
                    self.theme.muted,
                    col_w - 40.0,
                ),
                font(type_scale::CAPTION),
                self.theme.muted,
            );
            painter.text(
                Pos2::new(rect.left() + 20.0, rect.top() + 64.0),
                Align2::LEFT_CENTER,
                ellipsize(
                    painter,
                    value,
                    extrabold(value_size),
                    self.theme.ink,
                    col_w - 40.0,
                ),
                extrabold(value_size),
                self.theme.ink,
            );
            rect
        };
        // Ряд 1: достижения (широко) + время в игре.
        match (
            game.extra.achievements_unlocked,
            game.extra.achievements_total,
            game.extra.achievements_percent(),
        ) {
            (Some(done), Some(total), Some(pct)) => {
                let rect =
                    Rect::from_min_size(Pos2::new(x, y), Vec2::new(col_w * 2.0 + gap, card_h));
                painter.rect_filled(rect, CornerRadius::same(18), alpha(self.theme.surface, 205));
                painter.rect_stroke(
                    rect,
                    CornerRadius::same(18),
                    Stroke::new(1.0_f32, alpha(self.theme.ink, 32)),
                    egui::StrokeKind::Inside,
                );
                painter.text(
                    Pos2::new(rect.left() + 20.0, rect.top() + 26.0),
                    Align2::LEFT_CENTER,
                    self.t("game_achievements"),
                    font(type_scale::CAPTION),
                    self.theme.muted,
                );
                painter.text(
                    Pos2::new(rect.right() - 20.0, rect.top() + 26.0),
                    Align2::RIGHT_CENTER,
                    format!("{done}/{total} · {pct}%"),
                    tabular(type_scale::BODY),
                    self.theme.ink,
                );
                let bar = Rect::from_min_size(
                    Pos2::new(rect.left() + 20.0, rect.top() + 58.0),
                    Vec2::new(rect.width() - 40.0, 10.0),
                );
                painter.rect_filled(bar, CornerRadius::same(5), alpha(self.theme.ink, 40));
                painter.rect_filled(
                    Rect::from_min_size(bar.min, Vec2::new(bar.width() * pct as f32 / 100.0, 10.0)),
                    CornerRadius::same(5),
                    self.theme.accent,
                );
            }
            _ => {
                // Широкая карточка и без достижений: ряд не зияет.
                let rect =
                    Rect::from_min_size(Pos2::new(x, y), Vec2::new(col_w * 2.0 + gap, card_h));
                painter.rect_filled(rect, CornerRadius::same(18), alpha(self.theme.surface, 205));
                painter.rect_stroke(
                    rect,
                    CornerRadius::same(18),
                    Stroke::new(1.0_f32, alpha(self.theme.ink, 32)),
                    egui::StrokeKind::Inside,
                );
                painter.text(
                    Pos2::new(rect.left() + 20.0, rect.top() + 26.0),
                    Align2::LEFT_CENTER,
                    self.t("game_achievements"),
                    font(type_scale::CAPTION),
                    self.theme.muted,
                );
                painter.text(
                    Pos2::new(rect.left() + 20.0, rect.top() + 64.0),
                    Align2::LEFT_CENTER,
                    self.t("game_achievements_none"),
                    font(type_scale::BODY_SMALL),
                    self.theme.muted,
                );
            }
        }
        stat_card(
            &painter,
            2,
            y,
            self.t("playtime"),
            &format_playtime(lang, game.playtime_secs),
            type_scale::HEADING,
        );
        y += card_h + gap;
        // Ряд 2: последний запуск, запуски через PlayDeck, неделя.
        stat_card(
            &painter,
            0,
            y,
            self.t("game_last_played"),
            &match game.last_played {
                Some(last) => format_last_played(lang, last),
                None => self.t("never_played").to_string(),
            },
            type_scale::HEADING,
        );
        let launches_label = self.tf("game_launches", &[("n", "")]);
        stat_card(
            &painter,
            1,
            y,
            launches_label.trim_end().trim_end_matches(':'),
            &game.launch_count.to_string(),
            type_scale::HEADING,
        );
        match game.playtime_last_week(now_unix()) {
            Some(secs) => {
                stat_card(
                    &painter,
                    2,
                    y,
                    self.t("game_week"),
                    &format_playtime(lang, secs),
                    type_scale::HEADING,
                );
            }
            None => {
                stat_card(
                    &painter,
                    2,
                    y,
                    self.t("game_week"),
                    self.t("game_week_none"),
                    type_scale::BODY_SMALL,
                );
            }
        }
        y += card_h + gap;
        // Инфо-панель вместо дублей источника/размера: путь,
        // размер (один раз) и избранное.
        {
            let rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(max_w, card_h));
            painter.rect_filled(rect, CornerRadius::same(18), alpha(self.theme.surface, 205));
            painter.rect_stroke(
                rect,
                CornerRadius::same(18),
                Stroke::new(1.0_f32, alpha(self.theme.ink, 32)),
                egui::StrokeKind::Inside,
            );
            let path = game
                .install_dir
                .as_ref()
                .map(|dir| dir.display().to_string())
                .or_else(|| game.target.clone())
                .or_else(|| game.launch_uri.clone())
                .unwrap_or_else(|| "—".to_string());
            painter.text(
                Pos2::new(rect.left() + 20.0, rect.top() + 24.0),
                Align2::LEFT_CENTER,
                self.t("ctx_folder"),
                font(type_scale::CAPTION),
                self.theme.muted,
            );
            painter.text(
                Pos2::new(rect.left() + 20.0, rect.top() + 52.0),
                Align2::LEFT_CENTER,
                ellipsize(
                    &painter,
                    &path,
                    font(type_scale::BODY_SMALL),
                    self.theme.ink,
                    rect.width() - 40.0,
                ),
                font(type_scale::BODY_SMALL),
                self.theme.ink,
            );
            let size_text = match game.size_on_disk {
                Some(size) => format!("{}: {}", self.t("size"), format_size(lang, size)),
                None => format!("{}: —", self.t("size")),
            };
            painter.text(
                Pos2::new(rect.left() + 20.0, rect.top() + 82.0),
                Align2::LEFT_CENTER,
                size_text,
                tabular(type_scale::BODY_SMALL),
                self.theme.muted,
            );
            if game.favorite {
                painter.text(
                    Pos2::new(rect.right() - 20.0, rect.top() + 82.0),
                    Align2::RIGHT_CENTER,
                    format!("★ {}", self.t("row_favorites")),
                    semibold(type_scale::BODY_SMALL),
                    self.theme.favorite,
                );
            }
        }
        y += card_h + 26.0;
        // Друзья / облако / обновление / новости — только реальные данные.
        let mut notes: Vec<String> = Vec::new();
        if let Some(friends) = game.extra.friends_online.filter(|&n| n > 0) {
            notes.push(self.tf("game_friends", &[("n", &friends.to_string())]));
        }
        if let Some(sync) = game.extra.cloud_last_sync {
            notes.push(self.tf("game_cloud", &[("when", &format_last_played(lang, sync))]));
        } else if let Some(status) = &game.extra.cloud_status {
            notes.push(self.tf("game_cloud", &[("when", status)]));
        }
        if let Some(bytes) = game.extra.update_bytes {
            notes.push(self.tf("game_update", &[("size", &format_size(lang, bytes))]));
        } else if game.extra.install_incomplete {
            notes.push(self.t("game_install_incomplete").to_string());
        }
        if let Some(news) = &game.extra.news_title {
            notes.push(self.tf("game_news", &[("title", news)]));
        }
        for note in notes {
            if y > bottom - 40.0 {
                break;
            }
            painter.text(
                Pos2::new(x, y),
                Align2::LEFT_CENTER,
                ellipsize(
                    &painter,
                    &note,
                    semibold(type_scale::BODY),
                    self.theme.accent,
                    max_w,
                ),
                semibold(type_scale::BODY),
                self.theme.accent,
            );
            y += 34.0;
        }

        // Достижения с названиями и датами из локальных файлов
        // Steam; нет данных — честная строка, а не пустота.
        {
            let achievements = self
                .game_screen
                .as_ref()
                .map(|screen| screen.achievements.clone())
                .unwrap_or_default();
            if y < bottom - 60.0 {
                painter.text(
                    Pos2::new(x, y),
                    Align2::LEFT_CENTER,
                    self.t("achievements_title"),
                    semibold(type_scale::BODY),
                    self.theme.ink,
                );
                y += 32.0;
                if achievements.is_empty() {
                    painter.text(
                        Pos2::new(x, y),
                        Align2::LEFT_CENTER,
                        ellipsize(
                            &painter,
                            self.t("achievements_none_local"),
                            font(type_scale::BODY_SMALL),
                            self.theme.muted,
                            max_w,
                        ),
                        font(type_scale::BODY_SMALL),
                        self.theme.muted,
                    );
                } else {
                    for achievement in achievements.iter().take(6) {
                        if y > bottom - 30.0 {
                            break;
                        }
                        let mark = if achievement.unlocked { "★" } else { "☆" };
                        let date = achievement
                            .unlock_unix
                            .map(|at| format!(" · {}", crate::app::hub::format_date(at)))
                            .unwrap_or_default();
                        painter.text(
                            Pos2::new(x, y),
                            Align2::LEFT_CENTER,
                            ellipsize(
                                &painter,
                                &format!("{mark} {}{date}", achievement.title()),
                                font(type_scale::BODY_SMALL),
                                if achievement.unlocked {
                                    self.theme.ink
                                } else {
                                    self.theme.muted
                                },
                                max_w,
                            ),
                            font(type_scale::BODY_SMALL),
                            if achievement.unlocked {
                                self.theme.ink
                            } else {
                                self.theme.muted
                            },
                        );
                        y += 28.0;
                    }
                }
            }
        }

        // Действия колонкой под обложкой: видимый фокус — подъём,
        // заливка и единое акцентное кольцо 2 px.
        let actions = self.game_screen_actions(&game);
        let actions_top = (cover_rect.bottom() + 28.0).min(bottom - 4.0 * 68.0);
        let mut clicked: Option<usize> = None;
        for (i, (label_key, _)) in actions.iter().enumerate() {
            let btn = Rect::from_min_size(
                Pos2::new(left, actions_top + i as f32 * 68.0),
                Vec2::new(cover_w, 58.0),
            );
            let focused = focus == i;
            let (hovered, click) = ctx.input(|input| {
                let hovered = input
                    .pointer
                    .latest_pos()
                    .map(|pos| btn.contains(pos))
                    .unwrap_or(false);
                (hovered, hovered && input.pointer.primary_clicked())
            });
            if hovered && self.mouse_moved && self.last_input_kind == InputKind::Mouse {
                if let Some(screen_state) = &mut self.game_screen {
                    screen_state.focus = i;
                }
            }
            if click {
                clicked = Some(i);
            }
            if focused {
                painter.rect_filled(
                    btn.translate(Vec2::new(0.0, 6.0)),
                    CornerRadius::same(29),
                    alpha(Color32::BLACK, 120),
                );
                focus_ring(&painter, btn, 29, self.theme);
            }
            painter.rect_filled(
                btn,
                CornerRadius::same(29),
                if focused {
                    self.theme.focus_fill
                } else {
                    alpha(self.theme.surface, 190)
                },
            );
            let glyph = match i {
                0 => "▶",
                1 => "★",
                2 => "≡",
                _ => "←",
            };
            let color = if focused {
                self.theme.on_focus
            } else {
                self.theme.ink
            };
            painter.text(
                Pos2::new(btn.left() + 34.0, btn.center().y),
                Align2::CENTER_CENTER,
                glyph,
                semibold(type_scale::BODY),
                if i == 1 && game.favorite && !focused {
                    self.theme.favorite
                } else {
                    color
                },
            );
            painter.text(
                Pos2::new(btn.left() + 64.0, btn.center().y),
                Align2::LEFT_CENTER,
                self.t(label_key),
                semibold(type_scale::BODY),
                color,
            );
            if focused {
                draw_button_badge_styled(
                    &painter,
                    Pos2::new(btn.right() - 38.0, btn.center().y),
                    15.0,
                    self.pads.kind,
                    bound_button(self.lib.settings(), "confirm"),
                    "Enter",
                    true,
                    self.theme,
                );
            }
        }
        if let Some(index) = clicked {
            if let Some(screen_state) = &mut self.game_screen {
                screen_state.focus = index;
            }
            self.handle_game_screen_nav(Nav::Confirm);
        }
    }
}
