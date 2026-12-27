//! Библиотека профиля и продуктовые данные (разрезано из model.rs).

use super::game::{Game, Source};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;

/// Версия схемы данных библиотеки внутри profiles.json: ведётся
/// полем `ProfilesFile::version` (отдельное поле здесь не добавляем,
/// чтобы не ломать конструкторы библиотеки в UI). v0.6: месячные
/// агрегаты истории + толерантный Source.
#[allow(dead_code)] // маркер схемы для миграций/диагностики
pub const LIBRARY_VERSION: u32 = 1;

/// Пользовательская коллекция: свой ряд библиотеки. Игра может
/// быть в нескольких коллекциях сразу.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Collection {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub game_ids: Vec<String>,
}

/// Игра вишлиста с кэшем цены Steam Store (публичный appdetails
/// без ключа). `fetched_unix` — когда цена реально обновлялась;
/// офлайн показываем кэш с этой датой, а не выдуманную цену.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WishlistItem {
    pub appid: u32,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_final: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_initial: Option<String>,
    #[serde(default)]
    pub discount_percent: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub news_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetched_unix: Option<i64>,
}

/// Бесплатная игра Epic этой недели (кэш публичного endpoint).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EpicFreeGame {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends_unix: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// Своё событие в центре уведомлений (обновление, скидка,
/// достижение, бесплатная Epic). Локально, без сервера.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AppNotification {
    pub id: String,
    /// update | discount | achievement | epic_free | info
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub created_unix: i64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read: bool,
}

/// Настройка бэкапа сейвов одной игры: папка сейвов выбрана
/// вручную, бэкапы лежат в своей папке PlayDeck с датой.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SaveBackupConfig {
    pub game_id: String,
    pub save_dir: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_backup_unix: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_backup_path: Option<PathBuf>,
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
    /// Свои коллекции (ряды) профиля.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub collections: Vec<Collection>,
    /// Вишлист Steam с кэшем цен.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wishlist: Vec<WishlistItem>,
    /// Кэш бесплатных игр Epic + когда обновлялся.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub epic_free: Vec<EpicFreeGame>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub epic_fetched_unix: Option<i64>,
    /// Центр уведомлений своих событий.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notifications: Vec<AppNotification>,
    /// Бэкапы сейвов по играм.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub save_backups: Vec<SaveBackupConfig>,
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
    /// Скан был частичным: удаления и забывание скрытий не делались.
    pub partial: bool,
}

/// Контракт результата скана источника. Различает три ситуации,
/// которые раньше сливались в `Option<Vec<Game>>` и из-за этого
/// временно недоступный диск/папка выглядели как «все игры удалены»:
///
/// - `NotFound` — источника на машине нет, библиотеку не трогаем;
/// - `Partial` — источник есть, но часть данных недоступна
///   (диск отключён, папка не читается, манифест битый): найденное
///   добавляем/обновляем, но ничего не удаляем и скрытия не забываем;
/// - `Complete` — полный список: сверка с удалениями разрешена.
#[derive(Clone, Debug)]
#[allow(dead_code)] // поля/методы — контракт для UX-этапа (apply_scan)
pub enum ScanOutcome {
    NotFound,
    Partial {
        games: Vec<Game>,
        /// Что именно недоступно (пути/причины) — для лога.
        missing: Vec<String>,
    },
    Complete(Vec<Game>),
}

#[allow(dead_code)] // контракт для UX-этапа
impl ScanOutcome {
    pub fn games(&self) -> &[Game] {
        match self {
            ScanOutcome::NotFound => &[],
            ScanOutcome::Partial { games, .. } => games,
            ScanOutcome::Complete(games) => games,
        }
    }

    pub fn is_complete(&self) -> bool {
        matches!(self, ScanOutcome::Complete(_))
    }

    pub fn is_partial(&self) -> bool {
        matches!(self, ScanOutcome::Partial { .. })
    }

    /// Источник вообще нашёлся (полностью или частично).
    pub fn found(&self) -> bool {
        !matches!(self, ScanOutcome::NotFound)
    }

    /// Совместимость со старым контрактом `Option<Vec<Game>>` для
    /// вызывающих, которые ещё не переехали на `ScanOutcome`:
    /// частичный скан превращается в `None` («не трогать»), чтобы
    /// старая сверка с удалениями не снесла игры недоступного
    /// диска. Новые игры частичного скана при этом подождут
    /// полного скана или переезда вызывающего на `reconcile_scan`.
    pub fn into_legacy_option(self) -> Option<Vec<Game>> {
        match self {
            ScanOutcome::Complete(games) => Some(games),
            ScanOutcome::Partial { missing, .. } => {
                crate::log::warn(format!(
                    "частичный скан ({}), старая сверка пропущена во избежание удалений",
                    missing.join("; ")
                ));
                None
            }
            ScanOutcome::NotFound => None,
        }
    }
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
            game.rebuild_history_aggregates();
            game.favorite = existing.favorite;
            game.trusted = existing.trusted;
            game.tags = existing.tags.clone();
            game.is_app = existing.is_app;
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
            partial: false,
        }
    }

    /// Сверка по контракту `ScanOutcome`: частичный скан только
    /// добавляет/обновляет найденное и никогда не удаляет игры и
    /// не забывает скрытия (диск мог просто отключиться); полный —
    /// обычная сверка с удалениями; `NotFound` — ничего не трогаем.
    #[allow(dead_code)] // потребитель — UX-этап (apply_scan)
    pub fn reconcile_scan(&mut self, sources: &[Source], outcome: ScanOutcome) -> ReconcileReport {
        match outcome {
            ScanOutcome::NotFound => ReconcileReport::default(),
            ScanOutcome::Complete(found) => self.reconcile_imported(sources, found),
            ScanOutcome::Partial { games, missing } => {
                crate::log::warn(format!(
                    "частичный скан {:?}: недоступно: {}; удаления пропущены",
                    sources.iter().map(|s| s.as_str()).collect::<Vec<_>>(),
                    missing.join("; ")
                ));
                let mut report = ReconcileReport {
                    partial: true,
                    ..Default::default()
                };
                for game in games {
                    if self.is_hidden(&game.id) {
                        continue;
                    }
                    let differs = match self.games.iter().find(|g| g.id == game.id) {
                        None => true,
                        Some(e) => {
                            (!e.renamed && e.title != game.title)
                                || e.size_on_disk != game.size_on_disk
                                || game.playtime_secs > e.playtime_secs
                                || (game.last_played.is_some() && game.last_played > e.last_played)
                        }
                    };
                    if self.upsert(game) {
                        report.added += 1;
                    }
                    report.changed |= differs;
                }
                report
            }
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
        for game in self.games.iter().filter(|g| !g.is_app) {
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

/// Unix начала месяца (UTC), в который попадает момент `ts`.
/// Гражданский календарь без chrono: алгоритм days-from-civil
/// (Howard Hinnant), обратный к нему.
pub fn month_start_unix(ts: i64) -> i64 {
    let days = ts.div_euclid(86_400);
    // civil-from-days
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    // days-from-civil для (year, month, 1)
    let y_adj = if month <= 2 { year - 1 } else { year };
    let era2 = y_adj.div_euclid(400);
    let yoe2 = y_adj.rem_euclid(400);
    let mp2 = if month > 2 { month - 3 } else { month + 9 };
    let doy2 = (153 * mp2 + 2) / 5;
    let doe2 = yoe2 * 365 + yoe2 / 4 - yoe2 / 100 + doy2;
    (era2 * 146_097 + doe2 - 719_468) * 86_400
}

pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
