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

/// Проверка URL скачивания самообновления (B14): только HTTPS и
/// только хосты GitHub, а для github.com — только репозиторий
/// PlayDeck. Ответ API/редирект на чужой хост не должен приводить
/// к установке чужого exe, даже если JSON подменили.
pub fn validate_download_url(url: &str) -> Result<(), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| format!("обновление: URL не HTTPS: {url}"))?;
    let (host, path) = match rest.split_once('/') {
        Some((host, path)) => (host, path),
        None => (rest, ""),
    };
    let host = host
        .split('@')
        .next_back()
        .unwrap_or(host)
        .split(':')
        .next()
        .unwrap_or(host)
        .to_lowercase();
    let ok = match host.as_str() {
        "github.com" => path
            .to_lowercase()
            .starts_with("boyyhbm/playdeck/releases/download/"),
        // CDN ассетов релизов GitHub (сюда ведёт редирект с github.com;
        // прямой URL из API тоже может быть таким).
        "objects.githubusercontent.com" | "release-assets.githubusercontent.com" => true,
        _ => false,
    };
    if ok {
        Ok(())
    } else {
        Err(format!(
            "обновление: хост/путь URL не из GitHub PlayDeck, скачивание отменено: {url}"
        ))
    }
}

/// Проверка, что скачанное — настоящий Windows PE exe (MZ + PE
/// заголовок, разумные секции), а не HTML/архив/скрипт, который
/// потом ляжет вместо playdeck.exe.
pub fn validate_pe_executable(bytes: &[u8]) -> Result<(), String> {
    let err = |what: &str| Err(format!("обновление: скачанный файл не PE exe ({what})"));
    if bytes.len() < 0x40 || &bytes[0..2] != b"MZ" {
        return err("нет MZ");
    }
    let pe_offset = u32::from_le_bytes(bytes[0x3C..0x40].try_into().unwrap()) as usize;
    if pe_offset > 16 * 1024 * 1024 || pe_offset + 24 > bytes.len() {
        return err("e_lfanew вне файла");
    }
    if &bytes[pe_offset..pe_offset + 4] != b"PE\0\0" {
        return err("нет PE-сигнатуры");
    }
    let coff = pe_offset + 4;
    let machine = u16::from_le_bytes(bytes[coff..coff + 2].try_into().unwrap());
    // x86_64, x86, ARM64 — всё, что PlayDeck реально может получить.
    if !matches!(machine, 0x8664 | 0x014C | 0xAA64) {
        return err("неизвестная архитектура");
    }
    let sections = u16::from_le_bytes(bytes[coff + 2..coff + 4].try_into().unwrap());
    if sections == 0 || sections > 96 {
        return err("неразумное число секций");
    }
    let optional_size =
        u16::from_le_bytes(bytes[coff + 16..coff + 18].try_into().unwrap()) as usize;
    let optional = coff + 20;
    if optional + optional_size > bytes.len() || optional_size < 2 {
        return err("optional header вне файла");
    }
    let magic = u16::from_le_bytes(bytes[optional..optional + 2].try_into().unwrap());
    if !matches!(magic, 0x10B | 0x20B) {
        return err("неизвестный optional magic");
    }
    Ok(())
}

// --- Маркер успешного старта и откат (B14) --------------------------------
//
// После замены exe пишется pending-маркер (версия, путь бэкапа,
// число попыток старта). Новая версия при первом старте помечает
// попытку; если процесс прожил SUCCESS_DELAY и дошёл до рабочего
// состояния (main ставит таймер), маркер и .old удаляются. Если
// новая версия упала до подтверждения, следующий старт видит
// attempts>=1 без успеха и откатывает .old на место, запуская его.
// cleanup_old_exe маркер уважает и бэкап до подтверждения не трёт.

/// Сколько новая версия должна прожить, чтобы старт считался успешным.
pub const SUCCESS_DELAY_SECS: u64 = 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingUpdate {
    pub version: String,
    pub backup_path: PathBuf,
    pub attempts: u32,
}

fn pending_marker_path(config_dir: &Path) -> PathBuf {
    config_dir.join("update-pending.txt")
}

pub fn write_pending_marker(
    config_dir: &Path,
    version: &str,
    backup_path: &Path,
    attempts: u32,
) -> std::io::Result<()> {
    std::fs::create_dir_all(config_dir)?;
    let text = format!(
        "version={version}\nattempts={attempts}\nbackup={}\n",
        backup_path.display()
    );
    crate::cache::write_art_atomic(&pending_marker_path(config_dir), text.as_bytes())
}

pub fn read_pending_marker(config_dir: &Path) -> Option<PendingUpdate> {
    let text = std::fs::read_to_string(pending_marker_path(config_dir)).ok()?;
    let mut version = None;
    let mut backup_path = None;
    let mut attempts = 0;
    for line in text.lines() {
        if let Some((key, value)) = line.split_once('=') {
            match key.trim() {
                "version" => version = Some(value.trim().to_string()),
                "backup" => backup_path = Some(PathBuf::from(value.trim())),
                "attempts" => attempts = value.trim().parse().unwrap_or(0),
                _ => {}
            }
        }
    }
    Some(PendingUpdate {
        version: version?,
        backup_path: backup_path?,
        attempts,
    })
}

pub fn clear_pending_marker(config_dir: &Path) {
    let _ = std::fs::remove_file(pending_marker_path(config_dir));
}

/// Что делать при старте с учётом pending-обновления.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartupUpdateAction {
    /// Обновления в ожидании нет.
    None,
    /// Мы — новая версия, первая попытка: main должен через
    /// SUCCESS_DELAY подтвердить успех (mark_update_success).
    FirstLaunchOfNew,
    /// Новая версия уже пыталась стартовать и не подтвердила успех:
    /// бэкап возвращён на место exe, вызывающий запускает его и
    /// завершается. Путь — восстановленный exe.
    RolledBack(PathBuf),
    /// Маркер от чужой/старой версии или бэкапа нет: маркер убран.
    StaleMarkerCleared,
}

/// Проверка pending-обновления при старте. `current_version` —
/// версия этого процесса, `exe_path` — его exe. Откат физически
/// выполняется здесь (переименование файлов), запуск
/// восстановленного exe — на вызывающем (main).
pub fn check_pending_update(
    config_dir: &Path,
    exe_path: &Path,
    current_version: &str,
) -> StartupUpdateAction {
    let Some(pending) = read_pending_marker(config_dir) else {
        return StartupUpdateAction::None;
    };
    if pending.version != current_version {
        if pending.attempts == 0 {
            // Обновление установлено, но новая версия ещё не
            // запускалась (мы — старая): маркер не трогаем.
            return StartupUpdateAction::None;
        }
        // Мы не та версия, что обновлялась, а попытка уже была:
        // откат уже произошёл или пользователь вмешался вручную.
        clear_pending_marker(config_dir);
        return StartupUpdateAction::StaleMarkerCleared;
    }
    if pending.attempts == 0 {
        // Первая попытка новой версии: фиксируем её до UI, чтобы
        // падение до подтверждения было видно следующему старту.
        let _ = write_pending_marker(config_dir, &pending.version, &pending.backup_path, 1);
        return StartupUpdateAction::FirstLaunchOfNew;
    }
    // Попытка уже была, успеха не подтвердили — откат.
    if !pending.backup_path.exists() {
        crate::log::error(
            "самообновление: новая версия не подтвердила старт, но бэкап exe отсутствует, откатывать нечего",
        );
        clear_pending_marker(config_dir);
        return StartupUpdateAction::StaleMarkerCleared;
    }
    let broken = sibling_with_suffix(exe_path, ".broken");
    let _ = std::fs::remove_file(&broken);
    let renamed_current = !exe_path.exists() || std::fs::rename(exe_path, &broken).is_ok();
    if renamed_current && std::fs::rename(&pending.backup_path, exe_path).is_ok() {
        crate::log::error(format!(
            "самообновление: версия {} не подтвердила успешный старт, откатились на предыдущую (битая копия: {})",
            pending.version,
            broken.display()
        ));
        clear_pending_marker(config_dir);
        StartupUpdateAction::RolledBack(exe_path.to_path_buf())
    } else {
        crate::log::error(
            "самообновление: откат не удался (файлы заняты?), маркер оставлен для следующей попытки",
        );
        StartupUpdateAction::None
    }
}

/// Подтвердить успешный старт новой версии: убрать маркер и бэкап.
pub fn mark_update_success(config_dir: &Path, exe_path: &Path) {
    if read_pending_marker(config_dir).is_some() {
        clear_pending_marker(config_dir);
        let old = sibling_with_suffix(exe_path, ".old");
        let _ = std::fs::remove_file(&old);
        crate::log::info("самообновление: успешный старт новой версии подтверждён");
    }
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
    validate_download_url(url)?;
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
    validate_pe_executable(new_bytes)?;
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
    // Пока обновление не подтвердило успешный старт, .old — это
    // путь отката, удалять его нельзя (B14).
    if read_pending_marker(&crate::model::Library::config_dir()).is_some() {
        return;
    }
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
    validate_pe_executable(&bytes)?;
    let current_exe = std::env::current_exe()
        .map_err(|e| format!("не удалось определить путь текущего exe: {e}"))?;
    let backup_path = replace_exe(&current_exe, &bytes)?;
    // Маркер отката: если новая версия не подтвердит успешный
    // старт, следующий запуск вернёт этот бэкап на место.
    if let Err(e) = write_pending_marker(
        &crate::model::Library::config_dir(),
        &info.latest,
        &backup_path,
        0,
    ) {
        crate::log::warn(format!(
            "самообновление: маркер отката не записан ({e}), откат при неудачном старте недоступен"
        ));
    }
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

    /// Минимальный валидный PE32+ x86_64 для тестов.
    fn fake_pe(marker: u8) -> Vec<u8> {
        let mut pe = vec![0u8; 512];
        pe[0] = b'M';
        pe[1] = b'Z';
        pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        let coff = 0x84;
        pe[coff..coff + 2].copy_from_slice(&0x8664u16.to_le_bytes());
        pe[coff + 2..coff + 4].copy_from_slice(&1u16.to_le_bytes());
        pe[coff + 16..coff + 18].copy_from_slice(&240u16.to_le_bytes());
        pe[coff + 20..coff + 22].copy_from_slice(&0x20Bu16.to_le_bytes());
        pe[400] = marker;
        pe
    }

    #[test]
    fn replace_exe_swaps_and_keeps_backup() {
        let dir = std::env::temp_dir().join(format!("playdeck-selfupdate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("playdeck.exe");
        std::fs::write(&exe, fake_pe(1)).unwrap();
        let backup = replace_exe(&exe, &fake_pe(2)).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), fake_pe(2));
        assert_eq!(std::fs::read(&backup).unwrap(), fake_pe(1));
        assert!(!dir.join("playdeck.exe.new").exists());
        // Пустой и не-PE новый exe не трогают текущий.
        assert!(replace_exe(&exe, b"").is_err());
        assert!(replace_exe(&exe, b"<html>not an exe</html>").is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), fake_pe(2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn download_url_host_is_validated() {
        assert!(validate_download_url(
            "https://github.com/boyyhbm/PlayDeck/releases/download/v0.6.0/playdeck.exe"
        )
        .is_ok());
        assert!(validate_download_url(
            "https://objects.githubusercontent.com/github-production-release-asset/1/playdeck.exe"
        )
        .is_ok());
        assert!(validate_download_url(
            "https://release-assets.githubusercontent.com/github-production-release-asset/1/x"
        )
        .is_ok());
        // Чужой хост, чужой репозиторий, http, подмена поддоменом.
        assert!(validate_download_url("https://evil.example/playdeck.exe").is_err());
        assert!(validate_download_url(
            "https://github.com/evil/PlayDeck/releases/download/v1/x.exe"
        )
        .is_err());
        assert!(validate_download_url(
            "http://github.com/boyyhbm/PlayDeck/releases/download/v1/x.exe"
        )
        .is_err());
        assert!(validate_download_url(
            "https://github.com.evil.example/boyyhbm/PlayDeck/releases/download/v1/x.exe"
        )
        .is_err());
        assert!(validate_download_url("https://user@evil.example/x").is_err());
    }

    #[test]
    fn pe_validation_rejects_non_exe() {
        assert!(validate_pe_executable(&fake_pe(1)).is_ok());
        assert!(validate_pe_executable(b"").is_err());
        assert!(validate_pe_executable(b"MZ").is_err());
        let mut broken = fake_pe(1);
        broken[0x80] = b'X';
        assert!(validate_pe_executable(&broken).is_err());
        let mut wrong_arch = fake_pe(1);
        wrong_arch[0x84..0x86].copy_from_slice(&0x1234u16.to_le_bytes());
        assert!(validate_pe_executable(&wrong_arch).is_err());
    }

    #[test]
    fn pending_update_rolls_back_after_failed_start() {
        let dir = std::env::temp_dir().join(format!("playdeck-rollback-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("playdeck.exe");
        let backup = dir.join("playdeck.exe.old");
        std::fs::write(&exe, fake_pe(2)).unwrap(); // новая версия
        std::fs::write(&backup, fake_pe(1)).unwrap(); // старая
        write_pending_marker(&dir, "0.6.0", &backup, 0).unwrap();

        // Старая версия до перезапуска маркер не трогает.
        assert_eq!(
            check_pending_update(&dir, &exe, "0.5.0"),
            StartupUpdateAction::None
        );
        // Первый старт новой: попытка зафиксирована.
        assert_eq!(
            check_pending_update(&dir, &exe, "0.6.0"),
            StartupUpdateAction::FirstLaunchOfNew
        );
        assert_eq!(read_pending_marker(&dir).unwrap().attempts, 1);
        // Упала до подтверждения: следующий старт откатывает.
        assert_eq!(
            check_pending_update(&dir, &exe, "0.6.0"),
            StartupUpdateAction::RolledBack(exe.clone())
        );
        assert_eq!(std::fs::read(&exe).unwrap(), fake_pe(1));
        assert_eq!(
            std::fs::read(dir.join("playdeck.exe.broken")).unwrap(),
            fake_pe(2)
        );
        assert!(read_pending_marker(&dir).is_none());

        // Успешный старт: маркер и бэкап убираются, отката нет.
        std::fs::write(&exe, fake_pe(2)).unwrap();
        std::fs::write(&backup, fake_pe(1)).unwrap();
        write_pending_marker(&dir, "0.6.0", &backup, 0).unwrap();
        assert_eq!(
            check_pending_update(&dir, &exe, "0.6.0"),
            StartupUpdateAction::FirstLaunchOfNew
        );
        mark_update_success(&dir, &exe);
        assert!(read_pending_marker(&dir).is_none());
        assert!(!backup.exists());
        assert_eq!(
            check_pending_update(&dir, &exe, "0.6.0"),
            StartupUpdateAction::None
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
