//! Игра и её источник (разрезано из model.rs).

use super::month_start_unix;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

fn is_zero_u64(value: &u64) -> bool {
    *value == 0
}

/// Источник игры. Десериализация толерантна: неизвестный вариант из
/// более новой версии PlayDeck не роняет весь файл профилей.
/// Исходная строка сохраняется в `Game::unknown_source` и пишется
/// обратно как есть (см. wire-зеркало Game), а сам `source` на
/// время жизни в старой версии становится `Local` — игра видна,
/// скан её не удаляет, откат/апгрейд данные не теряет. Отдельный
/// вариант `Unknown` не добавляем: исчерпывающие match в UI
/// сломались бы, а пользы от него не больше.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Steam,
    Local,
    Browser,
    Epic,
    Gog,
    Xbox,
    /// Не-Steam игра, добавленная в Steam (shortcuts.vdf).
    SteamShortcut,
}

impl Source {
    /// Строковое имя в JSON (`steam`, `epic`, ...).
    pub fn as_str(&self) -> &str {
        match self {
            Source::Steam => "steam",
            Source::Local => "local",
            Source::Browser => "browser",
            Source::Epic => "epic",
            Source::Gog => "gog",
            Source::Xbox => "xbox",
            Source::SteamShortcut => "steamshortcut",
        }
    }

    /// Разобрать имя из файла. `None` — источник этой версии
    /// неизвестен (файл от более нового PlayDeck).
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "steam" => Some(Source::Steam),
            "local" => Some(Source::Local),
            "browser" => Some(Source::Browser),
            "epic" => Some(Source::Epic),
            "gog" => Some(Source::Gog),
            "xbox" => Some(Source::Xbox),
            "steamshortcut" => Some(Source::SteamShortcut),
            _ => None,
        }
    }
}

impl Serialize for Source {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Source {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        // Неизвестный источник не роняет весь файл: игра временно
        // считается локальной, исходная строка живёт в
        // Game::unknown_source и вернётся в файл при сохранении.
        Ok(Source::from_name(&name).unwrap_or(Source::Local))
    }
}

impl Source {
    pub fn label(&self) -> &'static str {
        match self {
            Source::Steam => "Steam",
            Source::Local => "На компьютере",
            Source::Browser => "Браузерная",
            Source::Epic => "Epic Games",
            Source::Gog => "GOG",
            Source::Xbox => "Xbox",
            Source::SteamShortcut => "Steam · ярлык",
        }
    }

    /// Префикс id игр этого источника.
    pub fn id_prefix(&self) -> &'static str {
        match self {
            Source::Steam => "steam:",
            Source::Local => "local:",
            Source::Browser => "browser:",
            Source::Epic => "epic:",
            Source::Gog => "gog:",
            Source::Xbox => "xbox:",
            Source::SteamShortcut => "shortcut:",
        }
    }

    /// Импортируемые источники: игры приходят из внешнего скана,
    /// скрытие при удалении переживает перескан.
    pub fn is_imported(&self) -> bool {
        !matches!(self, Source::Local | Source::Browser)
    }
}

/// Дополнительные данные игры из локальных файлов источника
/// (Steam localconfig/appmanifest, манифесты Epic и т.д.).
/// Все поля необязательные: `None` честно означает «источник не
/// отдаёт это локально», а не ноль. Экран игры (этап 3) будет
/// показывать их полностью; сейчас часть видна в чипах и меню игры.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GameExtra {
    /// Открыто достижений (если источник отдаёт локально).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub achievements_unlocked: Option<u32>,
    /// Всего достижений.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub achievements_total: Option<u32>,
    /// Сколько байт осталось скачать для обновления игры.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_bytes: Option<u64>,
    /// Установка не завершена / требуется обновление (без размера).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub install_incomplete: bool,
    /// Последняя синхронизация облачных сохранений (unix).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloud_last_sync: Option<i64>,
    /// Человеческий статус облака, если источник его отдаёт.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloud_status: Option<String>,
    /// Параметры запуска строкой (для показа; Steam/Epic применяют
    /// свои сами, PlayDeck их не дублирует).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch_options: Option<String>,
    /// Аргументы прямого запуска exe (локальные/GOG/Xbox).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub launch_args: Vec<String>,
    /// Друзей онлайн в этой игре (только если локальный файл
    /// источника реально содержит такие данные).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub friends_online: Option<u32>,
    /// Заголовок последней новости игры. Локально Steam новости не
    /// хранит в читаемом виде, поэтому поле пока всегда `None`;
    /// заполнится на этапе 3, если появится честный источник.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub news_title: Option<String>,
    /// Жанры из appdetails Steam (кэш арта) — для умных рядов.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
    /// Категории Steam из appdetails (Co-op, Shared/Split Screen…)
    /// — для ряда «Вдвоём на одном экране». Пусто = неизвестно.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<String>,
}

impl GameExtra {
    pub fn is_empty(&self) -> bool {
        *self == GameExtra::default()
    }

    /// Процент достижений 0..=100, если известны оба числа.
    pub fn achievements_percent(&self) -> Option<u32> {
        match (self.achievements_unlocked, self.achievements_total) {
            (Some(done), Some(total)) if total > 0 => {
                Some((done.min(total) * 100 / total).min(100))
            }
            _ => None,
        }
    }

    /// Слияние при перескане: свежее значение побеждает, но
    /// отсутствие данных в новом скане не стирает уже известное
    /// (источник мог временно не отдать файл).
    pub fn merge_from(&mut self, fresh: GameExtra) {
        if fresh.achievements_unlocked.is_some() {
            self.achievements_unlocked = fresh.achievements_unlocked;
        }
        if fresh.achievements_total.is_some() {
            self.achievements_total = fresh.achievements_total;
        }
        // Размер обновления: свежий скан авторитетен, включая
        // «обновления больше нет» (None при завершённой установке).
        self.update_bytes = fresh.update_bytes;
        self.install_incomplete = fresh.install_incomplete;
        if fresh.cloud_last_sync.is_some() {
            self.cloud_last_sync = fresh.cloud_last_sync;
        }
        if fresh.cloud_status.is_some() {
            self.cloud_status = fresh.cloud_status;
        }
        if fresh.launch_options.is_some() {
            self.launch_options = fresh.launch_options;
        }
        if !fresh.launch_args.is_empty() {
            self.launch_args = fresh.launch_args;
        }
        if fresh.friends_online.is_some() {
            self.friends_online = fresh.friends_online;
        }
        if fresh.news_title.is_some() {
            self.news_title = fresh.news_title;
        }
        if !fresh.genres.is_empty() {
            self.genres = fresh.genres;
        }
        if !fresh.categories.is_empty() {
            self.categories = fresh.categories;
        }
    }
}

#[derive(Clone, Debug)]
pub struct Game {
    /// Stable id: "steam:<appid>", "local:<path>", "browser:<url>".
    pub id: String,
    pub title: String,
    pub source: Source,
    /// Исходное имя источника, если файл пришёл от более нового
    /// PlayDeck и эта версия его не знает. Тогда `source == Local`
    /// (игра видна и не удаляется сканом), а при сохранении в файл
    /// пишется исходная строка. В JSON отдельного поля нет.
    pub unknown_source: Option<String>,
    /// Steam appid, when source == Steam.
    pub appid: Option<u32>,
    /// Executable / shortcut / html path, or URL for browser games.
    pub target: Option<String>,
    /// Local cover image path (downloaded cache or user art).
    pub cover: Option<PathBuf>,
    /// Remote cover URL (Steam CDN), downloaded into the cache on import.
    pub cover_url: Option<String>,
    /// Unix seconds of the last launch through PlayDeck (or Steam LastPlayed).
    pub last_played: Option<i64>,
    /// Accumulated seconds played through PlayDeck (local games only for now).
    pub playtime_secs: u64,
    /// Сколько раз игру запускали через PlayDeck (статистика профиля).
    pub launch_count: u64,
    pub size_on_disk: Option<u64>,
    /// В избранном (ряд «Избранное»).
    pub favorite: bool,
    /// Название изменено пользователем: скан его не перезаписывает.
    pub renamed: bool,
    /// Обложка выбрана пользователем: скан/валидация арта её не трогают.
    pub custom_cover: bool,
    /// URI запуска (Epic launcher, steam:// для ярлыков и т.п.).
    /// Если задан, запуск идёт через него, а target — путь к exe/папке.
    pub launch_uri: Option<String>,
    /// Папка установки (для «Открыть папку»).
    pub install_dir: Option<PathBuf>,
    /// Дополнительные данные источника (достижения, облако и т.д.).
    pub extra: GameExtra,
    /// История сессий по дням (unix дня, секунды) — для честных
    /// «часов за неделю» на экране игры. Ведётся с v0.4; у игр без
    /// истории экран честно говорит, что данных за неделю нет.
    pub play_history: Vec<(i64, u64)>,
    /// Агрегаты истории по месяцам (unix начала месяца UTC, секунды):
    /// фундамент статистики «за месяц/год» без прохода по дням.
    /// Ведётся вместе с `play_history`, история не обрезается.
    pub play_history_monthly: Vec<(i64, u64)>,
    /// Первый запуск вручную добавленной игры подтверждён
    /// пользователем (безопасность запуска). Импортированным играм
    /// подтверждение не требуется: их принёс сам лаунчер источника.
    pub trusted: bool,
    /// Пользовательские теги (коллекции/фильтры «Всех игр»).
    pub tags: Vec<String>,
    /// Закреплённое приложение (Discord/OBS/ярлык), а не игра:
    /// живёт в ряду «Приложения», в игровые ряды не попадает.
    pub is_app: bool,
}

/// Wire-зеркало `Game` для serde: то же самое, но `source` — строка,
/// чтобы неизвестный источник из нового файла не ронял загрузку и
/// сохранялся обратно как есть через `Game::unknown_source`.
#[derive(Serialize, Deserialize)]
struct GameWire {
    id: String,
    title: String,
    source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    appid: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cover: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cover_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_played: Option<i64>,
    #[serde(default)]
    playtime_secs: u64,
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    launch_count: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size_on_disk: Option<u64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    favorite: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    renamed: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    custom_cover: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    launch_uri: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    install_dir: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "GameExtra::is_empty")]
    extra: GameExtra,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    play_history: Vec<(i64, u64)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    play_history_monthly: Vec<(i64, u64)>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    trusted: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tags: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    is_app: bool,
}

impl From<&Game> for GameWire {
    fn from(game: &Game) -> Self {
        Self {
            id: game.id.clone(),
            title: game.title.clone(),
            source: game
                .unknown_source
                .clone()
                .unwrap_or_else(|| game.source.as_str().to_string()),
            appid: game.appid,
            target: game.target.clone(),
            cover: game.cover.clone(),
            cover_url: game.cover_url.clone(),
            last_played: game.last_played,
            playtime_secs: game.playtime_secs,
            launch_count: game.launch_count,
            size_on_disk: game.size_on_disk,
            favorite: game.favorite,
            renamed: game.renamed,
            custom_cover: game.custom_cover,
            launch_uri: game.launch_uri.clone(),
            install_dir: game.install_dir.clone(),
            extra: game.extra.clone(),
            play_history: game.play_history.clone(),
            play_history_monthly: game.play_history_monthly.clone(),
            trusted: game.trusted,
            tags: game.tags.clone(),
            is_app: game.is_app,
        }
    }
}

impl From<GameWire> for Game {
    fn from(wire: GameWire) -> Self {
        let (source, unknown_source) = match Source::from_name(&wire.source) {
            Some(source) => (source, None),
            None => {
                crate::log::warn(format!(
                    "игра {}: неизвестный источник {:?} (файл от более нового PlayDeck?),                      временно считается локальной, исходное значение сохранено",
                    wire.id, wire.source
                ));
                (Source::Local, Some(wire.source))
            }
        };
        Self {
            id: wire.id,
            title: wire.title,
            source,
            unknown_source,
            appid: wire.appid,
            target: wire.target,
            cover: wire.cover,
            cover_url: wire.cover_url,
            last_played: wire.last_played,
            playtime_secs: wire.playtime_secs,
            launch_count: wire.launch_count,
            size_on_disk: wire.size_on_disk,
            favorite: wire.favorite,
            renamed: wire.renamed,
            custom_cover: wire.custom_cover,
            launch_uri: wire.launch_uri,
            install_dir: wire.install_dir,
            extra: wire.extra,
            play_history: wire.play_history,
            play_history_monthly: wire.play_history_monthly,
            trusted: wire.trusted,
            tags: wire.tags,
            is_app: wire.is_app,
        }
    }
}

impl Serialize for Game {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        GameWire::from(self).serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Game {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(GameWire::deserialize(deserializer)?.into())
    }
}

impl Game {
    pub fn steam(appid: u32, title: String) -> Self {
        Self {
            id: format!("steam:{appid}"),
            title,
            source: Source::Steam,
            unknown_source: None,
            appid: Some(appid),
            target: None,
            cover: None,
            cover_url: Some(format!(
                "https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/library_600x900.jpg"
            )),
            last_played: None,
            playtime_secs: 0,
            launch_count: 0,
            size_on_disk: None,
            favorite: false,
            renamed: false,
            custom_cover: false,
            launch_uri: None,
            install_dir: None,
            extra: GameExtra::default(),
            play_history: Vec::new(),
            play_history_monthly: Vec::new(),
            trusted: false,
            tags: Vec::new(),
            is_app: false,
        }
    }

    pub fn local(path: PathBuf) -> Self {
        let title = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Игра".into());
        Self {
            id: format!("local:{}", path.display()),
            title,
            source: Source::Local,
            unknown_source: None,
            appid: None,
            target: Some(path.display().to_string()),
            cover: None,
            cover_url: None,
            last_played: None,
            playtime_secs: 0,
            launch_count: 0,
            size_on_disk: None,
            favorite: false,
            renamed: false,
            custom_cover: false,
            launch_uri: None,
            install_dir: None,
            extra: GameExtra::default(),
            play_history: Vec::new(),
            play_history_monthly: Vec::new(),
            trusted: false,
            tags: Vec::new(),
            is_app: false,
        }
    }

    pub fn browser(url: String, title: Option<String>) -> Self {
        let title = title.unwrap_or_else(|| {
            url.trim_start_matches("https://")
                .trim_start_matches("http://")
                .split('/')
                .next()
                .unwrap_or("Браузерная игра")
                .to_string()
        });
        Self {
            id: format!("browser:{url}"),
            title,
            source: Source::Browser,
            unknown_source: None,
            appid: None,
            target: Some(url),
            cover: None,
            cover_url: None,
            last_played: None,
            playtime_secs: 0,
            launch_count: 0,
            size_on_disk: None,
            favorite: false,
            renamed: false,
            custom_cover: false,
            launch_uri: None,
            install_dir: None,
            extra: GameExtra::default(),
            play_history: Vec::new(),
            play_history_monthly: Vec::new(),
            trusted: false,
            tags: Vec::new(),
            is_app: false,
        }
    }
}

impl Game {
    /// Записать завершённую сессию в историю по дням (для экрана
    /// игры и статистики). История хранится целиком, без обрезки
    /// по возрасту: запись дня — пара чисел, годы истории весят
    /// меньше одной обложки, а «сколько играл год назад» — честный
    /// вопрос статистики. Параллельно ведётся месячный агрегат.
    pub fn record_session(&mut self, now: i64, secs: u64) {
        if secs == 0 {
            return;
        }
        let day = now.div_euclid(86_400) * 86_400;
        match self.play_history.iter_mut().find(|(d, _)| *d == day) {
            Some(slot) => slot.1 += secs,
            None => self.play_history.push((day, secs)),
        }
        self.play_history.sort_unstable();
        let month = month_start_unix(now);
        match self
            .play_history_monthly
            .iter_mut()
            .find(|(m, _)| *m == month)
        {
            Some(slot) => slot.1 += secs,
            None => self.play_history_monthly.push((month, secs)),
        }
        self.play_history_monthly.sort_unstable();
    }

    /// Пересобрать месячные агрегаты из дневной истории, если их
    /// нет (данные до v0.6) или они разошлись с днями. Возвращает
    /// `true`, если что-то изменилось (стоит сохранить).
    pub fn rebuild_history_aggregates(&mut self) -> bool {
        let mut monthly: Vec<(i64, u64)> = Vec::new();
        for (day, secs) in &self.play_history {
            let month = month_start_unix(*day);
            match monthly.iter_mut().find(|(m, _)| *m == month) {
                Some(slot) => slot.1 += secs,
                None => monthly.push((month, *secs)),
            }
        }
        monthly.sort_unstable();
        if monthly == self.play_history_monthly {
            false
        } else {
            self.play_history_monthly = monthly;
            true
        }
    }

    /// Секунды истории в полуинтервале `[from, to)` по дням.
    #[allow(dead_code)] // потребитель — статистика UX-этапа
    pub fn playtime_between(&self, from: i64, to: i64) -> u64 {
        self.play_history
            .iter()
            .filter(|(day, _)| *day >= from && *day < to)
            .map(|(_, secs)| *secs)
            .sum()
    }

    /// Вся история суммарно (может быть меньше `playtime_secs`:
    /// тот включает время источника до учёта PlayDeck).
    #[allow(dead_code)] // потребитель — статистика UX-этапа
    pub fn total_history_secs(&self) -> u64 {
        self.play_history.iter().map(|(_, secs)| *secs).sum()
    }

    /// Секунды за последние 7 дней по истории сессий. `None` —
    /// истории нет вообще (учёт начался в v0.4): экран игры честно
    /// показывает отсутствие данных, а не выдуманный ноль из
    /// суммарного времени источника.
    pub fn playtime_last_week(&self, now: i64) -> Option<u64> {
        if self.play_history.is_empty() {
            return None;
        }
        let cutoff = now - 7 * 86_400;
        Some(
            self.play_history
                .iter()
                .filter(|(day, _)| *day >= cutoff - 86_400)
                .map(|(_, secs)| *secs)
                .sum(),
        )
    }
}

impl Game {
    /// Игра из внешнего импортёра (Epic/GOG/Xbox/ярлык Steam).
    pub fn imported(source: Source, key: &str, title: String) -> Self {
        Self {
            id: format!("{}{key}", source.id_prefix()),
            title,
            source,
            unknown_source: None,
            appid: None,
            target: None,
            cover: None,
            cover_url: None,
            last_played: None,
            playtime_secs: 0,
            launch_count: 0,
            size_on_disk: None,
            favorite: false,
            renamed: false,
            custom_cover: false,
            launch_uri: None,
            install_dir: None,
            extra: GameExtra::default(),
            play_history: Vec::new(),
            play_history_monthly: Vec::new(),
            trusted: false,
            tags: Vec::new(),
            is_app: false,
        }
    }
}
