//! Отрисовка хаба «Ещё», меню питания, выбора коллекции и
//! режима покоя. Логика — hub.rs.

use super::draw::widgets::*;
use super::hub::format_date;
use super::*;
use crate::theme::radius;

impl PlayDeck {
    pub(super) fn draw_hub(&mut self, ctx: &egui::Context) {
        let Some(hub) = &self.hub else { return };
        let section = hub.section;
        let focus_sections = hub.focus_sections;
        let focus = hub.focus;
        let screen = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("hub"),
        ));
        painter.rect_filled(screen, CornerRadius::ZERO, self.theme.bg);
        self.draw_overlay_backdrop(&painter, screen, ScreenKind::Hub, 210);
        let content = content_rect(screen);
        let top = screen.top() + 56.0;
        painter.text(
            Pos2::new(content.left(), top),
            Align2::LEFT_CENTER,
            self.t("hub_title"),
            extrabold(type_scale::TITLE),
            self.theme.ink,
        );
        // Непрочитанные уведомления — акцентной пилюлей у заголовка.
        let unread = crate::product::unread_notifications(self.lib.library());
        if unread > 0 {
            let label = unread.to_string();
            let w = painter
                .layout_no_wrap(
                    label.clone(),
                    semibold(type_scale::BODY),
                    self.theme.on_accent,
                )
                .size()
                .x
                + 28.0;
            let pill = Rect::from_min_size(
                Pos2::new(content.left() + 150.0, top - 17.0),
                Vec2::new(w, 34.0),
            );
            painter.rect_filled(pill, radius::pill(34.0), self.theme.accent);
            painter.text(
                pill.center(),
                Align2::CENTER_CENTER,
                label,
                semibold(type_scale::BODY),
                self.theme.on_accent,
            );
        }

        // Разделы слева.
        let sections_x = content.left();
        let sections_w = 300.0;
        let list_top = top + 56.0;
        let list_bottom = screen.bottom() - 84.0;
        let mut clicked_section: Option<HubSection> = None;
        for (index, item_section) in HubSection::ALL.iter().enumerate() {
            let rect = Rect::from_min_size(
                Pos2::new(sections_x, list_top + index as f32 * 58.0),
                Vec2::new(sections_w, 50.0),
            );
            let active = *item_section == section;
            let focused = focus_sections && active;
            let (hovered, clicked) = ctx.input(|input| {
                let hovered = input
                    .pointer
                    .latest_pos()
                    .map(|pos| rect.contains(pos))
                    .unwrap_or(false);
                (hovered, hovered && input.pointer.primary_clicked())
            });
            if hovered && self.hover_select() {
                if let Some(hub) = &mut self.hub {
                    hub.section = *item_section;
                    hub.focus_sections = true;
                    hub.focus = 0;
                }
            }
            if clicked {
                clicked_section = Some(*item_section);
            }
            if focused {
                focus_ring(&painter, rect, 16, self.theme);
            }
            painter.rect_filled(
                rect,
                CornerRadius::same(16),
                if active {
                    alpha(self.theme.accent, 46)
                } else {
                    alpha(self.theme.ink, 14)
                },
            );
            painter.text(
                Pos2::new(rect.left() + 22.0, rect.center().y),
                Align2::LEFT_CENTER,
                self.t(item_section.title_key()),
                semibold(type_scale::BODY),
                if active {
                    self.theme.ink
                } else {
                    alpha(self.theme.ink, 190)
                },
            );
            if *item_section == HubSection::Notifications && unread > 0 {
                painter.circle_filled(
                    Pos2::new(rect.right() - 24.0, rect.center().y),
                    5.0,
                    self.theme.accent,
                );
            }
        }
        if let Some(clicked) = clicked_section {
            if let Some(hub) = &mut self.hub {
                hub.section = clicked;
                hub.focus_sections = false;
                hub.focus = 0;
                hub.scroll = 0.0;
            }
            if clicked == HubSection::Gallery {
                self.load_gallery_pub();
            }
        }

        let items_x = sections_x + sections_w + 36.0;
        let items_w = content.right() - items_x;
        if section == HubSection::Gallery {
            self.draw_hub_gallery(ctx, &painter, items_x, list_top, items_w, list_bottom);
        } else {
            self.draw_hub_items(
                ctx,
                &painter,
                section,
                focus,
                focus_sections,
                items_x,
                list_top,
                items_w,
                list_bottom,
            );
        }

        painter.text(
            Pos2::new(content.left(), screen.bottom() - 42.0),
            Align2::LEFT_CENTER,
            self.t("hub_hint"),
            font(type_scale::CAPTION),
            self.theme.muted,
        );
    }

    fn load_gallery_pub(&mut self) {
        if let Some(hub) = &mut self.hub {
            if !hub.gallery_loaded {
                hub.gallery = crate::gallery::scan_gallery();
                hub.gallery_loaded = true;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_hub_items(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        section: HubSection,
        focus: usize,
        focus_sections: bool,
        x: f32,
        top: f32,
        width: f32,
        bottom: f32,
    ) {
        let items = self.hub_items(section);
        let item_h = 56.0;
        let gap = 8.0;
        let visible = (((bottom - top) + gap) / (item_h + gap)).floor().max(1.0) as usize;
        let focus = focus.min(items.len().saturating_sub(1));
        // Прокрутка за фокусом.
        let scroll = if let Some(hub) = &mut self.hub {
            let target = (focus as f32)
                .min(items.len().saturating_sub(visible) as f32)
                .max((focus + 1).saturating_sub(visible) as f32)
                .clamp(0.0, items.len().saturating_sub(visible) as f32);
            hub.scroll += (target - hub.scroll) * 0.35;
            if (target - hub.scroll).abs() < 0.01 {
                hub.scroll = target;
            }
            hub.scroll
        } else {
            0.0
        };
        let clip = painter.with_clip_rect(Rect::from_min_max(
            Pos2::new(x - 8.0, top - 6.0),
            Pos2::new(x + width + 8.0, bottom + 6.0),
        ));
        let mut clicked_index: Option<usize> = None;
        for (index, item) in items.iter().enumerate() {
            let y = top + (index as f32 - scroll) * (item_h + gap);
            if y + item_h < top - 6.0 || y > bottom {
                continue;
            }
            let rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(width, item_h));
            let focused = !focus_sections && index == focus;
            let (hovered, clicked) = ctx.input(|input| {
                let hovered = input
                    .pointer
                    .latest_pos()
                    .map(|pos| rect.contains(pos))
                    .unwrap_or(false);
                (hovered, hovered && input.pointer.primary_clicked())
            });
            if hovered && self.hover_select() {
                if let Some(hub) = &mut self.hub {
                    hub.focus = index;
                    hub.focus_sections = false;
                }
            }
            if clicked {
                clicked_index = Some(index);
            }
            if focused {
                soft_shadow(&clip, rect, 16.0, self.theme, 0.6);
                focus_ring(&clip, rect, 16, self.theme);
            }
            clip.rect_filled(
                rect,
                CornerRadius::same(16),
                if focused {
                    self.theme.focus_fill
                } else {
                    alpha(self.theme.surface, 190)
                },
            );
            let label_color = if focused {
                self.theme.on_focus
            } else {
                self.theme.ink
            };
            let value_w = if item.value.is_empty() {
                0.0
            } else {
                clip.layout_no_wrap(
                    item.value.clone(),
                    font(type_scale::BODY_SMALL),
                    label_color,
                )
                .size()
                .x
                .min(width * 0.45)
            };
            let label = ellipsize(
                &clip,
                &item.label,
                semibold(type_scale::BODY),
                label_color,
                width - value_w - 72.0,
            );
            clip.text(
                Pos2::new(rect.left() + 24.0, rect.center().y),
                Align2::LEFT_CENTER,
                label,
                semibold(type_scale::BODY),
                label_color,
            );
            if !item.value.is_empty() {
                let value = ellipsize(
                    &clip,
                    &item.value,
                    font(type_scale::BODY_SMALL),
                    label_color,
                    width * 0.45,
                );
                clip.text(
                    Pos2::new(rect.right() - 24.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    value,
                    font(type_scale::BODY_SMALL),
                    if focused {
                        label_color
                    } else {
                        alpha(self.theme.ink, 200)
                    },
                );
            }
        }
        if let Some(index) = clicked_index {
            if let Some(hub) = &mut self.hub {
                hub.focus = index;
                hub.focus_sections = false;
            }
            self.handle_hub_nav(Nav::Confirm, ctx);
        }
    }

    fn draw_hub_gallery(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        x: f32,
        top: f32,
        width: f32,
        bottom: f32,
    ) {
        self.load_gallery_pub();
        let (shots, focus, view) = match &self.hub {
            Some(hub) => (hub.gallery.clone(), hub.focus, hub.gallery_view),
            None => return,
        };
        if shots.is_empty() {
            painter.text(
                Pos2::new(x, top + 30.0),
                Align2::LEFT_CENTER,
                self.t("gallery_empty"),
                font(type_scale::BODY),
                self.theme.muted,
            );
            return;
        }
        if let Some(view) = view {
            let Some(shot) = shots.get(view) else { return };
            let key = shot.path.display().to_string();
            let tex = match &self.hub.as_ref().and_then(|h| h.gallery_tex.clone()) {
                Some((cached, tex)) if *cached == key => Some(tex.clone()),
                _ => {
                    let image = crate::images::decode_downscaled(&shot.path, 1600, 900);
                    let tex = image.map(|image| {
                        ctx.load_texture(format!("gallery:{key}"), image, TextureOptions::LINEAR)
                    });
                    if let Some(hub) = &mut self.hub {
                        hub.gallery_tex = tex.clone().map(|t| (key.clone(), t));
                    }
                    tex
                }
            };
            let rect = Rect::from_min_max(Pos2::new(x, top), Pos2::new(x + width, bottom - 40.0));
            if let Some(tex) = tex {
                draw_rounded_image(painter, rect, 20.0, &tex, Color32::WHITE);
            }
            painter.text(
                Pos2::new(x, bottom - 16.0),
                Align2::LEFT_CENTER,
                format!(
                    "{} · {} · {}",
                    shot.path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    format_date(shot.modified_unix),
                    self.t("gallery_set_backdrop")
                ),
                font(type_scale::CAPTION),
                self.theme.muted,
            );
            return;
        }
        let cols = 4usize;
        let gap = 16.0;
        let card_w = (width - gap * (cols - 1) as f32) / cols as f32;
        let card_h = card_w * 9.0 / 16.0;
        let rows_visible = (((bottom - top) + gap) / (card_h + gap)).floor().max(1.0) as usize;
        let focus_row = focus / cols;
        let first_row = focus_row
            .saturating_sub(rows_visible - 1)
            .min(shots.len().div_ceil(cols).saturating_sub(rows_visible));
        for (index, shot) in shots.iter().enumerate() {
            let row = index / cols;
            if row < first_row || row >= first_row + rows_visible {
                continue;
            }
            let col = index % cols;
            let rect = Rect::from_min_size(
                Pos2::new(
                    x + col as f32 * (card_w + gap),
                    top + (row - first_row) as f32 * (card_h + gap),
                ),
                Vec2::new(card_w, card_h),
            );
            let key = shot.path.display().to_string();
            let tex = match self
                .hub
                .as_ref()
                .and_then(|h| h.gallery_thumbs.get(&key).cloned())
            {
                Some(tex) => Some(tex),
                None => {
                    // Миниатюры декодируются лениво только для
                    // видимых карточек и кэшируются в хабе.
                    let image = crate::images::decode_downscaled(&shot.path, 480, 270);
                    let tex = image.map(|image| {
                        ctx.load_texture(
                            format!("gallery-thumb:{key}"),
                            image,
                            TextureOptions::LINEAR,
                        )
                    });
                    if let (Some(hub), Some(tex)) = (&mut self.hub, &tex) {
                        if hub.gallery_thumbs.len() < 120 {
                            hub.gallery_thumbs.insert(key, tex.clone());
                        }
                    }
                    tex
                }
            };
            // Мышь в галерее: ховер выбирает снимок, клик
            // открывает просмотр (как Confirm с геймпада).
            let (hovered, clicked) = ctx.input(|input| {
                let hovered = input
                    .pointer
                    .latest_pos()
                    .map(|pos| rect.contains(pos))
                    .unwrap_or(false);
                (hovered, hovered && input.pointer.primary_clicked())
            });
            if hovered && self.hover_select() && index != focus {
                if let Some(hub) = &mut self.hub {
                    hub.focus = index;
                    hub.focus_sections = false;
                }
            }
            if clicked {
                if let Some(hub) = &mut self.hub {
                    hub.focus = index;
                    hub.focus_sections = false;
                    hub.gallery_view = Some(index);
                    hub.gallery_tex = None;
                }
            }
            if index == focus {
                focus_ring(painter, rect, 14, self.theme);
            }
            match tex {
                Some(tex) => draw_rounded_image(painter, rect, 14.0, &tex, Color32::WHITE),
                None => {
                    painter.rect_filled(rect, CornerRadius::same(14), alpha(self.theme.ink, 24));
                }
            }
        }
    }

    pub(super) fn draw_power_menu(&mut self, ctx: &egui::Context) {
        let Some(menu) = &self.power_menu else { return };
        let focus = menu.focus;
        let items = self.power_items();
        let screen = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("power_menu"),
        ));
        painter.rect_filled(screen, CornerRadius::ZERO, self.theme.bg);
        self.draw_overlay_backdrop(&painter, screen, ScreenKind::Power, 210);
        let card_w = 640.0_f32.min(screen.width() - 64.0);
        let item_h = 62.0;
        let card_h = 150.0 + items.len() as f32 * (item_h + 8.0) + 24.0;
        let card = self.transition_rect(
            ScreenKind::Power,
            Rect::from_center_size(screen.center(), Vec2::new(card_w, card_h)),
        );
        soft_shadow(&painter, card, 28.0, self.theme, 0.8);
        painter.rect_filled(card, CornerRadius::same(28), self.theme.surface);
        let center = Pos2::new(card.left() + 58.0, card.top() + 58.0);
        painter.circle_filled(center, 30.0, alpha(self.theme.danger, 36));
        draw_power_glyph(&painter, center, 14.0, self.theme.danger);
        painter.text(
            Pos2::new(card.left() + 108.0, card.top() + 58.0),
            Align2::LEFT_CENTER,
            self.t("hint_power"),
            extrabold(type_scale::TITLE_SMALL),
            self.theme.ink,
        );
        let mut clicked_index: Option<usize> = None;
        for (index, (label, value)) in items.iter().enumerate() {
            let rect = Rect::from_min_size(
                Pos2::new(
                    card.left() + 28.0,
                    card.top() + 116.0 + index as f32 * (item_h + 8.0),
                ),
                Vec2::new(card_w - 56.0, item_h),
            );
            let focused = index == focus;
            let (hovered, clicked) = ctx.input(|input| {
                let hovered = input
                    .pointer
                    .latest_pos()
                    .map(|pos| rect.contains(pos))
                    .unwrap_or(false);
                (hovered, hovered && input.pointer.primary_clicked())
            });
            if hovered && self.hover_select() {
                if let Some(menu) = &mut self.power_menu {
                    menu.focus = index;
                }
            }
            if clicked {
                clicked_index = Some(index);
            }
            if focused {
                focus_ring(&painter, rect, 16, self.theme);
            }
            painter.rect_filled(
                rect,
                CornerRadius::same(16),
                if focused {
                    self.theme.focus_fill
                } else {
                    alpha(self.theme.ink, 24)
                },
            );
            let color = if focused {
                self.theme.on_focus
            } else {
                self.theme.ink
            };
            painter.text(
                Pos2::new(rect.left() + 28.0, rect.center().y),
                Align2::LEFT_CENTER,
                label,
                semibold(type_scale::BODY),
                color,
            );
            if !value.is_empty() {
                painter.text(
                    Pos2::new(rect.right() - 28.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    value,
                    semibold(type_scale::BODY),
                    color,
                );
            }
        }
        if let Some(index) = clicked_index {
            if let Some(menu) = &mut self.power_menu {
                menu.focus = index;
            }
            self.handle_power_nav(Nav::Confirm, ctx);
        }
    }

    pub(super) fn draw_collection_picker(&mut self, ctx: &egui::Context) {
        let Some(picker) = &self.collection_picker else {
            return;
        };
        let focus = picker.focus;
        let game_id = picker.game_id.clone();
        let collections = self.lib.library().collections.clone();
        let screen = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("collection_picker"),
        ));
        painter.rect_filled(screen, CornerRadius::ZERO, self.theme.bg);
        self.draw_overlay_backdrop(&painter, screen, ScreenKind::Menu, 205);
        let card_w = 600.0_f32.min(screen.width() - 64.0);
        let item_h = 60.0;
        let total = collections.len() + 1;
        let card_h = 130.0 + total as f32 * (item_h + 8.0) + 24.0;
        let card = Rect::from_center_size(screen.center(), Vec2::new(card_w, card_h));
        soft_shadow(&painter, card, 28.0, self.theme, 0.8);
        painter.rect_filled(card, CornerRadius::same(28), self.theme.surface);
        painter.text(
            Pos2::new(card.left() + 36.0, card.top() + 52.0),
            Align2::LEFT_CENTER,
            self.t("ctx_collection"),
            extrabold(type_scale::HEADING),
            self.theme.ink,
        );
        let mut labels = vec![format!("+ {}", self.t("collection_new"))];
        labels.extend(collections.iter().map(|collection| {
            let mark = if collection.game_ids.iter().any(|id| id == &game_id) {
                "✓ "
            } else {
                ""
            };
            format!("{mark}{}", collection.name)
        }));
        let mut clicked_index: Option<usize> = None;
        for (index, label) in labels.iter().enumerate() {
            let rect = Rect::from_min_size(
                Pos2::new(
                    card.left() + 28.0,
                    card.top() + 96.0 + index as f32 * (item_h + 8.0),
                ),
                Vec2::new(card_w - 56.0, item_h),
            );
            let focused = index == focus;
            let (hovered, clicked) = ctx.input(|input| {
                let hovered = input
                    .pointer
                    .latest_pos()
                    .map(|pos| rect.contains(pos))
                    .unwrap_or(false);
                (hovered, hovered && input.pointer.primary_clicked())
            });
            if hovered && self.hover_select() && index != focus {
                if let Some(picker) = &mut self.collection_picker {
                    picker.focus = index;
                }
            }
            if clicked {
                clicked_index = Some(index);
            }
            if focused {
                focus_ring(&painter, rect, 16, self.theme);
            }
            painter.rect_filled(
                rect,
                CornerRadius::same(16),
                if focused {
                    self.theme.focus_fill
                } else {
                    alpha(self.theme.ink, 24)
                },
            );
            painter.text(
                Pos2::new(rect.left() + 28.0, rect.center().y),
                Align2::LEFT_CENTER,
                label,
                semibold(type_scale::BODY),
                if focused {
                    self.theme.on_focus
                } else {
                    self.theme.ink
                },
            );
        }
        if let Some(index) = clicked_index {
            if let Some(picker) = &mut self.collection_picker {
                picker.focus = index;
            }
            self.handle_collection_picker_nav(Nav::Confirm);
        }
    }

    /// Режим покоя: часы крупно, дата, слайдшоу арта выбранной
    /// игры (кадры фона сменяются как в библиотеке) или свой фон
    /// из галереи. Выход — любая кнопка (update перехватывает).
    pub(super) fn draw_screensaver(&mut self, ctx: &egui::Context) {
        let screen = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("screensaver"),
        ));
        painter.rect_filled(screen, CornerRadius::ZERO, Color32::BLACK);
        if let Some(tex) = self.custom_backdrop_texture(ctx) {
            painter.image(
                tex.id(),
                screen,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                alpha(Color32::WHITE, 170),
            );
        } else if let Some(tex) = self.current_frame() {
            painter.image(
                tex.id(),
                screen,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                alpha(Color32::WHITE, 170),
            );
        }
        painter.rect_filled(screen, CornerRadius::ZERO, alpha(Color32::BLACK, 90));
        let (date, clock) = self.clock_strings();
        painter.text(
            Pos2::new(screen.center().x, screen.center().y - 40.0),
            Align2::CENTER_CENTER,
            clock,
            extrabold(150.0),
            Color32::WHITE,
        );
        painter.text(
            Pos2::new(screen.center().x, screen.center().y + 70.0),
            Align2::CENTER_CENTER,
            date,
            font(type_scale::HEADING),
            alpha(Color32::WHITE, 220),
        );
        if let Some(game) = self.lib.library().games.get(self.selected) {
            painter.text(
                Pos2::new(screen.center().x, screen.bottom() - 110.0),
                Align2::CENTER_CENTER,
                &game.title,
                semibold(type_scale::SUBHEADING),
                alpha(Color32::WHITE, 200),
            );
        }
        painter.text(
            Pos2::new(screen.center().x, screen.bottom() - 56.0),
            Align2::CENTER_CENTER,
            self.t("screensaver_hint"),
            font(type_scale::CAPTION),
            alpha(Color32::WHITE, 150),
        );
    }

    /// Текстура своего фона из галереи (ленивая загрузка).
    pub(super) fn custom_backdrop_texture(&mut self, ctx: &egui::Context) -> Option<TextureHandle> {
        let path = self.lib.settings().custom_backdrop.clone()?;
        if let Some((cached, tex)) = &self.custom_backdrop_tex {
            if *cached == path {
                return Some(tex.clone());
            }
        }
        let image = crate::images::decode_downscaled(std::path::Path::new(&path), 1920, 1080)?;
        let tex = ctx.load_texture(
            format!("custom-backdrop:{path}"),
            image,
            TextureOptions::LINEAR,
        );
        self.custom_backdrop_tex = Some((path, tex.clone()));
        Some(tex)
    }
}
