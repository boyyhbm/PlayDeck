use crate::exe_icon;
use crate::gamepad::{
    apply_remap, bound_button, button_color, button_label, pattern_steps, sanitize_bindings,
    Capture, DirectionRepeater, Gamepads, Nav, PadEvent, PadKind, VibratePattern, ACTIONS,
};
use crate::i18n::{tr, trf, Lang};
use crate::install;
use crate::launch::{
    launch, launch_confirmation, open_folder, system_temp_dirs, validate_web_url,
    LaunchConfirmReason, LaunchGuard, Launched,
};
use crate::model::{now_unix, Game, Source};
use crate::profiles::{avatar_color, initials};
use crate::rows::{build_rows, moved_col, remembered_col, search_indices, Row, RowKind};
use crate::sound::{self, UiSound};
use crate::tasks::TaskPool;
use chrono::{Datelike, Timelike};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Sense, Shape, Stroke,
    TextureHandle, TextureOptions, Vec2,
};
use gilrs::Button;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

// Цвета интерфейса — только из темы (src/theme.rs): тёмная,
// светлая и авто по времени + акцент пользователя. Констант
// цветов в UI больше нет, тема обновляется каждый кадр.
use crate::theme::{type_scale, Theme, ThemeMode};

/// Сколько секунд держится один кадр фона, прежде чем смениться.
const FRAME_SECS: f32 = 6.5;
/// Длительность кроссфейда между кадрами / играми.
const FADE_SECS: f32 = 1.0;
/// Воркеров в пуле фоновых задач; лимиты по видам задач — в tasks.rs.
const TASK_WORKERS: usize = 6;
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
/// Табличные цифры для часов и статистики: моноширинное семейство
/// (Onest первым в нём, см. main::install_fonts) — цифры не прыгают.
fn tabular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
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
    /// Верхняя панель: 0 — поиск, 1 — профиль, 2 — настройки, 3 — питание.
    TopBar,
}

#[derive(Clone, PartialEq, Eq)]
enum Dialog {
    Power,
    Remove,
    /// Подтверждение запуска игры (первый запуск вручную
    /// добавленной / запуск из временной папки).
    LaunchConfirm {
        game_id: String,
        reason: LaunchConfirmReason,
    },
    /// Подтверждение самообновления до известной новой версии.
    SelfUpdate,
    /// Новая версия установлена: перезапустить сейчас?
    RestartUpdate,
    /// Удаление профиля по id (подтверждение, по умолчанию «Нет»).
    ProfileDelete(String),
    /// Полное удаление PlayDeck и всех данных: план показан в
    /// диалоге, подтверждение — удержанием (защита от случайного).
    Uninstall,
}

/// Наблюдение за игрой, запущенной через лаунчер источника
/// (Epic/Steam/ярлык): ищем её процесс по exe и считаем время
/// в игре так же, как для локальных игр (см. proc_watch).
struct DetachedWatch {
    game_id: String,
    title: String,
    target: String,
    launched_at: Instant,
    /// Pid найденного процесса игры и момент его обнаружения.
    pid: Option<u32>,
    found_at: Option<Instant>,
    /// Pid, уже существовавшие до запуска (чужая копия игры).
    preexisting_pids: Vec<u32>,
    last_poll: Instant,
}

#[derive(Clone, PartialEq, Eq)]
enum SettingsMode {
    List,
    Deadzone,
    Tester,
    Remap(String),
    Diagnostics,
    About,
}

/// Разделы настроек слева: Общие, Геймпад, Внешний вид,
/// Библиотеки, Диагностика, О программе.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SettingsSection {
    General,
    Gamepad,
    Appearance,
    Libraries,
    Diagnostics,
    About,
}

impl SettingsSection {
    const ALL: [SettingsSection; 6] = [
        SettingsSection::General,
        SettingsSection::Gamepad,
        SettingsSection::Appearance,
        SettingsSection::Libraries,
        SettingsSection::Diagnostics,
        SettingsSection::About,
    ];

    fn title_key(self) -> &'static str {
        match self {
            SettingsSection::General => "section_general",
            SettingsSection::Gamepad => "section_gamepad",
            SettingsSection::Appearance => "section_appearance",
            SettingsSection::Libraries => "section_libraries",
            SettingsSection::Diagnostics => "section_diagnostics",
            SettingsSection::About => "section_about",
        }
    }

    fn shifted(self, delta: isize) -> SettingsSection {
        let index = Self::ALL.iter().position(|s| *s == self).unwrap_or(0);
        Self::ALL[(index as isize + delta).rem_euclid(Self::ALL.len() as isize) as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SettingsRow {
    Profile,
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
    RepeatSpeed,
    InvertStickX,
    InvertStickY,
    CacheLimit,
    ClearCache,
    UpdateCheck,
    SelfUpdate,
    Diagnostics,
    Version,
    Power,
    Close,
    Theme,
    Accent,
    Volume,
    Ambient,
    Onboarding,
    Rescan,
    AddGame,
    AddBrowser,
    OpenData,
    About,
    Uninstall,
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
    /// Имя нового профиля (создаётся при завершении ввода).
    NewProfile,
    /// Переименование профиля по его id.
    ProfileRename(String),
    /// Поиск по настройкам.
    SettingsSearch,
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
    /// Колонок в сетке результатов (ставит отрисовка поиска):
    /// вниз/вверх в результатах прыгают на ряд, как в сетке.
    result_cols: usize,
}

/// Экран «кто играет?»: фокус на карточке профиля или на карточке
/// «новый профиль» (индекс == числу профилей).
struct ProfilePicker {
    focus: usize,
    /// Статистика профилей, посчитанная при открытии экрана
    /// (жанры читаются из кэша арта — не каждый кадр).
    stats: Vec<crate::profiles::ProfileStats>,
}

/// Вид тоста-статуса. Рендер (draw/empty.rs::draw_toast) — тихая
/// компактная пилюля внизу справа над панелью подсказок, не баннер
/// поверх заголовков/контента/диалогов; Error — с иконкой ошибки
/// (theme.warning/danger) и более долгим показом, Info — нейтрально.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ToastKind {
    Info,
    Error,
}

/// Последний использованный ввод: подсказки и приоритет фокуса
/// следуют за ним явно — мышь не перехватывает фокус геймпада
/// незаметно, а геймпад не прячет курсор из-под мыши без причины.
#[derive(Clone, Copy, PartialEq, Eq)]
enum InputKind {
    Pad,
    Keyboard,
    Mouse,
}

/// Экраны с переходами открытия (слайд/фейд/масштаб от точки вызова).
#[derive(Clone, Copy, PartialEq, Eq)]
enum ScreenKind {
    Settings,
    Search,
    Menu,
    Game,
    Profiles,
    Onboarding,
    Dialog,
}

/// Переход открытия экрана: прогресс 0..1 за ~260 мс, панель
/// масштабируется и сдвигается от точки вызова (кнопка/карточка).
/// При reduce_motion переход мгновенный.
struct Transition {
    kind: ScreenKind,
    started: Instant,
    origin: Pos2,
}

/// Онбординг первого запуска: шаг и фокус кнопок шага.
struct Onboarding {
    step: usize,
    focus: usize,
}

/// Экран игры: действия Play / избранное / меню / назад.
struct GameScreen {
    game_id: String,
    focus: usize,
}

/// Приложение: UI-состояние и оркестрация сервисов.
/// Данные и фоновая работа живут в сервисах (см. services/mod.rs),
/// здесь — только то, что относится к экрану: фокус, ряды, диалоги,
/// анимации и ввод.
pub struct PlayDeck {
    // Сервисы и пул фоновых задач.
    lib: LibraryService,
    art: ArtService,
    scan: ScanService,
    updates: UpdateService,
    tasks: TaskPool,
    selected: usize,
    pads: Gamepads,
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
    /// Открыт экран выбора профиля «кто играет?».
    profile_picker: Option<ProfilePicker>,
    toast: Option<(String, Instant)>,
    /// Вид текущего тоста (см. ToastKind); сбрасывается в Info
    /// каждым обычным toast(), ошибка — только через toast_error().
    toast_kind: ToastKind,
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
    /// Монохромный знак для топбара (белый, красится tint-ом).
    mono_logo: Option<TextureHandle>,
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
    /// Мышь уже реально двигалась/кликала в этом запуске: до этого
    /// курсор скрыт (при старте он висит по центру экрана и не
    /// должен показываться, пока пользователь не тронул мышь).
    mouse_seen: bool,
    keyboard_repeater: DirectionRepeater,
    deadzone_repeater: DirectionRepeater,
    monitors: Vec<install::MonitorRect>,
    pending_monitor_frames: Option<u8>,
    last_sound: Instant,
    last_vibrate: Instant,
    last_mouse_move: Instant,
    hero_cache: Option<HeroCache>,
    clock_cache: Option<(i64, String, String)>,
    evict_pending: bool,
    /// Применить fullscreen нового профиля в следующем кадре.
    pending_fullscreen: Option<bool>,
    /// Кэш строк экрана диагностики (обновление раз в секунду:
    /// статистика читает жанры из файлового кэша арта).
    diagnostics_cache: Option<(Instant, Vec<String>)>,
    /// Guard единственного экземпляра; `None` в тестах. Дропается
    /// перед перезапуском после самообновления.
    instance_guard: Option<crate::single_instance::Guard>,
    /// Тяжёлая инициализация после первого кадра уже выполнена.
    deferred_done: bool,
    /// Первый кадр уже отрисован и замер старта записан в лог.
    first_frame_logged: bool,
    /// Момент прошлого кадра (стенные часы): большой разрыв =
    /// сон/пробуждение, повод перепроверить геометрию окна.
    last_frame_at: Instant,
    /// Последняя проверка запроса фокуса/геометрии.
    last_window_check: Instant,
    /// Игра, запущенная через лаунчер, за процессом которой следим.
    detached_watch: Option<DetachedWatch>,
    /// Размер кэша арта для настроек (считается при открытии).
    cache_size_bytes: u64,
    /// Тема текущего кадра (обновляется в update).
    theme: Theme,
    /// Переход открытия экрана и вуаль закрытия.
    transition: Option<Transition>,
    close_veil: Option<Instant>,
    /// Онбординг первого запуска / повторный показ из настроек.
    onboarding: Option<Onboarding>,
    /// Экран игры поверх библиотеки.
    game_screen: Option<GameScreen>,
    /// Раздел настроек и фокус на колонке разделов.
    settings_section: SettingsSection,
    settings_focus_sections: bool,
    /// Поиск по настройкам: непустой запрос фильтрует все разделы.
    settings_query: String,
    /// Последний ввод (подсказки и приоритет фокуса).
    last_input_kind: InputKind,
    /// Очередь шагов вибрации: (когда, сила, длительность мс).
    pending_vibrations: Vec<(Instant, u16, u32)>,
    /// Перезапуск амбиента после UI-звука (Windows: один канал).
    ambient_restart_at: Option<Instant>,
    /// Громкость, с которой амбиент сейчас играет.
    ambient_volume_applied: Option<f32>,
    /// Состояния сети/скана для баннера с кнопкой «повторить».
    offline: bool,
    scan_failed: bool,
    /// План полного удаления, показанный в диалоге.
    uninstall_plan: Option<crate::uninstall::UninstallPlan>,
    /// Удержание подтверждения удаления (защита от случайного).
    uninstall_hold_since: Option<Instant>,
    /// Идёт удаление: on_exit не должен пересоздавать папку данных.
    uninstalling: bool,
    /// Последний размер экрана (точки вызова переходов).
    screen_rect: Rect,
}

mod boot;
mod core;
mod dialogs;
mod draw;
mod game_screen;
mod library;
mod nav;
mod onboarding;
mod profiles_ui;
#[cfg(test)]
mod scenario_tests;
mod search;
mod services;
mod settings;
mod settings_ui;
mod transitions;
mod update;
mod util;

use dialogs::draw_power_glyph;
use draw::widgets::*;
use services::{
    ArtEvent, ArtService, LibraryService, LoadedBackdrop, ScanService, SelfUpdateState,
    UpdateService,
};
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
