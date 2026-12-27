//! Профили пользователей: у каждого своя библиотека (игры,
//! избранное, скрытые), свои настройки и своя статистика.
//!
//! Хранение — один файл `profiles.json` в папке данных, запись
//! атомарная с резервной копией (как раньше library/settings).
//! Миграция с v0.3: если `profiles.json` ещё нет, а `library.json`
//! и/или `settings.json` есть, они становятся профилем по умолчанию
//! без потери данных; старые файлы не удаляются и остаются как
//! снимок до миграции (откат на v0.3 продолжит с ними работать,
//! но новые изменения после миграции в них уже не попадут).
//!
//! Аватар — генеративный: цвет из палитры + инициалы имени,
//! без внешних файлов и загрузок.

use crate::model::{load_json, now_unix, save_json_atomic, Game, Library, Settings};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const PROFILES_VERSION: u32 = 1;
/// Имя профиля, в который мигрируют данные v0.3.
pub const DEFAULT_PROFILE_NAME: &str = "Игрок 1";
/// Максимум профилей: экран выбора — ряд карточек, не список.
pub const MAX_PROFILES: usize = 8;

/// Палитра аватаров (RGB). Индекс хранится в профиле.
pub const AVATAR_COLORS: [(u8, u8, u8); 8] = [
    (64, 156, 255),  // синий
    (196, 110, 255), // фиолетовый
    (255, 140, 66),  // оранжевый
    (52, 224, 196),  // бирюзовый
    (255, 196, 64),  // жёлтый
    (255, 92, 168),  // розовый
    (96, 220, 110),  // зелёный
    (255, 92, 92),   // красный
];

pub fn avatar_color(index: u8) -> (u8, u8, u8) {
    AVATAR_COLORS[index as usize % AVATAR_COLORS.len()]
}

/// Инициалы для аватара: первые буквы первых двух слов имени,
/// в верхнем регистре. Пустое имя — «?».
pub fn initials(name: &str) -> String {
    let letters: Vec<char> = name
        .split_whitespace()
        .filter_map(|word| word.chars().next())
        .take(2)
        .collect();
    if letters.is_empty() {
        return "?".to_string();
    }
    letters.iter().collect::<String>().to_uppercase()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Profile {
    /// Стабильный id: `profile-<unix>-<n>`, не зависит от имени.
    pub id: String,
    pub name: String,
    /// Индекс цвета аватара в AVATAR_COLORS.
    #[serde(default)]
    pub color_index: u8,
    #[serde(default)]
    pub created_unix: i64,
    /// Последний раз профиль был активным (для сортировки/статистики).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_active_unix: Option<i64>,
    pub library: Library,
    pub settings: Settings,
}

impl Profile {
    pub fn new(id: String, name: String, color_index: u8) -> Self {
        Self {
            id,
            name,
            color_index,
            created_unix: now_unix(),
            last_active_unix: None,
            library: Library::default(),
            settings: Settings::default(),
        }
    }
}

/// Статистика профиля для экрана выбора и настроек.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProfileStats {
    pub games: usize,
    pub favorites: usize,
    pub total_playtime_secs: u64,
    pub total_launches: u64,
    /// Любимый жанр по известным жанрам игр (кэш Steam-арта),
    /// взвешенный временем в игре. `None`, пока жанры неизвестны.
    pub favorite_genre: Option<String>,
    /// Последний запуск любой игры профиля (честный фолбэк
    /// «последней активности», если профиль ещё не переключали).
    pub last_played: Option<i64>,
}

impl ProfileStats {
    pub fn hours(&self) -> f64 {
        self.total_playtime_secs as f64 / 3600.0
    }
}

/// Посчитать статистику. Жанры берутся через замыкание, чтобы
/// функция была чистой и тестировалась без файлового кэша:
/// в приложении это `backdrop::cached_genres(appid)`.
pub fn profile_stats(library: &Library, genres_of: impl Fn(&Game) -> Vec<String>) -> ProfileStats {
    let mut stats = ProfileStats {
        games: library.games.len(),
        ..ProfileStats::default()
    };
    // Вес жанра: время в игре + небольшой базовый вес, чтобы жанр
    // был определён и у игр, в которые ещё не играли через PlayDeck.
    let mut genre_weight: HashMap<String, u64> = HashMap::new();
    for game in &library.games {
        if game.favorite {
            stats.favorites += 1;
        }
        stats.total_playtime_secs += game.playtime_secs;
        stats.last_played = stats.last_played.max(game.last_played);
        stats.total_launches += game.launch_count;
        for genre in genres_of(game) {
            *genre_weight.entry(genre).or_insert(0) += game.playtime_secs + 60;
        }
    }
    stats.favorite_genre = genre_weight
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
        .map(|(genre, _)| genre);
    stats
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProfilesFile {
    #[serde(default)]
    pub version: u32,
    pub active_id: String,
    pub profiles: Vec<Profile>,
    /// Временные профили (тесты/сценарии): save() ничего не пишет,
    /// чтобы сценарные тесты не трогали настоящие данные.
    #[serde(skip)]
    pub ephemeral: bool,
}

impl ProfilesFile {
    pub fn file_path() -> PathBuf {
        Library::config_dir().join("profiles.json")
    }

    fn legacy_library_path(dir: &Path) -> PathBuf {
        dir.join("library.json")
    }

    fn legacy_settings_path(dir: &Path) -> PathBuf {
        dir.join("settings.json")
    }

    /// Собрать профили из данных v0.3 (или пустые для первого
    /// запуска). Чистая функция от уже загруженных значений.
    pub fn migrate_legacy(library: Library, settings: Settings) -> Self {
        let mut profile = Profile::new(
            "profile-default".to_string(),
            DEFAULT_PROFILE_NAME.to_string(),
            0,
        );
        profile.library = library;
        profile.settings = settings;
        Self {
            version: PROFILES_VERSION,
            active_id: profile.id.clone(),
            profiles: vec![profile],
            ephemeral: false,
        }
    }

    /// Загрузить профили из папки данных, при необходимости
    /// мигрировав library.json/settings.json v0.3 в профиль по
    /// умолчанию и сразу сохранив profiles.json. Возвращает
    /// (профили, предупреждение для тоста).
    pub fn load_from(dir: &Path) -> (Self, Option<String>) {
        let path = dir.join("profiles.json");
        let (loaded, warning) = load_json::<ProfilesFile>(&path);
        if let Some(mut file) = loaded {
            file.sanitize();
            return (file, warning);
        }
        // profiles.json нет (или он битый и не восстановился —
        // предупреждение уже есть): мигрируем наследие v0.3.
        let (library, library_warning) = load_json::<Library>(&Self::legacy_library_path(dir));
        let (settings, settings_warning) = load_json::<Settings>(&Self::legacy_settings_path(dir));
        let had_legacy = library.is_some() || settings.is_some();
        let mut settings = settings.unwrap_or_default();
        settings.migrate_and_sanitize();
        if had_legacy {
            // Пользователь v0.3 уже пользуется PlayDeck: онбординг
            // первого запуска ему не показываем (можно из настроек).
            settings.onboarded = true;
        }
        let file = Self::migrate_legacy(library.unwrap_or_default(), settings);
        if had_legacy {
            crate::log::info(
                "миграция v0.3: library.json/settings.json стали профилем по умолчанию",
            );
        }
        if let Err(e) = save_json_atomic(&path, &file) {
            crate::log::error(format!("не удалось сохранить profiles.json: {e}"));
        }
        (file, warning.or(library_warning).or(settings_warning))
    }

    pub fn load_with_warning() -> (Self, Option<String>) {
        Self::load_from(&Library::config_dir())
    }

    /// Настройки активного профиля без миграции и без записи —
    /// для main.rs, которому fullscreen нужен до создания окна.
    /// Если profiles.json ещё нет, читаются настройки v0.3.
    pub fn peek_active_settings() -> Settings {
        // Только чтение и разбор, без load_json: восстановление из
        // бэкапа и предупреждения — дело полноценной загрузки в
        // приложении, здесь нельзя трогать файлы до неё.
        let dir = Library::config_dir();
        if let Ok(text) = std::fs::read_to_string(dir.join("profiles.json")) {
            if let Ok(file) = serde_json::from_str::<ProfilesFile>(&text) {
                let mut settings = file
                    .profiles
                    .iter()
                    .find(|p| p.id == file.active_id)
                    .or_else(|| file.profiles.first())
                    .map(|p| p.settings.clone())
                    .unwrap_or_default();
                settings.migrate_and_sanitize();
                return settings;
            }
        }
        if let Ok(text) = std::fs::read_to_string(Self::legacy_settings_path(&dir)) {
            if let Ok(mut settings) = serde_json::from_str::<Settings>(&text) {
                settings.migrate_and_sanitize();
                return settings;
            }
        }
        Settings::default()
    }

    /// Профили только в памяти (сценарные тесты навигации).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn in_memory(library: Library, settings: Settings) -> Self {
        let mut file = Self::migrate_legacy(library, settings);
        file.ephemeral = true;
        file
    }

    /// Сохранить; ошибка логируется здесь и возвращается
    /// вызывающему, чтобы UI мог показать её, а не глотать молча.
    pub fn save(&self) -> Result<(), String> {
        if self.ephemeral {
            return Ok(());
        }
        save_json_atomic(&Self::file_path(), self).map_err(|e| {
            crate::log::error(format!("не удалось сохранить профили: {e}"));
            e.to_string()
        })
    }

    /// Привести загруженный файл к инвариантам: хотя бы один
    /// профиль, active_id указывает на существующий, настройки
    /// каждого профиля санитизированы, цвета в диапазоне палитры.
    pub fn sanitize(&mut self) {
        if self.profiles.is_empty() {
            *self = Self::migrate_legacy(Library::default(), Settings::default());
            return;
        }
        self.profiles.truncate(MAX_PROFILES);
        for profile in &mut self.profiles {
            profile.color_index %= AVATAR_COLORS.len() as u8;
            if profile.name.trim().is_empty() {
                profile.name = DEFAULT_PROFILE_NAME.to_string();
            }
            profile.settings.migrate_and_sanitize();
        }
        if !self.profiles.iter().any(|p| p.id == self.active_id) {
            self.active_id = self.profiles[0].id.clone();
        }
        self.version = PROFILES_VERSION;
    }

    pub fn active(&self) -> &Profile {
        self.profiles
            .iter()
            .find(|p| p.id == self.active_id)
            .unwrap_or(&self.profiles[0])
    }

    pub fn active_mut(&mut self) -> &mut Profile {
        let index = self
            .profiles
            .iter()
            .position(|p| p.id == self.active_id)
            .unwrap_or(0);
        &mut self.profiles[index]
    }

    /// Переключить активный профиль. `false`, если такого нет.
    pub fn switch_to(&mut self, id: &str) -> bool {
        if !self.profiles.iter().any(|p| p.id == id) {
            return false;
        }
        self.active_id = id.to_string();
        self.active_mut().last_active_unix = Some(now_unix());
        true
    }

    /// Создать профиль с уникальным id и следующим свободным цветом.
    /// `None`, если достигнут лимит MAX_PROFILES.
    pub fn create(&mut self, name: &str) -> Option<String> {
        if self.profiles.len() >= MAX_PROFILES {
            return None;
        }
        let name = name.trim();
        let name = if name.is_empty() {
            format!("Игрок {}", self.profiles.len() + 1)
        } else {
            name.to_string()
        };
        let mut n = self.profiles.len() + 1;
        let id = loop {
            let candidate = format!("profile-{}-{n}", now_unix());
            if !self.profiles.iter().any(|p| p.id == candidate) {
                break candidate;
            }
            n += 1;
        };
        let color_index = (self.profiles.len() % AVATAR_COLORS.len()) as u8;
        self.profiles
            .push(Profile::new(id.clone(), name, color_index));
        Some(id)
    }

    pub fn rename(&mut self, id: &str, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() {
            return false;
        }
        match self.profiles.iter_mut().find(|p| p.id == id) {
            Some(profile) => {
                profile.name = name.to_string();
                true
            }
            None => false,
        }
    }

    pub fn cycle_color(&mut self, id: &str, delta: i32) -> bool {
        match self.profiles.iter_mut().find(|p| p.id == id) {
            Some(profile) => {
                let len = AVATAR_COLORS.len() as i32;
                profile.color_index = (profile.color_index as i32 + delta).rem_euclid(len) as u8;
                true
            }
            None => false,
        }
    }

    /// Удалить профиль. Нельзя удалить последний и активный —
    /// сначала переключись на другой.
    pub fn delete(&mut self, id: &str) -> bool {
        if self.profiles.len() <= 1 || self.active_id == id {
            return false;
        }
        let before = self.profiles.len();
        self.profiles.retain(|p| p.id != id);
        self.profiles.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Source;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "playdeck-profiles-test-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn migration_preserves_library_settings_and_favorites() {
        let dir = temp_dir("migrate");
        // Данные v0.3: библиотека с избранным/скрытым и настройки.
        let mut library = Library::default();
        let mut game = Game::steam(570, "Dota 2".into());
        game.favorite = true;
        game.playtime_secs = 7200;
        game.launch_count = 12;
        library.upsert(game);
        library.hide("steam:730");
        save_json_atomic(&dir.join("library.json"), &library).unwrap();
        let settings = Settings {
            fullscreen: false,
            language: "en".into(),
            deadzone: 0.25,
            ..Settings::default()
        };
        save_json_atomic(&dir.join("settings.json"), &settings).unwrap();

        let (file, warning) = ProfilesFile::load_from(&dir);
        assert!(warning.is_none());
        assert_eq!(file.profiles.len(), 1);
        let profile = file.active();
        assert_eq!(profile.name, DEFAULT_PROFILE_NAME);
        assert_eq!(profile.library.games.len(), 1);
        assert!(profile.library.games[0].favorite);
        assert_eq!(profile.library.games[0].playtime_secs, 7200);
        assert_eq!(profile.library.games[0].launch_count, 12);
        assert!(profile.library.is_hidden("steam:730"));
        assert!(!profile.settings.fullscreen);
        assert_eq!(profile.settings.language, "en");
        assert_eq!(profile.settings.deadzone, 0.25);
        // profiles.json создан, наследие не удалено.
        assert!(dir.join("profiles.json").exists());
        assert!(dir.join("library.json").exists());

        // Повторная загрузка берёт profiles.json, а не наследие:
        // правка наследия после миграции не воскресает.
        let mut legacy = Library::default();
        legacy.upsert(Game::steam(440, "TF2".into()));
        save_json_atomic(&dir.join("library.json"), &legacy).unwrap();
        let (again, _) = ProfilesFile::load_from(&dir);
        assert_eq!(again.active().library.games.len(), 1);
        assert_eq!(again.active().library.games[0].title, "Dota 2");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn first_launch_without_legacy_gets_default_profile() {
        let dir = temp_dir("fresh");
        let (file, warning) = ProfilesFile::load_from(&dir);
        assert!(warning.is_none());
        assert_eq!(file.profiles.len(), 1);
        assert!(file.active().library.games.is_empty());
        assert!(file.active().settings.fullscreen);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn profiles_are_isolated_and_switchable() {
        let mut file = ProfilesFile::migrate_legacy(Library::default(), Settings::default());
        file.active_mut()
            .library
            .upsert(Game::steam(570, "Dota 2".into()));
        let second = file.create("Аня").expect("create");
        assert!(file.switch_to(&second));
        // У второго профиля своя пустая библиотека и свои настройки.
        assert!(file.active().library.games.is_empty());
        file.active_mut().settings.language = "en".into();
        file.active_mut().library.upsert(Game::imported(
            Source::Epic,
            "fortnite",
            "Fortnite".into(),
        ));
        // Возврат к первому: его данные не тронуты.
        let first = file.profiles[0].id.clone();
        assert!(file.switch_to(&first));
        assert_eq!(file.active().library.games.len(), 1);
        assert_eq!(file.active().settings.language, "ru");
        // Несуществующий профиль не переключает.
        assert!(!file.switch_to("profile-nope"));
        assert_eq!(file.active().id, first);
    }

    #[test]
    fn create_rename_color_delete_rules() {
        let mut file = ProfilesFile::migrate_legacy(Library::default(), Settings::default());
        // Активный и последний профиль удалить нельзя.
        let only = file.active().id.clone();
        assert!(!file.delete(&only));
        let second = file.create("  ").expect("create with fallback name");
        assert_eq!(file.profiles[1].name, "Игрок 2");
        assert!(file.rename(&second, "  Борис  "));
        assert_eq!(file.profiles[1].name, "Борис");
        assert!(!file.rename(&second, "   "));
        let before = file.profiles[1].color_index;
        assert!(file.cycle_color(&second, 1));
        assert_eq!(
            file.profiles[1].color_index,
            (before + 1) % AVATAR_COLORS.len() as u8
        );
        assert!(file.cycle_color(&second, -1));
        assert_eq!(file.profiles[1].color_index, before);
        // Неактивный удаляется, активный — нет.
        assert!(file.delete(&second));
        assert_eq!(file.profiles.len(), 1);
        // Лимит профилей.
        for _ in 0..MAX_PROFILES {
            let _ = file.create("x");
        }
        assert_eq!(file.profiles.len(), MAX_PROFILES);
        assert!(file.create("лишний").is_none());
    }

    #[test]
    fn sanitize_fixes_active_and_colors() {
        let mut file = ProfilesFile::migrate_legacy(Library::default(), Settings::default());
        file.active_id = "profile-ghost".into();
        file.profiles[0].color_index = 250;
        file.profiles[0].name = "  ".into();
        file.sanitize();
        assert_eq!(file.active_id, file.profiles[0].id);
        assert!((file.profiles[0].color_index as usize) < AVATAR_COLORS.len());
        assert_eq!(file.profiles[0].name, DEFAULT_PROFILE_NAME);
    }

    #[test]
    fn initials_and_stats() {
        assert_eq!(initials("Борис Волков"), "БВ");
        assert_eq!(initials("anna"), "A");
        assert_eq!(initials("  "), "?");
        assert_eq!(initials("Игрок 1"), "И1");

        let mut library = Library::default();
        let mut a = Game::steam(570, "Dota 2".into());
        a.favorite = true;
        a.playtime_secs = 3600 * 10;
        a.launch_count = 5;
        let mut b = Game::steam(730, "CS2".into());
        b.playtime_secs = 3600;
        b.launch_count = 2;
        library.upsert(a);
        library.upsert(b);
        let stats = profile_stats(&library, |game| match game.appid {
            Some(570) => vec!["MOBA".to_string(), "Экшен".to_string()],
            Some(730) => vec!["Экшен".to_string()],
            _ => Vec::new(),
        });
        assert_eq!(stats.games, 2);
        assert_eq!(stats.favorites, 1);
        assert_eq!(stats.total_launches, 7);
        assert!((stats.hours() - 11.0).abs() < 0.01);
        // Экшен: 10ч+1ч против MOBA 10ч — любимый жанр Экшен.
        assert_eq!(stats.favorite_genre.as_deref(), Some("Экшен"));
        // Без известных жанров — честное None.
        let stats = profile_stats(&library, |_| Vec::new());
        assert_eq!(stats.favorite_genre, None);
    }
}
