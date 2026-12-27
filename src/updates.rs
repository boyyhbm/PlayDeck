//! Проверка обновлений PlayDeck на GitHub без токена:
//! последний релиз, а если релизов нет — последний тег репозитория
//! boyyhbm/PlayDeck. Недоступность сети — тихий `None`, никаких
//! ошибок в лицо пользователю при автоматической проверке.

use crate::install::parse_version;

pub const REPO: &str = "boyyhbm/PlayDeck";

/// Файл, приложенный к релизу GitHub.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub download_url: String,
    pub size: u64,
    /// SHA-256 из GitHub API (`digest: "sha256:..."`), если GitHub
    /// его отдаёт для этого ассета. `None` — хэш не опубликован.
    pub sha256: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    pub latest: String,
    pub url: String,
    pub is_newer: bool,
    /// Ассеты релиза (для самообновления). У тегов без релиза пусто:
    /// скачать и заменить exe тогда нечего, честно говорим об этом.
    pub assets: Vec<ReleaseAsset>,
}

impl UpdateInfo {
    /// Exe-ассет для самообновления: предпочитаем `playdeck.exe`,
    /// затем любой `*playdeck*.exe`, затем любой exe, кроме
    /// установщиков (`setup`/`installer` — их нельзя просто
    /// положить вместо текущего exe).
    pub fn exe_asset(&self) -> Option<&ReleaseAsset> {
        let exes: Vec<&ReleaseAsset> = self
            .assets
            .iter()
            .filter(|a| a.name.to_lowercase().ends_with(".exe"))
            .collect();
        exes.iter()
            .find(|a| a.name.eq_ignore_ascii_case("playdeck.exe"))
            .or_else(|| {
                exes.iter().find(|a| {
                    let name = a.name.to_lowercase();
                    name.contains("playdeck")
                        && !name.contains("setup")
                        && !name.contains("installer")
                })
            })
            .or_else(|| {
                exes.iter().find(|a| {
                    let name = a.name.to_lowercase();
                    !name.contains("setup") && !name.contains("installer")
                })
            })
            .copied()
    }

    /// Ассет с опубликованным хэшем для этого exe:
    /// `<exe>.sha256` или любой `*sha256*` рядом в релизе.
    pub fn hash_asset_for(&self, exe: &ReleaseAsset) -> Option<&ReleaseAsset> {
        let wanted = format!("{}.sha256", exe.name).to_lowercase();
        self.assets
            .iter()
            .find(|a| a.name.to_lowercase() == wanted)
            .or_else(|| {
                self.assets
                    .iter()
                    .find(|a| a.name.to_lowercase().contains("sha256"))
            })
    }

    /// Будет ли хэш скачанного exe проверен: digest из API или
    /// отдельный .sha256 ассет в релизе.
    pub fn hash_will_be_verified(&self) -> bool {
        match self.exe_asset() {
            Some(exe) => exe.sha256.is_some() || self.hash_asset_for(exe).is_some(),
            None => false,
        }
    }
}

/// Разобрать ассеты релиза из ответа GitHub API.
pub fn parse_assets(json: &serde_json::Value) -> Vec<ReleaseAsset> {
    let Some(assets) = json["assets"].as_array() else {
        return Vec::new();
    };
    assets
        .iter()
        .filter_map(|asset| {
            let name = asset["name"].as_str()?.to_string();
            let download_url = asset["browser_download_url"].as_str()?.to_string();
            let size = asset["size"].as_u64().unwrap_or(0);
            // B14: хэш обязателен, если опубликован. Digest есть, но
            // битый — это опубликованный хэш, который не сойдётся,
            // а не «хэша нет»: ставим заведомо невалидное значение,
            // проверка в perform_self_update отменит обновление.
            let sha256 = asset["digest"].as_str().map(|d| {
                let hash = d
                    .strip_prefix("sha256:")
                    .map(|h| h.trim().to_lowercase())
                    .filter(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()));
                hash.unwrap_or_else(|| "invalid-published-digest".to_string())
            });
            Some(ReleaseAsset {
                name,
                download_url,
                size,
                sha256,
            })
        })
        .collect()
}

/// Разобрать ответ GitHub API о релизе/теге.
pub fn parse_release_json(json: &serde_json::Value, current: &str) -> Option<UpdateInfo> {
    let tag = json["tag_name"]
        .as_str()
        .or_else(|| json["name"].as_str())?
        .trim()
        .to_string();
    let latest_tuple = parse_version(&tag)?;
    let current_tuple = parse_version(current)?;
    // Ссылка на релиз — только github.com нашего репозитория,
    // подменённый html_url не ведёт пользователя на чужой сайт.
    let url = json["html_url"]
        .as_str()
        .filter(|u| {
            u.to_lowercase()
                .starts_with(&format!("https://github.com/{}/", REPO.to_lowercase()))
        })
        .map(str::to_string)
        .unwrap_or_else(|| format!("https://github.com/{REPO}/releases"));
    Some(UpdateInfo {
        latest: tag.trim_start_matches('v').to_string(),
        url,
        is_newer: latest_tuple > current_tuple,
        assets: parse_assets(json),
    })
}

/// Разобрать ответ со списком тегов (первый — самый свежий по API).
pub fn parse_tags_json(json: &serde_json::Value, current: &str) -> Option<UpdateInfo> {
    let first = json.as_array()?.first()?;
    let tag = first["name"].as_str()?.trim().to_string();
    let latest_tuple = parse_version(&tag)?;
    let current_tuple = parse_version(current)?;
    Some(UpdateInfo {
        latest: tag.trim_start_matches('v').to_string(),
        url: format!("https://github.com/{REPO}/releases"),
        is_newer: latest_tuple > current_tuple,
        assets: Vec::new(),
    })
}

/// Блокирующая проверка (вызывать из фонового потока).
/// `None` — сеть/GitHub недоступны или релизов и тегов нет.
pub fn check_for_update() -> Option<UpdateInfo> {
    let current = env!("CARGO_PKG_VERSION");
    let agent = crate::net::agent();
    let release_url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    if let Ok(mut resp) = agent
        .get(&release_url)
        .header("Accept", "application/vnd.github+json")
        .call()
    {
        if let Ok(text) = resp.body_mut().read_to_string() {
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(info) = parse_release_json(&json, current) {
                    return Some(info);
                }
            }
        }
    }
    // Релизов может не быть — смотрим теги.
    let tags_url = format!("https://api.github.com/repos/{REPO}/tags?per_page=1");
    let mut resp = agent
        .get(&tags_url)
        .header("Accept", "application/vnd.github+json")
        .call()
        .ok()?;
    let text = resp.body_mut().read_to_string().ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    parse_tags_json(&json, current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_release_and_compares_versions() {
        let json = serde_json::json!({
            "tag_name": "v0.3.0",
            "html_url": "https://github.com/boyyhbm/PlayDeck/releases/tag/v0.3.0"
        });
        let info = parse_release_json(&json, "0.2.0").expect("info");
        assert_eq!(info.latest, "0.3.0");
        assert!(info.is_newer);
        assert!(info.url.contains("v0.3.0"));
        // Та же версия — обновления нет.
        assert!(!parse_release_json(&json, "0.3.0").unwrap().is_newer);
        // Мусор не разбирается.
        assert!(parse_release_json(&serde_json::json!({}), "0.2.0").is_none());
    }

    #[test]
    fn parses_tags_fallback() {
        let json = serde_json::json!([{"name": "v0.10.0"}, {"name": "v0.2.0"}]);
        let info = parse_tags_json(&json, "0.2.0").expect("info");
        assert_eq!(info.latest, "0.10.0");
        assert!(info.is_newer);
        assert!(parse_tags_json(&serde_json::json!([]), "0.2.0").is_none());
    }

    #[test]
    fn parses_release_assets_and_picks_exe() {
        let hash = "a".repeat(64);
        let json = serde_json::json!({
            "tag_name": "v0.5.0",
            "html_url": "https://github.com/boyyhbm/PlayDeck/releases/tag/v0.5.0",
            "assets": [
                {"name": "PlayDeck-Setup.exe", "browser_download_url": "https://x/setup", "size": 10},
                {"name": "playdeck.exe", "browser_download_url": "https://x/playdeck.exe",
                 "size": 12345, "digest": format!("sha256:{hash}")},
                {"name": "playdeck.exe.sha256", "browser_download_url": "https://x/hash", "size": 80}
            ]
        });
        let info = parse_release_json(&json, "0.4.0").unwrap();
        assert!(info.is_newer);
        let exe = info.exe_asset().expect("exe asset");
        assert_eq!(exe.name, "playdeck.exe");
        assert_eq!(exe.sha256.as_deref(), Some(hash.as_str()));
        assert!(info.hash_will_be_verified());
        assert_eq!(
            info.hash_asset_for(exe).map(|a| a.name.as_str()),
            Some("playdeck.exe.sha256")
        );
        // Релиз только с установщиком: самообновляться нечем.
        let setup_only = serde_json::json!({
            "tag_name": "v0.5.0",
            "assets": [{"name": "PlayDeck-Setup.exe",
                        "browser_download_url": "https://x/setup", "size": 10}]
        });
        let info = parse_release_json(&setup_only, "0.4.0").unwrap();
        assert!(info.exe_asset().is_none());
        assert!(!info.hash_will_be_verified());
        // Битый digest — опубликованный, но невалидный хэш:
        // обновление будет отменено проверкой, а не пойдёт без хэша.
        let bad = serde_json::json!({
            "tag_name": "v0.5.0",
            "assets": [{"name": "playdeck.exe", "browser_download_url": "https://x/e",
                        "size": 1, "digest": "sha256:xyz"}]
        });
        let info = parse_release_json(&bad, "0.4.0").unwrap();
        assert_eq!(
            info.exe_asset().unwrap().sha256.as_deref(),
            Some("invalid-published-digest")
        );
        assert!(info.hash_will_be_verified());
    }
}
