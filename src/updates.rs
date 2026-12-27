//! Проверка обновлений PlayDeck на GitHub без токена:
//! последний релиз, а если релизов нет — последний тег репозитория
//! boyyhbm/PlayDeck. Недоступность сети — тихий `None`, никаких
//! ошибок в лицо пользователю при автоматической проверке.

use crate::install::parse_version;

pub const REPO: &str = "boyyhbm/PlayDeck";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    pub latest: String,
    pub url: String,
    pub is_newer: bool,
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
    let url = json["html_url"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| format!("https://github.com/{REPO}/releases"));
    Some(UpdateInfo {
        latest: tag.trim_start_matches('v').to_string(),
        url,
        is_newer: latest_tuple > current_tuple,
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
}
