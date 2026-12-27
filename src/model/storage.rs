//! Надёжное хранение JSON (разрезано из model.rs).

use super::now_unix;
use serde::{de::DeserializeOwned, Serialize};
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Надёжное хранение JSON: атомарная запись + резервная копия.
//
// Запись: пишем во временный файл рядом, fsync, затем rename поверх
// основного (на Windows rename не перезаписывает — сначала уводим старый
// в .bak, потом переименовываем; окно неконсистентности минимально, а
// .bak всегда содержит предыдущую рабочую версию).
// Чтение: битый основной файл НЕ стирает данные молча — восстанавливаем
// из .bak и возвращаем предупреждение для тоста; если и бэкап битый,
// битый файл сохраняется рядом как .corrupt-<время> для ручного разбора.
// ---------------------------------------------------------------------------

pub(super) fn backup_path(path: &Path) -> PathBuf {
    path.with_extension("json.bak")
}

pub fn save_json_atomic<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    static TMP_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let tmp = path.with_extension(format!(
        "json.tmp{}-{}",
        std::process::id(),
        TMP_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    {
        use std::io::Write;
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
    }
    // Предыдущая версия становится резервной копией.
    if path.exists() {
        let _ = std::fs::copy(path, backup_path(path));
    }
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(_) => {
            // Windows: rename поверх существующего файла запрещён.
            let bak = backup_path(path);
            let _ = std::fs::remove_file(&bak);
            if path.exists() {
                std::fs::rename(path, &bak)?;
            }
            std::fs::rename(&tmp, path)
        }
    }
}

/// Загрузить JSON с восстановлением из резервной копии.
/// Возвращает (значение, предупреждение для пользователя).
pub fn load_json<T: DeserializeOwned>(path: &Path) -> (Option<T>, Option<String>) {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "файл".into());
    let main_text = match std::fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => {
            crate::log::warn(format!(
                "load_json: {name} не читается ({e}), пробуем резервную копию"
            ));
            None
        }
    };
    let Some(text) = main_text else {
        // Основного файла нет. Если резервная копия жива — это не
        // первый запуск, а потерянный файл (сбой записи, чистка,
        // антивирус): восстанавливаем из .bak, а не затираем
        // данные дефолтом при следующем сохранении.
        if let Ok(bak_text) = std::fs::read_to_string(backup_path(path)) {
            if let Ok(value) = serde_json::from_str::<T>(&bak_text) {
                crate::log::warn(format!(
                    "load_json: {name} отсутствует, восстановлен из резервной копии"
                ));
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(path, &bak_text);
                return (
                    Some(value),
                    Some(format!(
                        "Файл {name} отсутствовал — данные восстановлены из резервной копии"
                    )),
                );
            }
            crate::log::warn(format!(
                "load_json: {name} отсутствует и резервная копия не читается"
            ));
            return (
                None,
                Some(format!(
                    "Файл {name} отсутствовал, а резервная копия повреждена"
                )),
            );
        }
        return (None, None); // ни файла, ни бэкапа — первый запуск
    };
    match serde_json::from_str::<T>(&text) {
        Ok(value) => (Some(value), None),
        Err(parse_error) => {
            crate::log::warn(format!(
                "load_json: {name} повреждён ({parse_error}), пробуем резервную копию"
            ));
            // Основной файл битый: пробуем резервную копию.
            if let Ok(bak_text) = std::fs::read_to_string(backup_path(path)) {
                if let Ok(value) = serde_json::from_str::<T>(&bak_text) {
                    // Восстанавливаем основной файл из бэкапа.
                    let _ = std::fs::write(path, &bak_text);
                    crate::log::warn(format!("load_json: {name} восстановлен из резервной копии"));
                    return (
                        Some(value),
                        Some(format!(
                            "Файл {name} был повреждён — данные восстановлены из резервной копии"
                        )),
                    );
                }
            }
            crate::log::error(format!(
                "load_json: {name} и резервная копия повреждены, данные не восстановлены"
            ));
            // Восстановить не удалось: не теряем битый файл молча,
            // откладываем его рядом и честно предупреждаем.
            let corrupt = path.with_extension(format!("json.corrupt-{}", now_unix()));
            let _ = std::fs::rename(path, &corrupt);
            (
                None,
                Some(format!(
                    "Файл {name} повреждён и не восстановился; копия сохранена как {}",
                    corrupt
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                )),
            )
        }
    }
}
