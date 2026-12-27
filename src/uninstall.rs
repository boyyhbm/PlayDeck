//! Полное удаление PlayDeck и всех данных (кнопка в настройках).
//!
//! План удаления строится чистой функцией из путей и показывается
//! пользователю в диалоге ДО подтверждения — видно ровно то, что
//! будет удалено. Защиты от случайного/опасного удаления:
//! - удаляются только известные пути PlayDeck (папка данных,
//!   установленная копия, ярлыки PlayDeck.lnk, автозапуск,
//!   записи реестра с именем PlayDeck);
//! - план отказывается строиться, если папка данных подозрительно
//!   широкая (корень диска, домашняя папка, слишком короткий путь);
//! - запущенный exe нельзя удалить из-под себя на Windows, поэтому
//!   остаток (exe и его папка установки) удаляет отложенный скрипт
//!   после выхода приложения: он ждёт завершения процесса по pid,
//!   затем удаляет перечисленное и сам себя. Это работает и когда
//!   exe запущен вне установленной папки (например, из «Загрузок»):
//!   в диалоге этот файл перечислен явно.
//!
//! Linux: чистится папка данных, автозапуск и .desktop-ярлык,
//! exe — тем же отложенным скриптом. Windows-специфика (реестр,
//! .lnk, LocalAppData) — за cfg, план и исполнение тестируются
//! на временной папке без касания реальных данных.

use std::path::{Path, PathBuf};

/// Пути, из которых строится план. В приложении заполняются из
/// окружения (`current_paths`), в тестах — временной папкой.
#[derive(Clone, Debug)]
pub struct UninstallPaths {
    /// Папка данных: конфиг, библиотека, профили, кэш, логи.
    pub data_dir: PathBuf,
    /// Установленная копия (%LOCALAPPDATA%\Programs\PlayDeck).
    pub install_dir: Option<PathBuf>,
    /// Папка установщика Inno Setup, если PlayDeck ставился им
    /// (рядом с exe есть unins000.exe).
    pub installer_dir: Option<PathBuf>,
    /// Ярлыки: рабочий стол, меню «Пуск», applications.
    pub shortcuts: Vec<PathBuf>,
    /// Файл автозапуска Linux (~/.config/autostart/playdeck.desktop).
    pub autostart_file: Option<PathBuf>,
    /// Запущенный сейчас exe.
    pub current_exe: PathBuf,
    /// Куда положить отложенный скрипт (системный temp).
    pub temp_dir: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanKind {
    DataDir,
    InstallDir,
    InstallerDir,
    Shortcut,
    AutostartFile,
    /// Значение реестра Windows (автозапуск / запись установщика).
    #[cfg_attr(not(windows), allow(dead_code))]
    Registry,
    /// Запущенный exe — удаляется отложенным скриптом после выхода.
    CurrentExe,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanItem {
    pub kind: PlanKind,
    /// Путь или имя записи реестра.
    pub target: String,
    /// Удаляется отложенным скриптом после выхода приложения.
    pub deferred: bool,
}

#[derive(Clone, Debug)]
pub struct UninstallPlan {
    pub items: Vec<PlanItem>,
    pub paths: UninstallPaths,
}

/// Имя значения автозапуска и ключ деинсталлятора Inno Setup
/// (AppId из installer/playdeck.iss).
#[cfg_attr(not(windows), allow(dead_code))]
pub const REGISTRY_RUN_VALUE: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run\PlayDeck";
#[cfg_attr(not(windows), allow(dead_code))]
pub const REGISTRY_UNINSTALL_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{8E4B1C2A-5F3D-4A9E-B7C1-PlayDeck0001}_is1";

/// Папка слишком широкая для удаления целиком?
fn too_broad(path: &Path) -> bool {
    let components: Vec<_> = path.components().collect();
    // Корень, диск, домашняя папка вида /home/user или C:\Users\user.
    if components.len() < 3 {
        return true;
    }
    if let Some(home) = dirs::home_dir() {
        if path == home || home.starts_with(path) {
            return true;
        }
    }
    false
}

/// Папка похожа на папку PlayDeck: называется PlayDeck (регистр не
/// важен). Только такие папки план предлагает удалить целиком:
/// Inno Setup мог поставить PlayDeck в чужую общую папку
/// (например D:\\Games), и сносить её целиком нельзя — тогда в
/// план попадает только сам exe отдельным пунктом.
pub fn looks_like_playdeck_dir(path: &Path) -> bool {
    path.file_name()
        .map(|name| name.to_string_lossy().eq_ignore_ascii_case("playdeck"))
        .unwrap_or(false)
}

/// Построить план. Ошибка — план строить нельзя (опасные пути),
/// удаление не предлагается вовсе.
pub fn build_plan(paths: UninstallPaths) -> Result<UninstallPlan, String> {
    if too_broad(&paths.data_dir) || !looks_like_playdeck_dir(&paths.data_dir) {
        return Err(format!(
            "папка данных выглядит небезопасно для удаления: {}",
            paths.data_dir.display()
        ));
    }
    // Папки установки/установщика удаляем целиком, только если они
    // похожи на папку PlayDeck. Чужая папка (Inno поставил в общую
    // D:\\Games) в план целиком не попадает: exe перечислится
    // отдельным пунктом ниже, остальное не трогаем.
    let mut paths = paths;
    for slot in [&mut paths.install_dir, &mut paths.installer_dir] {
        if let Some(dir) = slot.as_ref() {
            if too_broad(dir) {
                return Err(format!(
                    "папка установки выглядит небезопасно для удаления: {}",
                    dir.display()
                ));
            }
            if !looks_like_playdeck_dir(dir) {
                crate::log::warn(format!(
                    "удаление: папка {} не похожа на папку PlayDeck, целиком не удаляем",
                    dir.display()
                ));
                *slot = None;
            }
        }
    }
    let mut items = Vec::new();
    let mut push = |kind, target: String, deferred| {
        if !items
            .iter()
            .any(|item: &PlanItem| item.kind == kind && item.target == target)
        {
            items.push(PlanItem {
                kind,
                target,
                deferred,
            });
        }
    };
    // Папка данных целиком: конфиг, профили, библиотека, кэш, логи.
    // Часть файлов может быть занята запущенным процессом (лог,
    // guard одного экземпляра) — остаток доберёт отложенный скрипт,
    // поэтому пункт помечен deferred как «включая остаток».
    push(
        PlanKind::DataDir,
        paths.data_dir.display().to_string(),
        true,
    );
    if let Some(dir) = &paths.install_dir {
        // Установленная копия: exe внутри неё запущен — папку
        // целиком удаляет отложенный скрипт после выхода.
        push(PlanKind::InstallDir, dir.display().to_string(), true);
    }
    if let Some(dir) = &paths.installer_dir {
        if Some(dir) != paths.install_dir.as_ref() {
            push(PlanKind::InstallerDir, dir.display().to_string(), true);
        }
    }
    for shortcut in &paths.shortcuts {
        let name_ok = shortcut
            .file_name()
            .map(|n| {
                let n = n.to_string_lossy().to_lowercase();
                n == "playdeck.lnk" || n == "playdeck.desktop"
            })
            .unwrap_or(false);
        if name_ok {
            push(PlanKind::Shortcut, shortcut.display().to_string(), false);
        }
    }
    if let Some(file) = &paths.autostart_file {
        push(PlanKind::AutostartFile, file.display().to_string(), false);
    }
    #[cfg(windows)]
    {
        push(PlanKind::Registry, REGISTRY_RUN_VALUE.to_string(), false);
        push(
            PlanKind::Registry,
            REGISTRY_UNINSTALL_KEY.to_string(),
            false,
        );
    }
    // Запущенный exe: если он внутри папки установки/данных, его
    // удалит скрипт вместе с папкой; если вне — отдельным пунктом,
    // явно видимым в диалоге.
    let exe_inside_known = [&paths.data_dir]
        .into_iter()
        .chain(paths.install_dir.iter())
        .chain(paths.installer_dir.iter())
        .any(|dir| paths.current_exe.starts_with(dir));
    if !exe_inside_known {
        push(
            PlanKind::CurrentExe,
            paths.current_exe.display().to_string(),
            true,
        );
    }
    Ok(UninstallPlan { items, paths })
}

/// Пути реального окружения.
pub fn current_paths() -> UninstallPaths {
    let data_dir = crate::model::Library::config_dir();
    let current_exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("playdeck"));
    let mut shortcuts = Vec::new();
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut install_dir = None;
    let mut autostart_file = None;
    #[cfg(windows)]
    {
        if let Some(local) = dirs::data_local_dir() {
            install_dir = Some(local.join("Programs").join("PlayDeck"));
        }
        if let Some(desktop) = dirs::desktop_dir() {
            shortcuts.push(desktop.join("PlayDeck.lnk"));
        }
        if let Some(appdata) = dirs::config_dir() {
            shortcuts.push(
                appdata
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs")
                    .join("PlayDeck.lnk"),
            );
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(config) = dirs::config_dir() {
            autostart_file = Some(config.join("autostart").join("playdeck.desktop"));
        }
        if let Some(data) = dirs::data_dir() {
            shortcuts.push(data.join("applications").join("playdeck.desktop"));
        }
    }
    // Установщик Inno: рядом с exe лежит unins000.exe.
    let installer_dir = current_exe
        .parent()
        .filter(|dir| dir.join("unins000.exe").exists())
        .map(|dir| dir.to_path_buf());
    UninstallPaths {
        data_dir,
        install_dir,
        installer_dir,
        shortcuts,
        autostart_file,
        current_exe,
        temp_dir: std::env::temp_dir(),
    }
}

/// Текст отложенного скрипта: ждёт завершения pid, удаляет
/// deferred-пункты плана и сам себя. Чистая функция для тестов.
pub fn deferred_script(plan: &UninstallPlan, pid: u32, script_path: &Path) -> String {
    let deferred: Vec<&PlanItem> = plan.items.iter().filter(|i| i.deferred).collect();
    if cfg!(windows) {
        let mut out = String::from("@echo off\r\n");
        out.push_str(&format!(
            ":wait\r\ntasklist /FI \"PID eq {pid}\" 2>nul | find \"{pid}\" >nul && (ping -n 2 127.0.0.1 >nul & goto wait)\r\n"
        ));
        for item in deferred {
            match item.kind {
                PlanKind::CurrentExe | PlanKind::Shortcut | PlanKind::AutostartFile => {
                    out.push_str(&format!("del /f /q \"{}\" 2>nul\r\n", item.target));
                }
                _ => {
                    out.push_str(&format!("rmdir /s /q \"{}\" 2>nul\r\n", item.target));
                }
            }
        }
        out.push_str(&format!(
            "del /f /q \"{}\" 2>nul\r\n",
            script_path.display()
        ));
        out
    } else {
        let mut out = String::from("#!/bin/sh\n");
        out.push_str(&format!(
            "while kill -0 {pid} 2>/dev/null; do sleep 1; done\n"
        ));
        for item in deferred {
            match item.kind {
                PlanKind::CurrentExe | PlanKind::Shortcut | PlanKind::AutostartFile => {
                    out.push_str(&format!("rm -f '{}'\n", item.target.replace('\'', "'\\''")));
                }
                _ => {
                    out.push_str(&format!(
                        "rm -rf '{}'\n",
                        item.target.replace('\'', "'\\''")
                    ));
                }
            }
        }
        out.push_str(&format!(
            "rm -f '{}'\n",
            script_path.display().to_string().replace('\'', "'\\''")
        ));
        out
    }
}

fn remove_path(path: &Path) -> Result<(), String> {
    if !path.exists() && !path.is_symlink() {
        return Ok(()); // уже нет — цель достигнута
    }
    let result = if path.is_dir() && !path.is_symlink() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    result.map_err(|e| format!("{}: {e}", path.display()))
}

/// Исполнить план: немедленные пункты удаляются сейчас, deferred
/// остаются отложенному скрипту (он запускается здесь же и ждёт
/// выхода процесса). Возвращает список ошибок немедленной части;
/// пустой список — можно закрывать приложение.
pub fn execute(plan: &UninstallPlan, spawn_deferred: bool) -> Vec<String> {
    let mut errors = Vec::new();
    for item in &plan.items {
        match item.kind {
            PlanKind::Shortcut | PlanKind::AutostartFile => {
                if let Err(e) = remove_path(Path::new(&item.target)) {
                    errors.push(e);
                }
            }
            PlanKind::Registry => {
                if let Err(e) = remove_registry(&item.target) {
                    errors.push(e);
                }
            }
            // Папки данных/установки пробуем удалить сразу, что не
            // выйдет из-за занятых файлов — доберёт скрипт, поэтому
            // ошибка здесь не фатальна и в список не идёт.
            PlanKind::DataDir | PlanKind::InstallDir | PlanKind::InstallerDir => {
                let _ = remove_path(Path::new(&item.target));
            }
            PlanKind::CurrentExe => {}
        }
    }
    if spawn_deferred {
        match spawn_deferred_script(plan) {
            Ok(()) => {}
            Err(e) => errors.push(e),
        }
    }
    errors
}

fn spawn_deferred_script(plan: &UninstallPlan) -> Result<(), String> {
    let pid = std::process::id();
    let script_path = plan.paths.temp_dir.join(if cfg!(windows) {
        format!("playdeck-uninstall-{pid}.bat")
    } else {
        format!("playdeck-uninstall-{pid}.sh")
    });
    std::fs::write(&script_path, deferred_script(plan, pid, &script_path))
        .map_err(|e| format!("отложенный скрипт удаления: {e}"))?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("cmd")
            .args(["/C", &script_path.display().to_string()])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("запуск скрипта удаления: {e}"))?;
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("sh")
            .arg(&script_path)
            .spawn()
            .map_err(|e| format!("запуск скрипта удаления: {e}"))?;
    }
    Ok(())
}

#[cfg(windows)]
fn remove_registry(target: &str) -> Result<(), String> {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_WRITE};
    use winreg::RegKey;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if target == REGISTRY_RUN_VALUE {
        if let Ok(key) =
            hkcu.open_subkey_with_flags(r"Software\Microsoft\Windows\CurrentVersion\Run", KEY_WRITE)
        {
            let _ = key.delete_value("PlayDeck");
        }
        Ok(())
    } else if target == REGISTRY_UNINSTALL_KEY {
        // Запись установщика Inno Setup в «Программах и компонентах».
        let _ = hkcu.delete_subkey_all(
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{8E4B1C2A-5F3D-4A9E-B7C1-PlayDeck0001}_is1",
        );
        Ok(())
    } else {
        Err(format!("неизвестная запись реестра: {target}"))
    }
}

#[cfg(not(windows))]
fn remove_registry(_target: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(tag: &str) -> (PathBuf, UninstallPaths) {
        let root = std::env::temp_dir().join(format!(
            "playdeck-uninstall-test-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let data_dir = root.join("config").join("PlayDeck");
        let install_dir = root.join("Programs").join("PlayDeck");
        let desktop = root.join("Desktop");
        let autostart = root.join("config").join("autostart");
        for dir in [&data_dir, &install_dir, &desktop, &autostart] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(data_dir.join("profiles.json"), "{}").unwrap();
        std::fs::write(data_dir.join("playdeck.log"), "log").unwrap();
        std::fs::write(install_dir.join("playdeck.exe"), "exe").unwrap();
        std::fs::write(install_dir.join("version.txt"), "0.4.0").unwrap();
        std::fs::write(desktop.join("PlayDeck.lnk"), "lnk").unwrap();
        std::fs::write(desktop.join("Чужая игра.lnk"), "keep").unwrap();
        std::fs::write(autostart.join("playdeck.desktop"), "desktop").unwrap();
        let paths = UninstallPaths {
            data_dir,
            install_dir: Some(install_dir.clone()),
            installer_dir: None,
            shortcuts: vec![desktop.join("PlayDeck.lnk"), desktop.join("Чужая игра.lnk")],
            autostart_file: Some(autostart.join("playdeck.desktop")),
            current_exe: install_dir.join("playdeck.exe"),
            temp_dir: root.clone(),
        };
        (root, paths)
    }

    #[test]
    fn plan_lists_everything_and_only_playdeck() {
        let (root, paths) = fixture("plan");
        let plan = build_plan(paths).unwrap();
        let kinds: Vec<PlanKind> = plan.items.iter().map(|i| i.kind).collect();
        assert!(kinds.contains(&PlanKind::DataDir));
        assert!(kinds.contains(&PlanKind::InstallDir));
        assert!(kinds.contains(&PlanKind::Shortcut));
        assert!(kinds.contains(&PlanKind::AutostartFile));
        // Exe внутри папки установки отдельным пунктом не дублируется.
        assert!(!kinds.contains(&PlanKind::CurrentExe));
        // Чужие ярлыки в план не попадают.
        assert!(plan.items.iter().all(|i| !i.target.contains("Чужая игра")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn external_exe_is_listed_as_deferred() {
        let (root, mut paths) = fixture("external");
        paths.current_exe = root.join("Downloads").join("playdeck.exe");
        let plan = build_plan(paths).unwrap();
        let exe_item = plan
            .items
            .iter()
            .find(|i| i.kind == PlanKind::CurrentExe)
            .expect("внешний exe перечислен явно");
        assert!(exe_item.deferred);
        assert!(exe_item.target.contains("Downloads"));
        // Скрипт ждёт pid и удаляет exe и папки, затем сам себя.
        let script = deferred_script(&plan, 4242, &root.join("uninstall.sh"));
        assert!(script.contains("4242"));
        assert!(script.contains("Downloads"));
        assert!(script.contains("uninstall.sh"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn execute_removes_fixture_and_keeps_unrelated() {
        let (root, paths) = fixture("execute");
        let desktop = root.join("Desktop");
        let plan = build_plan(paths).unwrap();
        // Без спауна скрипта: немедленная часть + папки.
        let errors = execute(&plan, false);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(!root.join("config").join("PlayDeck").exists());
        assert!(!root.join("Programs").join("PlayDeck").exists());
        assert!(!desktop.join("PlayDeck.lnk").exists());
        assert!(!root
            .join("config")
            .join("autostart")
            .join("playdeck.desktop")
            .exists());
        // Чужое не тронуто.
        assert!(desktop.join("Чужая игра.lnk").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn foreign_inno_dir_is_not_deleted_wholesale() {
        let (root, mut paths) = fixture("foreign-inno");
        // Inno поставил PlayDeck в общую папку игр: unins000.exe рядом,
        // но папка чужая и целиком её сносить нельзя.
        let games = root.join("Games");
        std::fs::create_dir_all(&games).unwrap();
        std::fs::write(games.join("unins000.exe"), "inno").unwrap();
        std::fs::write(games.join("playdeck.exe"), "exe").unwrap();
        std::fs::write(games.join("Чужая игра.exe"), "keep").unwrap();
        paths.installer_dir = Some(games.clone());
        paths.current_exe = games.join("playdeck.exe");
        let plan = build_plan(paths).unwrap();
        // Папка Games в план не попала ни одним пунктом целиком.
        assert!(plan
            .items
            .iter()
            .all(|i| i.target != games.display().to_string()));
        assert!(!plan.items.iter().any(|i| i.kind == PlanKind::InstallerDir));
        // Сам exe перечислен явно отдельным отложенным пунктом.
        let exe_item = plan
            .items
            .iter()
            .find(|i| i.kind == PlanKind::CurrentExe)
            .expect("exe перечислен отдельно");
        assert!(exe_item.target.ends_with("playdeck.exe"));
        // Исполнение плана чужую папку и её содержимое не трогает
        // (кроме отложенного exe, который удалит скрипт после выхода).
        let errors = execute(&plan, false);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(games.join("Чужая игра.exe").exists());
        assert!(games.join("unins000.exe").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn plan_refuses_broad_or_foreign_data_dir() {
        let (root, mut paths) = fixture("guard");
        paths.data_dir = PathBuf::from("/");
        assert!(build_plan(paths.clone()).is_err());
        paths.data_dir = root.join("Documents");
        assert!(build_plan(paths.clone()).is_err());
        if let Some(home) = dirs::home_dir() {
            paths.data_dir = home;
            assert!(build_plan(paths).is_err());
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
