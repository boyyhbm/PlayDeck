//! Настройки профиля (разрезано из model.rs).

use serde::{Deserialize, Serialize};

/// Пользовательские настройки, `settings.json` в конфиг-папке.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    /// Версия схемы настроек (для миграций дефолтов).
    #[serde(default)]
    pub version: u32,
    /// Открываться во весь экран (по умолчанию да, как приставка).
    #[serde(default = "default_true")]
    pub fullscreen: bool,
    /// Анимация запуска с логотипом (по умолчанию включена).
    #[serde(default = "default_true")]
    pub boot_animation: bool,
    /// Мёртвая зона стиков. Честно применяется к навигации как есть,
    /// без внутреннего клампа; разумный дефолт — 0.18.
    #[serde(default = "default_deadzone")]
    pub deadzone: f32,
    /// Переназначение кнопок: действие -> имя кнопки gilrs.
    /// Пусто = стандартные назначения.
    #[serde(default)]
    pub bindings: std::collections::HashMap<String, String>,
    /// Последняя выбранная игра — фокус восстанавливается при запуске.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_game_id: Option<String>,
    /// Масштаб интерфейса: множитель поверх авто-масштаба от высоты
    /// экрана (1.0 — авто). Диапазон 0.8..=1.5 (доступность).
    #[serde(default = "default_one")]
    pub ui_scale: f32,
    /// Звуки интерфейса (синтез, без внешних файлов).
    #[serde(default = "default_true")]
    pub sound: bool,
    /// Лёгкая вибрация при смене фокуса.
    #[serde(default = "default_true")]
    pub vibration: bool,
    /// Отключить движение фона (Ken Burns и кроссфейды кадров).
    #[serde(default)]
    pub reduce_motion: bool,
    /// Язык интерфейса: "ru" или "en".
    #[serde(default = "default_language")]
    pub language: String,
    /// Автозапуск с Windows (реестр Run / autostart на Linux).
    #[serde(default)]
    pub autostart: bool,
    /// Режим «приставка»: fullscreen + автозапуск + скрытие курсора.
    #[serde(default)]
    pub kiosk: bool,
    /// Монитор для fullscreen: 0 — основной/текущий, 1.. — по списку ОС.
    #[serde(default)]
    pub monitor_index: usize,
    /// Последний выбранный ряд библиотеки (id ряда).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_row: Option<String>,
    /// Задержка перед повтором направления при удержании, мс.
    #[serde(default = "default_repeat_delay_ms")]
    pub repeat_delay_ms: u32,
    /// Интервал повтора направления при удержании, мс.
    #[serde(default = "default_repeat_interval_ms")]
    pub repeat_interval_ms: u32,
    /// Инверсия горизонтальной оси стиков навигации.
    #[serde(default)]
    pub invert_stick_x: bool,
    /// Инверсия вертикальной оси стиков навигации.
    #[serde(default)]
    pub invert_stick_y: bool,
    /// Обмен осей геймпада местами (стик и крестовина): для
    /// драйверов/Steam Input, которые отдают X как Y и наоборот
    /// (вправо листает вверх). Клавиатура не затрагивается.
    #[serde(default)]
    pub swap_pad_axes: bool,
    /// Лимит кэша арта (обложки + фоны), МБ. 0 — без лимита.
    #[serde(default = "default_art_cache_limit_mb")]
    pub art_cache_limit_mb: u64,
    /// Тема: "dark" | "light" | "auto" (по времени суток).
    #[serde(default = "default_theme_mode")]
    pub theme_mode: String,
    /// Акцентный цвет (код из theme::ACCENTS).
    #[serde(default = "default_accent")]
    pub accent: String,
    /// Громкость звуков интерфейса и амбиента, 0..=1.
    #[serde(default = "default_volume")]
    pub sound_volume: f32,
    /// Тихий синтезированный амбиент меню.
    #[serde(default)]
    pub ambient: bool,
    /// Онбординг первого запуска пройден или пропущен.
    #[serde(default)]
    pub onboarded: bool,
    /// Высококонтрастный режим (доступность, v0.6 UX-этап):
    /// чистые чёрный/белый, усиленные границы и вторичный текст.
    #[serde(default)]
    pub high_contrast: bool,
    /// Альтернатива удержаниям (доступность): "hold" — удержание
    /// Confirm открывает меню, удаление — удержанием; "double" —
    /// двойное нажатие вместо удержания; "confirm" — без удержаний,
    /// подтверждение диалогом (меню — через экран игры / M).
    #[serde(default = "default_hold_mode")]
    pub hold_mode: String,
    /// Режим покоя (скринсейвер): минут простоя, 0 — выключен.
    #[serde(default = "default_screensaver_minutes")]
    pub screensaver_minutes: u32,
    /// Родительский контроль: SHA-256 PIN (не сам PIN). Честно:
    /// это барьер от ребёнка в интерфейсе, а не защита от
    /// взрослого с доступом к файлам ПК.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parental_pin_hash: Option<String>,
    /// Лимит сессии в минутах (0 — без лимита): предупреждение
    /// и мягкая блокировка запуска новых игр до PIN/перезапуска.
    #[serde(default)]
    pub session_limit_minutes: u32,
    /// Телефон-пульт по LAN (локальный HTTP + PIN).
    #[serde(default)]
    pub remote_enabled: bool,
    /// Discord application id пользователя для Rich Presence.
    /// Пусто — Rich Presence честно выключен (свой id PlayDeck
    /// не выдумывает).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub discord_app_id: String,
    /// Стиль фона выбранной игры: "accent" — арт акцентом в
    /// верхней правой зоне с растворением краёв (дефолт, как
    /// PS5), "full" — во весь экран, "none" — без арта,
    /// спокойный фон темы.
    #[serde(default = "default_backdrop_style")]
    pub backdrop_style: String,
    /// Фон библиотеки из галереи скриншотов (путь к картинке).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_backdrop: Option<String>,
    /// Видимые ряды библиотеки: id рядов в порядке показа
    /// (встроенные — `all`/`favorites`/`steam`/…, коллекции —
    /// `collection:<id>`, жанры — `genre:<имя>`). Дефолт —
    /// только «Все игры» и «Избранное» (v0.6.3): у старых
    /// профилей поля нет, и они получают ровно два ряда, без
    /// автоматического распределения. Остальное пользователь
    /// включает сам в настройках рядов.
    #[serde(default = "crate::rows::default_library_rows")]
    pub library_rows: Vec<String>,
    /// «Кнопка PS»: удержание Guide (или Select+Start) во время
    /// игры закрывает игру и возвращает PlayDeck. По умолчанию
    /// включено, как на приставке.
    #[serde(default = "default_true")]
    pub home_button: bool,
    /// Комбинация возврата: "guide" | "select_start" |
    /// "guide_or_select_start" (дефолт: Guide, запасная
    /// Select+Start, если Guide перехватывает Windows/Steam).
    #[serde(default = "default_home_combo")]
    pub home_combo: String,
    /// Поведение при срабатывании: "close" — сразу закрыть игру
    /// (дефолт), "confirm" — вернуть PlayDeck с диалогом
    /// «Закрыть игру?».
    #[serde(default = "default_home_action")]
    pub home_action: String,
    /// Скрывать курсор мыши при подключённом геймпаде: курсор
    /// виден только пока мышь реально двигается, использование
    /// геймпада прячет его сразу. По умолчанию включено.
    #[serde(default = "default_true")]
    pub hide_cursor_with_pad: bool,
}

fn default_home_combo() -> String {
    "guide_or_select_start".into()
}

fn default_home_action() -> String {
    "close".into()
}

fn default_backdrop_style() -> String {
    "accent".into()
}

fn default_screensaver_minutes() -> u32 {
    5
}

fn default_hold_mode() -> String {
    "hold".into()
}

fn default_repeat_delay_ms() -> u32 {
    350
}

fn default_repeat_interval_ms() -> u32 {
    120
}

fn default_art_cache_limit_mb() -> u64 {
    1024
}

fn default_theme_mode() -> String {
    "dark".into()
}

fn default_accent() -> String {
    "blue".into()
}

fn default_volume() -> f32 {
    0.8
}

pub const SETTINGS_VERSION: u32 = 4;

pub(super) fn default_deadzone() -> f32 {
    0.18
}

fn default_true() -> bool {
    true
}

fn default_one() -> f32 {
    1.0
}

fn default_language() -> String {
    "ru".into()
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            fullscreen: true,
            boot_animation: true,
            deadzone: default_deadzone(),
            bindings: Default::default(),
            selected_game_id: None,
            ui_scale: 1.0,
            sound: true,
            vibration: true,
            reduce_motion: false,
            language: default_language(),
            autostart: false,
            kiosk: false,
            monitor_index: 0,
            selected_row: None,
            repeat_delay_ms: default_repeat_delay_ms(),
            repeat_interval_ms: default_repeat_interval_ms(),
            invert_stick_x: false,
            invert_stick_y: false,
            swap_pad_axes: false,
            art_cache_limit_mb: default_art_cache_limit_mb(),
            theme_mode: default_theme_mode(),
            accent: default_accent(),
            sound_volume: default_volume(),
            ambient: false,
            onboarded: false,
            high_contrast: false,
            hold_mode: default_hold_mode(),
            screensaver_minutes: default_screensaver_minutes(),
            parental_pin_hash: None,
            session_limit_minutes: 0,
            remote_enabled: false,
            discord_app_id: String::new(),
            backdrop_style: default_backdrop_style(),
            custom_backdrop: None,
            library_rows: crate::rows::default_library_rows(),
            home_button: true,
            home_combo: default_home_combo(),
            home_action: default_home_action(),
            hide_cursor_with_pad: true,
        }
    }
}

impl Settings {
    /// Миграции старых схем и приведение значений к разумным
    /// диапазонам. Чистая функция без файлового ввода — покрыта
    /// тестами; загрузка профилей только читает файл и зовёт её.
    pub fn migrate_and_sanitize(&mut self) {
        // Миграция v0 -> v1: старый дефолт мёртвой зоны 0.35 был
        // слишком большим (стик «тупил»); если пользователь его не
        // трогал, заменяем на новый разумный дефолт.
        if self.version < SETTINGS_VERSION {
            if (self.deadzone - 0.35).abs() < f32::EPSILON {
                self.deadzone = default_deadzone();
            }
            // Миграция v2 -> v3 (v0.5): старый дефолт повтора
            // навигации 450/160 ощущался вязко против PS5; если
            // пара ровно старая (пользователь не настраивал),
            // заменяем на новый темп 350/120. Свои значения не
            // трогаем.
            // Миграция v3 -> v4 (v0.6.7): возврат из игры по
            // умолчанию сразу закрывает игру, без диалога
            // подтверждения поверх игры. Один раз сбрасываем
            // «confirm» в «close»: кнопка PS должна работать
            // как на приставке; подтверждение можно включить
            // обратно в настройках.
            if self.version < 4 {
                self.home_action = default_home_action();
            }
            if self.repeat_delay_ms == 450 && self.repeat_interval_ms == 160 {
                self.repeat_delay_ms = default_repeat_delay_ms();
                self.repeat_interval_ms = default_repeat_interval_ms();
            }
            self.version = SETTINGS_VERSION;
        }
        self.deadzone = self.deadzone.clamp(0.02, 0.90);
        self.repeat_delay_ms = self.repeat_delay_ms.clamp(120, 1200);
        self.repeat_interval_ms = self.repeat_interval_ms.clamp(50, 600);
        if self.art_cache_limit_mb > 65_536 {
            self.art_cache_limit_mb = 65_536;
        }
        self.ui_scale = self.ui_scale.clamp(0.8, 1.5);
        if self.language != "en" {
            self.language = "ru".into();
        }
        if !matches!(self.theme_mode.as_str(), "dark" | "light" | "auto") {
            self.theme_mode = default_theme_mode();
        }
        if crate::theme::accent_index(&self.accent) == 0 && self.accent != "blue" {
            self.accent = default_accent();
        }
        self.sound_volume = self.sound_volume.clamp(0.0, 1.0);
        if !matches!(self.backdrop_style.as_str(), "accent" | "full" | "none") {
            self.backdrop_style = default_backdrop_style();
        }
        if !matches!(
            self.home_combo.as_str(),
            "guide" | "select_start" | "guide_or_select_start"
        ) {
            self.home_combo = default_home_combo();
        }
        if !matches!(self.home_action.as_str(), "close" | "confirm") {
            self.home_action = default_home_action();
        }
        if !matches!(self.hold_mode.as_str(), "hold" | "double" | "confirm") {
            self.hold_mode = default_hold_mode();
        }
        if self.screensaver_minutes > 120 {
            self.screensaver_minutes = 120;
        }
        if self.session_limit_minutes > 24 * 60 {
            self.session_limit_minutes = 24 * 60;
        }
        self.discord_app_id = self
            .discord_app_id
            .chars()
            .filter(|c| c.is_ascii_digit())
            .take(20)
            .collect();
        // Ряды библиотеки: дубли/мусор убрать, пустой список —
        // fallback «Все игры» (см. rows::sanitize_library_rows).
        // Отсутствующее поле старых профилей serde уже заполнил
        // дефолтом «Все игры» + «Избранное».
        self.library_rows =
            crate::rows::sanitize_library_rows(std::mem::take(&mut self.library_rows));
    }
}
