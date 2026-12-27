//! Галерея скриншотов (этап 3, пункт 8): Steam userdata
//! screenshots и Windows Captures / папка скриншотов ОС.
//! Только чтение локальных папок; «сделать фоном» пишет путь в
//! настройки профиля, файл не копируется и не изменяется.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Screenshot {
    pub path: PathBuf,
    /// Unix-время изменения файла (для сортировки и подписи).
    pub modified_unix: i64,
    /// Откуда: "steam" | "captures" | "pictures".
    pub source: &'static str,
}

const IMAGE_EXTS: [&str; 4] = ["jpg", "jpeg", "png", "webp"];
pub const MAX_SCREENSHOTS: usize = 200;

fn is_image(path: &Path) -> bool {
    path.extension()
        .map(|e| IMAGE_EXTS.contains(&e.to_string_lossy().to_lowercase().as_str()))
        .unwrap_or(false)
}

fn collect_dir(dir: &Path, source: &'static str, out: &mut Vec<Screenshot>, depth: usize) {
    if depth > 4 || out.len() >= MAX_SCREENSHOTS {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            // Миниатюры Steam лежат в thumbnails — не галерея.
            if path.file_name().map(|n| n == "thumbnails").unwrap_or(false) {
                continue;
            }
            collect_dir(&path, source, out, depth + 1);
        } else if is_image(&path) {
            let modified_unix = entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            out.push(Screenshot {
                path,
                modified_unix,
                source,
            });
            if out.len() >= MAX_SCREENSHOTS {
                return;
            }
        }
    }
}

/// Скриншоты из заданных корней (чистая часть — тестируется на
/// временной папке). Сортировка: свежие первыми.
pub fn scan_roots(roots: &[(PathBuf, &'static str)]) -> Vec<Screenshot> {
    let mut out = Vec::new();
    for (root, source) in roots {
        collect_dir(root, source, &mut out, 0);
    }
    out.sort_by(|a, b| {
        b.modified_unix
            .cmp(&a.modified_unix)
            .then_with(|| a.path.cmp(&b.path))
    });
    out.truncate(MAX_SCREENSHOTS);
    out
}

/// Корни галереи на этой машине: Steam userdata (все аккаунты),
/// Windows Videos/Captures и Pictures/Screenshots, на Linux —
/// Pictures/Screenshots. Несуществующие папки просто пропускаются.
pub fn gallery_roots() -> Vec<(PathBuf, &'static str)> {
    let mut roots = Vec::new();
    if let Some(steam_dir) = crate::steam::find_steam_dir() {
        let userdata = steam_dir.join("userdata");
        if let Ok(entries) = std::fs::read_dir(&userdata) {
            for entry in entries.flatten() {
                // userdata/<id>/760/remote/<appid>/screenshots
                roots.push((entry.path().join("760").join("remote"), "steam"));
            }
        }
    }
    if let Some(home) = dirs::home_dir() {
        if cfg!(windows) {
            roots.push((home.join("Videos").join("Captures"), "captures"));
        }
        roots.push((home.join("Pictures").join("Screenshots"), "pictures"));
    }
    roots
}

pub fn scan_gallery() -> Vec<Screenshot> {
    scan_roots(&gallery_roots())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_collects_images_sorted_and_skips_thumbnails() {
        let dir = std::env::temp_dir().join(format!("playdeck-gallery-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("760/remote/570/screenshots/thumbnails")).unwrap();
        std::fs::create_dir_all(dir.join("760/remote/570/screenshots")).unwrap();
        std::fs::write(dir.join("760/remote/570/screenshots/a.jpg"), b"x").unwrap();
        std::fs::write(
            dir.join("760/remote/570/screenshots/thumbnails/a.jpg"),
            b"x",
        )
        .unwrap();
        std::fs::write(dir.join("760/remote/570/screenshots/readme.txt"), b"x").unwrap();
        std::fs::write(dir.join("b.png"), b"x").unwrap();
        let shots = scan_roots(&[(dir.clone(), "steam")]);
        assert_eq!(shots.len(), 2);
        assert!(shots.iter().all(|s| s.source == "steam"));
        assert!(scan_roots(&[(dir.join("нет"), "steam")]).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
