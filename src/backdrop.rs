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
    /// Категории Steam (Co-op и т.п.) для ряда вдвоём.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<String>,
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
    pub categories: Vec<String>,
}

impl BackdropData {
    /// Пустой результат (сеть/Steam не отдали арт) нельзя кэшировать
    /// как «загружено»: UI не должен вставлять его в карту фонов,
    /// иначе повторная попытка никогда не случится. Проверять
    /// перед insert_backdrop (UX-этап) / использовать как сигнал
    /// ошибки задачи.
    #[allow(dead_code)] // потребитель — UX-этап (insert_backdrop)
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
            && self.description.is_none()
            && self.genres.is_empty()
            && self.categories.is_empty()
    }
}

const MAX_SHOTS: usize = 6;
const CACHE_TTL_SECS: i64 = 30 * 86_400;

fn cache_dir(appid: u32) -> PathBuf {
    Library::backdrops_dir().join(appid.to_string())
}

fn agent() -> ureq::Agent {
    crate::net::agent()
}

/// Скачать кадр в staging-файл (не поверх живого кэша): лимит
/// чтения, проверка формата по magic bytes, атомарная запись.
/// Старый кадр уничтожается только после успешной загрузки нового.
fn download_staged(url: &str, staged: &std::path::Path, is_cancelled: &dyn Fn() -> bool) -> bool {
    if is_cancelled() {
        return false;
    }
    match crate::cache::fetch_art_to_cache(url, staged, is_cancelled) {
        Ok(_) => true,
        Err(e) => {
            if e != "cancelled" {
                crate::log::warn(format!("фон игры: {e}"));
            }
            false
        }
    }
}

/// Extract screenshot URLs, the short description and genres from a
/// Steam store `appdetails` response (already localized by `l=russian`).
pub fn parse_appdetails(
    json: &serde_json::Value,
    appid: u32,
) -> (Vec<String>, Option<String>, Vec<String>, Vec<String>) {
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
    let categories = data["categories"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|c| c["description"].as_str().map(str::to_string))
                .take(24)
                .collect()
        })
        .unwrap_or_default();
    (shots, description, genres, categories)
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
    // Кэш по (appid, mtime meta.json): статистика профиля зовёт это
    // из UI, читать и парсить файл на каждый вызов нельзя.
    use std::collections::HashMap;
    use std::sync::Mutex;
    type GenresCache = Mutex<HashMap<u32, (Option<std::time::SystemTime>, Vec<String>)>>;
    static CACHE: std::sync::OnceLock<GenresCache> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let meta_path = cache_dir(appid).join("meta.json");
    let mtime = std::fs::metadata(&meta_path)
        .and_then(|m| m.modified())
        .ok();
    if let Ok(guard) = cache.lock() {
        if let Some((cached_mtime, genres)) = guard.get(&appid) {
            if *cached_mtime == mtime {
                return genres.clone();
            }
        }
    }
    let genres = load_meta(appid).map(|meta| meta.genres).unwrap_or_default();
    if let Ok(mut guard) = cache.lock() {
        guard.insert(appid, (mtime, genres.clone()));
    }
    genres
}

/// Категории игры из локального кэша арта (без сети).
fn load_meta(appid: u32) -> Option<BackdropMeta> {
    // load_json восстанавливает из .bak при битом/отсутствующем main.
    let (meta, _warning) =
        crate::model::load_json::<BackdropMeta>(&cache_dir(appid).join("meta.json"));
    meta
}

/// Blocking fetch (call from a background thread). Returns cached data
/// immediately when fresh; otherwise downloads hero art + screenshots.
///
/// B7: обновление кэша не уничтожает старый арт до успешной загрузки
/// нового. Кадры качаются в staging-имена, проверяются по формату и
/// только потом переименовываются поверх старых; meta.json пишется
/// последним и только при непустом результате. Если сеть упала или
/// задача отменена — возвращается старый кэш как был.
#[allow(dead_code)] // legacy-обёртка этапа 1, app ходит в *_outcome/fetch_cancellable
pub fn fetch(appid: u32) -> BackdropData {
    fetch_cancellable(appid, &|| false)
}

/// Как `fetch`, но с проверкой отмены внутри (перед каждым
/// скачиванием и перед заменой кэша): отменённая задача не трогает
/// существующий кэш и не пишет пустой результат.
#[allow(dead_code)] // потребитель — UX-этап (токен задачи арта)
pub fn fetch_cancellable(appid: u32, is_cancelled: &dyn Fn() -> bool) -> BackdropData {
    fetch_in_dir(
        &cache_dir(appid),
        appid,
        is_cancelled,
        &RealArtSource,
        usize::MAX,
    )
}

/// Hero-first: только первый кадр (сосед по ряду при листании).
pub fn fetch_hero_cancellable(appid: u32, is_cancelled: &dyn Fn() -> bool) -> BackdropData {
    fetch_in_dir(&cache_dir(appid), appid, is_cancelled, &RealArtSource, 1)
}

/// Источник арта для fetch: сеть в проде, фикстура в тестах.
trait ArtSource {
    fn hero_url(&self, appid: u32) -> Option<String>;
    fn appdetails(&self, appid: u32) -> Option<serde_json::Value>;
    fn download(
        &self,
        url: &str,
        staged: &std::path::Path,
        is_cancelled: &dyn Fn() -> bool,
    ) -> bool;
}

struct RealArtSource;

impl ArtSource for RealArtSource {
    fn hero_url(&self, appid: u32) -> Option<String> {
        crate::steam::asset_urls(appid).map(|(_, hero)| hero)
    }

    fn appdetails(&self, appid: u32) -> Option<serde_json::Value> {
        let api = format!(
            "https://store.steampowered.com/api/appdetails?appids={appid}&filters=screenshots,basic,genres,categories&l=russian"
        );
        let agent = agent();
        let mut resp = agent.get(&api).call().ok()?;
        let text = resp
            .body_mut()
            .with_config()
            .limit(4 * 1024 * 1024)
            .read_to_string()
            .ok()?;
        serde_json::from_str(&text).ok()
    }

    fn download(
        &self,
        url: &str,
        staged: &std::path::Path,
        is_cancelled: &dyn Fn() -> bool,
    ) -> bool {
        download_staged(url, staged, is_cancelled)
    }
}

fn load_meta_in(dir: &std::path::Path) -> Option<BackdropMeta> {
    let (meta, _warning) = crate::model::load_json::<BackdropMeta>(&dir.join("meta.json"));
    meta
}

/// Как data_from_meta_in, но декодирует не больше max_frames
/// кадров: соседям по ряду нужен только hero (первый кадр),
/// скриншоты декодируются для выбранной игры после паузы —
/// иначе каждый шаг листания декодирует 7 кадров 720p соседа.
fn data_from_meta_limited(
    dir: &std::path::Path,
    meta: &BackdropMeta,
    max_frames: usize,
) -> BackdropData {
    BackdropData {
        frames: meta
            .frames
            .iter()
            .take(max_frames)
            .filter_map(|name| decode_backdrop_frame(&dir.join(name)))
            .collect(),
        description: meta.description.clone(),
        genres: meta.genres.clone(),
        categories: meta.categories.clone(),
    }
}

fn fetch_in_dir(
    dir: &std::path::Path,
    appid: u32,
    is_cancelled: &dyn Fn() -> bool,
    source: &dyn ArtSource,
    max_frames: usize,
) -> BackdropData {
    let old_meta = load_meta_in(dir);
    if let Some(meta) = &old_meta {
        let fresh = meta.version == ART_VERSION
            && crate::model::now_unix() - meta.fetched_at < CACHE_TTL_SECS;
        if fresh {
            let data = data_from_meta_limited(dir, meta, max_frames);
            if !data.frames.is_empty() {
                return data;
            }
        }
    }
    let old_data = || {
        old_meta
            .as_ref()
            .map(|meta| data_from_meta_limited(dir, meta, max_frames))
            .unwrap_or_default()
    };
    if is_cancelled() {
        return old_data();
    }
    let _ = std::fs::create_dir_all(dir);

    // Качаем в staging-имена рядом: живой кэш не трогаем, пока
    // новый арт не скачан и не проверен.
    let staging = |name: &str| dir.join(format!("{name}.staging"));
    let mut staged_frames: Vec<(String, PathBuf)> = Vec::new();
    let mut description = None;
    let mut genres = Vec::new();
    let mut categories = Vec::new();

    if let Some(hero_url) = source.hero_url(appid) {
        if crate::steam::validate_art_url(&hero_url, appid)
            && source.download(&hero_url, &staging("hero.jpg"), is_cancelled)
        {
            staged_frames.push(("hero.jpg".into(), staging("hero.jpg")));
        }
    }
    if !is_cancelled() {
        if let Some(json) = source.appdetails(appid) {
            let (shots, desc, gen, cats) = parse_appdetails(&json, appid);
            description = desc;
            genres = gen;
            categories = cats;
            for (i, url) in shots
                .iter()
                .filter(|url| crate::steam::validate_art_url(url, appid))
                .enumerate()
            {
                if is_cancelled() {
                    break;
                }
                let name = format!("shot{i}.jpg");
                if source.download(url, &staging(&name), is_cancelled) {
                    staged_frames.push((name.clone(), staging(&name)));
                }
            }
        }
    }

    // Ничего нового или отмена: старый кэш остаётся как был,
    // staging подчищаем, пустой результат в meta не пишем.
    if staged_frames.is_empty() || is_cancelled() {
        for (_, staged) in &staged_frames {
            let _ = std::fs::remove_file(staged);
        }
        return old_data();
    }

    // Успех: staging поверх живых файлов, meta — последней.
    let mut frames = Vec::new();
    for (name, staged) in &staged_frames {
        let dest = dir.join(name);
        let _ = std::fs::remove_file(&dest);
        if std::fs::rename(staged, &dest).is_ok() {
            frames.push(name.clone());
        }
    }
    if frames.is_empty() {
        return old_data();
    }
    // Описание/жанры: свежее побеждает, отсутствие не стирает старое.
    if description.is_none() {
        description = old_meta.as_ref().and_then(|m| m.description.clone());
    }
    if genres.is_empty() {
        if let Some(meta) = &old_meta {
            genres = meta.genres.clone();
        }
    }
    if categories.is_empty() {
        if let Some(meta) = &old_meta {
            categories = meta.categories.clone();
        }
    }
    let meta = BackdropMeta {
        frames,
        description,
        genres,
        categories,
        fetched_at: crate::model::now_unix(),
        version: ART_VERSION,
    };
    if let Err(e) = crate::model::save_json_atomic(&dir.join("meta.json"), &meta) {
        crate::log::warn(format!("фон игры {appid}: meta не записана: {e}"));
    }
    data_from_meta_limited(dir, &meta, max_frames)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeSource {
        download_ok: bool,
    }

    impl ArtSource for FakeSource {
        fn hero_url(&self, appid: u32) -> Option<String> {
            Some(format!(
                "https://cdn/steam/apps/{appid}/hash/library_hero.jpg"
            ))
        }
        fn appdetails(&self, _appid: u32) -> Option<serde_json::Value> {
            None
        }
        fn download(
            &self,
            _url: &str,
            staged: &std::path::Path,
            _is_cancelled: &dyn Fn() -> bool,
        ) -> bool {
            if !self.download_ok {
                return false;
            }
            // Настоящий маленький JPEG через image.
            let img = image::RgbImage::from_pixel(64, 36, image::Rgb([200, 40, 40]));
            img.save_with_format(staged, image::ImageFormat::Jpeg)
                .is_ok()
        }
    }

    fn stale_cache(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("playdeck-backdrop-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let img = image::RgbImage::from_pixel(64, 36, image::Rgb([40, 40, 200]));
        img.save(dir.join("hero.jpg")).unwrap();
        let meta = BackdropMeta {
            frames: vec!["hero.jpg".into()],
            description: Some("старое описание".into()),
            genres: vec!["Экшен".into()],
            categories: Vec::new(),
            fetched_at: 0, // протухший кэш: refresh попытается
            version: ART_VERSION,
        };
        crate::model::save_json_atomic(&dir.join("meta.json"), &meta).unwrap();
        dir
    }

    #[test]
    fn failed_refresh_keeps_old_cache_and_empty_is_not_cached() {
        let dir = stale_cache("fail");
        let old_hero = std::fs::read(dir.join("hero.jpg")).unwrap();
        let data = fetch_in_dir(
            &dir,
            570,
            &|| false,
            &FakeSource { download_ok: false },
            usize::MAX,
        );
        // Старый арт на месте и отдаётся, meta не переписана пустым.
        assert_eq!(data.frames.len(), 1);
        assert_eq!(data.description.as_deref(), Some("старое описание"));
        assert_eq!(std::fs::read(dir.join("hero.jpg")).unwrap(), old_hero);
        let meta = load_meta_in(&dir).unwrap();
        assert_eq!(meta.fetched_at, 0);
        assert!(!dir.join("hero.jpg.staging").exists());

        // Отмена до загрузки: кэш тоже не тронут.
        let data = fetch_in_dir(
            &dir,
            570,
            &|| true,
            &FakeSource { download_ok: true },
            usize::MAX,
        );
        assert_eq!(data.frames.len(), 1);
        assert_eq!(std::fs::read(dir.join("hero.jpg")).unwrap(), old_hero);

        // Успешный refresh заменяет арт и обновляет meta.
        let data = fetch_in_dir(
            &dir,
            570,
            &|| false,
            &FakeSource { download_ok: true },
            usize::MAX,
        );
        assert_eq!(data.frames.len(), 1);
        assert_ne!(std::fs::read(dir.join("hero.jpg")).unwrap(), old_hero);
        assert!(load_meta_in(&dir).unwrap().fetched_at > 0);
        // Описание не стёрлось отсутствием свежего.
        assert_eq!(data.description.as_deref(), Some("старое описание"));
        let _ = std::fs::remove_dir_all(&dir);
    }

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
        let (shots, desc, genres, cats) = parse_appdetails(&json, 570);
        assert!(cats.is_empty());
        assert_eq!(shots.len(), 2);
        assert_eq!(desc.as_deref(), Some("Самая популярная игра & точка"));
        assert_eq!(genres, vec!["Экшен", "Стратегия"]);
    }

    #[test]
    fn parse_tolerates_missing_data() {
        let json: serde_json::Value = serde_json::json!({"1": {"success": false}});
        let (shots, desc, genres, _cats) = parse_appdetails(&json, 1);
        assert!(shots.is_empty() && desc.is_none() && genres.is_empty());
    }
}
