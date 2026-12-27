use crate::backdrop::{self, BackdropData};
use crate::exe_icon;
use crate::gamepad::{
    apply_remap, bound_button, button_color, button_label, sanitize_bindings, Capture,
    DirectionRepeater, Gamepads, Nav, PadKind, ACTIONS, TEST_BUTTONS,
};
use crate::i18n::{tr, Lang};
use crate::images::{decode_downscaled, COVER_MAX};
use crate::importers;
use crate::install;
use crate::launch::{launch, open_folder, validate_web_url, LaunchGuard, Launched};
use crate::model::{now_unix, Counts, Game, Library, Settings, Source};
use crate::rows::{build_rows, moved_col, remembered_col, search_indices, Row, RowKind};
use crate::sound::{self, UiSound};
use crate::steam;
use crate::updates::UpdateInfo;
use chrono::{Datelike, Timelike};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Sense, Shape, Stroke,
    TextureHandle, TextureOptions, Vec2,
};
use gilrs::Button;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

const BG: Color32 = Color32::from_rgb(7, 9, 15);
const INK: Color32 = Color32::from_rgb(246, 248, 253);
const MUTED: Color32 = Color32::from_rgb(196, 204, 222);
const ACCENT: Color32 = Color32::from_rgb(64, 156, 255);

/// Сколько секунд держится один кадр фона, прежде чем смениться.
const FRAME_SECS: f32 = 6.5;
/// Длительность кроссфейда между кадрами / играми.
const FADE_SECS: f32 = 1.0;
/// Лимиты параллельных фоновых задач (сеть + декодирование).
const MAX_COVER_DOWNLOADS: usize = 3;
const MAX_BACKDROP_FETCHES: usize = 2;
const MAX_COVER_DECODES: usize = 4;
/// Автообновление Steam: периодически и при возврате фокуса.
const STEAM_RESCAN_SECS: u64 = 300;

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

// --- Кинематографичный фон вместо видео-трейлера ---------------------------
// Настоящий видео-фон из трейлеров Steam в egui лёгким путём не сделать:
// трейлеры отдаются как H.264 mp4/HLS, а egui не умеет видео; декодер
// H.264 — это либо тяжёлая нативная зависимость (ffmpeg/gstreamer/
// openh264: размер exe, системные библиотеки, лицензии кодеков), либо
// незрелый чистый Rust, который на полном экране съест CPU. Поэтому
// максимум разумного без тяжёлых зависимостей — «живые кадры»: hero-арт
// и скриншоты с медленным Ken Burns, чередованием наезда/отъезда,
// параллаксом от листания и длинным кроссфейдом, в котором уходящий
// кадр продолжает движение. Чистые функции ниже покрыты тестами.

/// Фаза движения кадра 0..=1. Для нескольких кадров — линейно за
/// FRAME_SECS; для единственного кадра — треугольная волна туда-обратно,
/// чтобы фон не замирал после первого периода.
fn ken_burns_phase(elapsed_secs: f32, frame_secs: f32, ping_pong: bool) -> f32 {
    if frame_secs <= 0.0 {
        return 0.5;
    }
    let t = (elapsed_secs / frame_secs).max(0.0);
    if ping_pong {
        let cycle = t % 2.0;
        if cycle <= 1.0 {
            cycle
        } else {
            2.0 - cycle
        }
    } else {
        t.clamp(0.0, 1.0)
    }
}

/// Масштаб Ken Burns: чётные кадры (dir > 0) медленно наезжают,
/// нечётные — отъезжают, как монтаж в трейлере. Движение сглажено
/// smoothstep: старт и финиш без рывка скорости.
fn ken_burns_zoom(phase: f32, dir: f32) -> f32 {
    let eased = smoothstep(phase);
    if dir >= 0.0 {
        1.07 + 0.11 * eased
    } else {
        1.18 - 0.11 * eased
    }
}

/// Горизонтальный сдвиг центра кадра в UV-координатах, сглаженный
/// так же, как зум, и направленный по знаку dir.
fn ken_burns_pan(phase: f32, dir: f32) -> f32 {
    (smoothstep(phase) - 0.5) * 0.035 * dir.signum()
}

/// Параллакс фона при листании: импульс противоположно движению
/// выбора, экспоненциально затухает (~полсекунды), в UV-координатах.
fn parallax_offset(impulse: f32, elapsed_secs: f32) -> f32 {
    impulse.clamp(-1.0, 1.0) * (-elapsed_secs.max(0.0) * 2.2).exp() * 0.014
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
    phase: f32,
    dir: f32,
}

/// Кэш hero-блока: строки считаются при смене игры/фона, не каждый кадр.
struct HeroCache {
    game_id: String,
    badge: String,
    title: String,
    title_size: f32,
    description: Option<String>,
    chips: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FocusZone {
    Library,
    /// Верхняя панель: 0 — настройки (шестерёнка), 1 — питание.
    TopBar,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dialog {
    Power,
    Remove,
}

#[derive(Clone, PartialEq, Eq)]
enum SettingsMode {
    List,
    Deadzone,
    Tester,
    Remap(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsRow {
    Fullscreen,
    Monitor,
    Autostart,
    Kiosk,
    BootAnimation,
    Shortcuts,
    Unhide,
    UiScale,
    ReduceMotion,
    Language,
    Sound,
    Vibration,
    Remap(usize),
    ResetBindings,
    Deadzone,
    Tester,
    Vibrate,
    UpdateCheck,
    Version,
    Power,
    Close,
}

/// Пункты контекстного меню игры.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ContextItem {
    Play,
    Favorite,
    Rename,
    Cover,
    Folder,
    Remove,
}

struct ContextMenu {
    game_id: String,
    focus: usize,
}

#[derive(Clone, PartialEq, Eq)]
enum KbMode {
    Search,
    Rename(String),
}

/// Экранная клавиатура: поиск и переименование с геймпада.
struct KeyboardState {
    mode: KbMode,
    buffer: String,
    layout_ru: bool,
    focus_row: usize,
    focus_col: usize,
    /// Фокус на результатах поиска (ниже клавиатуры).
    in_results: bool,
    result_focus: usize,
}

/// Итог фонового скана всех источников. `None` по источнику —
/// источник не найден, его игры в библиотеке не трогаем.
#[derive(Default)]
struct ScanBundle {
    steam: Option<Vec<Game>>,
    shortcuts: Option<Vec<Game>>,
    epic: Option<Vec<Game>>,
    gog: Option<Vec<Game>>,
    xbox: Option<Vec<Game>>,
}

pub struct PlayDeck {
    library: Library,
    selected: usize,
    pads: Gamepads,
    // Текстуры обложек: декодируются в фоне, дальние выгружаются (LRU).
    textures: HashMap<String, TextureHandle>,
    cover_img_pending: HashSet<String>,
    cover_img_failed: HashSet<String>,
    cover_img_queue: VecDeque<(String, PathBuf)>,
    cover_img_rx: Receiver<(String, Option<egui::ColorImage>)>,
    cover_img_tx: Sender<(String, Option<egui::ColorImage>)>,
    // Скачивание обложек: очередь с лимитом потоков.
    cover_dl_queue: VecDeque<(String, u32)>,
    cover_dl_queued: HashSet<String>,
    cover_dl_active: usize,
    cover_dl_rx: Receiver<(String, Option<PathBuf>)>,
    cover_dl_tx: Sender<(String, Option<PathBuf>)>,
    // Фоны: очередь с лимитом, в VRAM только выбранная игра и соседи.
    backdrops: HashMap<String, LoadedBackdrop>,
    backdrop_queue: VecDeque<(String, u32)>,
    backdrop_pending: HashSet<String>,
    backdrop_active: usize,
    backdrop_rx: Receiver<(String, BackdropData)>,
    backdrop_tx: Sender<(String, BackdropData)>,
    // Фоновый скан Steam.
    scan_pending: bool,
    scan_rx: Receiver<(ScanBundle, bool)>,
    scan_tx: Sender<(ScanBundle, bool)>,
    // Извлечение иконок из exe в фоне (Windows).
    icon_rx: Receiver<(String, Option<PathBuf>)>,
    #[cfg_attr(not(windows), allow(dead_code))]
    icon_tx: Sender<(String, Option<PathBuf>)>,
    icon_pending: HashSet<String>,
    // Проверка обновлений в фоне: (результат, ручная ли проверка).
    update_rx: Receiver<(Option<UpdateInfo>, bool)>,
    update_tx: Sender<(Option<UpdateInfo>, bool)>,
    update_info: Option<UpdateInfo>,
    update_checking: bool,
    last_scan: Instant,
    was_focused: bool,
    shown_game: Option<String>,
    frame_idx: usize,
    frame_since: Instant,
    fading: Option<FadingFrame>,
    /// Импульс параллакса фона и момент листания (см. parallax_offset).
    parallax: (f32, Instant),
    // Ряды библиотеки и навигация по ним.
    rows: Vec<Row>,
    row_focus: usize,
    row_cols: HashMap<String, usize>,
    row_scrolls: HashMap<String, f32>,
    rows_scroll: f32,
    card_anim: HashMap<String, f32>,
    context_menu: Option<ContextMenu>,
    keyboard: Option<KeyboardState>,
    toast: Option<(String, Instant)>,
    settings: Settings,
    settings_dirty_since: Option<Instant>,
    show_settings: bool,
    settings_mode: SettingsMode,
    settings_focus: usize,
    settings_scroll_pending: bool,
    remap_error: Option<String>,
    dialog: Option<Dialog>,
    dialog_yes: bool,
    focus_zone: FocusZone,
    top_focus: usize,
    empty_focus: usize,
    boot_icon: Option<TextureHandle>,
    fullscreen_forced: bool,
    boot_done: bool,
    show_browser_form: bool,
    form_title: String,
    form_url: String,
    last_click: Option<(usize, Instant)>,
    running: Option<(String, std::process::Child, Instant)>,
    launch_guard: LaunchGuard,
    started: Instant,
    last_input: Instant,
    last_pad_nav: Instant,
    last_mouse_pos: Option<Pos2>,
    mouse_moved: bool,
    keyboard_repeater: DirectionRepeater,
    deadzone_repeater: DirectionRepeater,
    counts: Counts,
    monitors: Vec<install::MonitorRect>,
    pending_monitor_frames: Option<u8>,
    last_sound: Instant,
    last_vibrate: Instant,
    last_mouse_move: Instant,
    hero_cache: Option<HeroCache>,
    clock_cache: Option<(i64, String, String)>,
    evict_pending: bool,
}

mod boot;
mod core;
mod dialogs;
mod draw;
mod library;
mod nav;
mod search;
mod settings;
mod settings_ui;
mod update;
mod util;

use dialogs::draw_power_glyph;
use draw::*;
use library::spawn_cover_download;
use util::*;
#[cfg(test)]
mod scale_tests {
    use super::auto_ui_scale;

    #[test]
    fn ui_scale_fits_common_screens() {
        // 1366x768: интерфейс ужимается до логических ~1080 по высоте.
        assert!((auto_ui_scale(768.0, 1.0) - 0.711).abs() < 0.01);
        assert!((auto_ui_scale(1080.0, 1.0) - 1.0).abs() < 0.001);
        // 4K: ровно вдвое.
        assert!((auto_ui_scale(2160.0, 1.0) - 2.0).abs() < 0.001);
        // Ultrawide 3440x1440: масштаб по высоте.
        assert!((auto_ui_scale(1440.0, 1.0) - 1.333).abs() < 0.01);
        // Пользовательский множитель поверх авто.
        assert!((auto_ui_scale(1080.0, 1.25) - 1.25).abs() < 0.001);
        assert!((auto_ui_scale(768.0, 0.85) - 0.604).abs() < 0.01);
        // Экстремальные значения не ломают раскладку.
        assert!(auto_ui_scale(200.0, 1.0) >= 0.5);
        assert!(auto_ui_scale(8000.0, 1.3) <= 2.6);
    }
}

#[cfg(test)]
mod backdrop_motion_tests {
    use super::{ken_burns_pan, ken_burns_phase, ken_burns_zoom, parallax_offset};

    #[test]
    fn single_frame_ping_pongs_instead_of_freezing() {
        // Один кадр: фаза идёт 0 -> 1 -> 0 -> 1, фон не замирает.
        assert_eq!(ken_burns_phase(0.0, 6.5, true), 0.0);
        assert!((ken_burns_phase(3.25, 6.5, true) - 0.5).abs() < 0.001);
        assert!((ken_burns_phase(6.5, 6.5, true) - 1.0).abs() < 0.001);
        assert!((ken_burns_phase(9.75, 6.5, true) - 0.5).abs() < 0.001);
        assert!(ken_burns_phase(13.0, 6.5, true).abs() < 0.001);
        // Несколько кадров: фаза просто упирается в конец периода.
        assert_eq!(ken_burns_phase(60.0, 6.5, false), 1.0);
        assert_eq!(ken_burns_phase(-1.0, 6.5, true), 0.0);
    }

    #[test]
    fn zoom_alternates_push_in_and_pull_out() {
        // Чётный кадр наезжает, нечётный отъезжает, диапазон один.
        assert!((ken_burns_zoom(0.0, 1.0) - 1.07).abs() < 0.001);
        assert!((ken_burns_zoom(1.0, 1.0) - 1.18).abs() < 0.001);
        assert!((ken_burns_zoom(0.0, -1.0) - 1.18).abs() < 0.001);
        assert!((ken_burns_zoom(1.0, -1.0) - 1.07).abs() < 0.001);
        // Сглаживание: в начале периода движение медленнее линейного.
        let early = ken_burns_zoom(0.1, 1.0) - 1.07;
        assert!(early < 0.011, "старт без рывка: {early}");
        // Панорама симметрична и меняет знак с направлением.
        assert!(ken_burns_pan(0.0, 1.0) < 0.0 && ken_burns_pan(1.0, 1.0) > 0.0);
        assert!((ken_burns_pan(1.0, -1.0) + ken_burns_pan(1.0, 1.0)).abs() < 0.001);
        assert!(ken_burns_pan(0.5, 1.0).abs() < 0.001);
    }

    #[test]
    fn parallax_impulse_decays_to_rest() {
        assert!(parallax_offset(1.0, 0.0) > 0.01);
        assert!(parallax_offset(-1.0, 0.0) < -0.01);
        // Через секунду почти ноль, знак не переворачивается.
        assert!(parallax_offset(1.0, 1.0).abs() < 0.002);
        assert!(parallax_offset(1.0, 5.0).abs() < 0.0001);
        // Импульс вне диапазона прижимается.
        assert_eq!(parallax_offset(9.0, 0.0), parallax_offset(1.0, 0.0));
    }
}
