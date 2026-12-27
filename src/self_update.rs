//! Самообновление PlayDeck из релиза GitHub.
//!
//! Поток: скачать exe-ассет релиза с прогрессом → проверить
//! SHA-256, если хэш опубликован (digest из GitHub API или
//! `playdeck.exe.sha256` рядом в релизе) → заменить текущий exe
//! с откатом при неудаче → предложить перезапуск.
//!
//! Если хэш в релизе не опубликован, обновление всё равно
//! возможно, но только после явного подтверждения, где честно
//! сказано, что проверить файл нельзя и доверие — только к
//! GitHub и HTTPS. Подписи кода у PlayDeck нет, поэтому Windows
//! SmartScreen может предупреждать и о скачанном вручную exe, и
//! о самообновлённом (см. README).
//!
//! Замена работающего exe на Windows: файл нельзя перезаписать,
//! но можно переименовать. Схема: новый файл пишем рядом
//! (`playdeck.exe.new`), текущий переименовываем в
//! `playdeck.exe.old`, новый — на место текущего. Если второй
//! шаг не удался, откатываем `.old` обратно. `.old` удаляется
//! при следующем старте, когда он уже не запущен.

use crate::sha256::sha256_hex;
use crate::updates::UpdateInfo;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Предел размера скачиваемого exe: защита от битого/подменённого
/// ассета гигантского размера.
const MAX_EXE_BYTES: u64 = 200 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelfUpdateOutcome {
    pub version: String,
    /// Хэш был опубликован и совпал.
    pub hash_verified: bool,
    /// Куда уехал предыдущий exe (удалится при следующем старте).
    pub backup_path: PathBuf,
}

/// Разобрать файл с хэшем: `<hash>  playdeck.exe`, `<hash> *name`
/// или просто `<hash>`. Если строк несколько, предпочитаем строку
/// с именем нашего файла.
pub fn parse_sha256_file(text: &str, file_name: &str) -> Option<String> {
    let mut fallback = None;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else { continue };
        let hash = hash.trim().to_lowercase();
        if hash.len() != 64 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        let name = parts.next().unwrap_or("").trim_start_matches('*');
        if name.eq_ignore_ascii_case(file_name) {
            return Some(hash);
        }
        if fallback.is_none() {
            fallback = Some(hash);
        }
    }
    fallback
}

pub fn verify_sha256(bytes: &[u8], expected_hex: &str) -> bool {
    sha256_hex(bytes).eq_ignore_ascii_case(expected_hex.trim())
}

/// Скачать файл с прогрессом `(скачано, всего_если_известно)`.
/// Блокирующая: вызывать из фоновой задачи.
pub fn download_with_progress(
    url: &str,
    progress: &dyn Fn(u64, Option<u64>),
) -> Result<Vec<u8>, String> {
    let agent = crate::net::agent_long();
    let mut resp = agent
        .get(url)
        .call()
        .map_err(|e| format!("скачивание обновления: {e}"))?;
    let total = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    if total.map(|t| t > MAX_EXE_BYTES).unwrap_or(false) {
        return Err("err_update_too_big".into());
    }
    let mut reader = resp.body_mut().as_reader();
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|e| format!("скачивание обновления: {e}"))?;
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(&buffer[..read]);
        if bytes.len() as u64 > MAX_EXE_BYTES {
            return Err("err_update_too_big".into());
        }
        progress(bytes.len() as u64, total);
    }
    if bytes.is_empty() {
        return Err("err_update_empty".into());
    }
    Ok(bytes)
}

fn sibling_with_suffix(exe: &Path, suffix: &str) -> PathBuf {
    let mut name = exe
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "playdeck".into());
    name.push_str(suffix);
    exe.with_file_name(name)
}

/// Заменить exe новым содержимым с откатом. Возвращает путь
/// резервной копии предыдущего exe.
pub fn replace_exe(current_exe: &Path, new_bytes: &[u8]) -> Result<PathBuf, String> {
    if new_bytes.is_empty() {
        return Err("err_update_empty_exe".into());
    }
    let new_path = sibling_with_suffix(current_exe, ".new");
    let backup_path = sibling_with_suffix(current_exe, ".old");
    // 1. Новый файл рядом, полностью записанный и сброшенный на диск.
    {
        use std::io::Write;
        let mut file = std::fs::File::create(&new_path)
            .map_err(|e| format!("не удалось записать {}: {e}", new_path.display()))?;
        file.write_all(new_bytes)
            .map_err(|e| format!("не удалось записать {}: {e}", new_path.display()))?;
        file.sync_all()
            .map_err(|e| format!("не удалось записать {}: {e}", new_path.display()))?;
    }
    // 2. Текущий exe в резервную копию (работающий exe на Windows
    //    переименовать можно, перезаписать — нет).
    let _ = std::fs::remove_file(&backup_path);
    if current_exe.exists() {
        std::fs::rename(current_exe, &backup_path).map_err(|e| {
            let _ = std::fs::remove_file(&new_path);
            format!("не удалось отложить текущий exe: {e}")
        })?;
    }
    // 3. Новый на место текущего; при неудаче — откат.
    match std::fs::rename(&new_path, current_exe) {
        Ok(()) => Ok(backup_path),
        Err(e) => {
            let rollback = std::fs::rename(&backup_path, current_exe);
            let _ = std::fs::remove_file(&new_path);
            match rollback {
                Ok(()) => Err(format!(
                    "не удалось поставить новый exe ({e}); предыдущая версия возвращена на место"
                )),
                Err(rollback_e) => Err(format!(
                    "не удалось поставить новый exe ({e}) и откатить старый ({rollback_e}); \
                     предыдущая версия лежит как {}",
                    backup_path.display()
                )),
            }
        }
    }
}

/// Убрать `playdeck.exe.old` после успешного самообновления.
/// Вызывать при старте; если файл ещё занят прошлым процессом,
/// просто попробуем в следующий раз.
pub fn cleanup_old_exe() {
    if let Ok(exe) = std::env::current_exe() {
        let old = sibling_with_suffix(&exe, ".old");
        if old.exists() && std::fs::remove_file(&old).is_ok() {
            crate::log::info(format!(
                "самообновление: удалён старый exe {}",
                old.display()
            ));
        }
        let new = sibling_with_suffix(&exe, ".new");
        if new.exists() {
            let _ = std::fs::remove_file(&new);
        }
    }
}

/// Полное самообновление: скачать, проверить хэш (если опубликован),
/// заменить exe. Блокирующая: вызывать из фоновой задачи.
/// `progress(скачано, всего)` дёргается по ходу скачивания.
pub fn perform_self_update(
    info: &UpdateInfo,
    progress: &dyn Fn(u64, Option<u64>),
) -> Result<SelfUpdateOutcome, String> {
    let exe_asset = info.exe_asset().ok_or_else(|| {
        "в релизе нет exe для самообновления (только установщик или нет файлов); \
         обновись вручную со страницы релиза"
            .to_string()
    })?;
    crate::log::info(format!(
        "самообновление: скачиваем {} ({})",
        exe_asset.name,
        crate::cache::format_bytes(exe_asset.size)
    ));
    let bytes = download_with_progress(&exe_asset.download_url, progress)?;
    if exe_asset.size > 0 && bytes.len() as u64 != exe_asset.size {
        return Err(format!(
            "размер скачанного файла не совпал с релизом ({} вместо {}), обновление отменено",
            bytes.len(),
            exe_asset.size
        ));
    }
    // Хэш: сначала digest из GitHub API, затем .sha256 ассет.
    let mut expected_hash = exe_asset.sha256.clone();
    if expected_hash.is_none() {
        if let Some(hash_asset) = info.hash_asset_for(exe_asset) {
            let hash_bytes = download_with_progress(&hash_asset.download_url, &|_, _| {})?;
            let text = String::from_utf8_lossy(&hash_bytes);
            expected_hash = parse_sha256_file(&text, &exe_asset.name);
            if expected_hash.is_none() {
                return Err(format!(
                    "файл {} в релизе не содержит понятного SHA-256, обновление отменено",
                    hash_asset.name
                ));
            }
        }
    }
    let hash_verified = match &expected_hash {
        Some(expected) => {
            if !verify_sha256(&bytes, expected) {
                return Err(
                    "SHA-256 скачанного exe не совпал с опубликованным, обновление отменено".into(),
                );
            }
            true
        }
        None => {
            crate::log::warn(
                "самообновление: хэш в релизе не опубликован, файл не проверен по хэшу",
            );
            false
        }
    };
    let current_exe = std::env::current_exe()
        .map_err(|e| format!("не удалось определить путь текущего exe: {e}"))?;
    let backup_path = replace_exe(&current_exe, &bytes)?;
    crate::log::info(format!(
        "самообновление: PlayDeck {} установлен (хэш проверен: {}), старый exe: {}",
        info.latest,
        if hash_verified { "да" } else { "нет" },
        backup_path.display()
    ));
    Ok(SelfUpdateOutcome {
        version: info.latest.clone(),
        hash_verified,
        backup_path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sha256_file_formats() {
        let hash = "a".repeat(64);
        let other = "b".repeat(64);
        assert_eq!(
            parse_sha256_file(&format!("{hash}  playdeck.exe\n"), "playdeck.exe"),
            Some(hash.clone())
        );
        assert_eq!(
            parse_sha256_file(&format!("{hash} *playdeck.exe"), "playdeck.exe"),
            Some(hash.clone())
        );
        assert_eq!(parse_sha256_file(&hash, "playdeck.exe"), Some(hash.clone()));
        // Строка именно нашего файла побеждает первую попавшуюся.
        let text = format!("{other}  other.exe\n{hash}  playdeck.exe\n");
        assert_eq!(parse_sha256_file(&text, "playdeck.exe"), Some(hash));
        assert_eq!(parse_sha256_file("не хэш", "playdeck.exe"), None);
        assert!(verify_sha256(
            b"abc",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        ));
        assert!(!verify_sha256(b"abd", &"a".repeat(64)));
    }

    #[test]
    fn replace_exe_swaps_and_keeps_backup() {
        let dir = std::env::temp_dir().join(format!("playdeck-selfupdate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("playdeck.exe");
        std::fs::write(&exe, b"old-version").unwrap();
        let backup = replace_exe(&exe, b"new-version").unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new-version");
        assert_eq!(std::fs::read(&backup).unwrap(), b"old-version");
        assert!(!dir.join("playdeck.exe.new").exists());
        // Пустой новый exe не трогает текущий.
        assert!(replace_exe(&exe, b"").is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"new-version");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
