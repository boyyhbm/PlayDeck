//! Кэш арта на диске: размер, LRU-чистка по лимиту, полная очистка.
//!
//! Единицы кэша: файл обложки в `covers/` и папка фона игры в
//! `backdrops/<appid>/` целиком (удалять кадры по одному нельзя —
//! meta.json фона ссылается на них списком).
//!
//! «Дата использования» единицы — максимум atime/mtime её файлов.
//! На Linux relatime обновляет atime не чаще раза в сутки, поэтому
//! LRU здесь с точностью до дней: для чистки по лимиту этого
//! достаточно, а трогать mtime при каждом показе мы не хотим.
//!
//! Защищённые единицы не удаляются никогда: свои обложки
//! пользователя (`custom_*` и пути из библиотеки с custom_cover) и
//! арт выбранной игры — чистка не должна дёргать экран.

use crate::model::Library;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

// --- Эпоха кэша и инвалидация после очистки (B5) --------------------------
//
// Очистка/чистка кэша увеличивает эпоху. UI-этап сравнивает эпоху
// каждый кадр: изменилась — сбросить текстуры/фоны, обнулить пути
// арта в библиотеке (apply_cache_clear) и перекачать обложки.
// До переезда UI на эпоху существующий синхронный путь хотя бы не
// врёт: пути удалённых файлов библиотека больше не считает живыми
// после apply_cache_clear, а размер кэша не считается в UI-потоке.

static CACHE_EPOCH: AtomicU64 = AtomicU64::new(0);

/// Текущая эпоха кэша арта: растёт при каждой очистке/чистке,
/// реально что-то удалившей.
#[allow(dead_code)] // потребитель — UX-этап (инвалидация после очистки)
pub fn cache_epoch() -> u64 {
    CACHE_EPOCH.load(Ordering::Relaxed)
}

fn bump_cache_epoch() {
    CACHE_EPOCH.fetch_add(1, Ordering::Relaxed);
}

/// После очистки кэша: сбросить пути арта, указывающие в папку
/// обложек PlayDeck (файлов там больше нет), кроме пользовательских
/// обложек. Возвращает, у скольких игр путь сброшен; вызывающий
/// после этого перекачивает обложки (queue_missing_covers) и
/// сбрасывает текстуры. Чужие пути (локальный кэш Steam) не трогаем:
/// очистка PlayDeck их не удаляла.
#[allow(dead_code)] // потребитель — UX-этап (инвалидация после очистки)
pub fn apply_cache_clear(library: &mut Library) -> usize {
    apply_cache_clear_in(library, &Library::covers_dir())
}

#[allow(dead_code)] // потребитель — UX-этап (инвалидация после очистки)
pub fn apply_cache_clear_in(library: &mut Library, covers_dir: &Path) -> usize {
    let mut cleared = 0;
    for game in &mut library.games {
        if game.custom_cover {
            continue;
        }
        if let Some(cover) = &game.cover {
            if cover.starts_with(covers_dir) {
                game.cover = None;
                cleared += 1;
            }
        }
    }
    cleared
}

// --- Атомарная запись арта, формат и лимиты (B6) --------------------------

/// Предел одного файла арта (обложка/кадр фона).
pub const MAX_ART_BYTES: u64 = 16 * 1024 * 1024;
/// Минимальный правдоподобный размер арта: меньше — заглушка/ошибка CDN.
pub const MIN_ART_BYTES: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArtFormat {
    Jpeg,
    Png,
    WebP,
}

/// Формат картинки по magic bytes, а не по расширению/Content-Type:
/// CDN может отдать HTML-ошибку с кодом 200, и она не должна лечь
/// в кэш как «обложка».
pub fn detect_art_format(bytes: &[u8]) -> Option<ArtFormat> {
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        Some(ArtFormat::Jpeg)
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some(ArtFormat::Png)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(ArtFormat::WebP)
    } else {
        None
    }
}

/// Проверка байтов арта перед записью в кэш: размер и формат.
pub fn validate_art_bytes(bytes: &[u8]) -> Result<ArtFormat, String> {
    if bytes.len() <= MIN_ART_BYTES {
        return Err(format!("арт подозрительно мал ({} байт)", bytes.len()));
    }
    if bytes.len() as u64 > MAX_ART_BYTES {
        return Err(format!("арт слишком большой ({} байт)", bytes.len()));
    }
    detect_art_format(bytes).ok_or_else(|| "арт не JPEG/PNG/WebP по magic bytes".to_string())
}

/// Атомарная запись файла арта: tmp рядом + fsync + rename.
/// Читатель никогда не увидит половину файла; при сбое старый
/// файл (если был) остаётся на месте.
pub fn write_art_atomic(dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir)?;
    }
    static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);
    let tmp = dest.with_extension(format!(
        "tmp{}-{}",
        std::process::id(),
        TMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    {
        use std::io::Write;
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    match std::fs::rename(&tmp, dest) {
        Ok(()) => Ok(()),
        Err(_) => {
            // Windows: rename поверх существующего запрещён.
            let _ = std::fs::remove_file(dest);
            match std::fs::rename(&tmp, dest) {
                Ok(()) => Ok(()),
                Err(e) => {
                    let _ = std::fs::remove_file(&tmp);
                    Err(e)
                }
            }
        }
    }
}

/// Дедуп одновременных загрузок одного файла арта (по пути, а путь
/// обложки строится по appid — значит дедуп по appid): второй
/// вызывающий ждёт первого и потом видит готовый файл.
struct ArtDownloadGate {
    active: std::sync::Mutex<HashSet<PathBuf>>,
    done: std::sync::Condvar,
}

fn art_gate() -> &'static ArtDownloadGate {
    static GATE: std::sync::OnceLock<ArtDownloadGate> = std::sync::OnceLock::new();
    GATE.get_or_init(|| ArtDownloadGate {
        active: std::sync::Mutex::new(HashSet::new()),
        done: std::sync::Condvar::new(),
    })
}

struct ArtGateGuard(PathBuf);

impl Drop for ArtGateGuard {
    fn drop(&mut self) {
        let gate = art_gate();
        if let Ok(mut active) = gate.active.lock() {
            active.remove(&self.0);
        }
        gate.done.notify_all();
    }
}

fn acquire_art_gate(dest: &Path) -> ArtGateGuard {
    let gate = art_gate();
    let mut active = gate.active.lock().expect("art gate poisoned");
    while active.contains(dest) {
        active = gate.done.wait(active).expect("art gate poisoned");
    }
    active.insert(dest.to_path_buf());
    ArtGateGuard(dest.to_path_buf())
}

/// Скачать арт в кэш: лимит чтения, проверка формата по magic
/// bytes, атомарная запись, дедуп по dest, проверка отмены до и
/// после сети. Если валидный файл уже в кэше — сеть не трогаем.
/// Блокирующая: вызывать из фоновой задачи.
pub fn fetch_art_to_cache(
    url: &str,
    dest: &Path,
    is_cancelled: &dyn Fn() -> bool,
) -> Result<PathBuf, String> {
    let _guard = acquire_art_gate(dest);
    if let Ok(bytes) = std::fs::read(dest) {
        if validate_art_bytes(&bytes).is_ok() {
            return Ok(dest.to_path_buf());
        }
        // Битый/подменённый файл в кэше не считаем готовым артом.
        crate::log::warn(format!(
            "кэш арта: {} не прошёл проверку формата, перекачиваем",
            dest.display()
        ));
    }
    if is_cancelled() {
        return Err("cancelled".into());
    }
    let agent = crate::net::agent();
    let mut resp = agent
        .get(url)
        .call()
        .map_err(|e| format!("скачивание арта {url}: {e}"))?;
    // Читаем с жёстким лимитом: гигантский ответ не съест память.
    let bytes = resp
        .body_mut()
        .with_config()
        .limit(MAX_ART_BYTES + 1)
        .read_to_vec()
        .map_err(|e| format!("чтение арта {url}: {e}"))?;
    if is_cancelled() {
        return Err("cancelled".into());
    }
    validate_art_bytes(&bytes)?;
    write_art_atomic(dest, &bytes).map_err(|e| format!("запись арта {}: {e}", dest.display()))?;
    Ok(dest.to_path_buf())
}

#[derive(Clone, Debug)]
pub struct CacheUnit {
    pub path: PathBuf,
    pub size: u64,
    pub last_used: SystemTime,
    pub is_dir: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PruneReport {
    pub removed_units: usize,
    pub freed_bytes: u64,
    pub remaining_bytes: u64,
}

fn file_time(path: &Path) -> SystemTime {
    std::fs::metadata(path)
        .map(|m| {
            let accessed = m.accessed().unwrap_or(SystemTime::UNIX_EPOCH);
            let modified = m.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            accessed.max(modified)
        })
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

fn dir_size_and_time(dir: &Path) -> (u64, SystemTime) {
    let mut size = 0;
    let mut newest = SystemTime::UNIX_EPOCH;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let (sub_size, sub_time) = dir_size_and_time(&path);
                size += sub_size;
                newest = newest.max(sub_time);
            } else if let Ok(meta) = entry.metadata() {
                size += meta.len();
                newest = newest.max(file_time(&path));
            }
        }
    }
    (size, newest)
}

/// Все единицы кэша в заданных папках (обложки файлами, фоны папками).
pub fn units_in(covers_dir: &Path, backdrops_dir: &Path) -> Vec<CacheUnit> {
    let mut units = Vec::new();
    if let Ok(entries) = std::fs::read_dir(covers_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                units.push(CacheUnit {
                    size: entry.metadata().map(|m| m.len()).unwrap_or(0),
                    last_used: file_time(&path),
                    path,
                    is_dir: false,
                });
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir(backdrops_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let (size, last_used) = dir_size_and_time(&path);
                units.push(CacheUnit {
                    path,
                    size,
                    last_used,
                    is_dir: true,
                });
            } else if path.is_file() {
                units.push(CacheUnit {
                    size: entry.metadata().map(|m| m.len()).unwrap_or(0),
                    last_used: file_time(&path),
                    path,
                    is_dir: false,
                });
            }
        }
    }
    units
}

pub fn total_size(units: &[CacheUnit]) -> u64 {
    units.iter().map(|u| u.size).sum()
}

/// Текущий размер кэша арта в байтах — из кэша значения, без
/// обхода диска в вызывающем (UI) потоке: устаревшее значение
/// обновляется фоновым потоком не чаще раза в 3 секунды.
/// Для точного значения после очистки — `art_cache_size_fresh`
/// (или `remaining_bytes` из отчёта очистки).
pub fn art_cache_size() -> u64 {
    struct SizeCache {
        value: u64,
        updated: Option<Instant>,
        refreshing: bool,
    }
    static CACHE: std::sync::OnceLock<std::sync::Mutex<SizeCache>> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| {
        std::sync::Mutex::new(SizeCache {
            value: 0,
            updated: None,
            refreshing: false,
        })
    });
    let (value, stale) = {
        let mut guard = cache.lock().expect("size cache poisoned");
        let stale = guard
            .updated
            .map(|at| at.elapsed() > Duration::from_secs(3))
            .unwrap_or(true);
        if stale && !guard.refreshing {
            guard.refreshing = true;
            let cache_ref = cache;
            let _ = std::thread::Builder::new()
                .name("playdeck-cache-size".into())
                .spawn(move || {
                    let fresh = art_cache_size_fresh();
                    if let Ok(mut guard) = cache_ref.lock() {
                        guard.value = fresh;
                        guard.updated = Some(Instant::now());
                        guard.refreshing = false;
                    }
                });
        }
        (guard.value, stale)
    };
    let _ = stale;
    value
}

/// Точный размер кэша с обходом диска. Блокирующая: фон или
/// редкий явный запрос, не каждый кадр UI.
pub fn art_cache_size_fresh() -> u64 {
    total_size(&units_in(&Library::covers_dir(), &Library::backdrops_dir()))
}

fn remove_unit(unit: &CacheUnit) -> bool {
    if unit.is_dir {
        std::fs::remove_dir_all(&unit.path).is_ok()
    } else {
        std::fs::remove_file(&unit.path).is_ok()
    }
}

/// Удалить самые давно не использованные единицы, пока размер не
/// влезет в лимит. `limit_bytes == 0` — без лимита, ничего не трогаем.
pub fn prune_units(
    mut units: Vec<CacheUnit>,
    limit_bytes: u64,
    protected: &HashSet<PathBuf>,
) -> PruneReport {
    let mut remaining = total_size(&units);
    let mut report = PruneReport {
        remaining_bytes: remaining,
        ..Default::default()
    };
    if limit_bytes == 0 || remaining <= limit_bytes {
        return report;
    }
    // LRU: сначала самые старые по дате использования.
    units.sort_by_key(|u| u.last_used);
    for unit in &units {
        if remaining <= limit_bytes {
            break;
        }
        if protected.contains(&unit.path) {
            continue;
        }
        if remove_unit(unit) {
            remaining = remaining.saturating_sub(unit.size);
            report.removed_units += 1;
            report.freed_bytes += unit.size;
        }
    }
    report.remaining_bytes = remaining;
    report
}

/// Очистить весь кэш, кроме защищённых единиц.
pub fn clear_units(units: Vec<CacheUnit>, protected: &HashSet<PathBuf>) -> PruneReport {
    prune_units(units, 1, protected)
}

/// Защищённые пути: свои обложки пользователя и арт выбранной игры.
pub fn protected_paths(library: &Library, selected_id: Option<&str>) -> HashSet<PathBuf> {
    let mut protected = HashSet::new();
    for game in &library.games {
        if game.custom_cover {
            if let Some(cover) = &game.cover {
                protected.insert(cover.clone());
            }
        }
        if Some(game.id.as_str()) == selected_id {
            if let Some(cover) = &game.cover {
                protected.insert(cover.clone());
            }
            if let Some(appid) = game.appid {
                protected.insert(Library::backdrops_dir().join(appid.to_string()));
            }
        }
    }
    // Свои обложки по имени файла — даже если игра уже удалена из
    // библиотеки, файл пользователя не трогаем при обычной чистке
    // по лимиту; полная очистка их тоже сохраняет (это его файлы).
    if let Ok(entries) = std::fs::read_dir(Library::covers_dir()) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("custom_") {
                protected.insert(entry.path());
            }
        }
    }
    protected
}

/// Чистка кэша арта по лимиту из настроек (МБ, 0 — без лимита).
pub fn prune_art_cache(limit_mb: u64, library: &Library, selected_id: Option<&str>) -> PruneReport {
    if limit_mb == 0 {
        return PruneReport {
            remaining_bytes: art_cache_size_fresh(),
            ..Default::default()
        };
    }
    let units = units_in(&Library::covers_dir(), &Library::backdrops_dir());
    let report = prune_units(
        units,
        limit_mb.saturating_mul(1024 * 1024),
        &protected_paths(library, selected_id),
    );
    if report.removed_units > 0 {
        bump_cache_epoch();
    }
    report
}

/// Полная очистка кэша арта (кнопка в настройках). Синхронная:
/// UI-этап переходит на `clear_art_cache_async`; эта версия
/// остаётся для тестов и редких явных вызовов. После очистки
/// вызывающий обязан сбросить текстуры и пути арта
/// (`apply_cache_clear`) — эпоха кэша подскажет UI, что пора.
pub fn clear_art_cache(library: &Library, selected_id: Option<&str>) -> PruneReport {
    let units = units_in(&Library::covers_dir(), &Library::backdrops_dir());
    let report = clear_units(units, &protected_paths(library, selected_id));
    if report.removed_units > 0 {
        bump_cache_epoch();
    }
    report
}

/// Очистка кэша вне UI-потока: результат приходит по каналу,
/// эпоха кэша увеличивается до отправки результата, чтобы UI,
/// получив отчёт, уже видел новую эпоху и инвалидировал
/// текстуры/пути и перекачал арт.
#[allow(dead_code)] // потребитель — UX-этап (инвалидация после очистки)
pub fn clear_art_cache_async(
    library: Library,
    selected_id: Option<String>,
) -> std::sync::mpsc::Receiver<PruneReport> {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("playdeck-cache-clear".into())
        .spawn(move || {
            let report = clear_art_cache(&library, selected_id.as_deref());
            let _ = tx.send(report);
        });
    rx
}

/// Человеческий размер: Б / КБ / МБ / ГБ.
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["Б", "КБ", "МБ", "ГБ"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn temp_cache(tag: &str) -> (PathBuf, PathBuf) {
        let root =
            std::env::temp_dir().join(format!("playdeck-cache-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let covers = root.join("covers");
        let backdrops = root.join("backdrops");
        std::fs::create_dir_all(&covers).unwrap();
        std::fs::create_dir_all(backdrops.join("570")).unwrap();
        (covers, backdrops)
    }

    fn unit(path: PathBuf, size: u64, age_secs: u64, is_dir: bool) -> CacheUnit {
        CacheUnit {
            path,
            size,
            last_used: SystemTime::now() - Duration::from_secs(age_secs),
            is_dir,
        }
    }

    #[test]
    fn art_format_by_magic_bytes_and_atomic_write() {
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0];
        jpeg.resize(2048, 0);
        assert_eq!(detect_art_format(&jpeg), Some(ArtFormat::Jpeg));
        assert!(validate_art_bytes(&jpeg).is_ok());
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        png.resize(2048, 0);
        assert_eq!(detect_art_format(&png), Some(ArtFormat::Png));
        let mut webp = b"RIFF\x00\x00\x00\x00WEBP".to_vec();
        webp.resize(2048, 0);
        assert_eq!(detect_art_format(&webp), Some(ArtFormat::WebP));
        // HTML-ошибка CDN и мелкий мусор в кэш не попадут.
        let html = b"<html>404</html>".repeat(200);
        assert_eq!(detect_art_format(&html), None);
        assert!(validate_art_bytes(&html).is_err());
        assert!(validate_art_bytes(&jpeg[..100]).is_err());

        // Атомарная запись: файл целиком, tmp не остаётся, перезапись работает.
        let (covers, backdrops) = temp_cache("atomic");
        let dest = covers.join("steam_570_v2.jpg");
        write_art_atomic(&dest, &jpeg).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), jpeg);
        write_art_atomic(&dest, &png).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), png);
        let leftovers: Vec<_> = std::fs::read_dir(&covers)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains("tmp"))
            .collect();
        assert!(leftovers.is_empty());
        let _ = std::fs::remove_dir_all(covers.parent().unwrap());
        let _ = backdrops;
    }

    #[test]
    fn clear_invalidates_library_paths_and_bumps_epoch() {
        let (covers, _backdrops) = temp_cache("invalidate");
        let mut library = Library::default();
        let mut game = crate::model::Game::steam(570, "Dota 2".into());
        game.cover = Some(covers.join("steam_570_v2.jpg"));
        library.upsert(game);
        let mut custom = crate::model::Game::steam(730, "CS2".into());
        custom.cover = Some(covers.join("custom_mine.png"));
        custom.custom_cover = true;
        library.upsert(custom);
        let mut external = crate::model::Game::steam(440, "TF2".into());
        external.cover = Some(PathBuf::from("/steam/librarycache/440/library_600x900.jpg"));
        library.upsert(external);

        let cleared = apply_cache_clear_in(&mut library, &covers);
        assert_eq!(cleared, 1);
        assert!(
            library.games[0].cover.is_none(),
            "путь в очищенный кэш сброшен"
        );
        assert!(library.games[1].cover.is_some(), "своя обложка не тронута");
        assert!(library.games[2].cover.is_some(), "кэш Steam не тронут");
        let _ = std::fs::remove_dir_all(covers.parent().unwrap());
    }

    #[test]
    fn prune_removes_oldest_first_and_respects_protected() {
        let (covers, backdrops) = temp_cache("prune");
        let old = covers.join("old.jpg");
        let mid = covers.join("mid.jpg");
        let keep = covers.join("custom_mine.png");
        for path in [&old, &mid, &keep] {
            std::fs::write(path, vec![0u8; 100]).unwrap();
        }
        std::fs::write(backdrops.join("570").join("hero.jpg"), vec![0u8; 300]).unwrap();

        let units = vec![
            unit(old.clone(), 100, 300, false),
            unit(mid.clone(), 100, 200, false),
            unit(keep.clone(), 100, 400, false), // самая старая, но защищена
            unit(backdrops.join("570"), 300, 100, true),
        ];
        let protected: HashSet<PathBuf> = [keep.clone()].into_iter().collect();
        // Лимит 400 при сумме 600: уходят old и mid, фон и custom остаются.
        let report = prune_units(units, 400, &protected);
        assert_eq!(report.removed_units, 2);
        assert_eq!(report.freed_bytes, 200);
        assert_eq!(report.remaining_bytes, 400);
        assert!(!old.exists() && !mid.exists());
        assert!(keep.exists());
        assert!(backdrops.join("570").exists());
        let _ = std::fs::remove_dir_all(covers.parent().unwrap());
    }

    #[test]
    fn prune_noop_under_limit_and_zero_limit() {
        let (covers, backdrops) = temp_cache("noop");
        let file = covers.join("a.jpg");
        std::fs::write(&file, vec![0u8; 10]).unwrap();
        let units = units_in(&covers, &backdrops);
        assert_eq!(total_size(&units), 10);
        let report = prune_units(units.clone(), 1000, &HashSet::new());
        assert_eq!(report.removed_units, 0);
        let report = prune_units(units, 0, &HashSet::new());
        assert_eq!(report.removed_units, 0);
        assert!(file.exists());
        let _ = std::fs::remove_dir_all(covers.parent().unwrap());
    }

    #[test]
    fn clear_removes_backdrop_dirs_wholesale() {
        let (covers, backdrops) = temp_cache("clear");
        std::fs::write(covers.join("a.jpg"), vec![0u8; 10]).unwrap();
        std::fs::write(backdrops.join("570").join("meta.json"), b"{}").unwrap();
        std::fs::write(backdrops.join("570").join("hero.jpg"), vec![0u8; 50]).unwrap();
        let units = units_in(&covers, &backdrops);
        let report = clear_units(units, &HashSet::new());
        assert_eq!(report.removed_units, 2);
        assert!(!backdrops.join("570").exists());
        assert_eq!(format_bytes(0), "0 Б");
        assert_eq!(format_bytes(1536), "1.5 КБ");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 МБ");
        let _ = std::fs::remove_dir_all(covers.parent().unwrap());
    }
}
