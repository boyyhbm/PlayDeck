//! Подэкран рядов библиотеки (настройки → Библиотеки → Ряды
//! библиотеки): переключатель каждого ряда и каждой коллекции,
//! порядок включённых — триггерами LT/RT (PgUp/PgDn) или
//! стрелками ↑↓ в фокусной строке. Включённые идут первыми в
//! порядке библиотеки, выключенные — следом в каноническом.

use super::*;

impl PlayDeck {
    /// Кандидаты рядов с кэшем по ревизии библиотеки и конфигу.
    pub(super) fn library_row_candidates(&mut self) -> Vec<crate::rows::RowCandidate> {
        let config = self.lib.settings().library_rows.clone();
        if let Some((revision, cached_config, candidates)) = &self.rows_candidates_cache {
            if *revision == self.library_revision && *cached_config == config {
                return candidates.clone();
            }
        }
        let candidates = crate::rows::row_candidates(
            &self.lib.library().games,
            &self.lib.library().collections,
            now_unix(),
            &config,
        );
        self.rows_candidates_cache = Some((self.library_revision, config, candidates.clone()));
        candidates
    }

    /// Применить новый конфиг рядов: сохранить, пересобрать
    /// библиотеку и удержать фокус экрана на том же ряде
    /// (включение/выключение перемещает строку между зонами).
    fn apply_library_rows(&mut self, next: Vec<String>, focus_id: &str) {
        self.lib.settings_mut().library_rows = next;
        self.save_settings_now();
        self.rebuild_rows();
        self.sync_row_to_selected();
        let candidates = self.library_row_candidates();
        if let Some(pos) = candidates.iter().position(|c| c.id == focus_id) {
            self.rows_focus = pos;
        } else {
            self.rows_focus = self.rows_focus.min(candidates.len().saturating_sub(1));
        }
        self.rows_scroll_pending = true;
    }

    /// Переключить ряд по id. Последний включённый выключить
    /// нельзя — библиотека не должна остаться без рядов.
    pub(super) fn toggle_library_row(&mut self, id: &str) {
        match crate::rows::toggle_library_row(&self.lib.settings().library_rows, id) {
            Some(next) => {
                self.apply_library_rows(next, id);
                self.feedback(UiSound::Confirm);
            }
            None => {
                self.toast_error(self.t("rows_last_hint"));
                self.feedback_error();
                self.bump_edge(0.0, 0.0);
            }
        }
    }

    /// Явное включение/выключение (←/→ как у прочих переключателей).
    pub(super) fn set_library_row_enabled(&mut self, id: &str, enabled: bool) {
        let is_enabled = self.lib.settings().library_rows.iter().any(|row| row == id);
        if is_enabled == enabled {
            self.bump_edge(if enabled { 1.0 } else { -1.0 }, 0.0);
            return;
        }
        self.toggle_library_row(id);
    }

    /// Сдвинуть включённый ряд вверх/вниз на одну позицию.
    pub(super) fn move_library_row(&mut self, id: &str, delta: isize) {
        let current = self.lib.settings().library_rows.clone();
        let next = crate::rows::move_library_row(&current, id, delta);
        if next == current {
            self.bump_edge(0.0, delta.signum() as f32);
            return;
        }
        self.apply_library_rows(next, id);
        self.feedback(UiSound::Move);
    }

    /// Отрисовка подэкрана рядов.
    pub(super) fn settings_library_rows(&mut self, ui: &mut egui::Ui) {
        ui.label(
            egui::RichText::new(self.t("rows_hint"))
                .color(self.theme.muted)
                .size(type_scale::BODY_SMALL),
        );
        ui.add_space(14.0);
        let candidates = self.library_row_candidates();
        if self.rows_focus >= candidates.len() {
            self.rows_focus = candidates.len().saturating_sub(1);
        }
        let enabled_total = candidates.iter().filter(|c| c.enabled).count();
        let mut toggle: Option<String> = None;
        let mut moved: Option<(String, isize)> = None;
        let scroll_h = ui.available_height().max(160.0);
        egui::ScrollArea::vertical()
            .max_height(scroll_h)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                let mut enabled_pos = 0usize;
                let mut header_shown = (false, false);
                for (i, candidate) in candidates.iter().enumerate() {
                    // Заголовки зон: «В библиотеке» / «Выключены».
                    let zone = if candidate.enabled { 0 } else { 1 };
                    let shown = if zone == 0 {
                        &mut header_shown.0
                    } else {
                        &mut header_shown.1
                    };
                    if !*shown {
                        *shown = true;
                        let (rect, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 34.0),
                            Sense::hover(),
                        );
                        ui.painter().text(
                            Pos2::new(rect.left() + 4.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            self.t(if zone == 0 {
                                "rows_enabled_header"
                            } else {
                                "rows_disabled_header"
                            }),
                            semibold(type_scale::CAPTION),
                            self.theme.muted,
                        );
                    }
                    if candidate.enabled {
                        enabled_pos += 1;
                    }
                    let focused = self.rows_focus == i;
                    let height = 56.0;
                    let (base_rect, resp) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), height),
                        Sense::click(),
                    );
                    let rect = if focused {
                        base_rect.translate(self.edge_bump_offset())
                    } else {
                        base_rect
                    };
                    let painter = ui.painter().clone();
                    if focused {
                        painter.rect_filled(
                            rect.translate(Vec2::new(0.0, 4.0)),
                            CornerRadius::same(16),
                            alpha(Color32::BLACK, 110),
                        );
                        focus_ring(&painter, rect, 16, self.theme);
                        painter.rect_filled(
                            rect,
                            CornerRadius::same(16),
                            alpha(self.theme.accent, 44),
                        );
                        if self.rows_scroll_pending {
                            resp.scroll_to_me(Some(egui::Align::Center));
                            self.rows_scroll_pending = false;
                        }
                    } else {
                        painter.rect_filled(
                            rect,
                            CornerRadius::same(16),
                            alpha(self.theme.ink, if candidate.enabled { 20 } else { 10 }),
                        );
                    }
                    // Номер включённого ряда — его место в библиотеке.
                    let mut text_left = rect.left() + 22.0;
                    if candidate.enabled {
                        let badge = Rect::from_center_size(
                            Pos2::new(rect.left() + 34.0, rect.center().y),
                            Vec2::splat(34.0),
                        );
                        painter.rect_filled(
                            badge,
                            CornerRadius::same(10),
                            alpha(self.theme.accent, 70),
                        );
                        painter.text(
                            badge.center(),
                            Align2::CENTER_CENTER,
                            enabled_pos.to_string(),
                            semibold(type_scale::BODY_SMALL),
                            self.theme.ink,
                        );
                        text_left = rect.left() + 66.0;
                    }
                    let title = candidate
                        .title
                        .clone()
                        .unwrap_or_else(|| self.t(candidate.kind.title_key()).to_string());
                    let title_color = if candidate.enabled {
                        self.theme.ink
                    } else {
                        self.theme.muted
                    };
                    painter.text(
                        Pos2::new(text_left, rect.center().y - 10.0),
                        Align2::LEFT_CENTER,
                        ellipsize(
                            &painter,
                            &title,
                            semibold(type_scale::BODY),
                            title_color,
                            rect.width() - 320.0,
                        ),
                        semibold(type_scale::BODY),
                        title_color,
                    );
                    // Счётчик игр; пустой включённый ряд честно
                    // помечен скрытым, а не молча отсутствует.
                    let count_text = if candidate.count > 0 {
                        self.tf("rows_count", &[("n", &candidate.count.to_string())])
                    } else if candidate.enabled {
                        self.t("rows_empty_hidden").to_string()
                    } else {
                        self.t("rows_empty").to_string()
                    };
                    painter.text(
                        Pos2::new(text_left, rect.center().y + 14.0),
                        Align2::LEFT_CENTER,
                        count_text,
                        font(type_scale::CAPTION),
                        self.theme.muted,
                    );
                    // Стрелки порядка у включённых рядов (мышь);
                    // с геймпада — LT/RT, с клавиатуры — PgUp/PgDn.
                    let mut arrow_clicked = false;
                    if candidate.enabled {
                        for (slot, delta, glyph) in [(0, -1isize, "↑"), (1, 1isize, "↓")] {
                            let at_edge = (delta < 0 && enabled_pos <= 1)
                                || (delta > 0 && enabled_pos >= enabled_total);
                            let arrow = Rect::from_center_size(
                                Pos2::new(
                                    rect.right() - 168.0 + slot as f32 * 44.0,
                                    rect.center().y,
                                ),
                                Vec2::splat(38.0),
                            );
                            let arrow_resp = ui.interact(
                                arrow,
                                egui::Id::new(("row_move", &candidate.id, slot)),
                                Sense::click(),
                            );
                            painter.rect_filled(
                                arrow,
                                CornerRadius::same(10),
                                alpha(
                                    self.theme.ink,
                                    if arrow_resp.hovered() && self.hover_highlight() {
                                        52
                                    } else if focused {
                                        34
                                    } else {
                                        16
                                    },
                                ),
                            );
                            painter.text(
                                arrow.center(),
                                Align2::CENTER_CENTER,
                                glyph,
                                semibold(type_scale::BODY),
                                if at_edge {
                                    alpha(self.theme.muted, 110)
                                } else {
                                    self.theme.ink
                                },
                            );
                            if arrow_resp.clicked() {
                                arrow_clicked = true;
                                moved = Some((candidate.id.clone(), delta));
                            }
                        }
                    }
                    self.draw_toggle(
                        &painter,
                        rect.right() - 20.0,
                        rect.center().y,
                        candidate.enabled,
                    );
                    if resp.hovered() && self.hover_select() {
                        self.rows_focus = i;
                    }
                    if resp.clicked() && !arrow_clicked {
                        self.rows_focus = i;
                        toggle = Some(candidate.id.clone());
                    }
                    ui.add_space(6.0);
                }
            });
        if let Some((id, delta)) = moved {
            self.move_library_row(&id, delta);
        } else if let Some(id) = toggle {
            self.toggle_library_row(&id);
        }
    }
}
