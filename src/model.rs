use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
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
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Game {
    /// Stable id: "steam:<appid>", "local:<path>", "browser:<url>".
    pub id: String,
    pub title: String,
    pub source: Source,
    /// Steam appid, when source == Steam.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appid: Option<u32>,
    /// Executable / shortcut / html path, or URL for browser games.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Local cover image path (downloaded cache or user art).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<PathBuf>,
    /// Remote cover URL (Steam CDN), downloaded into the cache on import.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_url: Option<String>,
    /// Unix seconds of the last launch through PlayDeck (or Steam LastPlayed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_played: Option<i64>,
    /// Accumulated seconds played through PlayDeck (local games only for now).
    #[serde(default)]
    pub playtime_secs: u64,
    /// Сколько раз игру запускали через PlayDeck (статистика профиля).
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub launch_count: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_on_disk: Option<u64>,
    /// В избранном (ряд «Избранное»).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub favorite: bool,
    /// Название изменено пользователем: скан его не перезаписывает.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub renamed: bool,
    /// Обложка выбрана пользователем: скан/валидация арта её не трогают.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub custom_cover: bool,
    /// URI запуска (Epic launcher, steam:// для ярлыков и т.п.).
    /// Если задан, запуск идёт через него, а target — путь к exe/папке.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch_uri: Option<String>,
    /// Папка установки (для «Открыть папку»).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_dir: Option<PathBuf>,
    /// Дополнительные данные источника (достижения, облако и т.д.).
    #[serde(default, skip_serializing_if = "GameExtra::is_empty")]
    pub extra: GameExtra,
    /// История сессий по дням (unix дня, секунды) — для честных
    /// «часов за неделю» на экране игры. Ведётся с v0.4; у игр без
    /// истории экран честно говорит, что данных за неделю нет.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub play_history: Vec<(i64, u64)>,
    /// Первый запуск вручную добавленной игры подтверждён
    /// пользователем (безопасность запуска). Импортированным играм
    /// подтверждение не требуется: их принёс сам лаунчер источника.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub trusted: bool,
}

impl Game {
    pub fn steam(appid: u32, title: String) -> Self {
        Self {
            id: format!("steam:{appid}"),
            title,
            source: Source::Steam,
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
            trusted: false,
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
            trusted: false,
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
            trusted: false,
        }
    }
}

impl Game {
    /// Записать завершённую сессию в историю по дням (для экрана
    /// игры). Хранятся последние 90 дней, записи одного дня суммируются.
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
        let cutoff = day - 90 * 86_400;
        self.play_history.retain(|(d, _)| *d >= cutoff);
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
            trusted: false,
        }
    }
}

// ---------------------------------------------------------------------------
// Надёжное хранение JSON: атомарная запись + резервная копия.
//
// Запись: пишем во временный файл рядом, fsync, затем rename поверх
// основного (на Windows rename не перезаписывает — сначала уводим старый
// в .bak, потом переименовываем; окно неконсистентности минимально, а
// .bak всегда содержит предыдущую рабочую версию).
// Чтение: битый основной файл НЕ стирает данные молча — восстанавливаем
// из .bak и возвращаем предупреждение для тоста; если и бэкап битый,
// битый файл сохраняется рядом как .corrupt-<время> для ручного разбора.
// ---------------------------------------------------------------------------

fn is_zero_u64(value: &u64) -> bool {
    *value == 0
}

fn backup_path(path: &Path) -> PathBuf {
    path.with_extension("json.bak")
}

pub fn save_json_atomic<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("json.tmp{}", std::process::id()));
    {
        use std::io::Write;
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
    }
    // Предыдущая версия становится резервной копией.
    if path.exists() {
        let _ = std::fs::copy(path, backup_path(path));
    }
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(_) => {
            // Windows: rename поверх существующего файла запрещён.
            let bak = backup_path(path);
            let _ = std::fs::remove_file(&bak);
            if path.exists() {
                std::fs::rename(path, &bak)?;
            }
            std::fs::rename(&tmp, path)
        }
    }
}

/// Загрузить JSON с восстановлением из резервной копии.
/// Возвращает (значение, предупреждение для пользователя).
pub fn load_json<T: DeserializeOwned>(path: &Path) -> (Option<T>, Option<String>) {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "файл".into());
    let Ok(text) = std::fs::read_to_string(path) else {
        return (None, None); // файла ещё нет — первый запуск, это нормально
    };
    match serde_json::from_str::<T>(&text) {
        Ok(value) => (Some(value), None),
        Err(_) => {
            // Основной файл битый: пробуем резервную копию.
            if let Ok(bak_text) = std::fs::read_to_string(backup_path(path)) {
                if let Ok(value) = serde_json::from_str::<T>(&bak_text) {
                    // Восстанавливаем основной файл из бэкапа.
                    let _ = std::fs::write(path, &bak_text);
                    return (
                        Some(value),
                        Some(format!(
                            "Файл {name} был повреждён — данные восстановлены из резервной копии"
                        )),
                    );
                }
            }
            // Восстановить не удалось: не теряем битый файл молча,
            // откладываем его рядом и честно предупреждаем.
            let corrupt = path.with_extension(format!("json.corrupt-{}", now_unix()));
            let _ = std::fs::rename(path, &corrupt);
            (
                None,
                Some(format!(
                    "Файл {name} повреждён и не восстановился; копия сохранена как {}",
                    corrupt
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                )),
            )
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Library {
    pub games: Vec<Game>,
    /// Скрытые пользователем Steam-игры (id). Скрытая игра не
    /// «воскресает» при обновлении Steam; вернуть можно в настройках.
    /// Если игра удалена из Steam, запись о скрытии убирается — при
    /// повторной установке игра снова появится.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_ids: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub steam: usize,
    pub local: usize,
    pub browser: usize,
    pub epic: usize,
    pub gog: usize,
    pub xbox: usize,
    pub favorites: usize,
}

/// Итог сверки библиотеки с установленным в Steam.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReconcileReport {
    pub added: usize,
    pub removed: usize,
    pub changed: bool,
}

impl Library {
    pub fn config_dir() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("PlayDeck")
    }

    pub fn covers_dir() -> PathBuf {
        Self::config_dir().join("covers")
    }

    pub fn backdrops_dir() -> PathBuf {
        Self::config_dir().join("backdrops")
    }

    /// Insert or refresh a game, preserving PlayDeck-side stats.
    /// Returns true if it was newly added.
    pub fn upsert(&mut self, mut game: Game) -> bool {
        if let Some(existing) = self.games.iter_mut().find(|g| g.id == game.id) {
            game.last_played = existing.last_played.max(game.last_played);
            // Время в игре: максимум из нашего учёта и внешнего
            // (Steam localconfig знает суммарное время).
            game.playtime_secs = existing.playtime_secs.max(game.playtime_secs);
            game.launch_count = existing.launch_count.max(game.launch_count);
            // История сессий: объединение по дням, максимум на день.
            for (day, secs) in &existing.play_history {
                match game.play_history.iter_mut().find(|(d, _)| d == day) {
                    Some(slot) => slot.1 = slot.1.max(*secs),
                    None => game.play_history.push((*day, *secs)),
                }
            }
            game.play_history.sort_unstable();
            game.favorite = existing.favorite;
            game.trusted = existing.trusted;
            let mut extra = existing.extra.clone();
            extra.merge_from(game.extra.clone());
            game.extra = extra;
            if existing.renamed {
                game.title = existing.title.clone();
                game.renamed = true;
            }
            if existing.custom_cover {
                game.cover = existing.cover.clone();
                game.custom_cover = true;
            } else if game.cover.is_none() {
                game.cover = existing.cover.clone();
            }
            *existing = game;
            false
        } else {
            self.games.push(game);
            true
        }
    }

    pub fn is_hidden(&self, id: &str) -> bool {
        self.hidden_ids.iter().any(|h| h == id)
    }

    /// Скрыть игру (для Steam — навсегда до ручного возврата в
    /// настройках, обновление её не вернёт).
    pub fn hide(&mut self, id: &str) {
        if !self.is_hidden(id) {
            self.hidden_ids.push(id.to_string());
        }
        self.games.retain(|g| g.id != id);
    }

    /// Вернуть все скрытые игры: они подтянутся при следующем скане Steam.
    pub fn unhide_all(&mut self) -> usize {
        let n = self.hidden_ids.len();
        self.hidden_ids.clear();
        n
    }

    /// Сверка со списком установленных игр Steam:
    /// новые добавляются, удалённые из Steam убираются из PlayDeck,
    /// скрытые пользователем не воскресают. Локальные и браузерные
    /// игры не трогаются. Вызывать только когда Steam реально найден
    /// (скан вернул Some), иначе можно снести библиотеку из-за
    /// временно недоступного диска.
    #[allow(dead_code)] // обёртка для тестов и совместимости
    pub fn reconcile_steam(&mut self, found: Vec<Game>) -> ReconcileReport {
        self.reconcile_imported(&[Source::Steam], found)
    }

    /// Общая сверка для импортируемых источников (Steam, Epic, GOG,
    /// Xbox, ярлыки Steam): игры перечисленных источников, которых
    /// больше нет в скане, убираются; скрытые не воскресают, пока
    /// игра установлена; скрытие удалённой игры забывается.
    pub fn reconcile_imported(&mut self, sources: &[Source], found: Vec<Game>) -> ReconcileReport {
        let found_ids: HashSet<&str> = found.iter().map(|g| g.id.as_str()).collect();
        let before = self.games.len();
        self.games
            .retain(|g| !sources.contains(&g.source) || found_ids.contains(g.id.as_str()));
        let removed = before - self.games.len();
        // Скрытие игры, которой больше нет в источнике, забываем:
        // переустановка должна показать игру снова. Скрытия чужих
        // источников не трогаем.
        let prefixes: Vec<&str> = sources.iter().map(|s| s.id_prefix()).collect();
        self.hidden_ids.retain(|id| {
            !prefixes.iter().any(|p| id.starts_with(p)) || found_ids.contains(id.as_str())
        });

        let mut added = 0;
        let mut changed = removed > 0;
        for game in found {
            if self.is_hidden(&game.id) {
                continue;
            }
            let existing = self.games.iter().find(|g| g.id == game.id);
            let differs = match existing {
                None => true,
                Some(e) => {
                    (!e.renamed && e.title != game.title)
                        || e.size_on_disk != game.size_on_disk
                        || game.playtime_secs > e.playtime_secs
                        || (game.last_played.is_some() && game.last_played > e.last_played)
                }
            };
            if self.upsert(game) {
                added += 1;
            }
            changed |= differs;
        }
        ReconcileReport {
            added,
            removed,
            changed,
        }
    }

    /// Console order: recently played first, then alphabetically.
    pub fn sort_console(&mut self) {
        self.games.sort_by(|a, b| {
            b.last_played
                .cmp(&a.last_played)
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        });
    }

    /// Счётчики по источникам — считаются при изменениях библиотеки,
    /// а не каждый кадр.
    pub fn counts(&self) -> Counts {
        let mut counts = Counts::default();
        for game in &self.games {
            match game.source {
                Source::Steam | Source::SteamShortcut => counts.steam += 1,
                Source::Local => counts.local += 1,
                Source::Browser => counts.browser += 1,
                Source::Epic => counts.epic += 1,
                Source::Gog => counts.gog += 1,
                Source::Xbox => counts.xbox += 1,
            }
            if game.favorite {
                counts.favorites += 1;
            }
        }
        counts
    }
}

pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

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
    /// экрана (1.0 — авто). Диапазон 0.8..=1.3.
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

pub const SETTINGS_VERSION: u32 = 3;

fn default_deadzone() -> f32 {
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
            art_cache_limit_mb: default_art_cache_limit_mb(),
            theme_mode: default_theme_mode(),
            accent: default_accent(),
            sound_volume: default_volume(),
            ambient: false,
            onboarded: false,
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
        self.ui_scale = self.ui_scale.clamp(0.8, 1.3);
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upsert_preserves_stats() {
        let mut lib = Library::default();
        let mut g = Game::steam(570, "Dota 2".into());
        g.last_played = Some(100);
        g.playtime_secs = 3600;
        assert!(lib.upsert(g));
        let fresh = Game::steam(570, "Dota 2".into());
        assert!(!lib.upsert(fresh));
        assert_eq!(lib.games.len(), 1);
        assert_eq!(lib.games[0].last_played, Some(100));
        assert_eq!(lib.games[0].playtime_secs, 3600);
    }

    #[test]
    fn console_sort_recent_first() {
        let mut lib = Library::default();
        let mut a = Game::steam(1, "Alpha".into());
        a.last_played = Some(10);
        let mut b = Game::steam(2, "Beta".into());
        b.last_played = Some(99);
        lib.upsert(a);
        lib.upsert(b);
        lib.sort_console();
        assert_eq!(lib.games[0].title, "Beta");
    }

    #[test]
    fn browser_title_from_host() {
        let g = Game::browser("https://krunker.io/".into(), None);
        assert_eq!(g.title, "krunker.io");
    }

    #[test]
    fn hidden_steam_game_does_not_resurrect_and_removed_is_pruned() {
        let mut lib = Library::default();
        lib.reconcile_steam(vec![
            Game::steam(570, "Dota 2".into()),
            Game::steam(730, "CS2".into()),
        ]);
        assert_eq!(lib.games.len(), 2);
        // Пользователь скрыл Dota 2 — обновление Steam её не возвращает.
        lib.hide("steam:570");
        let report = lib.reconcile_steam(vec![
            Game::steam(570, "Dota 2".into()),
            Game::steam(730, "CS2".into()),
            Game::steam(440, "TF2".into()),
        ]);
        assert_eq!(report.added, 1);
        assert!(lib.games.iter().all(|g| g.id != "steam:570"));
        assert_eq!(lib.games.len(), 2);
        // CS2 удалили из Steam — она уходит из PlayDeck, локальные остаются.
        lib.upsert(Game::local(PathBuf::from("/games/local.exe")));
        let report = lib.reconcile_steam(vec![Game::steam(570, "Dota 2".into())]);
        assert_eq!(report.removed, 2); // CS2 и TF2
        assert_eq!(lib.games.len(), 1);
        assert_eq!(lib.games[0].source, Source::Local);
        // Dota всё ещё установлена и скрыта; после удаления из Steam
        // скрытие забывается, переустановка покажет игру.
        assert!(lib.is_hidden("steam:570"));
        lib.reconcile_steam(vec![]);
        assert!(!lib.is_hidden("steam:570"));
        lib.reconcile_steam(vec![Game::steam(570, "Dota 2".into())]);
        assert!(lib.games.iter().any(|g| g.id == "steam:570"));
    }

    #[test]
    fn atomic_save_and_backup_recovery() {
        let dir = std::env::temp_dir().join(format!("playdeck-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("library.json");

        let mut lib = Library::default();
        lib.upsert(Game::steam(570, "Dota 2".into()));
        save_json_atomic(&path, &lib).unwrap();
        lib.upsert(Game::steam(730, "CS2".into()));
        save_json_atomic(&path, &lib).unwrap();
        // Резервная копия содержит предыдущую версию (1 игра).
        assert!(backup_path(&path).exists());

        // Портим основной файл — восстанавливаемся из бэкапа с предупреждением.
        std::fs::write(&path, "{битый json").unwrap();
        let (loaded, warning) = load_json::<Library>(&path);
        let loaded = loaded.expect("восстановление из бэкапа");
        assert_eq!(loaded.games.len(), 1);
        assert!(warning.is_some());
        // Основной файл снова валиден.
        let (again, warning2) = load_json::<Library>(&path);
        assert_eq!(again.unwrap().games.len(), 1);
        assert!(warning2.is_none());

        // Битые и основной, и бэкап: данные не стираются молча,
        // битый файл откладывается, предупреждение возвращается.
        std::fs::write(&path, "мусор").unwrap();
        std::fs::write(backup_path(&path), "мусор").unwrap();
        let (loaded, warning) = load_json::<Library>(&path);
        assert!(loaded.is_none());
        assert!(warning.is_some());
        assert!(!path.exists());
        let corrupt_exists = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains("corrupt"));
        assert!(corrupt_exists);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn upsert_preserves_favorite_rename_and_custom_cover() {
        let mut lib = Library::default();
        let mut g = Game::steam(570, "Dota 2".into());
        g.favorite = true;
        g.title = "Моя Дота".into();
        g.renamed = true;
        g.cover = Some(PathBuf::from("/cfg/covers/custom_x.png"));
        g.custom_cover = true;
        lib.upsert(g);
        // Перескан Steam приносит исходное название и свой арт —
        // пользовательские правки обязаны пережить его.
        let mut fresh = Game::steam(570, "Dota 2".into());
        fresh.playtime_secs = 7200;
        lib.upsert(fresh);
        let g = &lib.games[0];
        assert!(g.favorite);
        assert_eq!(g.title, "Моя Дота");
        assert_eq!(
            g.cover.as_deref(),
            Some(std::path::Path::new("/cfg/covers/custom_x.png"))
        );
        // Время в игре из localconfig подхватывается (максимум).
        assert_eq!(g.playtime_secs, 7200);
    }

    #[test]
    fn reconcile_imported_scopes_to_source() {
        let mut lib = Library::default();
        lib.reconcile_imported(
            &[Source::Epic],
            vec![Game::imported(Source::Epic, "fortnite", "Fortnite".into())],
        );
        lib.upsert(Game::steam(570, "Dota 2".into()));
        lib.hide("epic:fortnite");
        // Перескан Epic: скрытая не воскресает, Steam не тронут.
        let report = lib.reconcile_imported(
            &[Source::Epic],
            vec![Game::imported(Source::Epic, "fortnite", "Fortnite".into())],
        );
        assert_eq!(report.added, 0);
        assert_eq!(lib.games.len(), 1);
        assert!(lib.is_hidden("epic:fortnite"));
        // Epic удалён — скрытие забыто.
        lib.reconcile_imported(&[Source::Epic], vec![]);
        assert!(!lib.is_hidden("epic:fortnite"));
        assert_eq!(lib.games.len(), 1);
    }

    #[test]
    fn settings_default_deadzone_is_reasonable() {
        assert!(Settings::default().deadzone < 0.25);
    }

    #[test]
    fn settings_from_empty_json_get_console_defaults() {
        // Первый запуск / старый файл без новых полей: всё по
        // умолчанию, как у приставки.
        let mut settings: Settings = serde_json::from_str("{}").unwrap();
        settings.migrate_and_sanitize();
        assert!(settings.fullscreen && settings.boot_animation);
        assert!(settings.sound && settings.vibration);
        assert!(!settings.reduce_motion && !settings.kiosk && !settings.autostart);
        assert_eq!(settings.language, "ru");
        assert_eq!(settings.ui_scale, 1.0);
        assert_eq!(settings.version, SETTINGS_VERSION);
    }

    #[test]
    fn settings_migration_replaces_only_untouched_old_deadzone() {
        // v0 с дефолтной мёртвой зоной 0.35 — заменяем.
        let mut old: Settings = serde_json::from_str(r#"{"version":0,"deadzone":0.35}"#).unwrap();
        old.migrate_and_sanitize();
        assert_eq!(old.deadzone, default_deadzone());
        assert_eq!(old.version, SETTINGS_VERSION);
        // Пользователь сам выставил 0.35 уже на новой схеме — не трогаем.
        let mut custom = Settings {
            deadzone: 0.35,
            ..Settings::default()
        };
        custom.migrate_and_sanitize();
        assert_eq!(custom.deadzone, 0.35);
        // И на старой схеме своё значение (не 0.35) сохраняется.
        let mut old_custom: Settings =
            serde_json::from_str(r#"{"version":0,"deadzone":0.5}"#).unwrap();
        old_custom.migrate_and_sanitize();
        assert_eq!(old_custom.deadzone, 0.5);
    }

    #[test]
    fn settings_migration_speeds_up_untouched_old_repeat() {
        // v2 с нетронутым старым дефолтом повтора 450/160 — новый темп.
        let mut old: Settings =
            serde_json::from_str(r#"{"version":2,"repeat_delay_ms":450,"repeat_interval_ms":160}"#)
                .unwrap();
        old.migrate_and_sanitize();
        assert_eq!(old.repeat_delay_ms, 350);
        assert_eq!(old.repeat_interval_ms, 120);
        // Своя пара на старой схеме сохраняется.
        let mut custom: Settings =
            serde_json::from_str(r#"{"version":2,"repeat_delay_ms":450,"repeat_interval_ms":200}"#)
                .unwrap();
        custom.migrate_and_sanitize();
        assert_eq!(custom.repeat_delay_ms, 450);
        assert_eq!(custom.repeat_interval_ms, 200);
    }

    #[test]
    fn settings_sanitize_clamps_ranges_and_language() {
        let mut settings = Settings {
            deadzone: 5.0,
            ui_scale: 0.1,
            language: "de".into(),
            ..Settings::default()
        };
        settings.migrate_and_sanitize();
        assert_eq!(settings.deadzone, 0.90);
        assert_eq!(settings.ui_scale, 0.8);
        assert_eq!(settings.language, "ru");
        let mut en = Settings {
            language: "en".into(),
            ui_scale: 9.0,
            ..Settings::default()
        };
        en.migrate_and_sanitize();
        assert_eq!(en.language, "en");
        assert_eq!(en.ui_scale, 1.3);
    }

    #[test]
    fn settings_round_trip_through_json() {
        let settings = Settings {
            fullscreen: false,
            reduce_motion: true,
            language: "en".into(),
            monitor_index: 2,
            selected_row: Some("steam".into()),
            ..Settings::default()
        };
        let text = serde_json::to_string(&settings).unwrap();
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert!(!back.fullscreen && back.reduce_motion);
        assert_eq!(back.language, "en");
        assert_eq!(back.monitor_index, 2);
        assert_eq!(back.selected_row.as_deref(), Some("steam"));
    }

    #[test]
    fn game_extra_merge_keeps_known_and_clears_update() {
        let mut extra = GameExtra {
            achievements_unlocked: Some(12),
            achievements_total: Some(40),
            update_bytes: Some(1_000),
            cloud_last_sync: Some(100),
            ..Default::default()
        };
        assert_eq!(extra.achievements_percent(), Some(30));
        // Новый скан без достижений/облака, но обновление завершено.
        extra.merge_from(GameExtra::default());
        assert_eq!(extra.achievements_unlocked, Some(12));
        assert_eq!(extra.cloud_last_sync, Some(100));
        assert_eq!(extra.update_bytes, None);
        // Свежие значения побеждают.
        extra.merge_from(GameExtra {
            achievements_unlocked: Some(13),
            ..Default::default()
        });
        assert_eq!(extra.achievements_unlocked, Some(13));
        assert_eq!(GameExtra::default().achievements_percent(), None);
    }

    #[test]
    fn settings_accessibility_defaults_and_clamps() {
        let mut settings: Settings = serde_json::from_str("{}").unwrap();
        settings.migrate_and_sanitize();
        assert_eq!(settings.repeat_delay_ms, 350);
        assert_eq!(settings.repeat_interval_ms, 120);
        assert!(!settings.invert_stick_x && !settings.invert_stick_y);
        assert_eq!(settings.art_cache_limit_mb, 1024);
        settings.repeat_delay_ms = 5;
        settings.repeat_interval_ms = 99_999;
        settings.migrate_and_sanitize();
        assert_eq!(settings.repeat_delay_ms, 120);
        assert_eq!(settings.repeat_interval_ms, 600);
    }
    #[test]
    fn play_history_weekly_is_honest_without_data() {
        let mut game = Game::steam(570, "Dota 2".into());
        // Истории нет — честное None, а не 0.
        assert_eq!(game.playtime_last_week(1_700_000_000), None);
        let now = 1_700_000_000;
        game.record_session(now, 3600);
        game.record_session(now + 60, 1800); // тот же день суммируется
        game.record_session(now - 3 * 86_400, 7200);
        game.record_session(now - 30 * 86_400, 99_999); // вне недели
        assert_eq!(game.playtime_last_week(now), Some(3600 + 1800 + 7200));
        // Нулевая сессия не создаёт историю.
        let mut fresh = Game::steam(1, "X".into());
        fresh.record_session(now, 0);
        assert_eq!(fresh.playtime_last_week(now), None);
    }

    #[test]
    fn settings_theme_volume_sanitize() {
        let mut settings: Settings =
            serde_json::from_str(r#"{"theme_mode":"neon","accent":"plaid","sound_volume":7}"#)
                .unwrap();
        settings.migrate_and_sanitize();
        assert_eq!(settings.theme_mode, "dark");
        assert_eq!(settings.accent, "blue");
        assert_eq!(settings.sound_volume, 1.0);
        assert!(!settings.onboarded && !settings.ambient);
        let mut light: Settings =
            serde_json::from_str(r#"{"theme_mode":"light","accent":"pink"}"#).unwrap();
        light.migrate_and_sanitize();
        assert_eq!(light.theme_mode, "light");
        assert_eq!(light.accent, "pink");
    }
}
