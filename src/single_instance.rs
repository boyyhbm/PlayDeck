//! Один экземпляр PlayDeck.
//!
//! Windows: именованный mutex `Local\PlayDeck.SingleInstance`.
//! Второй запуск находит окно первого по заголовку, восстанавливает
//! и выводит его на передний план (`ShowWindow` + `SetForegroundWindow`)
//! и завершается, не открывая второе окно.
//!
//! Linux/macOS: эксклюзивный `flock` на `playdeck.lock` в папке
//! данных. Поднять чужое окно на Wayland нельзя в принципе, а на
//! X11 без дополнительных зависимостей — тоже, поэтому второй
//! запуск пишет файл-запрос фокуса, а первый экземпляр опрашивает
//! его и сам поднимает своё окно (тот же механизм работает и на
//! Windows как запасной, если `SetForegroundWindow` запретила ОС).
//!
//! `PLAYDECK_ALLOW_MULTIPLE=1` отключает проверку — для скриншотов
//! и отладки, когда рядом нужен второй экземпляр. Только в debug-
//! сборках и с фичей `dev-hooks`: в обычном release bypass нет.

use std::path::{Path, PathBuf};

/// Результат попытки занять роль единственного экземпляра.
pub enum Acquire {
    /// Мы первый экземпляр; guard держать до конца работы.
    Primary(Guard),
    /// PlayDeck уже запущен: фокус ему передан, надо завершиться.
    Secondary,
}

/// Держит mutex/лок; освобождается при Drop (в том числе при
/// самообновлении перед запуском новой версии).
pub struct Guard {
    #[cfg(windows)]
    handle: isize,
    #[cfg(not(windows))]
    _lock_file: Option<std::fs::File>,
    /// Опрос файла-запроса фокуса от второго запуска.
    pub focus_watcher: FocusWatcher,
}

#[cfg(windows)]
impl Drop for Guard {
    fn drop(&mut self) {
        if self.handle != 0 {
            #[link(name = "kernel32")]
            extern "system" {
                fn CloseHandle(handle: isize) -> i32;
            }
            unsafe {
                CloseHandle(self.handle);
            }
            self.handle = 0;
        }
    }
}

fn focus_request_path(config_dir: &Path) -> PathBuf {
    config_dir.join("focus-request")
}

/// Второй запуск просит первый поднять окно: файл с меткой времени.
fn request_focus(config_dir: &Path) {
    let _ = std::fs::create_dir_all(config_dir);
    let stamp = format!("{}-{}", crate::model::now_unix(), std::process::id());
    let _ = std::fs::write(focus_request_path(config_dir), stamp);
}

/// Первый экземпляр следит за файлом-запросом фокуса.
pub struct FocusWatcher {
    path: PathBuf,
    seen: Option<String>,
}

impl FocusWatcher {
    pub fn new(config_dir: &Path) -> Self {
        let path = focus_request_path(config_dir);
        // Запрос от прошлого сеанса не должен срабатывать при старте.
        let seen = std::fs::read_to_string(&path).ok();
        Self { path, seen }
    }

    /// `true` один раз на каждый новый запрос фокуса.
    pub fn poll(&mut self) -> bool {
        let current = std::fs::read_to_string(&self.path).ok();
        if current.is_some() && current != self.seen {
            self.seen = current;
            true
        } else {
            false
        }
    }
}

/// Занять роль единственного экземпляра или передать фокус живому.
pub fn acquire(config_dir: &Path) -> Acquire {
    #[cfg(any(debug_assertions, feature = "dev-hooks"))]
    if std::env::var_os("PLAYDECK_ALLOW_MULTIPLE").is_some() {
        return Acquire::Primary(Guard {
            #[cfg(windows)]
            handle: 0,
            #[cfg(not(windows))]
            _lock_file: None,
            focus_watcher: FocusWatcher::new(config_dir),
        });
    }
    #[cfg(windows)]
    {
        acquire_windows(config_dir)
    }
    #[cfg(not(windows))]
    {
        acquire_unix(config_dir)
    }
}

#[cfg(not(windows))]
fn acquire_unix(config_dir: &Path) -> Acquire {
    use std::os::unix::io::AsRawFd;
    let _ = std::fs::create_dir_all(config_dir);
    let lock_path = config_dir.join("playdeck.lock");
    let file = match std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock_path)
    {
        Ok(file) => file,
        Err(e) => {
            // Не смогли создать лок — лучше запуститься, чем не
            // запуститься вовсе; факт честно пишем в лог.
            crate::log::warn(format!("один экземпляр: не создан лок {lock_path:?}: {e}"));
            return Acquire::Primary(Guard {
                _lock_file: None,
                focus_watcher: FocusWatcher::new(config_dir),
            });
        }
    };
    // flock(2): LOCK_EX | LOCK_NB. Лок снимается ядром при смерти
    // процесса, поэтому «зависший» лок после падения невозможен.
    extern "C" {
        fn flock(fd: i32, operation: i32) -> i32;
    }
    const LOCK_EX: i32 = 2;
    const LOCK_NB: i32 = 4;
    let result = unsafe { flock(file.as_raw_fd(), LOCK_EX | LOCK_NB) };
    if result != 0 {
        request_focus(config_dir);
        return Acquire::Secondary;
    }
    // Pid в лок-файле — для диагностики «кто держит».
    use std::io::Write;
    let mut file = file;
    let _ = file.set_len(0);
    let _ = write!(file, "{}", std::process::id());
    Acquire::Primary(Guard {
        _lock_file: Some(file),
        focus_watcher: FocusWatcher::new(config_dir),
    })
}

#[cfg(windows)]
fn acquire_windows(config_dir: &Path) -> Acquire {
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(
            attrs: *mut std::ffi::c_void,
            initial_owner: i32,
            name: *const u16,
        ) -> isize;
        fn GetLastError() -> u32;
        fn CloseHandle(handle: isize) -> i32;
    }
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(class_name: *const u16, window_name: *const u16) -> isize;
        fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
        fn SetForegroundWindow(hwnd: isize) -> i32;
        fn BringWindowToTop(hwnd: isize) -> i32;
        fn IsIconic(hwnd: isize) -> i32;
    }
    let wide = |s: &str| {
        use std::os::windows::ffi::OsStrExt;
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect::<Vec<u16>>()
    };
    const ERROR_ALREADY_EXISTS: u32 = 183;
    const SW_RESTORE: i32 = 9;
    let name = wide(r"Local\PlayDeck.SingleInstance");
    let handle = unsafe { CreateMutexW(std::ptr::null_mut(), 0, name.as_ptr()) };
    if handle == 0 {
        crate::log::warn("один экземпляр: CreateMutexW не удался, запускаемся без проверки");
        return Acquire::Primary(Guard {
            handle: 0,
            focus_watcher: FocusWatcher::new(config_dir),
        });
    }
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        // Второй запуск: поднимаем существующее окно и выходим.
        // SetForegroundWindow ОС разрешает процессу, получившему
        // последний ввод (клик по ярлыку — как раз этот случай);
        // если запретит, первый экземпляр поднимет себя сам по
        // файлу-запросу фокуса.
        request_focus(config_dir);
        let title = wide("PlayDeck");
        let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
        if hwnd != 0 {
            unsafe {
                if IsIconic(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                }
                BringWindowToTop(hwnd);
                SetForegroundWindow(hwnd);
            }
        }
        unsafe {
            CloseHandle(handle);
        }
        return Acquire::Secondary;
    }
    Acquire::Primary(Guard {
        handle,
        focus_watcher: FocusWatcher::new(config_dir),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("playdeck-single-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn focus_watcher_fires_once_per_request() {
        let dir = temp_dir("focus");
        // Старый запрос до старта не срабатывает.
        request_focus(&dir);
        let mut watcher = FocusWatcher::new(&dir);
        assert!(!watcher.poll());
        // Новый запрос срабатывает ровно один раз.
        std::thread::sleep(std::time::Duration::from_millis(5));
        let _ = std::fs::write(
            focus_request_path(&dir),
            format!("{}-other", crate::model::now_unix() + 1000),
        );
        assert!(watcher.poll());
        assert!(!watcher.poll());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(not(windows))]
    #[test]
    fn unix_lock_blocks_second_instance_until_drop() {
        let dir = temp_dir("lock");
        let first = acquire_unix(&dir);
        assert!(matches!(first, Acquire::Primary(_)));
        // Второй запуск в том же процессе: flock на отдельном fd
        // конфликтует так же, как из другого процесса.
        assert!(matches!(acquire_unix(&dir), Acquire::Secondary));
        drop(first);
        assert!(matches!(acquire_unix(&dir), Acquire::Primary(_)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
