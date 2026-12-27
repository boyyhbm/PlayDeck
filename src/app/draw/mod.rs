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
        let accent = self.theme.accent;
        let (deep, glow) = if self.theme.light {
            (self.theme.bg, mix(glow, self.theme.bg, 0.55))
        } else {
            (deep, glow)
        };

        self.draw_background(&painter, rect, deep, glow);
        self.draw_top_bar(ui, rect);

        if self.lib.library().games.is_empty() {
            self.draw_empty(ui, rect, accent);
        } else {
            self.draw_hero(ui, rect, accent);
            self.draw_rows(ui, rect, accent, dt);
        }

        self.draw_frame_dots(&painter, rect);
        self.draw_state_banner(ui, rect);
        self.draw_hints(ui, rect);
        self.draw_toast(&painter, rect);
        let _ = ctx;
    }
}
