//! Бэкап сейвов в свою папку (этап 3, пункт 17) для игр без
//! облака: папку сейвов пользователь выбирает вручную, бэкап —
//! копия с датой в папке данных PlayDeck. Восстановление только
//! из UI с подтверждением и предварительным бэкапом текущего
//! состояния; файлы при восстановлении перезаписываются поверх,
//! лишние файлы в папке сейвов не удаляются.

use crate::model::{now_unix, Library};
use std::path::{Path, PathBuf};

/// Лимиты защиты от случайного выбора огромной папки (диск C:\).
pub const MAX_BACKUP_FILES: usize = 20_000;
pub const MAX_BACKUP_BYTES: u64 = 4 * 1024 * 1024 * 1024;

pub fn backups_root() -> PathBuf {
    Library::config_dir().join("save-backups")
}

fn sanitize_game_id(game_id: &str) -> String {
    game_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(80)
        .collect()
}

/// `20261227-231500` из unix (UTC) для имени папки бэкапа.
pub fn timestamp_name(unix: i64) -> String {
    let days = unix.div_euclid(86_400);
    let secs = unix.rem_euclid(86_400);
    // civil-from-days (Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CopyReport {
    pub files: usize,
    pub bytes: u64,
}

fn copy_tree(src: &Path, dst: &Path, report: &mut CopyReport) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| format!("{}: {e}", dst.display()))?;
    let entries = std::fs::read_dir(src).map_err(|e| format!("{}: {e}", src.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        let file_type = entry.file_type().map_err(|e| e.to_string())?;
        if file_type.is_dir() {
            copy_tree(&from, &to, report)?;
        } else if file_type.is_file() {
            report.files += 1;
            if report.files > MAX_BACKUP_FILES {
                return Err("err_backup_too_many_files".into());
            }
            let copied =
                std::fs::copy(&from, &to).map_err(|e| format!("{}: {e}", from.display()))?;
            report.bytes += copied;
            if report.bytes > MAX_BACKUP_BYTES {
                return Err("err_backup_too_big".into());
            }
        }
        // Симлинки не копируем: сейвы — обычные файлы, а линк мог
        // увести бэкап за пределы выбранной папки.
    }
    Ok(())
}

fn validate_save_dir(save_dir: &Path) -> Result<PathBuf, String> {
    let canonical = save_dir
        .canonicalize()
        .map_err(|_| "err_save_dir_missing".to_string())?;
    if !canonical.is_dir() || canonical.parent().is_none() {
        return Err("err_save_dir_missing".into());
    }
    // Папка бэкапов внутри папки сейвов = рекурсия и рост.
    if let Ok(root) = backups_root().canonicalize() {
        if root.starts_with(&canonical) {
            return Err("err_save_dir_contains_backups".into());
        }
    }
    Ok(canonical)
}

/// Сделать бэкап: `save-backups/<game>/<дата>/`. Возвращает
/// (путь бэкапа, отчёт). Частичный бэкап при ошибке удаляется,
/// чтобы не выглядеть целым.
pub fn make_backup(game_id: &str, save_dir: &Path) -> Result<(PathBuf, CopyReport), String> {
    let save_dir = validate_save_dir(save_dir)?;
    let dest = backups_root()
        .join(sanitize_game_id(game_id))
        .join(timestamp_name(now_unix()));
    let mut report = CopyReport::default();
    if let Err(e) = copy_tree(&save_dir, &dest, &mut report) {
        let _ = std::fs::remove_dir_all(&dest);
        return Err(e);
    }
    if report.files == 0 {
        let _ = std::fs::remove_dir_all(&dest);
        return Err("err_save_dir_empty".into());
    }
    Ok((dest, report))
}

/// Список бэкапов игры, свежие первыми (имена — даты).
pub fn list_backups(game_id: &str) -> Vec<PathBuf> {
    let dir = backups_root().join(sanitize_game_id(game_id));
    let mut out: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out.reverse();
    out
}

/// Восстановить бэкап поверх папки сейвов. Сначала текущее
/// состояние сохраняется рядом как `pre-restore-<дата>` —
/// восстановление обратимо. Подтверждение — забота UI.
pub fn restore_backup(game_id: &str, save_dir: &Path, backup: &Path) -> Result<CopyReport, String> {
    let save_dir = validate_save_dir(save_dir)?;
    if !backup.is_dir() {
        return Err("err_backup_missing".into());
    }
    // Предварительный бэкап текущего состояния (если есть что).
    let pre = backups_root()
        .join(sanitize_game_id(game_id))
        .join(format!("pre-restore-{}", timestamp_name(now_unix())));
    let mut pre_report = CopyReport::default();
    copy_tree(&save_dir, &pre, &mut pre_report)?;
    if pre_report.files == 0 {
        let _ = std::fs::remove_dir_all(&pre);
    }
    let mut report = CopyReport::default();
    copy_tree(backup, &save_dir, &mut report)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamp_and_sanitize() {
        assert_eq!(timestamp_name(0), "19700101-000000");
        assert_eq!(timestamp_name(1_767_225_600), "20260101-000000");
        assert_eq!(sanitize_game_id("steam:570"), "steam_570");
        assert_eq!(
            sanitize_game_id("local:C:\\Games\\a.exe"),
            "local_C__Games_a_exe"
        );
    }

    #[test]
    fn copy_tree_round_trip_and_limits() {
        let base = std::env::temp_dir().join(format!("playdeck-saves-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let src = base.join("saves");
        std::fs::create_dir_all(src.join("slot1")).unwrap();
        std::fs::write(src.join("slot1/save.dat"), b"hello").unwrap();
        std::fs::write(src.join("config.ini"), b"x=1").unwrap();
        let dst = base.join("backup");
        let mut report = CopyReport::default();
        copy_tree(&src, &dst, &mut report).unwrap();
        assert_eq!(report.files, 2);
        assert_eq!(std::fs::read(dst.join("slot1/save.dat")).unwrap(), b"hello");
        // Восстановление поверх: изменённый сейв возвращается.
        std::fs::write(src.join("slot1/save.dat"), b"changed").unwrap();
        let mut restore = CopyReport::default();
        copy_tree(&dst, &src, &mut restore).unwrap();
        assert_eq!(std::fs::read(src.join("slot1/save.dat")).unwrap(), b"hello");
        assert!(validate_save_dir(&base.join("нет")).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }
}
