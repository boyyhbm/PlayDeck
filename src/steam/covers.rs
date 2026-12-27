//! Обложки и арт Steam: URL, валидация по appid, скачивание
//! в кэш (разрезано из steam.rs).

use std::path::{Path, PathBuf};

/// Скачать обложку Steam-игры в кэш PlayDeck (B6): только
/// современный hashed-URL после проверки appid, лимит чтения,
/// magic bytes, атомарная запись, дедуп по appid. Блокирующая:
/// вызывать из фоновой задачи; `is_cancelled` — токен задачи.
#[allow(dead_code)] // потребитель — UX-этап (замена копии в app/services/art)
pub fn download_cover(appid: u32, is_cancelled: &dyn Fn() -> bool) -> Result<PathBuf, String> {
    let dir = crate::model::Library::covers_dir();
    let dest = dir.join(cover_cache_name(appid));
    if dest.exists() && validate_own_cache_path(&dest, appid) {
        if let Ok(bytes) = std::fs::read(&dest) {
            if crate::cache::validate_art_bytes(&bytes).is_ok() {
                return Ok(dest);
            }
        }
    }
    if is_cancelled() {
        return Err("cancelled".into());
    }
    let (cover_url, _) =
        asset_urls(appid).ok_or_else(|| format!("Steam API не отдал арт для appid {appid}"))?;
    if !validate_art_url(&cover_url, appid) {
        return Err(format!(
            "URL арта не соответствует appid {appid}: {cover_url}"
        ));
    }
    crate::cache::fetch_art_to_cache(&cover_url, &dest, is_cancelled)
}

/// Современные URL арта игры из Steam Store API.
///
/// ВАЖНО: legacy-CDN `cdn.../steam/apps/<appid>/library_600x900.jpg`
/// для части игр отдаёт УСТАРЕВШИЙ арт (например, appid 299970
/// Project Motor Racing отдавал обложку Farming Simulator 22).
/// Правильный арт лежит по hashed-путям `store_item_assets`, которые
/// возвращает IStoreBrowseService/GetItems.
pub fn parse_asset_urls(json: &serde_json::Value, appid: u32) -> Option<(String, String)> {
    let item = json["response"]["store_items"]
        .as_array()?
        .iter()
        .find(|i| i["appid"].as_u64() == Some(appid as u64))?;
    let assets = &item["assets"];
    let format = assets["asset_url_format"].as_str()?;
    let build = |key: &str| -> Option<String> {
        let file = assets[key].as_str()?;
        Some(format!(
            "https://shared.akamai.steamstatic.com/store_item_assets/{}",
            format.replace("${FILENAME}", file)
        ))
    };
    Some((build("library_capsule")?, build("library_hero")?))
}

/// (обложка 600x900, hero-арт) для appid; блокирующий запрос,
/// вызывать из фонового потока.
pub fn asset_urls(appid: u32) -> Option<(String, String)> {
    let input = serde_json::json!({
        "ids": [{"appid": appid}],
        "context": {"language": "russian", "country_code": "DE"},
        "data_request": {"include_assets": true}
    });
    let agent = crate::net::agent();
    let url = format!(
        "https://api.steampowered.com/IStoreBrowseService/GetItems/v1/?input_json={}",
        url_encode(&input.to_string())
    );
    let mut resp = match agent.get(&url).call() {
        Ok(r) => r,
        Err(e) => {
            crate::log::warn(format!("Steam asset_urls({appid}): {e}"));
            return None;
        }
    };
    let text = resp.body_mut().read_to_string().ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    let parsed = parse_asset_urls(&json, appid);
    if parsed.is_none() {
        crate::log::warn(format!("Steam asset_urls({appid}): нет арта в ответе API"));
    }
    parsed
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Системная гарантия соответствия арта игре: URL арта обязан
/// содержать сегмент `/steam/apps/<appid>/` именно этой игры.
/// Чужие/устаревшие картинки отбрасываются, а не показываются.
pub fn validate_art_url(url: &str, appid: u32) -> bool {
    url.contains(&format!("/steam/apps/{appid}/"))
}

/// Локальный кэш Steam валиден, только если файл лежит в папке
/// с именем ровно этого appid: `librarycache/<appid>/library_600x900.jpg`.
pub fn validate_local_cache_path(path: &Path, appid: u32) -> bool {
    // Нормализуем разделители: путь может быть Windows-стиля.
    let normalized = path.display().to_string().replace('\\', "/");
    let mut parts = normalized.rsplit('/');
    let file_ok = parts.next() == Some("library_600x900.jpg");
    let dir_ok = parts.next() == Some(appid.to_string().as_str());
    file_ok && dir_ok
}

/// Имя файла обложки в собственном кэше PlayDeck. Суффикс `_v2`
/// инвалидирует старый кэш, куда мог попасть устаревший legacy-арт.
pub fn cover_cache_name(appid: u32) -> String {
    format!("steam_{appid}_v2.jpg")
}

/// Собственный кэш валиден, только если имя файла строго по appid.
pub fn validate_own_cache_path(path: &Path, appid: u32) -> bool {
    let normalized = path.display().to_string().replace('\\', "/");
    normalized.rsplit('/').next() == Some(cover_cache_name(appid).as_str())
}

/// Обложка Steam-игры допустима, только если путь проходит одну из
/// проверок по appid. Всё остальное — перекачать, а не показывать.
pub fn validate_cover_path(path: &Path, appid: u32) -> bool {
    validate_local_cache_path(path, appid) || validate_own_cache_path(path, appid)
}
