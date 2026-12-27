//! Экран выбора профиля «кто играет?» и переключение профилей.
//!
//! Минимальный, но рабочий дизайн этапа 1: карточки с генеративным
//! аватаром (цвет + инициалы), именем и статистикой, карточка
//! нового профиля, переименование и смена цвета с геймпада.
//! Полный дизайн — этап 3.

use super::*;

impl ProfilePicker {
    pub(super) fn new(lib: &LibraryService) -> Self {
        let focus = lib
            .profiles()
            .iter()
            .position(|profile| profile.id == lib.profile().id)
            .unwrap_or(0);
        let stats = lib
            .profiles()
            .iter()
            .map(|profile| lib.stats_for(profile))
            .collect();
        Self { focus, stats }
    }
}

/// Генеративный аватар: цветной круг с инициалами, без файлов.
pub(super) fn draw_avatar(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    name: &str,
    color_index: u8,
) {
    let (r, g, b) = avatar_color(color_index);
    let fill = Color32::from_rgb(r, g, b);
    painter.circle_filled(
        center + Vec2::new(0.0, radius * 0.06),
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
        Stroke::new(1.2_f32, alpha(Color32::WHITE, 110)),
    );
    painter.text(
        center,
        Align2::CENTER_CENTER,
        initials(name),
        extrabold(radius * 0.78),
        Color32::WHITE,
    );
}

impl PlayDeck {
    pub(super) fn open_profile_picker(&mut self) {
        self.profile_picker = Some(ProfilePicker::new(&self.lib));
        let origin = Pos2::new(self.screen_rect.right() - 192.0, 46.0);
        self.start_transition(ScreenKind::Profiles, origin);
        self.feedback(UiSound::Enter);
    }

    /// Удалить профиль после подтверждения в диалоге.
    pub(super) fn delete_profile(&mut self, id: &str) {
        let name = self
            .lib
            .profiles()
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.name.clone())
            .unwrap_or_default();
        if self.lib.delete_profile(id) {
            self.toast(self.tf("profile_deleted", &[("name", &name)]));
            self.feedback(UiSound::Confirm);
        } else {
            crate::log::warn(format!("не удалось удалить профиль {id}"));
            self.toast(self.t("profile_delete_failed"));
            self.feedback_error();
        }
        self.refresh_profile_picker();
    }

    fn request_profile_delete(&mut self, focus: usize) {
        let Some(profile) = self.lib.profiles().get(focus) else {
            return;
        };
        if self.lib.profiles().len() <= 1 {
            self.toast(self.t("profile_delete_last"));
            self.feedback_error();
            return;
        }
        if profile.id == self.lib.profile().id {
            self.toast(self.t("profile_delete_active"));
            self.feedback_error();
            return;
        }
        let id = profile.id.clone();
        self.open_dialog(Dialog::ProfileDelete(id));
    }

    fn refresh_profile_picker(&mut self) {
        if self.profile_picker.is_some() {
            let focus = self.profile_picker.as_ref().map(|p| p.focus).unwrap_or(0);
            let mut picker = ProfilePicker::new(&self.lib);
            picker.focus = focus.min(self.lib.profiles().len());
            self.profile_picker = Some(picker);
        }
    }

    /// Переключиться на профиль: сохранить текущий, сбросить арт и
    /// UI-состояние библиотеки, восстановить выбор нового профиля.
    pub(super) fn switch_to_profile(&mut self, id: &str) {
        if self.lib.profile().id == id {
            self.profile_picker = None;
            return;
        }
        self.save_settings_now();
        if !self.lib.switch_profile(id) {
            crate::log::warn(format!("не удалось переключиться на профиль {id}"));
            self.toast(self.t("profile_switch_failed"));
            self.feedback_error();
            return;
        }
        sanitize_bindings(self.lib.settings_mut());
        self.art.reset_for_profile_switch(&self.tasks);
        self.context_menu = None;
        self.keyboard = None;
        self.hero_cache = None;
        self.shown_game = None;
        self.fading = None;
        self.frame_idx = 0;
        self.row_cols.clear();
        self.row_scrolls.clear();
        self.card_anim.clear();
        self.selected = self
            .lib
            .settings()
            .selected_game_id
            .as_ref()
            .and_then(|game_id| {
                self.lib
                    .library()
                    .games
                    .iter()
                    .position(|g| &g.id == game_id)
            })
            .unwrap_or(0);
        self.row_focus = 0;
        self.rows_scroll = 0.0;
        self.rebuild_rows();
        if let Some(row_id) = self.lib.settings().selected_row.clone() {
            if let Some(pos) = self
                .rows
                .iter()
                .position(|r| r.id == row_id || Some(r.kind) == RowKind::from_id(&row_id))
            {
                self.row_focus = pos;
                self.rows_scroll = pos as f32;
            }
        }
        self.sync_row_to_selected();
        self.sanitize_covers();
        self.queue_missing_covers();
        self.queue_missing_icons();
        // Fullscreen/режим приставки — настройки профиля: применить
        // в следующем кадре update().
        self.pending_fullscreen = Some(self.lib.settings().fullscreen || self.lib.settings().kiosk);
        self.profile_picker = None;
        self.feedback(UiSound::Confirm);
        let name = self.lib.profile().name.clone();
        self.toast(self.tf("playing_as", &[("name", &name)]));
        // Библиотека нового профиля сверяется с установленными играми.
        self.queue_scan(false);
    }

    pub(super) fn create_profile_from_keyboard(&mut self, name: &str) {
        match self.lib.create_profile(name) {
            Some(id) => {
                crate::log::info(format!("создан профиль {id}"));
                self.switch_to_profile(&id);
            }
            None => {
                self.toast(self.t("profile_limit"));
                self.feedback_error();
                self.refresh_profile_picker();
            }
        }
    }

    pub(super) fn rename_profile_from_keyboard(&mut self, id: &str, name: &str) {
        if self.lib.rename_profile(id, name) {
            self.feedback(UiSound::Confirm);
        } else {
            self.toast(self.t("profile_name_empty"));
            self.feedback_error();
        }
        self.refresh_profile_picker();
    }

    fn open_profile_name_keyboard(&mut self, mode: KbMode, buffer: String) {
        self.keyboard = Some(KeyboardState {
            mode,
            buffer,
            layout_ru: self.lang() == Lang::Ru,
            // Стартовый фокус — первая буква, цифры рядом выше.
            focus_row: 1,
            focus_col: 0,
            in_results: false,
            result_focus: 0,
            result_cols: 7,
        });
        self.feedback(UiSound::Confirm);
    }

    /// Навигация экрана профилей. Фокус: карточки профилей и
    /// последняя карточка «новый профиль».
    pub(super) fn handle_profile_nav(&mut self, nav: Nav) {
        let Some(picker) = &self.profile_picker else {
            return;
        };
        let total = self.lib.profiles().len()
            + usize::from(self.lib.profiles().len() < crate::profiles::MAX_PROFILES);
        let focus = picker.focus.min(total - 1);
        match nav {
            Nav::Left | Nav::Up => {
                if focus > 0 {
                    if let Some(picker) = &mut self.profile_picker {
                        picker.focus = focus - 1;
                    }
                    self.feedback(UiSound::Move);
                } else {
                    self.bump_edge(if focus == 0 { -1.0 } else { 1.0 }, 0.0);
                }
            }
            Nav::Right | Nav::Down => {
                if focus + 1 < total {
                    if let Some(picker) = &mut self.profile_picker {
                        picker.focus = focus + 1;
                    }
                    self.feedback(UiSound::Move);
                } else {
                    self.bump_edge(if focus == 0 { -1.0 } else { 1.0 }, 0.0);
                }
            }
            Nav::PageLeft | Nav::PageRight => {
                if let Some(profile) = self.lib.profiles().get(focus) {
                    let id = profile.id.clone();
                    self.lib
                        .cycle_profile_color(&id, if nav == Nav::PageRight { 1 } else { -1 });
                    self.feedback(UiSound::Move);
                }
            }
            Nav::Delete | Nav::Select => self.request_profile_delete(focus),
            Nav::Confirm => {
                if focus < self.lib.profiles().len() {
                    let id = self.lib.profiles()[focus].id.clone();
                    self.switch_to_profile(&id);
                } else {
                    let buffer = self.tf(
                        "player_n",
                        &[("n", &(self.lib.profiles().len() + 1).to_string())],
                    );
                    self.open_profile_name_keyboard(KbMode::NewProfile, buffer);
                }
            }
            // Y/△ — переименовать, X/□ — сменить цвет аватара.
            Nav::Context => {
                if let Some(profile) = self.lib.profiles().get(focus) {
                    let (id, name) = (profile.id.clone(), profile.name.clone());
                    self.open_profile_name_keyboard(KbMode::ProfileRename(id), name);
                }
            }
            Nav::Alt => {
                if let Some(profile) = self.lib.profiles().get(focus) {
                    let id = profile.id.clone();
                    self.lib.cycle_profile_color(&id, 1);
                    self.feedback(UiSound::Move);
                }
            }
            Nav::Back => {
                self.profile_picker = None;
                self.start_close_veil();
                self.feedback(UiSound::Exit);
            }
            _ => {}
        }
    }

    pub(super) fn draw_profile_picker(&mut self, ctx: &egui::Context) {
        let Some(picker) = &self.profile_picker else {
            return;
        };
        let focus = picker.focus;
        let stats = picker.stats.clone();
        let screen = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("profile_picker"),
        ));
        // Полноэкранная сцена: непрозрачный фон, размытый кадр под
        // вуалью + свечение цвета сфокусированного профиля.
        painter.rect_filled(screen, CornerRadius::ZERO, self.theme.bg);
        self.draw_overlay_backdrop(&painter, screen, ScreenKind::Profiles, 212);
        let profiles: Vec<(String, String, u8, bool, Option<i64>)> = self
            .lib
            .profiles()
            .iter()
            .map(|p| {
                (
                    p.id.clone(),
                    p.name.clone(),
                    p.color_index,
                    p.id == self.lib.profile().id,
                    p.last_active_unix,
                )
            })
            .collect();
        if let Some((_, _, color_index, _, _)) = profiles.get(focus) {
            let (r, g, b) = avatar_color(*color_index);
            let glow = Color32::from_rgb(r, g, b);
            radial_glow(
                &painter,
                Pos2::new(screen.center().x, screen.height() * 0.42),
                560.0,
                glow,
                52,
            );
        }
        let progress = self.transition_progress(ScreenKind::Profiles);
        let slide = (1.0 - progress) * 40.0;
        painter.text(
            Pos2::new(
                screen.center().x,
                screen.top() + screen.height() * 0.13 + slide,
            ),
            Align2::CENTER_CENTER,
            self.t("who_plays"),
            extrabold(type_scale::HERO_SMALL),
            self.theme.ink,
        );
        painter.text(
            Pos2::new(
                screen.center().x,
                screen.top() + screen.height() * 0.13 + 52.0 + slide,
            ),
            Align2::CENTER_CENTER,
            self.t("who_plays_sub"),
            font(type_scale::BODY),
            self.theme.muted,
        );

        let total = profiles.len() + usize::from(profiles.len() < crate::profiles::MAX_PROFILES);
        let gap = 26.0;
        let card_w = ((screen.width() - 180.0) / total as f32 - gap).clamp(200.0, 300.0);
        let card_h = (card_w * 1.5).clamp(380.0, (screen.height() * 0.56).max(380.0));
        let row_w = total as f32 * card_w + (total as f32 - 1.0) * gap;
        let start_x = screen.center().x - row_w / 2.0;
        let top = screen.center().y - card_h / 2.0 + 56.0 + slide;

        let mut clicked: Option<usize> = None;
        let mut hovered: Option<usize> = None;
        for index in 0..total {
            let is_focused = focus == index;
            let lift = if is_focused { 14.0 } else { 0.0 };
            let rect = Rect::from_min_size(
                Pos2::new(start_x + index as f32 * (card_w + gap), top - lift),
                Vec2::new(card_w, card_h),
            );
            let (is_hovered, is_clicked) = ctx.input(|input| {
                let hovered = input
                    .pointer
                    .latest_pos()
                    .map(|pos| rect.contains(pos))
                    .unwrap_or(false);
                (hovered, hovered && input.pointer.primary_clicked())
            });
            if is_hovered {
                hovered = Some(index);
            }
            if is_clicked {
                clicked = Some(index);
            }
            painter.rect_filled(
                rect.translate(Vec2::new(0.0, 12.0)),
                CornerRadius::same(26),
                alpha(Color32::BLACK, 150),
            );
            if is_focused {
                focus_ring(&painter, rect, 26, self.theme);
            }
            painter.rect_filled(
                rect,
                CornerRadius::same(26),
                if is_focused {
                    self.theme.surface2
                } else {
                    self.theme.surface
                },
            );
            // Цветная полоса профиля: inset-пилюля внутри
            // карточки, не спорит со скруглёнными углами.
            if let Some((_, _, color_index, _, _)) = profiles.get(index) {
                let (r, g, b) = avatar_color(*color_index);
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(rect.left() + 28.0, rect.top() + 16.0),
                        Vec2::new(rect.width() - 56.0, 7.0),
                    ),
                    CornerRadius::same(4),
                    Color32::from_rgb(r, g, b),
                );
            }
            if !is_focused {
                painter.rect_stroke(
                    rect,
                    CornerRadius::same(26),
                    Stroke::new(1.2_f32, alpha(self.theme.ink, 44)),
                    egui::StrokeKind::Inside,
                );
            }
            let center_x = rect.center().x;
            if index < profiles.len() {
                let (_, name, color_index, is_active, last_active) = &profiles[index];
                draw_avatar(
                    &painter,
                    Pos2::new(center_x, rect.top() + card_h * 0.27),
                    card_w * 0.25,
                    name,
                    *color_index,
                );
                painter.text(
                    Pos2::new(center_x, rect.top() + card_h * 0.52),
                    Align2::CENTER_CENTER,
                    ellipsize(
                        &painter,
                        name,
                        extrabold(type_scale::HEADING),
                        self.theme.ink,
                        card_w - 28.0,
                    ),
                    extrabold(type_scale::HEADING),
                    self.theme.ink,
                );
                if let Some(stats) = stats.get(index) {
                    let lang = self.lang();
                    // Без филлеров: жанр только если известен.
                    let genre = stats
                        .favorite_genre
                        .as_ref()
                        .map(|genre| self.tf("profile_genre", &[("genre", genre)]));
                    // Строки статистики не обрезаются многоточием:
                    // карточка шире, жанр переносится на вторую строку.
                    let lines = [
                        format!(
                            "{} {} · {}",
                            stats.games,
                            self.t("profile_games"),
                            format_hours_value(lang, stats.hours())
                        ),
                        format!(
                            "{} {} · {} {}",
                            stats.total_launches,
                            self.t("profile_launches"),
                            stats.favorites,
                            self.t("profile_favorites")
                        ),
                        match last_active.or(stats.last_played) {
                            Some(at) => format!(
                                "{}: {}",
                                self.t("profile_last_active"),
                                format_last_played(lang, at)
                            ),
                            None => self.t("profile_never_active").to_string(),
                        },
                    ];
                    let mut line_y = rect.top() + card_h * 0.60;
                    for line in &lines {
                        painter.text(
                            Pos2::new(center_x, line_y),
                            Align2::CENTER_CENTER,
                            line,
                            tabular(type_scale::BODY_SMALL),
                            self.theme.muted,
                        );
                        line_y += 30.0;
                    }
                    if let Some(genre) = genre {
                        let genre_galley = painter.layout(
                            genre,
                            font(type_scale::BODY_SMALL),
                            self.theme.muted,
                            card_w - 36.0,
                        );
                        painter.galley(
                            Pos2::new(center_x - genre_galley.size().x / 2.0, line_y - 12.0),
                            genre_galley,
                            self.theme.muted,
                        );
                    }
                }
                if *is_active {
                    let pill = Rect::from_center_size(
                        Pos2::new(center_x, rect.bottom() - 26.0),
                        Vec2::new(150.0, 30.0),
                    );
                    painter.rect_filled(pill, CornerRadius::same(15), alpha(self.theme.accent, 60));
                    painter.text(
                        pill.center(),
                        Align2::CENTER_CENTER,
                        self.t("playing_now"),
                        semibold(type_scale::CAPTION),
                        self.theme.accent,
                    );
                }
            } else {
                let center = Pos2::new(center_x, rect.top() + card_h * 0.27);
                painter.circle_stroke(
                    center,
                    card_w * 0.25,
                    Stroke::new(2.0_f32, alpha(self.theme.ink, 120)),
                );
                painter.text(
                    center,
                    Align2::CENTER_CENTER,
                    "+",
                    extrabold(card_w * 0.30),
                    self.theme.ink,
                );
                painter.text(
                    Pos2::new(center_x, rect.top() + card_h * 0.52),
                    Align2::CENTER_CENTER,
                    self.t("new_profile"),
                    extrabold(type_scale::SUBHEADING),
                    self.theme.ink,
                );
            }
        }

        // Подсказки с глифами кнопок всегда: геймпад — бейджи,
        // клавиатура — пилюли клавиш.
        let hint_y = top + card_h + 58.0;
        {
            let hints: [(&str, &str, &str); 5] = [
                ("confirm", "hint_choose", "Enter"),
                ("context", "ctx_rename", "Y"),
                ("alt", "set_accent", "X"),
                ("select", "hint_profile_delete", "Del"),
                ("back", "hint_back", "Esc"),
            ];
            let kind = if self.last_input_kind == InputKind::Keyboard {
                PadKind::None
            } else {
                self.pads.kind
            };
            let total_w: f32 = hints
                .iter()
                .map(|(_, label_key, key)| {
                    badge_width(kind, key, 14.0)
                        + 8.0
                        + painter
                            .layout_no_wrap(
                                self.t(label_key).to_string(),
                                font(type_scale::CAPTION),
                                self.theme.muted,
                            )
                            .size()
                            .x
                        + 30.0
                })
                .sum();
            let mut x = screen.center().x - total_w / 2.0;
            for (action, label_key, key) in hints {
                let label = self.t(label_key);
                let bw = badge_width(kind, key, 14.0);
                draw_button_badge(
                    &painter,
                    Pos2::new(x + bw / 2.0, hint_y),
                    14.0,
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
                    Pos2::new(x + bw + 8.0, hint_y),
                    Align2::LEFT_CENTER,
                    label,
                    font(type_scale::CAPTION),
                    self.theme.muted,
                );
                x += bw + 8.0 + label_w + 30.0;
            }
        }

        if let Some(index) = hovered {
            if self.mouse_moved && self.last_input_kind == InputKind::Mouse {
                if let Some(picker) = &mut self.profile_picker {
                    picker.focus = index;
                }
            }
        }
        if let Some(index) = clicked {
            if let Some(picker) = &mut self.profile_picker {
                picker.focus = index;
            }
            self.handle_profile_nav(Nav::Confirm);
        }
    }
}
