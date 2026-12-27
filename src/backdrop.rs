//! Animated backdrop art for the selected game: Steam hero art plus
//! store screenshots, downloaded in the background and cached on disk
//! under the config dir (`backdrops/<appid>/`).

use crate::images::{decode_backdrop_frame, ProcessedFrame};
use crate::model::Library;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BackdropMeta {
    /// Cached frame file names inside the appid cache dir, hero first.
    pub frames: Vec<String>,
    pub description: Option<String>,
    pub genres: Vec<String>,
    pub fetched_at: i64,
    /// Версия схемы арта; старые кэши (legacy-CDN) перекачиваются.
    #[serde(default)]
    pub version: u32,
}

pub const ART_VERSION: u32 = 2;

/// Готовые к загрузке в VRAM кадры: декодирование и даунскейл уже
/// сделаны в фоновом потоке, UI-поток только создаёт текстуры.
#[derive(Default)]
pub struct BackdropData {
    pub frames: Vec<ProcessedFrame>,
    pub description: Option<String>,
    pub genres: Vec<String>,
}

const MAX_SHOTS: usize = 6;
const CACHE_TTL_SECS: i64 = 30 * 86_400;

fn cache_dir(appid: u32) -> PathBuf {
    Library::backdrops_dir().join(appid.to_string())
}

fn agent() -> ureq::Agent {
    crate::net::agent()
}

fn download(agent: &ureq::Agent, url: &str, dest: &PathBuf) -> bool {
    if dest.exists() {
        return true;
    }
    let Ok(mut resp) = agent.get(url).call() else {
        return false;
    };
    let Ok(bytes) = resp.body_mut().read_to_vec() else {
        return false;
    };
    bytes.len() > 4096 && std::fs::write(dest, &bytes).is_ok()
}

/// Extract screenshot URLs, the short description and genres from a
/// Steam store `appdetails` response (already localized by `l=russian`).
pub fn parse_appdetails(
    json: &serde_json::Value,
    appid: u32,
) -> (Vec<String>, Option<String>, Vec<String>) {
    let data = &json[appid.to_string()]["data"];
    let shots = data["screenshots"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|s| s["path_full"].as_str().map(str::to_string))
                .take(MAX_SHOTS)
                .collect()
        })
        .unwrap_or_default();
    let description = data["short_description"]
        .as_str()
        .map(strip_html)
        .filter(|s| !s.is_empty());
    let genres = data["genres"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|g| g["description"].as_str().map(str::to_string))
                .take(3)
                .collect()
        })
        .unwrap_or_default();
    (shots, description, genres)
}

fn strip_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&quot;", "\"")
        .replace("&amp;", "&")
        .replace("&#39;", "'")
        .trim()
        .to_string()
}

/// Жанры игры из локального кэша арта (без сети): для статистики
/// профиля. Пустой вектор, если арт этой игры ещё не загружался.
pub fn cached_genres(appid: u32) -> Vec<String> {
    load_meta(appid).map(|meta| meta.genres).unwrap_or_default()
}

fn load_meta(appid: u32) -> Option<BackdropMeta> {
    let text = std::fs::read_to_string(cache_dir(appid).join("meta.json")).ok()?;
    serde_json::from_str(&text).ok()
}

fn data_from_meta(appid: u32, meta: &BackdropMeta) -> BackdropData {
    let dir = cache_dir(appid);
    BackdropData {
        // Декодируем и ужимаем здесь, в фоновом потоке.
        frames: meta
            .frames
            .iter()
            .filter_map(|name| decode_backdrop_frame(&dir.join(name)))
            .collect(),
        description: meta.description.clone(),
        genres: meta.genres.clone(),
    }
}

/// Blocking fetch (call from a background thread). Returns cached data
/// immediately when fresh; otherwise downloads hero art + screenshots.
pub fn fetch(appid: u32) -> BackdropData {
    if let Some(meta) = load_meta(appid) {
        let fresh = meta.version == ART_VERSION
            && crate::model::now_unix() - meta.fetched_at < CACHE_TTL_SECS;
        let data = data_from_meta(appid, &meta);
        if fresh && !data.frames.is_empty() {
            return data;
        }
    }

    let dir = cache_dir(appid);
    let _ = std::fs::create_dir_all(&dir);
    let agent = agent();
    let mut frames: Vec<String> = Vec::new();

    // Hero только по современному hashed-URL и только после проверки
    // appid в пути: legacy-CDN отдаёт устаревший чужой арт.
    let hero = dir.join("hero.jpg");
    let _ = std::fs::remove_file(&hero);
    if let Some((_, hero_url)) = crate::steam::asset_urls(appid) {
        if crate::steam::validate_art_url(&hero_url, appid) && download(&agent, &hero_url, &hero) {
            frames.push("hero.jpg".into());
        }
    }

    let mut description = None;
    let mut genres = Vec::new();
    let api = format!(
        "https://store.steampowered.com/api/appdetails?appids={appid}&filters=screenshots,basic,genres&l=russian"
    );
    if let Ok(mut resp) = agent.get(&api).call() {
        if let Ok(text) = resp.body_mut().read_to_string() {
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
                let (shots, desc, gen) = parse_appdetails(&json, appid);
                description = desc;
                genres = gen;
                for (i, url) in shots
                    .iter()
                    .filter(|url| crate::steam::validate_art_url(url, appid))
                    .enumerate()
                {
                    let name = format!("shot{i}.jpg");
                    let dest = dir.join(&name);
                    let _ = std::fs::remove_file(&dest);
                    if download(&agent, url, &dest) {
                        frames.push(name);
                    }
                }
            }
        }
    }

    // Fall back to whatever an older cache had if the network failed.
    if frames.is_empty() {
        if let Some(meta) = load_meta(appid) {
            return data_from_meta(appid, &meta);
        }
        return BackdropData::default();
    }

    let meta = BackdropMeta {
        frames,
        description,
        genres,
        fetched_at: crate::model::now_unix(),
        version: ART_VERSION,
    };
    let _ = crate::model::save_json_atomic(&dir.join("meta.json"), &meta);
    data_from_meta(appid, &meta)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_screenshots_description_genres() {
        let json: serde_json::Value = serde_json::json!({
            "570": {"success": true, "data": {
                "short_description": "Самая <strong>популярная</strong> игра &amp; точка",
                "genres": [{"description": "Экшен"}, {"description": "Стратегия"}],
                "screenshots": [
                    {"path_full": "https://cdn/1.jpg"},
                    {"path_full": "https://cdn/2.jpg"}
                ]
            }}
        });
        let (shots, desc, genres) = parse_appdetails(&json, 570);
        assert_eq!(shots.len(), 2);
        assert_eq!(desc.as_deref(), Some("Самая популярная игра & точка"));
        assert_eq!(genres, vec!["Экшен", "Стратегия"]);
    }

    #[test]
    fn parse_tolerates_missing_data() {
        let json: serde_json::Value = serde_json::json!({"1": {"success": false}});
        let (shots, desc, genres) = parse_appdetails(&json, 1);
        assert!(shots.is_empty() && desc.is_none() && genres.is_empty());
    }
}
