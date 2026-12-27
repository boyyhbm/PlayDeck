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
use std::time::SystemTime;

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

/// Текущий размер кэша арта PlayDeck в байтах.
pub fn art_cache_size() -> u64 {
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
            remaining_bytes: art_cache_size(),
            ..Default::default()
        };
    }
    let units = units_in(&Library::covers_dir(), &Library::backdrops_dir());
    prune_units(
        units,
        limit_mb.saturating_mul(1024 * 1024),
        &protected_paths(library, selected_id),
    )
}

/// Полная очистка кэша арта (кнопка в настройках).
pub fn clear_art_cache(library: &Library, selected_id: Option<&str>) -> PruneReport {
    let units = units_in(&Library::covers_dir(), &Library::backdrops_dir());
    clear_units(units, &protected_paths(library, selected_id))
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
