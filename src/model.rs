use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Steam,
    Local,
    Browser,
}

impl Source {
    pub fn label(&self) -> &'static str {
        match self {
            Source::Steam => "Steam",
            Source::Local => "На компьютере",
            Source::Browser => "Браузерная",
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_on_disk: Option<u64>,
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
            size_on_disk: None,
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
            size_on_disk: None,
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
            size_on_disk: None,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Library {
    pub games: Vec<Game>,
}

impl Library {
    pub fn config_dir() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("PlayDeck")
    }

    pub fn file_path() -> PathBuf {
        Self::config_dir().join("library.json")
    }

    pub fn covers_dir() -> PathBuf {
        Self::config_dir().join("covers")
    }

    pub fn backdrops_dir() -> PathBuf {
        Self::config_dir().join("backdrops")
    }

    pub fn load() -> Self {
        let path = Self::file_path();
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) {
        let dir = Self::config_dir();
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::file_path(), text);
        }
    }

    /// Insert or refresh a game, preserving PlayDeck-side stats.
    /// Returns true if it was newly added.
    pub fn upsert(&mut self, mut game: Game) -> bool {
        if let Some(existing) = self.games.iter_mut().find(|g| g.id == game.id) {
            game.last_played = existing.last_played.max(game.last_played);
            game.playtime_secs = existing.playtime_secs;
            if game.cover.is_none() {
                game.cover = existing.cover.clone();
            }
            *existing = game;
            false
        } else {
            self.games.push(game);
            true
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
}

pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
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
}

/// Пользовательские настройки, `settings.json` в конфиг-папке.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    /// Открываться во весь экран (по умолчанию да, как приставка).
    #[serde(default = "default_true")]
    pub fullscreen: bool,
    /// Анимация запуска с логотипом (по умолчанию включена).
    #[serde(default = "default_true")]
    pub boot_animation: bool,
    /// Мёртвая зона левого стика, 0.05..0.8.
    #[serde(default = "default_deadzone")]
    pub deadzone: f32,
    /// Переназначение кнопок: действие -> имя кнопки gilrs.
    /// Пусто = стандартные назначения.
    #[serde(default)]
    pub bindings: std::collections::HashMap<String, String>,
}

fn default_deadzone() -> f32 {
    0.35
}

fn default_true() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            fullscreen: true,
            boot_animation: true,
            deadzone: default_deadzone(),
            bindings: Default::default(),
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        let path = Library::config_dir().join("settings.json");
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) {
        let dir = Library::config_dir();
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(dir.join("settings.json"), text);
        }
    }
}
