use crate::gamepad::{Gamepads, Nav, PadKind};
use crate::launch::{launch, Launched};
use crate::model::{now_unix, Game, Library};
use crate::steam;
use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, CornerRadius, Sense, Stroke, TextureHandle,
    TextureOptions, Vec2,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::time::Instant;

const BG: Color32 = Color32::from_rgb(7, 9, 15);
const INK: Color32 = Color32::from_rgb(244, 246, 252);
const MUTED: Color32 = Color32::from_rgb(158, 166, 188);
const ACCENT: Color32 = Color32::from_rgb(64, 156, 255);

/// Cinematic palettes picked per game (by title hash) for hero art
/// when a game has no cover yet: (deep, glow, accent).
const PALETTES: [(Color32, Color32, Color32); 6] = [
    (
        Color32::from_rgb(10, 18, 38),
        Color32::from_rgb(28, 78, 160),
        Color32::from_rgb(64, 156, 255),
    ),
    (
        Color32::from_rgb(26, 10, 34),
        Color32::from_rgb(96, 36, 140),
        Color32::from_rgb(196, 110, 255),
    ),
    (
        Color32::from_rgb(34, 12, 10),
        Color32::from_rgb(150, 52, 32),
        Color32::from_rgb(255, 140, 66),
    ),
    (
        Color32::from_rgb(6, 28, 26),
        Color32::from_rgb(14, 110, 96),
        Color32::from_rgb(52, 224, 196),
    ),
    (
        Color32::from_rgb(30, 24, 8),
        Color32::from_rgb(140, 104, 28),
        Color32::from_rgb(255, 196, 64),
    ),
    (
        Color32::from_rgb(24, 8, 20),
        Color32::from_rgb(140, 30, 84),
        Color32::from_rgb(255, 92, 168),
    ),
];

fn palette_for(title: &str) -> (Color32, Color32, Color32) {
    let mut hash: u32 = 2166136261;
    for b in title.bytes() {
        hash ^= b as u32;
        hash = hash.wrapping_mul(16777619);
    }
    PALETTES[(hash as usize) % PALETTES.len()]
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

fn alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

pub struct PlayDeck {
    library: Library,
    selected: usize,
    pads: Gamepads,
    textures: HashMap<String, TextureHandle>,
    cover_rx: Receiver<(String, PathBuf)>,
    cover_tx: std::sync::mpsc::Sender<(String, PathBuf)>,
    scroll: f32,
    card_anim: Vec<f32>,
    toast: Option<(String, Instant)>,
    show_browser_form: bool,
    form_title: String,
    form_url: String,
    last_click: Option<(usize, Instant)>,
    running: Option<(String, std::process::Child, Instant)>,
    started: Instant,
}

impl PlayDeck {
    pub fn new() -> Self {
        let mut library = Library::load();
        if library.games.is_empty() {
            // First run: quietly import whatever Steam has installed.
            for game in steam::scan_installed_games() {
                library.upsert(game);
            }
            library.sort_console();
            library.save();
        }
        let (cover_tx, cover_rx) = channel();
        let app = Self {
            library,
            selected: 0,
            pads: Gamepads::new(),
            textures: HashMap::new(),
            cover_rx,
            cover_tx,
            scroll: 0.0,
            card_anim: Vec::new(),
            toast: None,
            show_browser_form: false,
            form_title: String::new(),
            form_url: String::new(),
            last_click: None,
            running: None,
            started: Instant::now(),
        };
        app.queue_missing_covers();
        app
    }

    fn toast(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
    }

    fn queue_missing_covers(&self) {
        for game in &self.library.games {
            if game.cover.is_none() {
                if let Some(url) = &game.cover_url {
                    spawn_cover_download(self.cover_tx.clone(), game.id.clone(), url.clone());
                }
            }
        }
    }

    fn rescan_steam(&mut self) {
        let found = steam::scan_installed_games();
        if found.is_empty() {
            self.toast("Steam не найден или игр не установлено");
            return;
        }
        let mut added = 0;
        for game in found {
            if self.library.upsert(game) {
                added += 1;
            }
        }
        self.library.sort_console();
        self.library.save();
        self.queue_missing_covers();
        self.toast(format!(
            "Steam: игр в библиотеке {}, новых {}",
            self.library.games.len(),
            added
        ));
    }

    fn add_paths(&mut self, paths: Vec<PathBuf>) {
        let mut added = 0;
        for path in paths {
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let game = match ext.as_str() {
                "url" => {
                    // Internet shortcut: extract URL= line.
                    let text = std::fs::read_to_string(&path).unwrap_or_default();
                    let url = text
                        .lines()
                        .find_map(|l| l.strip_prefix("URL="))
                        .map(|u| u.trim().to_string());
                    match url {
                        Some(url) => Game::browser(
                            url,
                            path.file_stem().map(|s| s.to_string_lossy().into_owned()),
                        ),
                        None => continue,
                    }
                }
                "exe" | "lnk" | "html" | "htm" | "bat" => Game::local(path),
                _ => continue,
            };
            if self.library.upsert(game) {
                added += 1;
            }
        }
        if added > 0 {
            self.library.sort_console();
            self.library.save();
            self.toast(format!("Добавлено игр: {added}"));
        }
    }

    fn launch_selected(&mut self) {
        let Some(game) = self.library.games.get(self.selected).cloned() else {
            return;
        };
        match launch(&game) {
            Ok(launched) => {
                if let Launched::Process(child) = launched {
                    self.running = Some((game.id.clone(), child, Instant::now()));
                }
                if let Some(g) = self.library.games.iter_mut().find(|g| g.id == game.id) {
                    g.last_played = Some(now_unix());
                }
                self.library.sort_console();
                self.selected = self
                    .library
                    .games
                    .iter()
                    .position(|g| g.id == game.id)
                    .unwrap_or(0);
                self.library.save();
                self.toast(format!("Запуск: {}", game.title));
            }
            Err(e) => self.toast(e),
        }
    }

    fn remove_selected(&mut self) {
        if self.selected < self.library.games.len() {
            let removed = self.library.games.remove(self.selected);
            self.selected = self.selected.min(self.library.games.len().saturating_sub(1));
            self.library.save();
            self.toast(format!("Удалено из библиотеки: {}", removed.title));
        }
    }

    fn handle_nav(&mut self, nav: Nav, ctx: &egui::Context) {
        if self.show_browser_form {
            if nav == Nav::Back {
                self.show_browser_form = false;
            }
            return;
        }
        match nav {
            Nav::Left => self.selected = self.selected.saturating_sub(1),
            Nav::Right => {
                if !self.library.games.is_empty() {
                    self.selected = (self.selected + 1).min(self.library.games.len() - 1);
                }
            }
            Nav::Up | Nav::Down => {}
            Nav::Confirm => self.launch_selected(),
            Nav::Back => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Nav::Alt => self.rescan_steam(),
            Nav::Remove => self.remove_selected(),
        }
    }

    fn texture_for(&mut self, ctx: &egui::Context, game: &Game) -> Option<TextureHandle> {
        if let Some(tex) = self.textures.get(&game.id) {
            return Some(tex.clone());
        }
        let cover = game.cover.as_ref()?;
        let img = image::open(cover).ok()?.to_rgba8();
        let (w, h) = img.dimensions();
        let color = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
        let tex = ctx.load_texture(&game.id, color, TextureOptions::LINEAR);
        self.textures.insert(game.id.clone(), tex.clone());
        Some(tex)
    }
}

fn spawn_cover_download(
    tx: std::sync::mpsc::Sender<(String, PathBuf)>,
    game_id: String,
    url: String,
) {
    std::thread::spawn(move || {
        let dir = Library::covers_dir();
        let _ = std::fs::create_dir_all(&dir);
        let safe: String = game_id
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '_' })
            .collect();
        let dest = dir.join(format!("{safe}.jpg"));
        if dest.exists() {
            let _ = tx.send((game_id, dest));
            return;
        }
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(ureq::Proxy::try_from_env())
            .build()
            .into();
        if let Ok(mut resp) = agent.get(&url).call() {
            if let Ok(bytes) = resp.body_mut().read_to_vec() {
                if bytes.len() > 1024 && std::fs::write(&dest, &bytes).is_ok() {
                    let _ = tx.send((game_id, dest));
                }
            }
        }
    });
}

impl eframe::App for PlayDeck {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
        let dt = ctx.input(|i| i.stable_dt).min(0.05);

        // Finished cover downloads.
        while let Ok((game_id, path)) = self.cover_rx.try_recv() {
            if let Some(game) = self.library.games.iter_mut().find(|g| g.id == game_id) {
                game.cover = Some(path);
            }
            self.textures.remove(&game_id);
        }

        // Playtime tracking for local games.
        if let Some((game_id, child, started)) = &mut self.running {
            if let Ok(Some(_)) = child.try_wait() {
                let secs = started.elapsed().as_secs();
                let game_id = game_id.clone();
                if let Some(g) = self.library.games.iter_mut().find(|g| g.id == game_id) {
                    g.playtime_secs += secs;
                }
                self.library.save();
                self.running = None;
            }
        }

        // Drag & drop.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            self.add_paths(dropped);
        }

        // Gamepad + keyboard.
        for nav in self.pads.poll(dt) {
            self.handle_nav(nav, ctx);
        }
        if !self.show_browser_form {
            let keys = ctx.input(|i| {
                (
                    i.key_pressed(egui::Key::ArrowLeft),
                    i.key_pressed(egui::Key::ArrowRight),
                    i.key_pressed(egui::Key::Enter),
                    i.key_pressed(egui::Key::Escape),
                    i.key_pressed(egui::Key::F5),
                    i.key_pressed(egui::Key::Delete),
                )
            });
            if keys.0 {
                self.handle_nav(Nav::Left, ctx);
            }
            if keys.1 {
                self.handle_nav(Nav::Right, ctx);
            }
            if keys.2 {
                self.handle_nav(Nav::Confirm, ctx);
            }
            if keys.3 {
                self.handle_nav(Nav::Back, ctx);
            }
            if keys.4 {
                self.handle_nav(Nav::Alt, ctx);
            }
            if keys.5 {
                self.handle_nav(Nav::Remove, ctx);
            }
        } else if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.show_browser_form = false;
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BG))
            .show(ctx, |ui| {
                self.draw(ui, ctx, dt);
            });

        if self.show_browser_form {
            self.draw_browser_form(ctx);
        }
    }
}

impl PlayDeck {
    fn draw(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, dt: f32) {
        let rect = ui.max_rect();
        let painter = ui.painter().clone();
        let selected_game = self.library.games.get(self.selected).cloned();
        let (deep, glow, accent) = selected_game
            .as_ref()
            .map(|g| palette_for(&g.title))
            .unwrap_or((BG, Color32::from_rgb(24, 44, 86), ACCENT));

        // --- Hero background: layered gradient + glow orbs (parallax drift).
        let t = self.started.elapsed().as_secs_f32();
        for i in 0..48 {
            let f = i as f32 / 47.0;
            let color = mix(mix(deep, BG, 0.25), BG, f.powf(1.4));
            let y0 = rect.top() + rect.height() * f;
            let y1 = rect.top() + rect.height() * (f + 1.0 / 48.0) + 1.0;
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(rect.left(), y0), Pos2::new(rect.right(), y1)),
                CornerRadius::ZERO,
                color,
            );
        }
        let drift = (t * 0.07).sin() * 26.0;
        for (cx, cy, r, a) in [
            (0.82, 0.16, 420.0, 52u8),
            (0.94, 0.42, 300.0, 36),
            (0.68, 0.05, 240.0, 30),
        ] {
            for step in 0..14 {
                let f = step as f32 / 14.0;
                painter.circle_filled(
                    Pos2::new(
                        rect.left() + rect.width() * cx + drift,
                        rect.top() + rect.height() * cy,
                    ),
                    r * (1.0 - f * 0.55),
                    alpha(glow, (a as f32 * 0.16) as u8),
                );
            }
        }
        // Vignette floor for the cover strip.
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(rect.left(), rect.bottom() - 430.0),
                rect.right_bottom(),
            ),
            CornerRadius::ZERO,
            alpha(BG, 120),
        );

        // --- Top bar.
        let pad_y = rect.top() + 44.0;
        painter.text(
            Pos2::new(rect.left() + 64.0, pad_y),
            Align2::LEFT_CENTER,
            "▶  P L A Y D E C K",
            FontId::proportional(21.0),
            INK,
        );
        let clock = chrono::Local::now().format("%H:%M").to_string();
        let pad_label = match self.pads.kind {
            PadKind::None => "Геймпад не подключён".to_string(),
            _ => self
                .pads
                .name
                .clone()
                .unwrap_or_else(|| "Геймпад".into()),
        };
        painter.text(
            Pos2::new(rect.right() - 64.0, pad_y),
            Align2::RIGHT_CENTER,
            format!("{pad_label}    {clock}"),
            FontId::proportional(17.0),
            MUTED,
        );

        if self.library.games.is_empty() {
            self.draw_empty(ui, rect, accent);
        } else if let Some(game) = &selected_game {
            self.draw_hero(ui, rect, game, accent);
            self.draw_strip(ui, ctx, rect, accent, dt);
        }

        self.draw_hints(ui, rect);
        self.draw_toast(&painter, rect);
    }

    fn draw_hero(&mut self, ui: &mut egui::Ui, rect: Rect, game: &Game, accent: Color32) {
        let painter = ui.painter().clone();
        let x = rect.left() + 72.0;
        let title_y = rect.top() + rect.height() * 0.30;

        // Source badge.
        let badge = game.source.label().to_uppercase();
        let badge_w = 26.0 + badge.chars().count() as f32 * 9.5;
        let badge_rect = Rect::from_min_size(
            Pos2::new(x, title_y - 92.0),
            Vec2::new(badge_w, 30.0),
        );
        painter.rect_filled(badge_rect, CornerRadius::same(15), alpha(accent, 46));
        painter.rect_stroke(
            badge_rect,
            CornerRadius::same(15),
            Stroke::new(1.0_f32, alpha(accent, 160)),
            egui::StrokeKind::Inside,
        );
        painter.text(
            badge_rect.center(),
            Align2::CENTER_CENTER,
            badge,
            FontId::proportional(13.0),
            INK,
        );

        // Title (shrinks for long names).
        let title_size = if game.title.chars().count() > 26 {
            44.0
        } else if game.title.chars().count() > 16 {
            56.0
        } else {
            72.0
        };
        painter.text(
            Pos2::new(x, title_y),
            Align2::LEFT_CENTER,
            &game.title,
            FontId::proportional(title_size),
            INK,
        );

        // Meta line.
        let mut meta: Vec<String> = Vec::new();
        if let Some(size) = game.size_on_disk {
            meta.push(format!("{:.1} ГБ", size as f64 / 1_073_741_824.0));
        }
        if game.playtime_secs > 60 {
            meta.push(format!(
                "Играли {:.1} ч",
                game.playtime_secs as f64 / 3600.0
            ));
        }
        if let Some(last) = game.last_played {
            let days = (now_unix() - last).max(0) / 86_400;
            meta.push(match days {
                0 => "Играли сегодня".into(),
                1 => "Играли вчера".into(),
                d => format!("Играли {d} дн. назад"),
            });
        }
        if meta.is_empty() {
            meta.push("Готово к запуску".into());
        }
        painter.text(
            Pos2::new(x + 2.0, title_y + title_size * 0.72),
            Align2::LEFT_CENTER,
            meta.join("   ·   "),
            FontId::proportional(18.0),
            MUTED,
        );

        // Play pill.
        let (confirm, _, _, _) = self.pads.kind.hints();
        let play_rect = Rect::from_min_size(
            Pos2::new(x, title_y + title_size * 0.72 + 42.0),
            Vec2::new(232.0, 56.0),
        );
        let resp = ui.interact(play_rect, egui::Id::new("play"), Sense::click());
        let hover = if resp.hovered() { 1.12 } else { 1.0 };
        painter.rect_filled(
            play_rect.expand(6.0),
            CornerRadius::same(34),
            alpha(accent, 52),
        );
        painter.rect_filled(
            play_rect,
            CornerRadius::same(28),
            mix(accent, INK, if resp.hovered() { 0.18 } else { 0.0 }),
        );
        painter.text(
            play_rect.center(),
            Align2::CENTER_CENTER,
            format!("▶  Играть   {confirm}"),
            FontId::proportional(20.0 * hover),
            Color32::from_rgb(6, 10, 18),
        );
        if resp.clicked() {
            self.launch_selected();
        }
    }

    fn draw_strip(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        rect: Rect,
        accent: Color32,
        dt: f32,
    ) {
        let painter = ui.painter().clone();
        let card_w = 168.0;
        let card_h = 252.0;
        let gap = 22.0;
        let strip_y = rect.bottom() - 338.0;
        let left = rect.left() + 72.0;

        let has_recent = self
            .library
            .games
            .first()
            .map(|g| g.last_played.is_some())
            .unwrap_or(false);
        painter.text(
            Pos2::new(left, strip_y - 72.0),
            Align2::LEFT_CENTER,
            if has_recent {
                "Продолжить играть"
            } else {
                "Библиотека"
            },
            FontId::proportional(20.0),
            INK,
        );
        painter.text(
            Pos2::new(rect.right() - 72.0, strip_y - 72.0),
            Align2::RIGHT_CENTER,
            format!("{} / {}", self.selected + 1, self.library.games.len()),
            FontId::proportional(16.0),
            MUTED,
        );

        // Smooth scroll so the selected card stays in view.
        let target_scroll = (self.selected as f32 * (card_w + gap)
            - (rect.width() - left * 2.0 - card_w) * 0.38)
            .max(0.0);
        self.scroll += (target_scroll - self.scroll) * (1.0 - (-dt * 9.0).exp());

        if self.card_anim.len() != self.library.games.len() {
            self.card_anim = vec![0.0; self.library.games.len()];
        }
        let games = self.library.games.clone();
        for (i, game) in games.iter().enumerate() {
            let target = if i == self.selected { 1.0 } else { 0.0 };
            self.card_anim[i] += (target - self.card_anim[i]) * (1.0 - (-dt * 11.0).exp());
            let a = self.card_anim[i];
            let scale = 1.0 + a * 0.13;
            let w = card_w * scale;
            let h = card_h * scale;
            let x = left + i as f32 * (card_w + gap) - self.scroll - (w - card_w) / 2.0;
            let y = strip_y - a * 18.0 - (h - card_h);
            if x + w < rect.left() - 40.0 || x > rect.right() + 40.0 {
                continue;
            }
            let card = Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h));
            let rounding = CornerRadius::same((16.0 + a * 4.0) as u8);

            // Shadow + glow for the focused card.
            painter.rect_filled(
                card.translate(Vec2::new(0.0, 14.0 + a * 10.0)),
                rounding,
                alpha(Color32::BLACK, 110),
            );
            if a > 0.02 {
                painter.rect_filled(
                    card.expand(10.0 * a),
                    CornerRadius::same(24),
                    alpha(accent, (64.0 * a) as u8),
                );
            }

            // Cover or generated art.
            let tex = self.texture_for(ctx, game);
            match tex {
                Some(tex) => {
                    painter.image(
                        tex.id(),
                        card,
                        Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                None => {
                    let (deep, glow, acc) = palette_for(&game.title);
                    for s in 0..24 {
                        let f = s as f32 / 23.0;
                        let c = mix(glow, deep, f);
                        let y0 = card.top() + card.height() * f;
                        let y1 = card.top() + card.height() * (f + 1.0 / 24.0) + 1.0;
                        painter.rect_filled(
                            Rect::from_min_max(
                                Pos2::new(card.left(), y0),
                                Pos2::new(card.right(), y1),
                            ),
                            CornerRadius::ZERO,
                            c,
                        );
                    }
                    painter.circle_filled(
                        Pos2::new(card.right() - 18.0, card.top() + 34.0),
                        52.0,
                        alpha(acc, 70),
                    );
                    let initial = game
                        .title
                        .chars()
                        .next()
                        .unwrap_or('▶')
                        .to_uppercase()
                        .to_string();
                    painter.text(
                        Pos2::new(card.center().x, card.center().y - 16.0),
                        Align2::CENTER_CENTER,
                        initial,
                        FontId::proportional(84.0),
                        alpha(INK, 235),
                    );
                }
            }
            // Bottom shade + title on card.
            let painter = painter.with_clip_rect(card);
            painter.rect_filled(
                Rect::from_min_max(
                    Pos2::new(card.left(), card.bottom() - 74.0),
                    card.right_bottom(),
                ),
                rounding,
                alpha(BG, 150),
            );
            painter.text(
                Pos2::new(card.left() + 14.0, card.bottom() - 30.0),
                Align2::LEFT_CENTER,
                truncate(&game.title, 18),
                FontId::proportional(15.5),
                INK,
            );
            painter.text(
                Pos2::new(card.left() + 14.0, card.bottom() - 52.0),
                Align2::LEFT_CENTER,
                game.source.label(),
                FontId::proportional(12.5),
                alpha(MUTED, 220),
            );

            if a > 0.02 {
                painter.rect_stroke(
                    card.expand(2.5 * a),
                    CornerRadius::same(18),
                    Stroke::new(2.5_f32, alpha(INK, (255.0 * a) as u8)),
                    egui::StrokeKind::Inside,
                );
            }

            let resp = ui.interact(card, egui::Id::new(("card", i)), Sense::click());
            if resp.clicked() {
                let now = Instant::now();
                let double = matches!(self.last_click, Some((idx, at)) if idx == i && now.duration_since(at).as_millis() < 450);
                self.selected = i;
                self.last_click = Some((i, now));
                if double {
                    self.launch_selected();
                }
            }
            if resp.hovered() && self.selected != i {
                self.selected = i;
            }
        }
    }

    fn draw_empty(&mut self, ui: &mut egui::Ui, rect: Rect, accent: Color32) {
        let painter = ui.painter().clone();
        let cx = rect.center().x;
        let cy = rect.center().y - 60.0;
        painter.circle_filled(Pos2::new(cx, cy - 120.0), 120.0, alpha(accent, 36));
        painter.text(
            Pos2::new(cx, cy - 120.0),
            Align2::CENTER_CENTER,
            "▶",
            FontId::proportional(72.0),
            INK,
        );
        painter.text(
            Pos2::new(cx, cy),
            Align2::CENTER_CENTER,
            "Твоя библиотека пуста",
            FontId::proportional(44.0),
            INK,
        );
        painter.text(
            Pos2::new(cx, cy + 52.0),
            Align2::CENTER_CENTER,
            "Импортируй игры из Steam или перетащи сюда exe, ярлык или браузерную игру",
            FontId::proportional(18.0),
            MUTED,
        );
        let btn = Rect::from_center_size(Pos2::new(cx, cy + 130.0), Vec2::new(300.0, 58.0));
        let resp = ui.interact(btn, egui::Id::new("import"), Sense::click());
        painter.rect_filled(btn, CornerRadius::same(29), accent);
        painter.text(
            btn.center(),
            Align2::CENTER_CENTER,
            "Импорт из Steam",
            FontId::proportional(20.0),
            Color32::from_rgb(6, 10, 18),
        );
        if resp.clicked() {
            self.rescan_steam();
        }
    }

    fn draw_hints(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let painter = ui.painter().clone();
        let (confirm, back, alt, remove) = self.pads.kind.hints();
        let y = rect.bottom() - 46.0;
        let mut x = rect.left() + 72.0;
        for (glyph, label) in [
            (confirm, "Играть"),
            (back, "Выход"),
            (alt, "Steam"),
            (remove, "Убрать"),
        ] {
            let r = 15.0;
            painter.circle_filled(Pos2::new(x + r, y), r, alpha(INK, 26));
            painter.circle_stroke(Pos2::new(x + r, y), r, Stroke::new(1.2_f32, alpha(INK, 120)));
            painter.text(
                Pos2::new(x + r, y),
                Align2::CENTER_CENTER,
                glyph,
                FontId::proportional(if glyph.chars().count() > 1 { 10.0 } else { 14.0 }),
                INK,
            );
            painter.text(
                Pos2::new(x + r * 2.0 + 10.0, y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(15.0),
                MUTED,
            );
            x += r * 2.0 + 26.0 + label.chars().count() as f32 * 8.6 + 34.0;
        }

        // Mouse actions on the right.
        let mut rx = rect.right() - 72.0;
        for (id, label) in [
            ("add_browser", "+ Браузерная"),
            ("add_game", "+ Игра"),
            ("rescan", "⟳ Steam"),
        ] {
            let w = 34.0 + label.chars().count() as f32 * 9.0;
            rx -= w;
            let btn = Rect::from_min_size(Pos2::new(rx, y - 19.0), Vec2::new(w, 38.0));
            let resp = ui.interact(btn, egui::Id::new(id), Sense::click());
            painter.rect_filled(
                btn,
                CornerRadius::same(19),
                alpha(INK, if resp.hovered() { 44 } else { 20 }),
            );
            painter.text(
                btn.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(15.0),
                INK,
            );
            if resp.clicked() {
                match id {
                    "rescan" => self.rescan_steam(),
                    "add_browser" => self.show_browser_form = true,
                    "add_game" => {
                        if let Some(paths) = rfd::FileDialog::new()
                            .add_filter("Игры", &["exe", "lnk", "url", "html", "htm", "bat"])
                            .set_title("Добавить игру")
                            .pick_files()
                        {
                            self.add_paths(paths);
                        }
                    }
                    _ => {}
                }
            }
            rx -= 14.0;
        }
    }

    fn draw_toast(&self, painter: &egui::Painter, rect: Rect) {
        if let Some((text, at)) = &self.toast {
            let age = at.elapsed().as_secs_f32();
            if age < 3.2 {
                let a = if age > 2.6 {
                    ((3.2 - age) / 0.6 * 255.0) as u8
                } else {
                    255
                };
                let w = 60.0 + text.chars().count() as f32 * 9.2;
                let pill = Rect::from_center_size(
                    Pos2::new(rect.center().x, rect.bottom() - 108.0),
                    Vec2::new(w, 44.0),
                );
                painter.rect_filled(pill, CornerRadius::same(22), alpha(Color32::from_rgb(18, 22, 34), a));
                painter.rect_stroke(pill, CornerRadius::same(22), Stroke::new(1.0_f32, alpha(INK, a / 3)), egui::StrokeKind::Inside);
                painter.text(
                    pill.center(),
                    Align2::CENTER_CENTER,
                    text,
                    FontId::proportional(16.0),
                    alpha(INK, a),
                );
            }
        }
    }

    fn draw_browser_form(&mut self, ctx: &egui::Context) {
        egui::Window::new("Браузерная игра")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgb(16, 20, 32))
                    .corner_radius(CornerRadius::same(20))
                    .inner_margin(egui::Margin::same(24))
                    .stroke(Stroke::new(1.0_f32, alpha(INK, 40))),
            )
            .show(ctx, |ui| {
                ui.set_width(440.0);
                ui.label(egui::RichText::new("Название").color(MUTED));
                ui.text_edit_singleline(&mut self.form_title);
                ui.add_space(10.0);
                ui.label(egui::RichText::new("Ссылка (https://…)").color(MUTED));
                ui.text_edit_singleline(&mut self.form_url);
                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    if ui
                        .button(egui::RichText::new("  Добавить  ").size(17.0))
                        .clicked()
                    {
                        let url = self.form_url.trim().to_string();
                        if !url.is_empty() {
                            let url = if url.starts_with("http") {
                                url
                            } else {
                                format!("https://{url}")
                            };
                            let title = if self.form_title.trim().is_empty() {
                                None
                            } else {
                                Some(self.form_title.trim().to_string())
                            };
                            self.library.upsert(Game::browser(url, title));
                            self.library.sort_console();
                            self.library.save();
                            self.form_title.clear();
                            self.form_url.clear();
                            self.show_browser_form = false;
                            self.toast("Браузерная игра добавлена");
                        }
                    }
                    if ui.button(egui::RichText::new("  Отмена  ").size(17.0)).clicked() {
                        self.show_browser_form = false;
                    }
                });
            });
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(max - 1).collect::<String>())
    }
}
