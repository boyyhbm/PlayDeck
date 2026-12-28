//! Отрисовка главного экрана, разбитая по экранам/зонам:
//! фон, верхняя панель, hero-блок, ряды, пустое состояние,
//! плюс общие виджеты. Здесь только оркестрация кадра.

mod background;
mod empty;
mod hero;
mod rows;
mod topbar;
pub(super) mod widgets;

use super::*;

impl PlayDeck {
    pub(super) fn draw(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, dt: f32) {
        let rect = ui.max_rect();
        let painter = ui.painter().clone();
        let (deep, glow, _game_accent) = self
            .lib
            .library()
            .games
            .get(self.selected)
            .map(|g| palette_for(&g.title))
            .unwrap_or((
                self.theme.bg,
                Color32::from_rgb(24, 44, 86),
                self.theme.accent,
            ));
        // Акцент интерфейса — выбор пользователя, не палитра игры.
        // Сцена нейтральна: акцент лишь слегка подмешивается в
        // свечение, а живёт в фокусе/прогрессе/бейджах.
        let accent = self.theme.accent;
        let (deep, glow) = if self.theme.light {
            (
                self.theme.bg,
                mix(mix(glow, accent, 0.18), self.theme.bg, 0.62),
            )
        } else {
            (mix(deep, accent, 0.05), mix(glow, accent, 0.18))
        };

        self.draw_background(&painter, rect, deep, glow);
        // Свой фон из галереи скриншотов поверх процедурного,
        // в том же стиле, что и арт игры: акцентом, во весь
        // экран или никак.
        if self.lib.settings().backdrop_style != "none" {
            if let Some(tex) = self.custom_backdrop_texture(ctx) {
                if self.lib.settings().backdrop_style == "full" {
                    painter.image(
                        tex.id(),
                        rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        alpha(Color32::WHITE, 130),
                    );
                    painter.rect_filled(rect, CornerRadius::ZERO, alpha(self.theme.bg, 70));
                } else {
                    widgets::draw_cover_image_masked(
                        &painter,
                        widgets::accent_zone(rect),
                        &tex,
                        200,
                        0.5,
                        1.0,
                        0.0,
                    );
                }
            }
        }
        self.draw_top_bar(ui, rect);

        if self.lib.library().games.is_empty() {
            self.draw_empty(ui, rect, accent);
        } else {
            self.draw_hero(ui, rect, accent);
            self.draw_rows(ui, rect, accent, dt);
        }

        // Одна панель подсказок: библиотечные подсказки, баннер
        // состояния и точки кадров не просвечивают под настройками,
        // диалогами, поиском/клавиатурой, профилями, онбордингом,
        // экраном игры, контекстным меню и формой браузерной игры —
        // у каждого оверлея свои подсказки внутри.
        let overlay_open = self.show_settings
            || self.dialog.is_some()
            || self.keyboard.is_some()
            || self.profile_picker.is_some()
            || self.onboarding.is_some()
            || self.game_screen.is_some()
            || self.context_menu.is_some()
            || self.hub.is_some()
            || self.power_menu.is_some()
            || self.collection_picker.is_some()
            || self.show_browser_form
            || self.all_games.is_some();
        if !overlay_open {
            self.draw_frame_dots(&painter, rect);
            self.draw_state_banner(ui, rect);
            self.draw_hints(ui, rect);
        }
        let _ = ctx;
    }
}
