//! Продуктовая логика v0.6 (этап 3): коллекции и теги, статистика
//! профиля и «Итоги года», хранилище, центр уведомлений,
//! родительский контроль, экспорт/импорт профиля.
//!
//! Всё локально и честно офлайн: данные живут в `Library`/
//! `Settings` профиля, сеть здесь не используется вовсе.

use crate::model::{
    month_start_unix, now_unix, AppNotification, Collection, Game, Library, Settings,
};
use crate::profiles::Profile;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// --- Коллекции и теги -------------------------------------------------------

/// Создать коллекцию. Пустое имя и дубли имён (без учёта
/// регистра) отклоняются: ряд с тем же именем не отличить.
pub fn create_collection(library: &mut Library, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("err_collection_name_empty".into());
    }
    if library
        .collections
        .iter()
        .any(|c| c.name.to_lowercase() == name.to_lowercase())
    {
        return Err("err_collection_exists".into());
    }
    let id = format!("col-{}-{}", now_unix(), library.collections.len());
    library.collections.push(Collection {
        id: id.clone(),
        name: name.to_string(),
        game_ids: Vec::new(),
    });
    Ok(id)
}

pub fn rename_collection(library: &mut Library, id: &str, name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("err_collection_name_empty".into());
    }
    if library
        .collections
        .iter()
        .any(|c| c.id != id && c.name.to_lowercase() == name.to_lowercase())
    {
        return Err("err_collection_exists".into());
    }
    match library.collections.iter_mut().find(|c| c.id == id) {
        Some(collection) => {
            collection.name = name.to_string();
            Ok(())
        }
        None => Err("err_collection_missing".into()),
    }
}

pub fn delete_collection(library: &mut Library, id: &str) -> bool {
    let before = library.collections.len();
    library.collections.retain(|c| c.id != id);
    library.collections.len() != before
}

/// Переключить игру в коллекции. Возвращает новое состояние
/// (true — теперь в коллекции).
pub fn toggle_in_collection(
    library: &mut Library,
    collection_id: &str,
    game_id: &str,
) -> Option<bool> {
    let collection = library
        .collections
        .iter_mut()
        .find(|c| c.id == collection_id)?;
    if let Some(pos) = collection.game_ids.iter().position(|id| id == game_id) {
        collection.game_ids.remove(pos);
        Some(false)
    } else {
        collection.game_ids.push(game_id.to_string());
        Some(true)
    }
}

#[cfg(test)]
pub fn game_in_collection(library: &Library, collection_id: &str, game_id: &str) -> bool {
    library
        .collections
        .iter()
        .find(|c| c.id == collection_id)
        .map(|c| c.game_ids.iter().any(|id| id == game_id))
        .unwrap_or(false)
}

/// Добавить тег игре (без дублей без учёта регистра).
pub fn add_tag(game: &mut Game, tag: &str) -> bool {
    let tag = tag.trim();
    if tag.is_empty()
        || game
            .tags
            .iter()
            .any(|t| t.to_lowercase() == tag.to_lowercase())
    {
        return false;
    }
    game.tags.push(tag.to_string());
    game.tags.sort_by_key(|t| t.to_lowercase());
    true
}

pub fn remove_tag(game: &mut Game, tag: &str) -> bool {
    let before = game.tags.len();
    game.tags.retain(|t| t.to_lowercase() != tag.to_lowercase());
    game.tags.len() != before
}

/// Убрать игру из всех коллекций и бэкапов (при удалении игры,
/// чтобы не оставалось висячих ссылок).
pub fn forget_game(library: &mut Library, game_id: &str) {
    for collection in &mut library.collections {
        collection.game_ids.retain(|id| id != game_id);
    }
    library.save_backups.retain(|b| b.game_id != game_id);
}

// --- Статистика профиля и итоги года ---------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProfileReport {
    pub total_games: usize,
    pub total_playtime_secs: u64,
    pub total_launches: u64,
    pub favorites: usize,
    /// Топ игр по времени: (название, секунды, запуски).
    pub top_games: Vec<(String, u64, u64)>,
    /// Часы по месяцам истории: (unix начала месяца, секунды),
    /// по возрастанию. Пусто — истории сессий ещё нет (честно).
    pub monthly: Vec<(i64, u64)>,
    /// Итоги года: (год, секунды, самая играемая игра года).
    pub yearly: Vec<(i64, u64, Option<String>)>,
    /// Достижения суммарно по играм, где источник их отдаёт.
    pub achievements_unlocked: u32,
    pub achievements_total: u32,
    pub achievements_games: usize,
}

/// Год (UTC) из unix-метки — гражданский календарь без chrono.
pub fn year_of_unix(ts: i64) -> i64 {
    // civil-from-days (Howard Hinnant), как в month_start_unix.
    let days = ts.div_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        y + 1
    } else {
        y
    }
}

pub fn profile_report(library: &Library) -> ProfileReport {
    let games: Vec<&Game> = library.games.iter().filter(|g| !g.is_app).collect();
    let mut report = ProfileReport {
        total_games: games.len(),
        ..Default::default()
    };
    let mut monthly: HashMap<i64, u64> = HashMap::new();
    let mut yearly: HashMap<i64, (u64, HashMap<String, u64>)> = HashMap::new();
    for game in &games {
        report.total_playtime_secs += game.playtime_secs;
        report.total_launches += game.launch_count;
        if game.favorite {
            report.favorites += 1;
        }
        if let (Some(done), Some(total)) = (
            game.extra.achievements_unlocked,
            game.extra.achievements_total,
        ) {
            if total > 0 {
                report.achievements_unlocked += done.min(total);
                report.achievements_total += total;
                report.achievements_games += 1;
            }
        }
        // Месячные агрегаты; если их нет, а дневная история есть
        // (данные до v0.6 без пересборки) — считаем из дней.
        if game.play_history_monthly.is_empty() {
            for (day, secs) in &game.play_history {
                *monthly.entry(month_start_unix(*day)).or_insert(0) += secs;
                let slot = yearly.entry(year_of_unix(*day)).or_default();
                slot.0 += secs;
                *slot.1.entry(game.title.clone()).or_insert(0) += secs;
            }
        } else {
            for (month, secs) in &game.play_history_monthly {
                *monthly.entry(*month).or_insert(0) += secs;
                let slot = yearly.entry(year_of_unix(*month)).or_default();
                slot.0 += secs;
                *slot.1.entry(game.title.clone()).or_insert(0) += secs;
            }
        }
    }
    let mut top: Vec<(String, u64, u64)> = games
        .iter()
        .filter(|g| g.playtime_secs > 0)
        .map(|g| (g.title.clone(), g.playtime_secs, g.launch_count))
        .collect();
    top.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    top.truncate(8);
    report.top_games = top;
    report.monthly = monthly.into_iter().collect();
    report.monthly.sort_unstable();
    // Последние 12 месяцев истории для графика.
    if report.monthly.len() > 12 {
        report.monthly = report.monthly.split_off(report.monthly.len() - 12);
    }
    report.yearly = yearly
        .into_iter()
        .map(|(year, (secs, by_game))| {
            let best = by_game
                .into_iter()
                .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
                .map(|(title, _)| title);
            (year, secs, best)
        })
        .collect();
    report.yearly.sort_unstable();
    report
}

// --- Хранилище --------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StorageReport {
    pub total_bytes: u64,
    /// Игры с известным размером, по убыванию:
    /// (id, название, байты, appid если Steam).
    pub biggest: Vec<(String, String, u64, Option<u32>)>,
    /// Сколько игр без известного размера (честно: не ноль).
    pub unknown_size: usize,
}

pub fn storage_report(library: &Library) -> StorageReport {
    let mut report = StorageReport::default();
    for game in library.games.iter().filter(|g| !g.is_app) {
        match game.size_on_disk {
            Some(bytes) if bytes > 0 => {
                report.total_bytes += bytes;
                report
                    .biggest
                    .push((game.id.clone(), game.title.clone(), bytes, game.appid));
            }
            _ => report.unknown_size += 1,
        }
    }
    report
        .biggest
        .sort_by_key(|entry| std::cmp::Reverse(entry.2));
    report
}

/// URI удаления через родной лаунчер Steam. Только для Steam-игр
/// с appid; PlayDeck сам файлы игр не удаляет.
pub fn steam_uninstall_uri(appid: u32) -> String {
    format!("steam://uninstall/{appid}")
}

// --- Центр уведомлений ------------------------------------------------------

pub const MAX_NOTIFICATIONS: usize = 100;

/// Добавить событие. Дубли по id не плодятся (повторная проверка
/// скидки/обновления не спамит центр).
pub fn push_notification(
    library: &mut Library,
    id: &str,
    kind: &str,
    title: String,
    body: String,
) -> bool {
    if library.notifications.iter().any(|n| n.id == id) {
        return false;
    }
    library.notifications.push(AppNotification {
        id: id.to_string(),
        kind: kind.to_string(),
        title,
        body,
        created_unix: now_unix(),
        read: false,
    });
    if library.notifications.len() > MAX_NOTIFICATIONS {
        let excess = library.notifications.len() - MAX_NOTIFICATIONS;
        library.notifications.drain(0..excess);
    }
    true
}

pub fn unread_notifications(library: &Library) -> usize {
    library.notifications.iter().filter(|n| !n.read).count()
}

pub fn mark_all_notifications_read(library: &mut Library) {
    for notification in &mut library.notifications {
        notification.read = true;
    }
}

// --- Родительский контроль --------------------------------------------------

/// Хэш PIN с солью приложения. Это барьер в интерфейсе, а не
/// криптографическая защита: взрослый с доступом к файлам ПК
/// может сбросить его в profiles.json (честно сказано в UI).
pub fn pin_hash(pin: &str) -> String {
    crate::sha256::sha256_hex(format!("playdeck-parental-v1:{pin}").as_bytes())
}

pub fn pin_is_valid_format(pin: &str) -> bool {
    (4..=8).contains(&pin.len()) && pin.chars().all(|c| c.is_ascii_digit())
}

pub fn pin_matches(settings: &Settings, pin: &str) -> bool {
    settings
        .parental_pin_hash
        .as_deref()
        .map(|hash| hash == pin_hash(pin))
        .unwrap_or(false)
}

pub fn parental_enabled(settings: &Settings) -> bool {
    settings.parental_pin_hash.is_some()
}

/// Лимит сессии исчерпан? `session_secs` — время с запуска
/// PlayDeck (или с последнего ввода PIN).
pub fn session_limit_reached(settings: &Settings, session_secs: u64) -> bool {
    settings.session_limit_minutes > 0 && session_secs >= settings.session_limit_minutes as u64 * 60
}

/// Предупреждение за 5 минут до лимита (один раз — решает UI).
pub fn session_limit_warning(settings: &Settings, session_secs: u64) -> bool {
    settings.session_limit_minutes > 5
        && session_secs >= (settings.session_limit_minutes as u64 - 5) * 60
        && !session_limit_reached(settings, session_secs)
}

// --- Экспорт/импорт профиля -------------------------------------------------

/// Файл экспорта одного профиля: библиотека + настройки.
/// Импорт заменяет активный профиль только после подтверждения
/// в UI; здесь — чистая сериализация и проверка формата.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProfileExport {
    pub format: String,
    pub version: u32,
    pub exported_unix: i64,
    pub name: String,
    pub color_index: u8,
    pub library: Library,
    pub settings: Settings,
}

pub const PROFILE_EXPORT_FORMAT: &str = "playdeck-profile";

pub fn export_profile(profile: &Profile) -> ProfileExport {
    ProfileExport {
        format: PROFILE_EXPORT_FORMAT.into(),
        version: 1,
        exported_unix: now_unix(),
        name: profile.name.clone(),
        color_index: profile.color_index,
        library: profile.library.clone(),
        settings: profile.settings.clone(),
    }
}

pub fn export_profile_json(profile: &Profile) -> Result<String, String> {
    serde_json::to_string_pretty(&export_profile(profile)).map_err(|e| e.to_string())
}

/// Разобрать файл экспорта. Чужие/битые файлы отклоняются с
/// понятной ошибкой, текущий профиль при этом не трогается.
pub fn parse_profile_export(text: &str) -> Result<ProfileExport, String> {
    let export: ProfileExport =
        serde_json::from_str(text).map_err(|_| "err_import_not_profile".to_string())?;
    if export.format != PROFILE_EXPORT_FORMAT {
        return Err("err_import_not_profile".into());
    }
    if export.version > 1 {
        return Err("err_import_newer".into());
    }
    Ok(export)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Source;

    fn game(appid: u32, title: &str) -> Game {
        Game::steam(appid, title.into())
    }

    #[test]
    fn collections_crud_and_multi_membership() {
        let mut lib = Library {
            games: vec![game(1, "A"), game(2, "B")],
            ..Default::default()
        };
        let c1 = create_collection(&mut lib, "Вечером").unwrap();
        let c2 = create_collection(&mut lib, "Кооп").unwrap();
        assert!(create_collection(&mut lib, "вечером").is_err());
        assert!(create_collection(&mut lib, "  ").is_err());
        assert_eq!(toggle_in_collection(&mut lib, &c1, "steam:1"), Some(true));
        assert_eq!(toggle_in_collection(&mut lib, &c2, "steam:1"), Some(true));
        assert!(game_in_collection(&lib, &c1, "steam:1"));
        assert_eq!(toggle_in_collection(&mut lib, &c1, "steam:1"), Some(false));
        assert!(rename_collection(&mut lib, &c1, "Выходные").is_ok());
        assert!(rename_collection(&mut lib, &c1, "Кооп").is_err());
        forget_game(&mut lib, "steam:1");
        assert!(!game_in_collection(&lib, &c2, "steam:1"));
        assert!(delete_collection(&mut lib, &c2));
        assert!(!delete_collection(&mut lib, &c2));
    }

    #[test]
    fn tags_dedup_case_insensitive() {
        let mut g = game(1, "A");
        assert!(add_tag(&mut g, "кооп"));
        assert!(!add_tag(&mut g, "Кооп"));
        assert!(add_tag(&mut g, "вечером"));
        assert!(remove_tag(&mut g, "КООП"));
        assert_eq!(g.tags, vec!["вечером".to_string()]);
    }

    #[test]
    fn report_monthly_yearly_and_top() {
        let mut lib = Library::default();
        let mut a = game(1, "Alpha");
        a.playtime_secs = 7200;
        a.launch_count = 3;
        // 2026-01-15 и 2026-02-15 UTC примерно.
        a.record_session(1_768_435_200, 3600);
        a.record_session(1_771_113_600, 1800);
        a.extra.achievements_unlocked = Some(9);
        a.extra.achievements_total = Some(10);
        let mut b = game(2, "Beta");
        b.playtime_secs = 3600;
        let mut app = Game::local(std::path::PathBuf::from("/x/discord.exe"));
        app.is_app = true;
        app.playtime_secs = 999_999;
        lib.games = vec![a, b, app];
        let report = profile_report(&lib);
        assert_eq!(report.total_games, 2);
        assert_eq!(report.total_playtime_secs, 10_800);
        assert_eq!(report.top_games[0].0, "Alpha");
        assert_eq!(report.monthly.len(), 2);
        assert_eq!(report.yearly.len(), 1);
        assert_eq!(report.yearly[0].0, 2026);
        assert_eq!(report.yearly[0].1, 5400);
        assert_eq!(report.yearly[0].2.as_deref(), Some("Alpha"));
        assert_eq!(report.achievements_unlocked, 9);
        assert_eq!(year_of_unix(0), 1970);
        assert_eq!(year_of_unix(1_768_435_200), 2026);
    }

    #[test]
    fn storage_and_notifications_and_pin() {
        let mut lib = Library::default();
        let mut a = game(570, "Dota");
        a.size_on_disk = Some(40_000_000_000);
        let b = game(730, "CS");
        lib.games = vec![a, b];
        let storage = storage_report(&lib);
        assert_eq!(storage.total_bytes, 40_000_000_000);
        assert_eq!(storage.unknown_size, 1);
        assert_eq!(storage.biggest[0].3, Some(570));
        assert_eq!(steam_uninstall_uri(570), "steam://uninstall/570");

        assert!(push_notification(
            &mut lib,
            "upd:1",
            "update",
            "T".into(),
            String::new()
        ));
        assert!(!push_notification(
            &mut lib,
            "upd:1",
            "update",
            "T".into(),
            String::new()
        ));
        assert_eq!(unread_notifications(&lib), 1);
        mark_all_notifications_read(&mut lib);
        assert_eq!(unread_notifications(&lib), 0);

        let mut settings = Settings::default();
        assert!(!parental_enabled(&settings));
        settings.parental_pin_hash = Some(pin_hash("1234"));
        assert!(pin_matches(&settings, "1234"));
        assert!(!pin_matches(&settings, "0000"));
        assert!(pin_is_valid_format("1234"));
        assert!(!pin_is_valid_format("12a4"));
        settings.session_limit_minutes = 60;
        assert!(!session_limit_reached(&settings, 3599));
        assert!(session_limit_reached(&settings, 3600));
        assert!(session_limit_warning(&settings, 56 * 60));
        assert_eq!(Source::Steam.as_str(), "steam");
    }

    #[test]
    fn profile_export_round_trip_and_rejects_foreign() {
        let mut profile = Profile::new("p1".into(), "Игрок".into(), 2);
        profile.library.games = vec![game(570, "Dota 2")];
        let json = export_profile_json(&profile).unwrap();
        let parsed = parse_profile_export(&json).unwrap();
        assert_eq!(parsed.name, "Игрок");
        assert_eq!(parsed.library.games.len(), 1);
        assert!(parse_profile_export("{}").is_err());
        assert!(parse_profile_export("не json").is_err());
    }
}
