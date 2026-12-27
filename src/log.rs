//! Лог PlayDeck с ротацией в папке данных (`playdeck.log`).
//!
//! Ключевые ошибки (импорт, арт, Steam, сохранение) пишутся сюда,
//! а не только в тост/консоль: на Windows консоли у приложения нет,
//! и без файла диагностировать «обложки не грузятся» невозможно.
//! Последние ошибки также держатся в памяти для экрана диагностики.

use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Размер одного файла лога перед ротацией.
pub const MAX_LOG_BYTES: u64 = 512 * 1024;
/// Сколько архивных файлов держать (`playdeck.log.1` .. `.3`).
pub const KEEP_ROTATED: usize = 3;
/// Сколько последних ошибок помнить для экрана диагностики.
const RECENT_ERRORS: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Warn,
    Error,
}

impl Level {
    fn label(self) -> &'static str {
        match self {
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
        }
    }
}

/// Писатель лога с ротацией. Отдельная структура (а не только
/// глобальный синглтон), чтобы ротацию можно было тестировать
/// на временной папке.
pub struct Logger {
    dir: PathBuf,
    max_bytes: u64,
    keep: usize,
    recent_errors: VecDeque<String>,
    /// Постоянно открытый файл лога и его текущий размер: раньше
    /// каждое сообщение открывало файл и делало metadata — лишние
    /// syscall'ы на горячем пути ошибок арта/скана.
    file: Option<std::fs::File>,
    current_size: u64,
}

impl Logger {
    pub fn new(dir: PathBuf) -> Self {
        Self::with_limits(dir, MAX_LOG_BYTES, KEEP_ROTATED)
    }

    pub fn with_limits(dir: PathBuf, max_bytes: u64, keep: usize) -> Self {
        Self {
            dir,
            max_bytes,
            keep,
            recent_errors: VecDeque::new(),
            file: None,
            current_size: 0,
        }
    }

    pub fn log_path(&self) -> PathBuf {
        self.dir.join("playdeck.log")
    }

    fn rotated_path(&self, index: usize) -> PathBuf {
        self.dir.join(format!("playdeck.log.{index}"))
    }

    /// Сдвинуть архивы: `.2 -> .3`, `.1 -> .2`, текущий -> `.1`.
    /// Самый старый архив удаляется. Ошибки ротации не фатальны:
    /// лог не должен ронять приложение.
    fn rotate(&self) {
        if self.keep == 0 {
            let _ = std::fs::remove_file(self.log_path());
            return;
        }
        let _ = std::fs::remove_file(self.rotated_path(self.keep));
        for index in (1..self.keep).rev() {
            let _ = std::fs::rename(self.rotated_path(index), self.rotated_path(index + 1));
        }
        let _ = std::fs::rename(self.log_path(), self.rotated_path(1));
    }

    pub fn log(&mut self, level: Level, message: &str) {
        let entry = format!(
            "[{}] {} {}\n",
            crate::model::now_unix(),
            level.label(),
            message.replace('\n', " ")
        );
        if level == Level::Error {
            self.recent_errors.push_back(entry.trim_end().to_string());
            while self.recent_errors.len() > RECENT_ERRORS {
                self.recent_errors.pop_front();
            }
        }
        if self.file.is_none() {
            let _ = std::fs::create_dir_all(&self.dir);
            let path = self.log_path();
            self.current_size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            self.file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .ok();
        }
        if self.current_size > 0 && self.current_size + entry.len() as u64 > self.max_bytes {
            // Ротация: закрыть дескриптор, сдвинуть архивы, открыть заново.
            self.file = None;
            self.rotate();
            self.current_size = 0;
            self.file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(self.log_path())
                .ok();
        }
        if let Some(file) = self.file.as_mut() {
            if file.write_all(entry.as_bytes()).is_ok() {
                self.current_size += entry.len() as u64;
            } else {
                // Дескриптор протух (папку удалили при деинсталляции
                // и т.п.): следующее сообщение переоткроет файл.
                self.file = None;
                self.current_size = 0;
            }
        }
        // В dev-сборке дублируем в консоль — так ошибки видны при
        // разработке без открытия файла.
        #[cfg(debug_assertions)]
        eprint!("[playdeck] {entry}");
    }

    pub fn recent_errors(&self) -> Vec<String> {
        self.recent_errors.iter().cloned().collect()
    }
}

static LOGGER: OnceLock<Mutex<Logger>> = OnceLock::new();

/// Инициализировать глобальный лог в папке данных. Повторный вызов
/// игнорируется (первый путь побеждает).
pub fn init(dir: &Path) {
    let _ = LOGGER.set(Mutex::new(Logger::new(dir.to_path_buf())));
}

fn with_logger(f: impl FnOnce(&mut Logger)) {
    if let Some(logger) = LOGGER.get() {
        if let Ok(mut guard) = logger.lock() {
            f(&mut guard);
        }
    }
}

pub fn info(message: impl AsRef<str>) {
    with_logger(|l| l.log(Level::Info, message.as_ref()));
}

pub fn warn(message: impl AsRef<str>) {
    with_logger(|l| l.log(Level::Warn, message.as_ref()));
}

pub fn error(message: impl AsRef<str>) {
    with_logger(|l| l.log(Level::Error, message.as_ref()));
}

pub fn recent_errors() -> Vec<String> {
    let mut out = Vec::new();
    with_logger(|l| out = l.recent_errors());
    out
}

/// Данные для экрана диагностики: версия, пути, последние ошибки.
/// Сам экран может быть минимальным — данные собираются здесь.
#[derive(Clone, Debug)]
pub struct Diagnostics {
    pub version: &'static str,
    pub config_dir: PathBuf,
    pub profiles_path: PathBuf,
    pub log_path: PathBuf,
    pub crash_log_path: PathBuf,
    pub recent_errors: Vec<String>,
}

pub fn diagnostics() -> Diagnostics {
    let config_dir = crate::model::Library::config_dir();
    Diagnostics {
        version: env!("CARGO_PKG_VERSION"),
        profiles_path: config_dir.join("profiles.json"),
        log_path: config_dir.join("playdeck.log"),
        crash_log_path: config_dir.join("crash.log"),
        config_dir,
        recent_errors: recent_errors(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("playdeck-log-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn rotation_keeps_bounded_archives() {
        let dir = temp_dir("rotate");
        let mut logger = Logger::with_limits(dir.clone(), 120, 2);
        for i in 0..30 {
            logger.log(
                Level::Info,
                &format!("запись номер {i} с текстом подлиннее"),
            );
        }
        assert!(logger.log_path().exists());
        assert!(dir.join("playdeck.log.1").exists());
        assert!(dir.join("playdeck.log.2").exists());
        // Третий архив не создаётся: keep=2.
        assert!(!dir.join("playdeck.log.3").exists());
        // Текущий файл не разрастается сильно за лимит одной записи.
        let size = std::fs::metadata(logger.log_path()).unwrap().len();
        assert!(size <= 120 + 80, "размер лога {size}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recent_errors_are_bounded_and_only_errors() {
        let dir = temp_dir("errors");
        let mut logger = Logger::with_limits(dir.clone(), 1_000_000, 1);
        logger.log(Level::Info, "обычная запись");
        logger.log(Level::Warn, "предупреждение");
        for i in 0..25 {
            logger.log(Level::Error, &format!("ошибка {i}"));
        }
        let recent = logger.recent_errors();
        assert_eq!(recent.len(), RECENT_ERRORS);
        assert!(recent[0].contains("ошибка 5"));
        assert!(recent[RECENT_ERRORS - 1].contains("ошибка 24"));
        assert!(recent.iter().all(|e| e.contains("ERROR")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
