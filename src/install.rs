//! Установка и самообновление на Windows.
//!
//! Готовый exe из GitHub Actions — это один файл без установщика,
//! поэтому PlayDeck сам копирует себя в
//! `%LOCALAPPDATA%\Programs\PlayDeck` и создаёт ярлыки на рабочем
//! столе и в меню «Пуск» (через COM WScript.Shell из PowerShell).
//!
//! Самообновление: при каждом запуске версия текущего exe сравнивается
//! с версией установленной копии (`version.txt` рядом с ней). Если
//! запущенный exe новее (скачал свежий артефакт и запустил из
//! «Загрузок»), он перезаписывает установленную копию и обновляет
//! ярлыки — ярлык никогда не ведёт на старую версию. Старый exe
//! поверх нового не ставится (защита от даунгрейда случайным запуском).
//! Для классической установки есть `installer/playdeck.iss` (Inno Setup).

/// Разобрать версию вида "0.2.0" в кортеж для сравнения.
#[cfg_attr(not(windows), allow(dead_code))] // на Windows + в тестах
pub fn parse_version(text: &str) -> Option<(u32, u32, u32)> {
    let mut parts = text.trim().trim_start_matches('v').split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts
        .next()
        .unwrap_or("0")
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()?;
    Some((major, minor, patch))
}

/// Нужно ли обновлять установленную копию до текущего exe.
/// Идентификаторы — как теги релизов: `v<номер сборки>` у CI-exe,
/// семвер у локальной сборки (см. updates::BuildInfo::id).
/// Неизвестная установленная версия (нет version.txt) считается старой.
#[cfg_attr(not(windows), allow(dead_code))] // на Windows + в тестах
pub fn should_update(current: &str, installed: Option<&str>) -> bool {
    use crate::updates::parse_build_tag;
    match (
        parse_build_tag(current),
        installed.and_then(parse_build_tag),
    ) {
        // Обе сборки CI: сравниваем номера, а не семвер (он у
        // соседних сборок одинаковый).
        (Some(current), Some(installed)) => current > installed,
        // CI-сборка поверх дорелизной установленной копии.
        (Some(_), None) => true,
        // Локальная сборка без номера не перезаписывает CI-установку.
        (None, Some(_)) => false,
        (None, None) => {
            let Some(current) = parse_version(current) else {
                return false;
            };
            match installed.and_then(parse_version) {
                None => true,
                Some(installed) => current > installed,
            }
        }
    }
}

/// При запуске: установиться впервые или обновить установленную копию,
/// если запущен более новый exe. B11: работа идёт в фоновом потоке
/// (копирование exe + PowerShell для ярлыков не блокирует второй
/// кадр), функция возвращается сразу. Результат для тоста UI
/// забирает через `take_self_install_message()`; до переезда UI
/// результат хотя бы честно пишется в лог.
pub fn maybe_self_install() -> Option<String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::Relaxed) {
        return None;
    }
    #[cfg(windows)]
    {
        let _ = std::thread::Builder::new()
            .name("playdeck-self-install".into())
            .spawn(|| {
                if let Some(message) = windows::maybe_self_install() {
                    crate::log::info(format!("самоустановка: {message}"));
                    if let Ok(mut slot) = self_install_message().lock() {
                        *slot = Some(message);
                    }
                }
            });
    }
    None
}

fn self_install_message() -> &'static std::sync::Mutex<Option<String>> {
    static MESSAGE: std::sync::OnceLock<std::sync::Mutex<Option<String>>> =
        std::sync::OnceLock::new();
    MESSAGE.get_or_init(|| std::sync::Mutex::new(None))
}

/// Забрать результат фоновой самоустановки для тоста (один раз).
#[allow(dead_code)] // потребитель — UX-этап (опрос в update)
pub fn take_self_install_message() -> Option<String> {
    self_install_message()
        .lock()
        .ok()
        .and_then(|mut slot| slot.take())
}

/// Принудительная установка/обновление ярлыков из настроек.
pub fn install_now() -> Result<String, String> {
    #[cfg(windows)]
    {
        windows::install(true).map(|_| "Ярлыки созданы: рабочий стол и меню «Пуск»".into())
    }
    #[cfg(not(windows))]
    {
        Err("err_shortcuts_windows_only".into())
    }
}

#[cfg(windows)]
mod windows {
    use super::{parse_version, should_update};
    use crate::model::Library;
    use std::path::PathBuf;
    use std::process::Command;

    fn install_dir() -> Result<PathBuf, String> {
        Ok(dirs::data_local_dir()
            .ok_or("нет папки LocalAppData")?
            .join("Programs")
            .join("PlayDeck"))
    }

    fn installed_version(dir: &PathBuf) -> Option<String> {
        std::fs::read_to_string(dir.join("version.txt"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| parse_version(s).is_some())
    }

    pub fn maybe_self_install() -> Option<String> {
        // version.txt хранит идентификатор сборки (v<номер> у
        // CI-exe), иначе соседние сборки с одним семвером не
        // обновляли бы установленную копию.
        let current = crate::updates::current_build().id();
        let dir = install_dir().ok()?;
        let target = dir.join("playdeck.exe");
        let exe = std::env::current_exe().ok()?;
        let marker = Library::config_dir().join("installed.marker");

        if exe == target {
            // Запущены из установленной копии: подчистить хвост
            // прошлого обновления и зафиксировать версию.
            let _ = std::fs::remove_file(dir.join("playdeck.old.exe"));
            if installed_version(&dir).as_deref() != Some(current.as_str()) {
                let _ = std::fs::write(dir.join("version.txt"), &current);
            }
            if !marker.exists() {
                // Ярлыки могли удалить вручную — пересоздать один раз.
                if install(true).is_ok() {
                    let _ = std::fs::create_dir_all(Library::config_dir());
                    let _ = std::fs::write(&marker, "ok");
                    return Some(
                        "PlayDeck установлен: ярлыки на рабочем столе и в меню «Пуск»".into(),
                    );
                }
            }
            return None;
        }

        let installed = installed_version(&dir);
        let first_install = !target.exists();
        if !first_install
            && !should_update(&current, installed.as_deref())
            && !is_newer_build(&exe, &target)
        {
            // Установленная копия та же или новее: ничего не трогаем,
            // ярлык продолжает вести на неё.
            return None;
        }
        match install(false) {
            Ok(()) => {
                let _ = std::fs::create_dir_all(Library::config_dir());
                let _ = std::fs::write(&marker, "ok");
                if first_install {
                    Some("PlayDeck установлен: ярлыки на рабочем столе и в меню «Пуск»".into())
                } else {
                    Some(format!(
                        "Установленная копия PlayDeck обновлена (версия {current}): ярлыки ведут на неё"
                    ))
                }
            }
            Err(_) => None,
        }
    }

    /// Та же версия, но запущенный exe новее установленного
    /// (тестовая сборка до подъёма версии): размер отличается и
    /// файл свежее — установленную копию стоит перезаписать.
    fn is_newer_build(exe: &PathBuf, target: &PathBuf) -> bool {
        let (Ok(a), Ok(b)) = (std::fs::metadata(exe), std::fs::metadata(target)) else {
            return false;
        };
        if a.len() == b.len() {
            return false;
        }
        match (a.modified(), b.modified()) {
            (Ok(a_time), Ok(b_time)) => a_time > b_time,
            _ => false,
        }
    }

    /// Скопировать текущий exe в папку установки и (пере)создать ярлыки.
    /// `force` — из настроек: копировать даже ту же версию.
    pub fn install(force: bool) -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let dir = install_dir()?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let target = dir.join("playdeck.exe");

        if exe != target {
            let current = crate::updates::current_build().id();
            let installed = installed_version(&dir);
            if force
                || !target.exists()
                || should_update(&current, installed.as_deref())
                || is_newer_build(&exe, &target)
            {
                copy_over(&exe, &target)?;
                let _ = std::fs::write(dir.join("version.txt"), &current);
            }
        } else {
            let _ = std::fs::write(
                dir.join("version.txt"),
                crate::updates::current_build().id(),
            );
        }
        let target = if target.exists() { target } else { exe };
        create_shortcuts(&target, &dir)
    }

    /// Перезаписать установленный exe, даже если старая копия сейчас
    /// запущена: запущенный exe нельзя перезаписать, но можно
    /// переименовать. Старый уезжает в playdeck.old.exe и удаляется
    /// при следующем запуске установленной копии.
    fn copy_over(from: &PathBuf, to: &PathBuf) -> Result<(), String> {
        if std::fs::copy(from, to).is_ok() {
            return Ok(());
        }
        let old = to.with_file_name("playdeck.old.exe");
        let _ = std::fs::remove_file(&old);
        if to.exists() {
            std::fs::rename(to, &old).map_err(|e| e.to_string())?;
        }
        match std::fs::copy(from, to) {
            Ok(_) => Ok(()),
            Err(e) => {
                // Откатываем старую копию, чтобы ярлык не остался битым.
                let _ = std::fs::rename(&old, to);
                Err(e.to_string())
            }
        }
    }

    fn create_shortcuts(target: &PathBuf, workdir: &PathBuf) -> Result<(), String> {
        let mut shortcut_dirs: Vec<PathBuf> = Vec::new();
        if let Some(desktop) = dirs::desktop_dir() {
            shortcut_dirs.push(desktop);
        }
        if let Some(appdata) = dirs::config_dir() {
            shortcut_dirs.push(
                appdata
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs"),
            );
        }
        let esc = |p: &PathBuf| p.display().to_string().replace('\'', "''");
        for dir in shortcut_dirs {
            let _ = std::fs::create_dir_all(&dir);
            let link = dir.join("PlayDeck.lnk");
            let script = format!(
                "$s = (New-Object -ComObject WScript.Shell).CreateShortcut('{link}'); \
                 $s.TargetPath = '{target}'; \
                 $s.WorkingDirectory = '{workdir}'; \
                 $s.IconLocation = '{target},0'; \
                 $s.Description = 'PlayDeck — твоя приставка'; \
                 $s.Save()",
                link = esc(&link),
                target = esc(target),
                workdir = esc(workdir),
            );
            let status = Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", &script])
                .status()
                .map_err(|e| e.to_string())?;
            if !status.success() {
                return Err("err_shortcut_failed".into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison_for_self_update() {
        assert_eq!(parse_version("0.2.0"), Some((0, 2, 0)));
        assert_eq!(parse_version("v1.10.3"), Some((1, 10, 3)));
        assert!(parse_version("мусор").is_none());
        // Новый exe обновляет старую копию, старый — не даунгрейдит.
        assert!(should_update("0.3.0", Some("0.2.0")));
        assert!(!should_update("0.2.0", Some("0.3.0")));
        assert!(!should_update("0.2.0", Some("0.2.0")));
        // Нет version.txt (установка от v0.2) — обновляемся.
        assert!(should_update("0.2.0", None));
        // Сборки CI с одним семвером: решает номер сборки.
        assert!(should_update("v124", Some("v123")));
        assert!(!should_update("v123", Some("v123")));
        assert!(!should_update("v122", Some("v123")));
        // CI-сборка поверх дорелизной копии — да, локальная
        // сборка без номера поверх CI-установки — нет.
        assert!(should_update("v124", Some("0.6.2")));
        assert!(!should_update("0.6.2", Some("v123")));
    }
}

// --- Автозапуск и мониторы ------------------------------------------------

/// Автозапуск глобальный для пользователя ОС, а не per-profile:
/// запись одна на машину (HKCU Run / autostart .desktop), профили
/// PlayDeck только хранят флаг настройки. Включение в одном
/// профиле включает автозапуск для всех — это честно отражено в
/// описании настройки и в логе, а не маскируется под per-profile.
#[allow(dead_code)] // факт для UI-этапа/диагностики
pub const AUTOSTART_IS_GLOBAL: bool = true;

/// Включить/выключить автозапуск PlayDeck с системой (глобально
/// для пользователя ОС, см. AUTOSTART_IS_GLOBAL).
/// Windows: значение PlayDeck в HKCU\...\CurrentVersion\Run —
/// надёжный per-user способ без прав администратора.
/// Linux: ~/.config/autostart/playdeck.desktop.
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    crate::log::info(format!(
        "автозапуск {} (глобально для пользователя ОС, не per-profile)",
        if enabled {
            "включён"
        } else {
            "выключен"
        }
    ));
    #[cfg(windows)]
    {
        use winreg::enums::{HKEY_CURRENT_USER, KEY_WRITE};
        use winreg::RegKey;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = hkcu
            .create_subkey_with_flags(r"Software\Microsoft\Windows\CurrentVersion\Run", KEY_WRITE)
            .map_err(|e| e.to_string())?;
        if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            // Установленная копия предпочтительнее временного exe.
            let installed = dirs::data_local_dir()
                .map(|d| d.join("Programs").join("PlayDeck").join("playdeck.exe"))
                .filter(|p| p.exists());
            let target = installed.unwrap_or(exe);
            key.set_value("PlayDeck", &format!("\"{}\"", target.display()))
                .map_err(|e| e.to_string())?;
        } else {
            let _ = key.delete_value("PlayDeck");
        }
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        let dir = dirs::config_dir()
            .ok_or("нет папки конфигурации")?
            .join("autostart");
        let file = dir.join("playdeck.desktop");
        if enabled {
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            std::fs::write(
                &file,
                format!(
                    "[Desktop Entry]\nType=Application\nName=PlayDeck\nExec=\"{}\"\nX-GNOME-Autostart-enabled=true\n",
                    exe.display()
                ),
            )
            .map_err(|e| e.to_string())?;
        } else {
            let _ = std::fs::remove_file(&file);
        }
        Ok(())
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = enabled;
        Err("err_autostart_unsupported".into())
    }
}

/// Прямоугольник монитора в координатах рабочего стола: (x, y, w, h).
pub type MonitorRect = (i32, i32, u32, u32);

/// Список мониторов от ОС. egui/winit не даёт выбрать монитор для
/// fullscreen напрямую, поэтому PlayDeck перемещает окно на нужный
/// монитор (OuterPosition) и включает borderless fullscreen уже там —
/// winit разворачивает окно на мониторе, где оно находится.
pub fn list_monitors() -> Vec<MonitorRect> {
    // Кэш на 5 секунд: на Linux это спавн xrandr, из UI дёргать
    // каждый кадр/открытие настроек синхронно нельзя.
    use std::sync::Mutex;
    type MonitorsCache = Mutex<Option<(std::time::Instant, Vec<MonitorRect>)>>;
    static CACHE: std::sync::OnceLock<MonitorsCache> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cache.lock() {
        if let Some((at, monitors)) = guard.as_ref() {
            if at.elapsed() < std::time::Duration::from_secs(5) {
                return monitors.clone();
            }
        }
    }
    let monitors = list_monitors_fresh();
    if let Ok(mut guard) = cache.lock() {
        *guard = Some((std::time::Instant::now(), monitors.clone()));
    }
    monitors
}

fn list_monitors_fresh() -> Vec<MonitorRect> {
    #[cfg(windows)]
    {
        monitors_impl::list_monitors()
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xrandr")
            .arg("--query")
            .output()
            .ok()
            .and_then(|out| String::from_utf8(out.stdout).ok())
            .map(|text| parse_xrandr(&text))
            .unwrap_or_default()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        Vec::new()
    }
}

/// Разобрать вывод `xrandr --query`: строки вида
/// `DP-1 connected primary 2560x1440+1920+0 ...`.
pub fn parse_xrandr(text: &str) -> Vec<MonitorRect> {
    let mut monitors = Vec::new();
    for line in text.lines() {
        if !line.contains(" connected") {
            continue;
        }
        for token in line.split_whitespace() {
            // Геометрия WxH+X+Y (смещения могут быть отрицательными).
            let Some((size, rest)) = token.split_once('+').or_else(|| {
                // WxH-X+Y: ищем '-' после 'x'.
                let x_pos = token.find('x')?;
                let dash = token[x_pos..].find('-')? + x_pos;
                Some((&token[..dash], &token[dash + 1..]))
            }) else {
                continue;
            };
            let Some((w, h)) = size.split_once('x') else {
                continue;
            };
            let (Ok(w), Ok(h)) = (w.parse::<u32>(), h.parse::<u32>()) else {
                continue;
            };
            // rest: "X+Y" или "X-Y" в зависимости от знаков.
            let (x_str, y_str, y_negative) = match rest.split_once('+') {
                Some((a, b)) => (a, b, false),
                None => match rest.split_once('-') {
                    Some((a, b)) => (a, b, true),
                    None => continue,
                },
            };
            let x_negative = token.contains(&format!("{size}-"));
            let (Ok(x), Ok(y)) = (x_str.parse::<i32>(), y_str.parse::<i32>()) else {
                continue;
            };
            monitors.push((
                if x_negative { -x } else { x },
                if y_negative { -y } else { y },
                w,
                h,
            ));
            break;
        }
    }
    monitors
}

#[cfg(windows)]
mod monitors_impl {
    use super::MonitorRect;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct MonitorInfo {
        cb_size: u32,
        rc_monitor: Rect,
        rc_work: Rect,
        dw_flags: u32,
    }

    type MonitorEnumProc =
        unsafe extern "system" fn(monitor: isize, hdc: isize, rect: *mut Rect, data: isize) -> i32;

    #[link(name = "user32")]
    extern "system" {
        fn EnumDisplayMonitors(
            hdc: isize,
            clip: *const Rect,
            proc_: MonitorEnumProc,
            data: isize,
        ) -> i32;
        fn GetMonitorInfoW(monitor: isize, info: *mut MonitorInfo) -> i32;
    }

    unsafe extern "system" fn collect(
        monitor: isize,
        _hdc: isize,
        _rect: *mut Rect,
        data: isize,
    ) -> i32 {
        let out = &mut *(data as *mut Vec<MonitorRect>);
        let mut info = MonitorInfo {
            cb_size: std::mem::size_of::<MonitorInfo>() as u32,
            rc_monitor: Rect::default(),
            rc_work: Rect::default(),
            dw_flags: 0,
        };
        if GetMonitorInfoW(monitor, &mut info) != 0 {
            let r = info.rc_monitor;
            out.push((
                r.left,
                r.top,
                (r.right - r.left).max(0) as u32,
                (r.bottom - r.top).max(0) as u32,
            ));
        }
        1 // продолжать перечисление
    }

    pub fn list_monitors() -> Vec<MonitorRect> {
        let mut out: Vec<MonitorRect> = Vec::new();
        unsafe {
            EnumDisplayMonitors(
                0,
                std::ptr::null(),
                collect,
                &mut out as *mut Vec<MonitorRect> as isize,
            );
        }
        out
    }
}

#[cfg(test)]
mod monitor_tests {
    use super::*;

    #[test]
    fn parses_xrandr_monitors() {
        let text = "\
Screen 0: minimum 320 x 200, current 4480 x 1440, maximum 16384 x 16384
DP-1 connected primary 2560x1440+0+0 (normal left inverted right x axis y axis) 597mm x 336mm
HDMI-1 connected 1920x1080+2560+180 (normal left inverted right x axis y axis) 527mm x 296mm
DP-2 disconnected (normal left inverted right x axis y axis)
";
        assert_eq!(
            parse_xrandr(text),
            vec![(0, 0, 2560, 1440), (2560, 180, 1920, 1080)]
        );
        assert!(parse_xrandr("").is_empty());
    }
}
