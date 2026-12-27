use crate::backdrop::{self, BackdropData};
use crate::gamepad::{button_from_name, button_label, button_name, default_binding, Gamepads, Nav, PadKind, ACTIONS, TEST_BUTTONS};
use crate::launch::{launch, Launched};
use crate::install;
use crate::model::{now_unix, Game, Library, Settings, Source};
use crate::steam;
use chrono::{Datelike, Timelike};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Sense, Shape, Stroke,
    TextureHandle, TextureOptions, Vec2,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Instant;

const BG: Color32 = Color32::from_rgb(7, 9, 15);
const INK: Color32 = Color32::from_rgb(246, 248, 253);
const MUTED: Color32 = Color32::from_rgb(196, 204, 222);
const ACCENT: Color32 = Color32::from_rgb(64, 156, 255);

/// Сколько секунд держится один кадр фона, прежде чем смениться.
const FRAME_SECS: f32 = 6.5;
/// Длительность кроссфейда между кадрами / играми.
const FADE_SECS: f32 = 1.0;

fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}
fn extrabold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("extrabold".into()))
}

/// Кинематографичные палитры для генеративного фона игр без арта:
/// (глубокий, свечение, акцент).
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

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Загруженный фон одной игры: кадры-текстуры + описание и жанры.
struct LoadedBackdrop {
    frames: Vec<TextureHandle>,
    description: Option<String>,
    genres: Vec<String>,
}

/// Уходящий кадр при кроссфейде.
struct FadingFrame {
    tex: TextureHandle,
    /// Фаза Ken Burns на момент начала фейда и направление панорамы.
    phase: f32,
    dir: f32,
}

pub struct PlayDeck {
    library: Library,
    selected: usize,
    pads: Gamepads,
    textures: HashMap<String, TextureHandle>,
    cover_rx: Receiver<(String, PathBuf)>,
    cover_tx: Sender<(String, PathBuf)>,
    backdrops: HashMap<String, LoadedBackdrop>,
    backdrop_pending: HashSet<String>,
    backdrop_rx: Receiver<(String, BackdropData)>,
    backdrop_tx: Sender<(String, BackdropData)>,
    shown_game: Option<String>,
    frame_idx: usize,
    frame_since: Instant,
    fading: Option<FadingFrame>,
    scroll: f32,
    card_anim: Vec<f32>,
    toast: Option<(String, Instant)>,
    settings: Settings,
    show_settings: bool,
    remapping: Option<String>,
    boot_icon: Option<TextureHandle>,
    fullscreen_forced: bool,
    boot_done: bool,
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
            // Первый запуск: тихо импортируем установленные игры Steam.
            for game in steam::scan_installed_games() {
                library.upsert(game);
            }
            library.sort_console();
            library.save();
        }
        let (cover_tx, cover_rx) = channel();
        let (backdrop_tx, backdrop_rx) = channel();
        let mut app = Self {
            library,
            selected: 0,
            pads: Gamepads::new(),
            textures: HashMap::new(),
            cover_rx,
            cover_tx,
            backdrops: HashMap::new(),
            backdrop_pending: HashSet::new(),
            backdrop_rx,
            backdrop_tx,
            shown_game: None,
            frame_idx: 0,
            frame_since: Instant::now(),
            fading: None,
            scroll: 0.0,
            card_anim: Vec::new(),
            toast: None,
            settings: Settings::load(),
            show_settings: std::env::var_os("PLAYDECK_OPEN_SETTINGS").is_some(),
            remapping: None,
            boot_icon: None,
            fullscreen_forced: false,
            boot_done: false,
            show_browser_form: false,
            form_title: String::new(),
            form_url: String::new(),
            last_click: None,
            running: None,
            started: Instant::now(),
        };
        app.sanitize_covers();
        app.queue_missing_covers();
        if let Some(msg) = install::first_run_install() {
            app.toast(msg);
        }
        app
    }

    fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        self.settings.fullscreen = !self.settings.fullscreen;
        self.settings.save();
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.settings.fullscreen));
        ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(!self.settings.fullscreen));
        self.toast(if self.settings.fullscreen {
            "Полноэкранный режим включён"
        } else {
            "Оконный режим"
        });
    }

    fn boot_active(&self) -> bool {
        self.settings.boot_animation
            && !self.boot_done
            && self.started.elapsed().as_secs_f32() < 3.4
    }

    fn toast(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
    }

    fn queue_missing_covers(&self) {
        for game in &self.library.games {
            if game.cover.is_none() {
                if let Some(appid) = game.appid {
                    spawn_cover_download(self.cover_tx.clone(), game.id.clone(), appid);
                }
            }
        }
    }

    /// Системная проверка обложек: у Steam-игр путь обязан проходить
    /// валидацию по appid, иначе обложка отбрасывается и перекачивается.
    fn sanitize_covers(&mut self) {
        for game in &mut self.library.games {
            if let (Some(appid), Some(cover)) = (game.appid, &game.cover) {
                if !steam::validate_cover_path(cover, appid) {
                    game.cover = None;
                    self.textures.remove(&game.id);
                }
            }
        }
    }

    /// Фоновая загрузка фона игры (hero-арт + скриншоты из Steam).
    fn ensure_backdrop(&mut self, game: &Game) {
        if game.source != Source::Steam {
            return;
        }
        let Some(appid) = game.appid else { return };
        if self.backdrops.contains_key(&game.id) || self.backdrop_pending.contains(&game.id) {
            return;
        }
        self.backdrop_pending.insert(game.id.clone());
        let tx = self.backdrop_tx.clone();
        let game_id = game.id.clone();
        std::thread::spawn(move || {
            let data = backdrop::fetch(appid);
            let _ = tx.send((game_id, data));
        });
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
        self.sanitize_covers();
        self.library.save();
        self.queue_missing_covers();
        self.toast(format!(
            "Библиотека Steam обновлена: всего игр {}, новых {}",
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
                self.toast(format!("Запускаем: {}", game.title));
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
        if self.show_settings {
            match nav {
                Nav::Back | Nav::Menu => self.show_settings = false,
                Nav::Select => self.toggle_fullscreen(ctx),
                _ => {}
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
            Nav::Menu => self.show_settings = true,
            Nav::Select => self.toggle_fullscreen(ctx),
        }
    }

    fn texture_for(&mut self, ctx: &egui::Context, game: &Game) -> Option<TextureHandle> {
        if let Some(tex) = self.textures.get(&game.id) {
            return Some(tex.clone());
        }
        let cover = game.cover.as_ref()?;
        let tex = load_texture(ctx, &game.id, cover)?;
        self.textures.insert(game.id.clone(), tex.clone());
        Some(tex)
    }

    /// Текущий кадр фона выбранной игры, если уже загрузился.
    fn current_frame(&self) -> Option<TextureHandle> {
        let game = self.library.games.get(self.selected)?;
        let loaded = self.backdrops.get(&game.id)?;
        if loaded.frames.is_empty() {
            return None;
        }
        Some(loaded.frames[self.frame_idx % loaded.frames.len()].clone())
    }

    fn frame_dir(&self) -> f32 {
        if self.frame_idx % 2 == 0 {
            1.0
        } else {
            -1.0
        }
    }

    /// Смена выбранной игры / кадра: уходящий кадр уходит в кроссфейд.
    fn advance_backdrop(&mut self) {
        let selected_id = self
            .library
            .games
            .get(self.selected)
            .map(|g| g.id.clone());
        if self.shown_game != selected_id {
            if let Some(tex) = self.current_frame_for(self.shown_game.as_deref()) {
                self.fading = Some(FadingFrame {
                    tex,
                    phase: self.frame_since.elapsed().as_secs_f32() / FRAME_SECS,
                    dir: self.frame_dir(),
                });
            }
            self.shown_game = selected_id;
            self.frame_idx = 0;
            self.frame_since = Instant::now();
            return;
        }
        let frames = selected_id
            .as_ref()
            .and_then(|id| self.backdrops.get(id))
            .map(|b| b.frames.len())
            .unwrap_or(0);
        if frames > 1 && self.frame_since.elapsed().as_secs_f32() > FRAME_SECS {
            if let Some(tex) = self.current_frame() {
                self.fading = Some(FadingFrame {
                    tex,
                    phase: 1.0,
                    dir: self.frame_dir(),
                });
            }
            self.frame_idx = (self.frame_idx + 1) % frames;
            self.frame_since = Instant::now();
        }
    }

    fn current_frame_for(&self, game_id: Option<&str>) -> Option<TextureHandle> {
        let loaded = self.backdrops.get(game_id?)?;
        if loaded.frames.is_empty() {
            return None;
        }
        Some(loaded.frames[self.frame_idx % loaded.frames.len()].clone())
    }
}

fn load_texture(ctx: &egui::Context, name: &str, path: &PathBuf) -> Option<TextureHandle> {
    let img = image::open(path).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let color = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
    Some(ctx.load_texture(name, color, TextureOptions::LINEAR))
}

fn spawn_cover_download(tx: Sender<(String, PathBuf)>, game_id: String, appid: u32) {
    std::thread::spawn(move || {
        let dir = Library::covers_dir();
        let _ = std::fs::create_dir_all(&dir);
        let dest = dir.join(steam::cover_cache_name(appid));
        if dest.exists() && steam::validate_own_cache_path(&dest, appid) {
            let _ = tx.send((game_id, dest));
            return;
        }
        // Только современный hashed-URL после проверки appid в пути.
        // Legacy-CDN не используем: он отдаёт устаревший чужой арт.
        let Some((cover_url, _)) = steam::asset_urls(appid) else {
            return;
        };
        if !steam::validate_art_url(&cover_url, appid) {
            return;
        }
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(ureq::Proxy::try_from_env())
            .build()
            .into();
        if let Ok(mut resp) = agent.get(&cover_url).call() {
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
        if !self.fullscreen_forced {
            self.fullscreen_forced = true;
            if self.settings.fullscreen {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            }
        }
        let dt = ctx.input(|i| i.stable_dt).min(0.05);

        while let Ok((game_id, path)) = self.cover_rx.try_recv() {
            if let Some(game) = self.library.games.iter_mut().find(|g| g.id == game_id) {
                game.cover = Some(path);
            }
            self.textures.remove(&game_id);
        }

        // Готовые фоны: превращаем файлы в текстуры.
        while let Ok((game_id, data)) = self.backdrop_rx.try_recv() {
            self.backdrop_pending.remove(&game_id);
            let frames = data
                .frames
                .iter()
                .enumerate()
                .filter_map(|(i, path)| load_texture(ctx, &format!("bg:{game_id}:{i}"), path))
                .collect();
            let is_shown = self.shown_game.as_deref() == Some(game_id.as_str());
            self.backdrops.insert(
                game_id,
                LoadedBackdrop {
                    frames,
                    description: data.description,
                    genres: data.genres,
                },
            );
            if is_shown {
                // Фон только что появился — плавно проявляем его.
                self.frame_idx = 0;
                self.frame_since = Instant::now();
            }
        }

        // Подгружаем фон выбранной игры и соседей заранее.
        let around: Vec<Game> = [self.selected.wrapping_sub(1), self.selected, self.selected + 1]
            .iter()
            .filter_map(|&i| self.library.games.get(i).cloned())
            .collect();
        for game in &around {
            self.ensure_backdrop(game);
        }
        self.advance_backdrop();

        // Время игры для локальных игр.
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

        let navs = self.pads.poll(dt, &self.settings.clone());
        if self.show_settings {
            if let Some(action) = self.remapping.clone() {
                if let Some(button) = self.pads.last_pressed.take() {
                    // Одна кнопка — одно действие: снимаем её с других.
                    let name = button_name(button).to_string();
                    self.settings.bindings.retain(|_, v| v != &name);
                    self.settings.bindings.insert(action, name);
                    self.settings.save();
                    self.remapping = None;
                    self.toast(format!(
                        "Кнопка назначена: {}",
                        button_label(self.pads.kind, button)
                    ));
                }
            }
        }
        if self.boot_active()
            && (!navs.is_empty()
                || ctx.input(|i| i.pointer.any_click() || !i.keys_down.is_empty()))
        {
            // Любая кнопка пропускает анимацию запуска.
            self.boot_done = true;
        } else if self.remapping.is_none() {
            for nav in navs {
                self.handle_nav(nav, ctx);
            }
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F11)) {
            self.toggle_fullscreen(ctx);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F2)) {
            self.show_settings = !self.show_settings;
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
        if self.show_settings {
            self.draw_settings(ctx);
        }
        if self.boot_active() {
            self.draw_boot(ctx);
        }
    }
}

/// Картинка «cover» на весь прямоугольник с Ken Burns: медленный зум
/// и панорама, фаза 0..1, направление dir = ±1.
fn draw_cover_image(
    painter: &egui::Painter,
    rect: Rect,
    tex: &TextureHandle,
    alpha_u8: u8,
    phase: f32,
    dir: f32,
) {
    let img = tex.size_vec2();
    if img.x <= 0.0 || img.y <= 0.0 {
        return;
    }
    let rect_aspect = rect.width() / rect.height();
    let img_aspect = img.x / img.y;
    let (mut uv_w, mut uv_h) = if img_aspect > rect_aspect {
        (rect_aspect / img_aspect, 1.0)
    } else {
        (1.0, img_aspect / rect_aspect)
    };
    let zoom = 1.07 + 0.11 * phase.clamp(0.0, 1.0);
    uv_w /= zoom;
    uv_h /= zoom;
    let pan = (phase.clamp(0.0, 1.0) - 0.5) * 0.035 * dir;
    let cx = (0.5 + pan).clamp(uv_w / 2.0, 1.0 - uv_w / 2.0);
    let cy = (0.46 + pan * 0.4).clamp(uv_h / 2.0, 1.0 - uv_h / 2.0);
    let uv = Rect::from_center_size(Pos2::new(cx, cy), Vec2::new(uv_w, uv_h));

    let color = Color32::from_rgba_unmultiplied(255, 255, 255, alpha_u8);
    let mut mesh = egui::epaint::Mesh::with_texture(tex.id());
    for (pos, uv_pos) in [
        (rect.left_top(), uv.left_top()),
        (rect.right_top(), uv.right_top()),
        (rect.right_bottom(), uv.right_bottom()),
        (rect.left_bottom(), uv.left_bottom()),
    ] {
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv: uv_pos,
            color,
        });
    }
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(Shape::mesh(mesh));
}

/// Прямоугольник с градиентом по углам (для затемнений поверх фона).
fn gradient_rect(painter: &egui::Painter, rect: Rect, corners: [Color32; 4]) {
    let mut mesh = egui::epaint::Mesh::default();
    for (pos, color) in [
        (rect.left_top(), corners[0]),
        (rect.right_top(), corners[1]),
        (rect.right_bottom(), corners[2]),
        (rect.left_bottom(), corners[3]),
    ] {
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv: Pos2::ZERO,
            color,
        });
    }
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(Shape::mesh(mesh));
}

/// Обложка со скруглёнными углами: веерный меш по периметру.
fn draw_rounded_image(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    tex: &TextureHandle,
    tint: Color32,
) {
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let corners = [
        (Pos2::new(rect.right() - r, rect.top() + r), -90.0f32),
        (Pos2::new(rect.right() - r, rect.bottom() - r), 0.0),
        (Pos2::new(rect.left() + r, rect.bottom() - r), 90.0),
        (Pos2::new(rect.left() + r, rect.top() + r), 180.0),
    ];
    let mut mesh = egui::epaint::Mesh::with_texture(tex.id());
    let uv_of = |pos: Pos2| {
        Pos2::new(
            (pos.x - rect.left()) / rect.width(),
            (pos.y - rect.top()) / rect.height(),
        )
    };
    mesh.vertices.push(egui::epaint::Vertex {
        pos: rect.center(),
        uv: Pos2::new(0.5, 0.5),
        color: tint,
    });
    let steps = 6;
    for (center, start_deg) in corners {
        for s in 0..=steps {
            let ang = (start_deg + 90.0 * s as f32 / steps as f32).to_radians();
            let pos = Pos2::new(center.x + r * ang.cos(), center.y + r * ang.sin());
            mesh.vertices.push(egui::epaint::Vertex {
                pos,
                uv: uv_of(pos),
                color: tint,
            });
        }
    }
    let n = mesh.vertices.len() as u32;
    for i in 1..n {
        let next = if i + 1 < n { i + 1 } else { 1 };
        mesh.indices.extend_from_slice(&[0, i, next]);
    }
    painter.add(Shape::mesh(mesh));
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

        self.draw_background(&painter, rect, deep, glow);

        self.draw_top_bar(&painter, rect);

        if self.library.games.is_empty() {
            self.draw_empty(ui, rect, accent);
        } else if let Some(game) = &selected_game {
            self.draw_hero(ui, rect, game, accent);
            self.draw_strip(ui, ctx, rect, accent, dt);
        }

        self.draw_frame_dots(&painter, rect);
        self.draw_hints(ui, rect);
        self.draw_toast(&painter, rect);
    }

    /// Живой фон: генеративная база, поверх — кадры выбранной игры
    /// с Ken Burns и кроссфейдом, затем градиентные затемнения.
    fn draw_background(&self, painter: &egui::Painter, rect: Rect, deep: Color32, glow: Color32) {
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

        // Кадры игры: уходящий под новым, новый проявляется.
        let fade_t = smoothstep(self.frame_since.elapsed().as_secs_f32() / FADE_SECS);
        if let Some(fading) = &self.fading {
            if fade_t < 1.0 {
                draw_cover_image(painter, rect, &fading.tex, 255, fading.phase, fading.dir);
            }
        }
        if let Some(tex) = self.current_frame() {
            let phase = self.frame_since.elapsed().as_secs_f32() / FRAME_SECS;
            let a = if self.fading.is_some() {
                (fade_t * 255.0) as u8
            } else {
                255
            };
            draw_cover_image(painter, rect, &tex, a, phase, self.frame_dir());
        }

        // Затемнения для читаемости: слева под текст, снизу под ленту,
        // сверху под статус-бар.
        let shade = Color32::from_rgb(4, 6, 11);
        gradient_rect(
            painter,
            rect,
            [
                alpha(shade, 205),
                alpha(shade, 30),
                alpha(shade, 30),
                alpha(shade, 205),
            ],
        );
        gradient_rect(
            painter,
            Rect::from_min_max(
                Pos2::new(rect.left(), rect.bottom() - rect.height() * 0.52),
                rect.right_bottom(),
            ),
            [
                alpha(shade, 0),
                alpha(shade, 0),
                alpha(shade, 235),
                alpha(shade, 235),
            ],
        );
        gradient_rect(
            painter,
            Rect::from_min_max(rect.left_top(), Pos2::new(rect.right(), rect.top() + 130.0)),
            [
                alpha(shade, 150),
                alpha(shade, 150),
                alpha(shade, 0),
                alpha(shade, 0),
            ],
        );
    }

    fn draw_top_bar(&self, painter: &egui::Painter, rect: Rect) {
        let y = rect.top() + 46.0;
        painter.text(
            Pos2::new(rect.left() + 64.0, y),
            Align2::LEFT_CENTER,
            "▶",
            semibold(20.0),
            INK,
        );
        painter.text(
            Pos2::new(rect.left() + 94.0, y),
            Align2::LEFT_CENTER,
            "P L A Y D E C K",
            extrabold(19.0),
            INK,
        );

        let now = chrono::Local::now();
        const WEEKDAYS: [&str; 7] = [
            "понедельник",
            "вторник",
            "среда",
            "четверг",
            "пятница",
            "суббота",
            "воскресенье",
        ];
        const MONTHS: [&str; 12] = [
            "января",
            "февраля",
            "марта",
            "апреля",
            "мая",
            "июня",
            "июля",
            "августа",
            "сентября",
            "октября",
            "ноября",
            "декабря",
        ];
        let date = format!(
            "{}, {} {}",
            WEEKDAYS[now.weekday().num_days_from_monday() as usize],
            now.day(),
            MONTHS[(now.month() - 1) as usize]
        );
        let clock = format!("{:02}:{:02}", now.hour(), now.minute());
        let pad_label = match self.pads.kind {
            PadKind::None => "Геймпад не подключён".to_string(),
            _ => self.pads.name.clone().unwrap_or_else(|| "Геймпад".into()),
        };
        let clock_w = painter
            .layout_no_wrap(clock.clone(), extrabold(24.0), INK)
            .size()
            .x;
        painter.text(
            Pos2::new(rect.right() - 64.0, y),
            Align2::RIGHT_CENTER,
            clock,
            extrabold(24.0),
            INK,
        );
        painter.text(
            Pos2::new(rect.right() - 64.0 - clock_w - 28.0, y),
            Align2::RIGHT_CENTER,
            format!("{pad_label}   ·   {date}"),
            font(16.0),
            alpha(MUTED, 230),
        );
    }

    fn draw_hero(&mut self, ui: &mut egui::Ui, rect: Rect, game: &Game, accent: Color32) {
        let painter = ui.painter().clone();
        let x = rect.left() + 72.0;
        let title_y = rect.top() + rect.height() * 0.295;
        let backdrop = self.backdrops.get(&game.id);

        // Бейдж: источник и жанры игры.
        let mut badge_parts = vec![game.source.label().to_string()];
        if let Some(b) = backdrop {
            badge_parts.extend(b.genres.iter().cloned());
        }
        let badge = badge_parts.join("  ·  ");
        let badge_font = semibold(13.5);
        let badge_text_w = painter
            .layout_no_wrap(badge.clone(), badge_font.clone(), INK)
            .size()
            .x;
        let badge_rect = Rect::from_min_size(
            Pos2::new(x, title_y - 104.0),
            Vec2::new(badge_text_w + 34.0, 32.0),
        );
        painter.rect_filled(badge_rect, CornerRadius::same(16), alpha(Color32::BLACK, 110));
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
            INK,
        );

        // Название игры.
        let title_size = if game.title.chars().count() > 26 {
            46.0
        } else if game.title.chars().count() > 16 {
            58.0
        } else {
            76.0
        };
        painter.text(
            Pos2::new(x - 2.0, title_y),
            Align2::LEFT_CENTER,
            &game.title,
            extrabold(title_size),
            INK,
        );

        let mut cursor_y = title_y + title_size * 0.62 + 16.0;

        // Описание из Steam (по-русски), максимум две строки.
        if let Some(desc) = backdrop.and_then(|b| b.description.clone()) {
            let wrap = (rect.width() * 0.44).min(760.0);
            let galley = painter.layout(desc, font(18.5), alpha(MUTED, 245), wrap);
            let lines = galley.rows.len().min(2);
            let height = galley.size().y / galley.rows.len().max(1) as f32 * lines as f32;
            let clipped = painter.with_clip_rect(Rect::from_min_size(
                Pos2::new(x, cursor_y),
                Vec2::new(wrap, height + 4.0),
            ));
            clipped.galley(Pos2::new(x, cursor_y), galley, alpha(MUTED, 245));
            cursor_y += height + 18.0;
        }

        // Детали игры чипами: источник, размер, время, последний запуск.
        let mut chips: Vec<String> = vec![format!("Источник: {}", game.source.label())];
        if let Some(size) = game.size_on_disk {
            chips.push(format!("Размер: {:.1} ГБ", size as f64 / 1_073_741_824.0));
        }
        if game.playtime_secs > 60 {
            chips.push(format!(
                "Время в игре: {}",
                format_playtime(game.playtime_secs)
            ));
        }
        if let Some(last) = game.last_played {
            chips.push(format!("Последний запуск: {}", format_last_played(last)));
        } else {
            chips.push("Ещё не запускалась".into());
        }
        if let Some(appid) = game.appid {
            chips.push(format!("Steam AppID: {appid}"));
        }
        let mut chip_x = x;
        let chip_y = cursor_y + 12.0;
        for chip in &chips {
            let w = painter
                .layout_no_wrap(chip.clone(), semibold(14.5), INK)
                .size()
                .x
                + 30.0;
            if chip_x + w > rect.left() + rect.width() * 0.72 {
                break;
            }
            let chip_rect = Rect::from_min_size(Pos2::new(chip_x, chip_y), Vec2::new(w, 34.0));
            painter.rect_filled(chip_rect, CornerRadius::same(17), alpha(Color32::BLACK, 105));
            painter.rect_stroke(
                chip_rect,
                CornerRadius::same(17),
                Stroke::new(1.0_f32, alpha(INK, 52)),
                egui::StrokeKind::Inside,
            );
            painter.text(
                chip_rect.center(),
                Align2::CENTER_CENTER,
                chip,
                semibold(14.5),
                alpha(INK, 238),
            );
            chip_x += w + 10.0;
        }
        cursor_y = chip_y + 34.0;

        // Кнопка «Играть» в стиле PS5: белая пилюля.
        let (confirm, ..) = self.pads.kind.hints();
        let play_rect = Rect::from_min_size(
            Pos2::new(x, cursor_y + 26.0),
            Vec2::new(248.0, 58.0),
        );
        let resp = ui.interact(play_rect, egui::Id::new("play"), Sense::click());
        painter.rect_filled(
            play_rect.translate(Vec2::new(0.0, 8.0)),
            CornerRadius::same(29),
            alpha(Color32::BLACK, 120),
        );
        painter.rect_filled(
            play_rect,
            CornerRadius::same(29),
            if resp.hovered() {
                Color32::WHITE
            } else {
                Color32::from_rgb(238, 241, 248)
            },
        );
        painter.text(
            play_rect.center(),
            Align2::CENTER_CENTER,
            format!("▶  Играть    {confirm}"),
            semibold(20.0),
            Color32::from_rgb(8, 11, 18),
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
        let card_w = 172.0;
        let card_h = 258.0;
        let gap = 22.0;
        let strip_y = rect.bottom() - 344.0;
        let left = rect.left() + 72.0;

        let has_recent = self
            .library
            .games
            .first()
            .map(|g| g.last_played.is_some())
            .unwrap_or(false);
        painter.text(
            Pos2::new(left, strip_y - 74.0),
            Align2::LEFT_CENTER,
            if has_recent {
                "Продолжить играть"
            } else {
                "Моя библиотека"
            },
            extrabold(22.0),
            INK,
        );
        painter.text(
            Pos2::new(rect.right() - 72.0, strip_y - 74.0),
            Align2::RIGHT_CENTER,
            format!(
                "Steam: {}  ·  На компьютере: {}  ·  Браузерных: {}      {} из {}",
                self.library.games.iter().filter(|g| g.source == Source::Steam).count(),
                self.library.games.iter().filter(|g| g.source == Source::Local).count(),
                self.library.games.iter().filter(|g| g.source == Source::Browser).count(),
                self.selected + 1,
                self.library.games.len()
            ),
            semibold(15.5),
            alpha(MUTED, 220),
        );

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
            let a = smoothstep(self.card_anim[i]);
            let scale = 1.0 + a * 0.14;
            let w = card_w * scale;
            let h = card_h * scale;
            let x = left + i as f32 * (card_w + gap) - self.scroll - (w - card_w) / 2.0;
            let y = strip_y - a * 20.0 - (h - card_h);
            if x + w < rect.left() - 40.0 || x > rect.right() + 40.0 {
                continue;
            }
            let card = Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h));
            let radius = 18.0 + a * 4.0;
            let rounding = CornerRadius::same(radius as u8);

            painter.rect_filled(
                card.translate(Vec2::new(0.0, 16.0 + a * 12.0)),
                rounding,
                alpha(Color32::BLACK, 130),
            );
            if a > 0.02 {
                painter.rect_filled(
                    card.expand(12.0 * a),
                    CornerRadius::same(26),
                    alpha(accent, (56.0 * a) as u8),
                );
            }

            let dim = (168.0 + 87.0 * a) as u8;
            let tex = self.texture_for(ctx, game);
            match tex {
                Some(tex) => {
                    draw_rounded_image(
                        &painter,
                        card,
                        radius,
                        &tex,
                        Color32::from_rgb(dim, dim, dim),
                    );
                }
                None => {
                    let (deep, glow, acc) = palette_for(&game.title);
                    let clipped = painter.with_clip_rect(card);
                    for s in 0..24 {
                        let f = s as f32 / 23.0;
                        let c = mix(glow, deep, f);
                        let y0 = card.top() + card.height() * f;
                        let y1 = card.top() + card.height() * (f + 1.0 / 24.0) + 1.0;
                        clipped.rect_filled(
                            Rect::from_min_max(
                                Pos2::new(card.left(), y0),
                                Pos2::new(card.right(), y1),
                            ),
                            CornerRadius::ZERO,
                            c,
                        );
                    }
                    clipped.circle_filled(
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
                    clipped.text(
                        Pos2::new(card.center().x, card.center().y - 16.0),
                        Align2::CENTER_CENTER,
                        initial,
                        extrabold(84.0),
                        alpha(INK, 235),
                    );
                }
            }

            // Затемнение снизу карточки и подпись.
            gradient_rect(
                &painter.with_clip_rect(card),
                Rect::from_min_max(
                    Pos2::new(card.left(), card.bottom() - 96.0),
                    card.right_bottom(),
                ),
                [
                    alpha(BG, 0),
                    alpha(BG, 0),
                    alpha(BG, 215),
                    alpha(BG, 215),
                ],
            );
            let clipped = painter.with_clip_rect(card);
            clipped.text(
                Pos2::new(card.left() + 15.0, card.bottom() - 30.0),
                Align2::LEFT_CENTER,
                truncate(&game.title, 18),
                semibold(15.5),
                INK,
            );
            clipped.text(
                Pos2::new(card.left() + 15.0, card.bottom() - 54.0),
                Align2::LEFT_CENTER,
                game.source.label(),
                font(12.5),
                alpha(MUTED, 225),
            );

            if a > 0.02 {
                painter.rect_stroke(
                    card.expand(2.5 * a),
                    CornerRadius::same((radius + 2.0) as u8),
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
        painter.circle_filled(Pos2::new(cx, cy - 130.0), 120.0, alpha(accent, 36));
        painter.text(
            Pos2::new(cx, cy - 130.0),
            Align2::CENTER_CENTER,
            "▶",
            extrabold(72.0),
            INK,
        );
        painter.text(
            Pos2::new(cx, cy),
            Align2::CENTER_CENTER,
            "Твоя библиотека пока пуста",
            extrabold(46.0),
            INK,
        );
        painter.text(
            Pos2::new(cx, cy + 56.0),
            Align2::CENTER_CENTER,
            "Импортируй игры из Steam или перетащи сюда exe, ярлык или браузерную игру",
            font(18.5),
            MUTED,
        );
        let btn = Rect::from_center_size(Pos2::new(cx, cy + 140.0), Vec2::new(320.0, 60.0));
        let resp = ui.interact(btn, egui::Id::new("import"), Sense::click());
        painter.rect_filled(
            btn.translate(Vec2::new(0.0, 8.0)),
            CornerRadius::same(30),
            alpha(Color32::BLACK, 120),
        );
        painter.rect_filled(
            btn,
            CornerRadius::same(30),
            if resp.hovered() {
                Color32::WHITE
            } else {
                Color32::from_rgb(238, 241, 248)
            },
        );
        painter.text(
            btn.center(),
            Align2::CENTER_CENTER,
            "Импортировать из Steam",
            semibold(19.0),
            Color32::from_rgb(8, 11, 18),
        );
        if resp.clicked() {
            self.rescan_steam();
        }
    }

    fn draw_hints(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let painter = ui.painter().clone();
        let (confirm, back, alt, remove, menu) = self.pads.kind.hints();
        let y = rect.bottom() - 46.0;
        let mut x = rect.left() + 72.0;
        for (glyph, label) in [
            (confirm, "Играть"),
            (back, "Выход"),
            (alt, "Обновить Steam"),
            (remove, "Убрать"),
            (menu, "Настройки"),
        ] {
            let r = 15.0;
            painter.circle_filled(Pos2::new(x + r, y), r, alpha(INK, 26));
            painter.circle_stroke(Pos2::new(x + r, y), r, Stroke::new(1.2_f32, alpha(INK, 130)));
            painter.text(
                Pos2::new(x + r, y),
                Align2::CENTER_CENTER,
                glyph,
                semibold(if glyph.chars().count() > 1 { 10.5 } else { 14.0 }),
                INK,
            );
            let label_w = painter
                .layout_no_wrap(label.to_string(), font(15.0), MUTED)
                .size()
                .x;
            painter.text(
                Pos2::new(x + r * 2.0 + 10.0, y),
                Align2::LEFT_CENTER,
                label,
                font(15.0),
                MUTED,
            );
            x += r * 2.0 + 10.0 + label_w + 36.0;
        }

        // Действия мышью справа.
        let mut rx = rect.right() - 72.0;
        for (id, label) in [
            ("add_browser", "+ Браузерная игра"),
            ("add_game", "+ Добавить игру"),
            ("rescan", "⟳ Обновить Steam"),
        ] {
            let label_w = painter
                .layout_no_wrap(label.to_string(), semibold(15.0), INK)
                .size()
                .x;
            let w = label_w + 40.0;
            rx -= w;
            let btn = Rect::from_min_size(Pos2::new(rx, y - 20.0), Vec2::new(w, 40.0));
            let resp = ui.interact(btn, egui::Id::new(id), Sense::click());
            painter.rect_filled(
                btn,
                CornerRadius::same(20),
                alpha(INK, if resp.hovered() { 48 } else { 22 }),
            );
            painter.text(btn.center(), Align2::CENTER_CENTER, label, semibold(15.0), INK);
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
                let text_w = painter
                    .layout_no_wrap(text.clone(), semibold(16.0), INK)
                    .size()
                    .x;
                let pill = Rect::from_center_size(
                    Pos2::new(rect.center().x, rect.bottom() - 112.0),
                    Vec2::new(text_w + 56.0, 46.0),
                );
                painter.rect_filled(
                    pill,
                    CornerRadius::same(23),
                    alpha(Color32::from_rgb(16, 20, 32), a),
                );
                painter.rect_stroke(
                    pill,
                    CornerRadius::same(23),
                    Stroke::new(1.0_f32, alpha(INK, a / 3)),
                    egui::StrokeKind::Inside,
                );
                painter.text(
                    pill.center(),
                    Align2::CENTER_CENTER,
                    text,
                    semibold(16.0),
                    alpha(INK, a),
                );
            }
        }
    }

    /// Индикатор кадров фона: точки цикла скриншотов выбранной игры.
    fn draw_frame_dots(&self, painter: &egui::Painter, rect: Rect) {
        let Some(game) = self.library.games.get(self.selected) else {
            return;
        };
        let Some(loaded) = self.backdrops.get(&game.id) else {
            return;
        };
        if loaded.frames.len() < 2 {
            return;
        }
        let n = loaded.frames.len();
        let total_w = n as f32 * 18.0;
        let mut x = rect.center().x - total_w / 2.0 + 9.0;
        let y = rect.bottom() - 92.0;
        for i in 0..n {
            let active = i == self.frame_idx % n;
            painter.circle_filled(
                Pos2::new(x, y),
                if active { 4.5 } else { 3.0 },
                alpha(INK, if active { 255 } else { 90 }),
            );
            x += 18.0;
        }
    }

    /// Анимация запуска как у приставки: переливающийся фон, логотип
    /// PlayDeck со свечением, название, кроссфейд в библиотеку.
    fn draw_boot(&mut self, ctx: &egui::Context) {
        let t = self.started.elapsed().as_secs_f32();
        let fade_out = 1.0 - smoothstep((t - 2.55) / 0.8);
        if fade_out <= 0.0 {
            self.boot_done = true;
            return;
        }
        if self.boot_icon.is_none() {
            let rgba = crate::icon::render(256);
            let image = egui::ColorImage::from_rgba_unmultiplied([256, 256], &rgba);
            self.boot_icon = Some(ctx.load_texture("boot-icon", image, TextureOptions::LINEAR));
        }
        let rect = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("boot"),
        ));
        let a = |v: u8| (v as f32 * fade_out) as u8;

        // Переливающийся фон: глубокий синий с дрейфующими свечениями.
        painter.rect_filled(rect, CornerRadius::ZERO, alpha(Color32::from_rgb(4, 6, 14), a(255)));
        let hues = [
            Color32::from_rgb(28, 78, 200),
            Color32::from_rgb(110, 44, 200),
            Color32::from_rgb(20, 150, 190),
        ];
        for (i, color) in hues.iter().enumerate() {
            let phase = t * 0.55 + i as f32 * 2.1;
            let cx = rect.center().x + phase.sin() * rect.width() * 0.30;
            let cy = rect.center().y + (phase * 0.8).cos() * rect.height() * 0.22;
            for step in 0..28 {
                let f = step as f32 / 28.0;
                painter.circle_filled(
                    Pos2::new(cx, cy),
                    430.0 * (1.0 - f * 0.6),
                    alpha(*color, a((11.0 * (1.0 - f)) as u8)),
                );
            }
        }

        // Логотип: появляется с масштабом и свечением.
        let appear = smoothstep(t / 0.9);
        let overshoot = 1.0 + (1.0 - appear) * -0.0 + (appear * std::f32::consts::PI).sin() * 0.04;
        let logo_size = 196.0 * (0.72 + 0.28 * appear) * overshoot;
        let center = Pos2::new(rect.center().x, rect.center().y - 92.0);
        let pulse = 0.75 + 0.25 * (t * 2.2).sin();
        for step in 0..12 {
            let f = step as f32 / 12.0;
            painter.circle_filled(
                center,
                logo_size * (0.95 - f * 0.35),
                alpha(ACCENT, a((16.0 * pulse * (1.0 - f)) as u8)),
            );
        }
        if let Some(tex) = &self.boot_icon {
            let logo_rect = Rect::from_center_size(center, Vec2::splat(logo_size));
            painter.image(
                tex.id(),
                logo_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                alpha(Color32::WHITE, a((255.0 * appear) as u8)),
            );
        }

        // Название и слоган.
        let title_a = smoothstep((t - 0.45) / 0.7);
        let slide = (1.0 - title_a) * 26.0;
        painter.text(
            Pos2::new(rect.center().x, center.y + 168.0 + slide),
            Align2::CENTER_CENTER,
            "P L A Y D E C K",
            extrabold(54.0),
            alpha(INK, a((255.0 * title_a) as u8)),
        );
        painter.text(
            Pos2::new(rect.center().x, center.y + 222.0 + slide),
            Align2::CENTER_CENTER,
            "Твой компьютер. Твоя приставка.",
            font(20.0),
            alpha(MUTED, a((235.0 * title_a) as u8)),
        );

        // Тонкая полоса загрузки.
        let bar_w = 300.0;
        let bar = Rect::from_center_size(
            Pos2::new(rect.center().x, rect.bottom() - 110.0),
            Vec2::new(bar_w, 4.0),
        );
        painter.rect_filled(bar, CornerRadius::same(2), alpha(INK, a(46)));
        let progress = smoothstep(t / 2.5);
        painter.rect_filled(
            Rect::from_min_size(bar.min, Vec2::new(bar_w * progress, 4.0)),
            CornerRadius::same(2),
            alpha(INK, a(230)),
        );
        painter.text(
            Pos2::new(rect.center().x, rect.bottom() - 76.0),
            Align2::CENTER_CENTER,
            "Нажми любую кнопку, чтобы пропустить",
            font(14.5),
            alpha(MUTED, a(170)),
        );
    }

    /// Вкладка «Настройки»: общие, геймпад (переназначение, мёртвые
    /// зоны, тестер кнопок, вибрация).
    fn draw_settings(&mut self, ctx: &egui::Context) {
        let screen = ctx.screen_rect();
        ctx.layer_painter(egui::LayerId::new(
            egui::Order::Background,
            egui::Id::new("settings_dim"),
        ))
        .rect_filled(screen, CornerRadius::ZERO, alpha(Color32::BLACK, 170));

        let mut close = false;
        egui::Window::new("Настройки")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(1120.0, screen.height() * 0.92))
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgb(13, 17, 29))
                    .corner_radius(CornerRadius::same(24))
                    .inner_margin(egui::Margin::same(30))
                    .stroke(Stroke::new(1.0_f32, alpha(INK, 44))),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.set_width(1040.0);
                    self.settings_content(ui, ctx, &mut close);
                });
            });
        if close {
            self.show_settings = false;
            self.remapping = None;
        }
    }

    fn settings_content(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, close: &mut bool) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Настройки").font(extrabold(32.0)).color(INK));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("  Закрыть  ").clicked() {
                    *close = true;
                }
            });
        });
        let pad_status = match &self.pads.name {
            Some(name) => format!(
                "Геймпад: {name} · вибрация: {}",
                if self.pads.ff_supported {
                    "поддерживается"
                } else {
                    "не поддерживается"
                }
            ),
            None => "Геймпад не подключён — подключи Xbox или DualSense".into(),
        };
        ui.label(egui::RichText::new(pad_status).color(MUTED).size(15.5));
        ui.add_space(14.0);

        // --- Общие
        ui.label(egui::RichText::new("Общие").font(extrabold(21.0)).color(INK));
        ui.add_space(6.0);
        let mut fullscreen = self.settings.fullscreen;
        if ui
            .checkbox(
                &mut fullscreen,
                egui::RichText::new("Открываться во весь экран (F11 — переключить)").size(16.5),
            )
            .changed()
        {
            self.toggle_fullscreen(ctx);
        }
        let mut boot = self.settings.boot_animation;
        if ui
            .checkbox(
                &mut boot,
                egui::RichText::new("Анимация запуска с логотипом PlayDeck").size(16.5),
            )
            .changed()
        {
            self.settings.boot_animation = boot;
            self.settings.save();
        }
        ui.horizontal(|ui| {
            if ui.button("  Создать ярлыки на рабочем столе и в меню «Пуск»  ").clicked() {
                match install::install_now() {
                    Ok(msg) => self.toast(msg),
                    Err(e) => self.toast(e),
                }
            }
        });
        ui.add_space(18.0);

        // --- Переназначение кнопок
        ui.label(
            egui::RichText::new("Геймпад — переназначение кнопок")
                .font(extrabold(21.0))
                .color(INK),
        );
        ui.label(
            egui::RichText::new(
                "Нажми «Назначить» и затем кнопку на геймпаде. Крестовина и стик всегда листают библиотеку.",
            )
            .color(MUTED)
            .size(14.5),
        );
        ui.add_space(8.0);
        for (action, label) in ACTIONS {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(label).size(16.5).color(INK));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let waiting = self.remapping.as_deref() == Some(action);
                    if ui
                        .button(if waiting {
                            "  Нажми кнопку на геймпаде…  "
                        } else {
                            "  Назначить  "
                        })
                        .clicked()
                    {
                        self.remapping = if waiting {
                            None
                        } else {
                            self.pads.last_pressed = None;
                            Some(action.to_string())
                        };
                    }
                    let bound = self
                        .settings
                        .bindings
                        .get(action)
                        .map(|s| s.as_str())
                        .unwrap_or_else(|| default_binding(action));
                    let glyph = button_from_name(bound)
                        .map(|b| button_label(self.pads.kind, b))
                        .unwrap_or("?");
                    ui.label(
                        egui::RichText::new(format!("[ {glyph} ]"))
                            .font(semibold(16.5))
                            .color(ACCENT),
                    );
                });
            });
            ui.add_space(4.0);
        }
        if ui.button("  Сбросить кнопки к стандартным  ").clicked() {
            self.settings.bindings.clear();
            self.settings.save();
            self.toast("Кнопки сброшены к стандартным");
        }
        ui.add_space(18.0);

        // --- Мёртвые зоны стиков
        ui.label(
            egui::RichText::new("Геймпад — мёртвые зоны стиков")
                .font(extrabold(21.0))
                .color(INK),
        );
        ui.label(
            egui::RichText::new(
                "Точка — положение стика, кольцо — мёртвая зона. Если точка в покое уходит из центра, увеличь мёртвую зону.",
            )
            .color(MUTED)
            .size(14.5),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            stick_visualizer(ui, "Левый стик", self.pads.left_stick, self.settings.deadzone);
            ui.add_space(36.0);
            stick_visualizer(ui, "Правый стик", self.pads.right_stick, self.settings.deadzone);
            ui.add_space(36.0);
            ui.vertical(|ui| {
                ui.label(egui::RichText::new("Мёртвая зона").size(16.5).color(INK));
                let mut dz = self.settings.deadzone;
                if ui
                    .add(egui::Slider::new(&mut dz, 0.05..=0.8).text("").fixed_decimals(2))
                    .changed()
                {
                    self.settings.deadzone = dz;
                    self.settings.save();
                }
                ui.label(
                    egui::RichText::new(format!(
                        "Триггеры: LT {:.2} · RT {:.2}",
                        self.pads.triggers.0, self.pads.triggers.1
                    ))
                    .color(MUTED)
                    .size(15.0),
                );
            });
        });
        ui.add_space(18.0);

        // --- Тестер кнопок
        ui.label(
            egui::RichText::new("Геймпад — проверка кнопок")
                .font(extrabold(21.0))
                .color(INK),
        );
        ui.label(
            egui::RichText::new("Нажимай кнопки и триггеры — нажатые подсвечиваются.")
                .color(MUTED)
                .size(14.5),
        );
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            for button in TEST_BUTTONS {
                let pressed = self.pads.pressed.contains(&button);
                let label = button_label(self.pads.kind, button);
                let (rect, _) = ui.allocate_exact_size(Vec2::new(92.0, 44.0), Sense::hover());
                let painter = ui.painter();
                painter.rect_filled(
                    rect,
                    CornerRadius::same(12),
                    if pressed {
                        ACCENT
                    } else {
                        alpha(INK, 22)
                    },
                );
                painter.rect_stroke(
                    rect,
                    CornerRadius::same(12),
                    Stroke::new(1.0_f32, alpha(INK, if pressed { 0 } else { 56 })),
                    egui::StrokeKind::Inside,
                );
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    label,
                    semibold(15.0),
                    if pressed {
                        Color32::from_rgb(6, 10, 18)
                    } else {
                        INK
                    },
                );
            }
        });
        ui.add_space(18.0);

        // --- Вибрация
        ui.label(
            egui::RichText::new("Геймпад — вибрация")
                .font(extrabold(21.0))
                .color(INK),
        );
        ui.add_space(6.0);
        if ui.button("  Проверить вибрацию  ").clicked() {
            match self.pads.vibrate() {
                Ok(msg) => self.toast(msg),
                Err(e) => self.toast(e),
            }
        }
        ui.add_space(10.0);
    }

    fn draw_browser_form(&mut self, ctx: &egui::Context) {
        // Затемнение фона под формой.
        let screen = ctx.screen_rect();
        ctx.layer_painter(egui::LayerId::new(
            egui::Order::Background,
            egui::Id::new("form_dim"),
        ))
        .rect_filled(screen, CornerRadius::ZERO, alpha(Color32::BLACK, 150));

        egui::Window::new("Браузерная игра")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgb(16, 20, 32))
                    .corner_radius(CornerRadius::same(22))
                    .inner_margin(egui::Margin::same(26))
                    .stroke(Stroke::new(1.0_f32, alpha(INK, 44))),
            )
            .show(ctx, |ui| {
                ui.set_width(460.0);
                ui.label(egui::RichText::new("Название игры").color(MUTED));
                ui.add(
                    egui::TextEdit::singleline(&mut self.form_title)
                        .hint_text("Например, Krunker")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(12.0);
                ui.label(egui::RichText::new("Ссылка на игру").color(MUTED));
                ui.add(
                    egui::TextEdit::singleline(&mut self.form_url)
                        .hint_text("https://…")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(20.0);
                ui.horizontal(|ui| {
                    if ui.button("  Добавить в библиотеку  ").clicked() {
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
                    if ui.button("  Отмена  ").clicked() {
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


fn format_playtime(secs: u64) -> String {
    let hours = secs / 3600;
    let minutes = (secs % 3600) / 60;
    if hours > 0 {
        format!("{hours} ч {minutes} мин")
    } else {
        format!("{minutes} мин")
    }
}

fn format_last_played(last: i64) -> String {
    let days = (now_unix() - last).max(0) / 86_400;
    match days {
        0 => "сегодня".into(),
        1 => "вчера".into(),
        d if d < 30 => format!("{d} дн. назад"),
        d => format!("{} мес. назад", d / 30),
    }
}


/// Круг-визуализатор стика: кольцо мёртвой зоны и точка положения.
fn stick_visualizer(ui: &mut egui::Ui, title: &str, value: (f32, f32), deadzone: f32) {
    ui.vertical(|ui| {
        ui.label(egui::RichText::new(title).size(15.5).color(MUTED));
        let size = 168.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
        let painter = ui.painter();
        let center = rect.center();
        let radius = size / 2.0 - 6.0;
        painter.circle_filled(center, radius, alpha(INK, 16));
        painter.circle_stroke(center, radius, Stroke::new(1.2_f32, alpha(INK, 70)));
        // Кольцо мёртвой зоны.
        painter.circle_stroke(
            center,
            radius * deadzone.clamp(0.0, 1.0),
            Stroke::new(1.5_f32, alpha(ACCENT, 200)),
        );
        // Крестик центра.
        painter.line_segment(
            [Pos2::new(center.x - 7.0, center.y), Pos2::new(center.x + 7.0, center.y)],
            Stroke::new(1.0_f32, alpha(INK, 90)),
        );
        painter.line_segment(
            [Pos2::new(center.x, center.y - 7.0), Pos2::new(center.x, center.y + 7.0)],
            Stroke::new(1.0_f32, alpha(INK, 90)),
        );
        let dot = Pos2::new(
            center.x + value.0.clamp(-1.0, 1.0) * radius,
            center.y - value.1.clamp(-1.0, 1.0) * radius,
        );
        let outside = (value.0 * value.0 + value.1 * value.1).sqrt() > deadzone;
        painter.circle_filled(
            dot,
            11.0,
            if outside { ACCENT } else { alpha(INK, 200) },
        );
        ui.label(
            egui::RichText::new(format!("X {:+.2} · Y {:+.2}", value.0, value.1))
                .color(MUTED)
                .size(14.5),
        );
    });
}
