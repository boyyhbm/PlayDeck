use crate::exe_icon;
use crate::gamepad::{
    apply_remap, bound_button, button_color, button_label, pattern_steps, sanitize_bindings,
    Capture, DirectionRepeater, Gamepads, HomeCombo, HomeWatcher, Nav, PadEvent, PadKind,
    VibratePattern, ACTIONS,
};
use crate::i18n::{tr, trf, Lang};
use crate::install;
use crate::launch::{
    launch, launch_confirmation, open_folder, system_temp_dirs, validate_web_url,
    LaunchConfirmReason, LaunchGuard, Launched,
};
use crate::model::{now_unix, Game, Source};
use crate::profiles::{avatar_color, initials};
use crate::rows::{moved_col, remembered_col, search_indices, AllSort, Row, RowKind};
use crate::sound::{self, UiSound};
use crate::tasks::TaskPool;
use chrono::{Datelike, Timelike};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Sense, Shape, Stroke,
    TextureHandle, TextureOptions, Vec2,
};
use gilrs::Button;
use std::collections::{HashMap, HashSet, VecDeque};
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
/// Дисплейный Unbounded Bold: только hero-заголовок, название на
/// экране игры и логотип. Он заметно шире и выше Inter Tight при том
/// же кегле, поэтому размер ужимается до визуально равной высоты
/// прописных — длинные названия не уезжают в многоточие раньше, чем
/// с интерфейсным шрифтом.
fn display(size: f32) -> FontId {
    FontId::new(size * 0.92, FontFamily::Name("display".into()))
}
/// Цифры часов и статистики: моноширинное семейство (Inter Tight
/// первым в нём, см. main::install_fonts). Цифры у шрифта
/// пропорциональные, но часы и статистика рисуются в полях
/// фиксированной ширины с выравниванием по краю — вёрстка не прыгает.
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
    /// Верхняя панель: 0 — поиск, 1 — все игры, 2 — профиль,
    /// 3 — настройки, 4 — питание.
    TopBar,
    /// Баннер состояния с кнопкой «повторить» (ошибка скана/сеть).
    Banner,
    /// Нижняя панель действий: все игры / + игра / + браузерная.
    Actions,
}

/// Экран «Все игры»: сетка с сортировкой и фильтром по источнику.
/// Индексы кэшируются и пересчитываются при открытии, смене
/// сортировки/фильтра и изменении библиотеки (library_revision).
struct AllGames {
    focus: usize,
    /// Фокус на чипах сортировки/фильтров (ховер мышью или
    /// вверх из первого ряда сетки); None — фокус на сетке.
    chip_focus: Option<usize>,
    sort: AllSort,
    source: Option<Source>,
    /// Фильтр коллекции (id) и тега поверх источника (v0.6).
    collection: Option<String>,
    tag: Option<String>,
    cols: usize,
    indices: Vec<usize>,
    revision: u64,
    scroll: f32,
}

/// Текстура в очереди загрузки в VRAM: бюджет загрузок на кадр
/// не даёт пачке готовых обложек/фонов уронить кадр.
enum PendingTexture {
    Cover {
        game_id: String,
        image: egui::ColorImage,
    },
    Backdrop {
        game_id: String,
        full: bool,
        frames: VecDeque<crate::images::ProcessedFrame>,
        /// Blur+яркость кадра, чьё изображение уже загружено:
        /// грузится следующим кадром, а не тем же (спайк кадра).
        half: Option<(egui::ColorImage, f32)>,
        loaded_frames: Vec<TextureHandle>,
        loaded_blurred: Vec<TextureHandle>,
        brightness: Vec<f32>,
        description: Option<String>,
        genres: Vec<String>,
    },
}

/// Пружина фокуса карточки: значение + скорость, overshoot при
/// входе в фокус. Чистая функция — покрыта тестом.
fn spring_step(value: f32, velocity: f32, target: f32, dt: f32) -> (f32, f32) {
    // Жёсткость/демпфирование: лёгкий overshoot (~8%) и
    // успокоение за ~0.35 с при 60 fps.
    let stiffness = 220.0;
    let damping = 18.0;
    let dt = dt.clamp(0.0, 0.05);
    let accel = (target - value) * stiffness - velocity * damping;
    let velocity = velocity + accel * dt;
    (value + velocity * dt, velocity)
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
    /// Общее подтверждение продуктовых действий (удаление
    /// коллекции, steam://uninstall, восстановление сейвов,
    /// импорт профиля, питание ПК).
    Confirm {
        title: String,
        subtitle: String,
        action: ConfirmAction,
    },
}

/// Действие после подтверждения в Dialog::Confirm.
#[derive(Clone, PartialEq, Eq)]
enum ConfirmAction {
    DeleteCollection(String),
    DeleteTag(String),
    SteamUninstall(u32),
    RestoreSave(String),
    ImportProfile(std::path::PathBuf),
    Power(crate::system_ctl::PowerAction),
    DeleteApp(String),
    /// Закрыть запущенную игру по «кнопке PS» (подтверждение).
    CloseGame {
        game_id: String,
        pid: u32,
        title: String,
    },
}

/// Разделы хаба «Ещё» (v0.6 продукт).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HubSection {
    Collections,
    Apps,
    Stats,
    Gallery,
    Wishlist,
    Notifications,
    Storage,
    System,
}

impl HubSection {
    const ALL: [HubSection; 8] = [
        HubSection::Collections,
        HubSection::Apps,
        HubSection::Stats,
        HubSection::Gallery,
        HubSection::Wishlist,
        HubSection::Notifications,
        HubSection::Storage,
        HubSection::System,
    ];

    fn title_key(self) -> &'static str {
        match self {
            HubSection::Collections => "hub_collections",
            HubSection::Apps => "hub_apps",
            HubSection::Stats => "hub_stats",
            HubSection::Gallery => "hub_gallery",
            HubSection::Wishlist => "hub_wishlist",
            HubSection::Notifications => "hub_notifications",
            HubSection::Storage => "hub_storage",
            HubSection::System => "hub_system",
        }
    }
}

/// Экран хаба: раздел слева, список справа, галерея — сетка.
struct Hub {
    section: HubSection,
    focus_sections: bool,
    focus: usize,
    scroll: f32,
    /// Галерея: кэш списка скриншотов при открытии раздела.
    gallery: Vec<crate::gallery::Screenshot>,
    gallery_loaded: bool,
    /// Просмотр скриншота целиком (индекс в gallery).
    gallery_view: Option<usize>,
    gallery_tex: Option<(String, TextureHandle)>,
    gallery_thumbs: HashMap<String, TextureHandle>,
}

/// Меню питания ПК: список действий + таймер выключения.
struct PowerMenu {
    focus: usize,
    /// Выбранный таймер в минутах (0 — нет) до подтверждения.
    timer_minutes: u32,
}

/// Выбор коллекции для игры из контекстного меню.
struct CollectionPicker {
    game_id: String,
    focus: usize,
}

#[derive(Clone, PartialEq, Eq)]
enum SettingsMode {
    List,
    /// Подэкран рядов библиотеки: переключатели и порядок.
    Rows,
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
    HighContrast,
    HoldMode,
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
    SwapPadAxes,
    HomeButton,
    HomeCombo,
    HomeAction,
    HideCursorPad,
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
    BackdropStyle,
    Volume,
    Ambient,
    Onboarding,
    Hub,
    Screensaver,
    LibraryRows,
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
    Collection,
    Tag,
    Wishlist,
    PinApp,
    SaveBackup,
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
    NewCollection,
    RenameCollection(String),
    AddTag(String),
    WishlistAppId,
    AppUrl,
    ParentalPin,
    ParentalUnlock,
    DiscordAppId,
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
    AllGames,
    Settings,
    Search,
    Menu,
    Game,
    Profiles,
    Onboarding,
    Dialog,
    Hub,
    Power,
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
    /// Детали достижений из локальных файлов Steam при открытии.
    achievements: Vec<crate::steam::AchievementDetail>,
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
    /// Пружины фокуса карточек: ключ "row_id:game_id" ->
    /// (значение, скорость). Чистится по видимым рядам.
    card_anim: HashMap<(u32, usize), (f32, f32)>,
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
    /// Фокус подэкрана рядов библиотеки (индекс кандидата).
    rows_focus: usize,
    rows_scroll_pending: bool,
    /// Кэш кандидатов экрана рядов: (ревизия библиотеки,
    /// конфиг рядов, кандидаты). Пересборка всех рядов каждый
    /// кадр — лишние аллокации на большой библиотеке.
    rows_candidates_cache: Option<(u64, Vec<String>, Vec<crate::rows::RowCandidate>)>,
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
    /// Наблюдатели запущенных игр: несколько одновременно,
    /// время засчитывается профилю запустившего.
    child_watcher: crate::proc_watch::ChildWatcher,
    detached_watcher: crate::proc_watch::DetachedWatcher,
    /// «Кнопка PS»: фоновый наблюдатель удержания Select+Start
    /// (Guide на Windows не отдаётся), пока запущена игра;
    /// канал исхода фонового закрытия игры. Игра, от запуска
    /// которой возврат вооружён, даже если её процесс ещё не
    /// нашёлся наблюдателем: (game_id, title, target).
    home_watcher: HomeWatcher,
    home_armed_game: Option<(String, String, Option<String>)>,
    home_close_rx: Option<(
        String,
        std::sync::mpsc::Receiver<crate::game_close::CloseOutcome>,
    )>,
    /// Восстановление окна после возврата из игры по кадрам:
    /// fullscreen(false) -> fullscreen(true) + foreground.
    /// Одним кадром нельзя: winit считает окно уже fullscreen
    /// и игнорирует повторную команду, хотя ОС вывела его
    /// в оконный режим под игрой.
    pending_return_restore: Option<u8>,
    launch_guard: LaunchGuard,
    started: Instant,
    last_input: Instant,
    last_pad_nav: Instant,
    /// Детект реального движения мыши накоплением от опоры
    /// (hover.rs): неподвижный курсор фокус не крадёт.
    mouse_tracker: MouseTracker,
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
    /// Когда выбор последний раз менялся (dwell для скриншотов фона).
    selected_since: Instant,
    clock_cache: Option<(i64, String, String)>,
    evict_pending: bool,
    /// Применить fullscreen нового профиля в следующем кадре.
    pending_fullscreen: Option<bool>,
    /// Кэш строк экрана диагностики (обновление раз в секунду:
    /// статистика читает жанры из файлового кэша арта).
    diagnostics_cache: Option<(Instant, Vec<String>)>,
    /// Профилировщик кадра (диагностика + лог медленных кадров).
    perf: crate::perf::Perf,
    /// Последняя сводка perf в лог (dev-замеры PLAYDECK_PERF).
    #[cfg(any(debug_assertions, feature = "dev-hooks"))]
    perf_log_at: Instant,
    /// Vsync не пейсит кадры (интервалы <2.6 мс подряд):
    /// активный repaint получает пол 3 мс вместо busy-loop.
    repaint_floor: bool,
    /// Сколько кадров подряд пришло быстрее 2.6 мс.
    fast_frames: u32,
    /// Текущий режим repaint: переходы пишутся в лог, режим
    /// виден в диагностике. После игры интерфейс обязан
    /// вернуться в Active (vsync), а не остаться в троттлинге.
    repaint_mode: RepaintMode,
    /// Игра только что завершилась, а окно ещё не в фокусе:
    /// watchdog возвращает foreground/fullscreen, пока фокус
    /// не вернётся (или не пройдёт окно попыток).
    return_focus_pending_since: Option<Instant>,
    /// Последняя попытка вернуть фокус после игры (троттлинг
    /// попыток, чтобы не дёргать ОС каждый кадр).
    last_focus_reclaim: Option<Instant>,
    /// Dev-замеры: кольцо perf сброшено после прогрева.
    #[cfg(any(debug_assertions, feature = "dev-hooks"))]
    perf_warmed: bool,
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
    /// Экран «Все игры» поверх библиотеки.
    all_games: Option<AllGames>,
    /// Фокус нижней панели действий (FocusZone::Actions).
    actions_focus: usize,
    /// Визуальный упор в край навигации: (dx, dy, когда).
    edge_bump: Option<(f32, f32, Instant)>,
    /// Кнопки геймпада прошлого кадра (edge-детект Confirm/Y/RB).
    prev_pad_pressed: HashSet<Button>,
    /// Последнее нажатие Confirm (двойное нажатие вместо удержания).
    last_confirm_press: Option<Instant>,
    /// Защёлка запуска (момент запуска): пока она стоит, ввод
    /// запуска игнорируется полностью — Confirm, Enter, клики.
    /// Снимается, только когда все кнопки подтверждения
    /// отпущены И запуск осел (игра найдена/завершилась или
    /// прошёл кулдаун guard). Залипший/остаточный Confirm во
    /// время анимации запуска открывал вторую игру.
    confirm_launch_latched: Option<Instant>,
    /// Причина следующего запуска для лога (какое событие).
    pending_launch_cause: &'static str,
    /// Первое нажатие подтверждения удаления в режиме "double".
    uninstall_confirm_armed: Option<Instant>,
    /// Ревизия библиотеки для кэшей поиска/«Всех игр».
    library_revision: u64,
    /// Кэш пунктов хаба (раздел, момент, пункты): пересборка
    /// из 350 игр каждый кадр не нужна, TTL 500 мс.
    hub_items_cache: Option<(HubSection, Instant, Vec<hub::HubItem>)>,
    /// Кэш результатов поиска: (запрос, ревизия, индексы).
    search_cache: Option<(String, u64, Vec<usize>)>,
    /// Последняя раскладка поиска (по вводу пользователя).
    last_search_layout_ru: Option<bool>,
    /// Кэш темы: (режим, акцент, час, высокий контраст, системная).
    theme_cache_key: Option<(String, String, u32, bool, Option<bool>)>,
    /// Кэш системной темы Windows (реестр не читаем каждый кадр).
    system_light_cache: Option<(Instant, Option<bool>)>,
    /// Час для авто-темы: chrono::Local::now() не дёргаем каждый
    /// кадр (на Windows это запрос часового пояса), раз в 30 с.
    theme_hour_cache: Option<(Instant, u32)>,
    /// Идущая фоновая очистка кэша арта.
    cache_clear_rx: Option<std::sync::mpsc::Receiver<crate::cache::PruneReport>>,
    /// Поколение кэша арта, уже учтённое UI (cache::cache_epoch).
    cache_epoch_seen: u64,
    /// Очередь загрузки текстур в VRAM (бюджет на кадр).
    texture_queue: VecDeque<PendingTexture>,
    /// Частичный скан: тихий статус в баннере (не ошибка).
    partial_scan: bool,
    /// Хаб «Ещё» поверх библиотеки (v0.6 продукт).
    hub: Option<Hub>,
    /// Меню питания ПК.
    power_menu: Option<PowerMenu>,
    /// Выбор коллекции из контекстного меню игры.
    collection_picker: Option<CollectionPicker>,
    /// Режим покоя активен (часы + слайдшоу арта).
    screensaver_active: bool,
    screensaver_since: Option<Instant>,
    /// Родительский PIN уже введён в этой сессии.
    parental_unlocked: bool,
    /// Начало сессии для лимита времени (сброс после PIN).
    session_started: Instant,
    session_warned: bool,
    session_blocked_notified: bool,
    /// Телефон-пульт LAN, если включён.
    remote_server: Option<crate::remote::RemoteServer>,
    /// Результаты фонового обновления вишлиста/Epic.
    store_rx: Option<std::sync::mpsc::Receiver<StoreUpdate>>,
    /// Стартовое обновление магазина тихое: без тостов.
    store_quiet: bool,
    /// Снимки достижений до запуска игры: game_id -> детали.
    achievement_snapshots: HashMap<String, Vec<crate::steam::AchievementDetail>>,
    /// Текстура своего фона библиотеки из галереи.
    custom_backdrop_tex: Option<(String, TextureHandle)>,
}

/// Итог фонового обновления магазина (вишлист + Epic).
struct StoreUpdate {
    wishlist: Vec<crate::model::WishlistItem>,
    epic: Option<Vec<crate::model::EpicFreeGame>>,
    errors: usize,
}

mod all_games;
mod boot;
mod core;
mod dialogs;
mod draw;
mod game_screen;
mod hover;
mod hub;
mod hub_actions;
mod hub_draw;
mod hub_items;
mod library;
mod nav;
mod onboarding;
mod profiles_ui;
#[cfg(test)]
mod scenario_tests;
mod search;
mod services;
mod settings;
mod settings_labels;
mod settings_modes;
mod settings_rows;
mod settings_ui;
mod transitions;
mod update;
mod util;

use dialogs::draw_power_glyph;
use draw::widgets::*;
use hover::MouseTracker;
use nav::RepaintMode;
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
        // Доступность: пользовательский масштаб до 150%.
        assert!((auto_ui_scale(1080.0, 1.5) - 1.5).abs() < 0.001);
    }
}

#[cfg(test)]
mod spring_tests {
    use super::spring_step;

    #[test]
    fn focus_spring_overshoots_and_settles() {
        let (mut value, mut velocity) = (0.0, 0.0);
        let mut peak = 0.0f32;
        for _ in 0..120 {
            (value, velocity) = spring_step(value, velocity, 1.0, 1.0 / 60.0);
            peak = peak.max(value);
        }
        assert!(peak > 1.02, "overshoot ожидается, пик {peak}");
        assert!((value - 1.0).abs() < 0.01, "успокоилась на {value}");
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
