//! Системное управление (этап 3, пункты 11 и 13): настоящее меню
//! питания ПК и быстрые настройки — только то, что реально
//! доступно без тяжёлых COM-обвязок, остальное честно помечено
//! недоступным в UI.
//!
//! Питание: Windows — штатные `shutdown`/`rundll32` (сон,
//! гибернация, блокировка, выключение, перезагрузка, таймер
//! выключения `shutdown /s /t N` и его отмена `/a`); Linux —
//! `systemctl`/`loginctl` аналоги и `shutdown -h +N`.
//! Команды строятся чистой функцией и покрыты тестами; на этой
//! машине Windows-путь не проверялся (нет mingw/Windows).

use std::process::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerAction {
    /// Закрыть только PlayDeck.
    ExitApp,
    Sleep,
    Hibernate,
    Lock,
    Shutdown,
    Restart,
}

impl PowerAction {
    pub const ALL: [PowerAction; 6] = [
        PowerAction::Sleep,
        PowerAction::Hibernate,
        PowerAction::Lock,
        PowerAction::Restart,
        PowerAction::Shutdown,
        PowerAction::ExitApp,
    ];

    pub fn title_key(self) -> &'static str {
        match self {
            PowerAction::ExitApp => "power_exit_app",
            PowerAction::Sleep => "power_sleep",
            PowerAction::Hibernate => "power_hibernate",
            PowerAction::Lock => "power_lock",
            PowerAction::Shutdown => "power_shutdown",
            PowerAction::Restart => "power_restart",
        }
    }

    /// Действие требует подтверждения (всё, кроме блокировки и
    /// выхода из приложения — они обратимы одним жестом).
    #[cfg(test)]
    pub fn needs_confirm(self) -> bool {
        matches!(
            self,
            PowerAction::Sleep
                | PowerAction::Hibernate
                | PowerAction::Shutdown
                | PowerAction::Restart
        )
    }
}

/// Команда питания для платформы: (программа, аргументы).
/// `os` — "windows" | "linux" | прочее (честно None).
pub fn power_command(action: PowerAction, os: &str) -> Option<(String, Vec<String>)> {
    let cmd = |program: &str, args: &[&str]| {
        Some((
            program.to_string(),
            args.iter().map(|a| a.to_string()).collect(),
        ))
    };
    match (os, action) {
        (_, PowerAction::ExitApp) => None,
        ("windows", PowerAction::Shutdown) => cmd("shutdown", &["/s", "/t", "0"]),
        ("windows", PowerAction::Restart) => cmd("shutdown", &["/r", "/t", "0"]),
        ("windows", PowerAction::Hibernate) => cmd("shutdown", &["/h"]),
        // SetSuspendState(Hibernate=0, Force=1, WakeupEventsDisabled=0) — сон.
        ("windows", PowerAction::Sleep) => {
            cmd("rundll32.exe", &["powrprof.dll,SetSuspendState", "0,1,0"])
        }
        ("windows", PowerAction::Lock) => cmd("rundll32.exe", &["user32.dll,LockWorkStation"]),
        ("linux", PowerAction::Shutdown) => cmd("systemctl", &["poweroff"]),
        ("linux", PowerAction::Restart) => cmd("systemctl", &["reboot"]),
        ("linux", PowerAction::Sleep) => cmd("systemctl", &["suspend"]),
        ("linux", PowerAction::Hibernate) => cmd("systemctl", &["hibernate"]),
        ("linux", PowerAction::Lock) => cmd("loginctl", &["lock-session"]),
        _ => None,
    }
}

/// Таймер выключения: Windows `shutdown /s /t <сек>`, Linux
/// `shutdown -h +<мин>` (минуты — минимум интерфейса shutdown).
pub fn shutdown_timer_command(minutes: u32, os: &str) -> Option<(String, Vec<String>)> {
    if minutes == 0 {
        return None;
    }
    match os {
        "windows" => Some((
            "shutdown".into(),
            vec!["/s".into(), "/t".into(), (minutes * 60).to_string()],
        )),
        "linux" => Some(("shutdown".into(), vec!["-h".into(), format!("+{minutes}")])),
        _ => None,
    }
}

pub fn shutdown_timer_cancel_command(os: &str) -> Option<(String, Vec<String>)> {
    match os {
        "windows" => Some(("shutdown".into(), vec!["/a".into()])),
        "linux" => Some(("shutdown".into(), vec!["-c".into()])),
        _ => None,
    }
}

pub fn current_os() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "other"
    }
}

fn run_command(command: (String, Vec<String>)) -> Result<(), String> {
    let (program, args) = command;
    let status = Command::new(&program)
        .args(&args)
        .status()
        .map_err(|e| format!("{program}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} завершилась с кодом {status}"))
    }
}

/// Выполнить действие питания ПК (не ExitApp — его закрывает UI).
pub fn execute_power(action: PowerAction) -> Result<(), String> {
    let command =
        power_command(action, current_os()).ok_or_else(|| "err_power_unavailable".to_string())?;
    crate::log::warn(format!("питание: {action:?} через {:?}", command.0));
    run_command(command)
}

pub fn schedule_shutdown(minutes: u32) -> Result<(), String> {
    let command = shutdown_timer_command(minutes, current_os())
        .ok_or_else(|| "err_power_unavailable".to_string())?;
    run_command(command)
}

pub fn cancel_shutdown_timer() -> Result<(), String> {
    let command = shutdown_timer_cancel_command(current_os())
        .ok_or_else(|| "err_power_unavailable".to_string())?;
    run_command(command)
}

// --- Быстрые настройки: громкость и аудиовыход -------------------------------
//
// Linux: PulseAudio/PipeWire через pactl, если он есть (реальная
// системная громкость и список выходов). Windows: мастер-громкость
// и выбор выхода живут в Core Audio COM; без тяжёлой COM-обвязки
// честно недоступны (UI так и пишет), а не имитируются waveOut.
// HDR: честно недоступен на обеих платформах без DisplayConfig.

/// Системная громкость 0..=100, если платформа отдаёт её без COM.
pub fn system_volume() -> Option<u32> {
    #[cfg(target_os = "linux")]
    {
        let out = Command::new("pactl")
            .args(["get-sink-volume", "@DEFAULT_SINK@"])
            .output()
            .ok()?;
        parse_pactl_volume(&String::from_utf8_lossy(&out.stdout))
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

pub fn set_system_volume(percent: u32) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let percent = percent.min(100);
        run_command((
            "pactl".into(),
            vec![
                "set-sink-volume".into(),
                "@DEFAULT_SINK@".into(),
                format!("{percent}%"),
            ],
        ))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = percent;
        Err("err_volume_unavailable".into())
    }
}

/// Разобрать вывод `pactl get-sink-volume`: первый процент.
pub fn parse_pactl_volume(text: &str) -> Option<u32> {
    for token in text.split(|c: char| c.is_whitespace() || c == '/') {
        if let Some(num) = token.strip_suffix('%') {
            if let Ok(value) = num.parse::<u32>() {
                return Some(value.min(100));
            }
        }
    }
    None
}

/// Аудиовыходы (имя, описание) — только Linux/pactl.
pub fn audio_outputs() -> Vec<(String, String)> {
    #[cfg(target_os = "linux")]
    {
        let Ok(out) = Command::new("pactl")
            .args(["list", "short", "sinks"])
            .output()
        else {
            return Vec::new();
        };
        parse_pactl_sinks(&String::from_utf8_lossy(&out.stdout))
    }
    #[cfg(not(target_os = "linux"))]
    {
        Vec::new()
    }
}

pub fn parse_pactl_sinks(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            let _index = parts.next()?;
            let name = parts.next()?.trim().to_string();
            if name.is_empty() {
                return None;
            }
            Some((name.clone(), name))
        })
        .collect()
}

pub fn set_audio_output(name: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        run_command((
            "pactl".into(),
            vec!["set-default-sink".into(), name.to_string()],
        ))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = name;
        Err("err_volume_unavailable".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_commands_windows_and_linux() {
        assert_eq!(
            power_command(PowerAction::Shutdown, "windows"),
            Some((
                "shutdown".into(),
                vec!["/s".into(), "/t".into(), "0".into()]
            ))
        );
        assert_eq!(
            power_command(PowerAction::Lock, "windows").unwrap().0,
            "rundll32.exe"
        );
        assert_eq!(
            power_command(PowerAction::Sleep, "linux"),
            Some(("systemctl".into(), vec!["suspend".into()]))
        );
        assert_eq!(power_command(PowerAction::ExitApp, "windows"), None);
        assert_eq!(power_command(PowerAction::Shutdown, "macos"), None);
        assert!(PowerAction::Shutdown.needs_confirm());
        assert!(!PowerAction::Lock.needs_confirm());
    }

    #[test]
    fn shutdown_timer_commands() {
        assert_eq!(
            shutdown_timer_command(30, "windows").unwrap().1,
            vec!["/s", "/t", "1800"]
        );
        assert_eq!(
            shutdown_timer_command(30, "linux").unwrap().1,
            vec!["-h", "+30"]
        );
        assert_eq!(shutdown_timer_command(0, "windows"), None);
        assert_eq!(
            shutdown_timer_cancel_command("windows").unwrap().1,
            vec!["/a"]
        );
    }

    #[test]
    fn pactl_parsing() {
        assert_eq!(
            parse_pactl_volume("Volume: front-left: 32768 /  50% / -18.06 dB"),
            Some(50)
        );
        assert_eq!(parse_pactl_volume("нет процентов"), None);
        let sinks = parse_pactl_sinks(
            "0\talsa_output.pci.analog-stereo\tmodule-alsa-card.c\n1\tbluez_output.AA\tmodule-bluez5\n",
        );
        assert_eq!(sinks.len(), 2);
        assert_eq!(sinks[0].0, "alsa_output.pci.analog-stereo");
    }
}
