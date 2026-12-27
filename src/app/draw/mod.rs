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
        // Акцент интерфейса — выбор пользователя, не палитра игры:
        // свечение и глубина фона подмешивают акцент, поэтому
        // розовый акцент перекрашивает сцену, а не только логотип.
        let accent = self.theme.accent;
        let (deep, glow) = if self.theme.light {
            (
                self.theme.bg,
                mix(mix(glow, accent, 0.45), self.theme.bg, 0.55),
            )
        } else {
            (mix(deep, accent, 0.16), mix(glow, accent, 0.45))
        };

        self.draw_background(&painter, rect, deep, glow);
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
            || self.show_browser_form;
        if !overlay_open {
            self.draw_frame_dots(&painter, rect);
            self.draw_state_banner(ui, rect);
            self.draw_hints(ui, rect);
        }
        let _ = ctx;
    }
}
