//! Discord Rich Presence (этап 3, пункт 21) через локальный
//! Discord IPC — без ключей и сети, но с application id, который
//! пользователь создаёт сам в Discord Developer Portal и вводит
//! в настройках. Свой id PlayDeck не выдумывает: без id функция
//! честно выключена (см. README).
//!
//! SMTC («сейчас играет» в Windows) честно не реализован: нужен
//! WinRT COM (SystemMediaTransportControls), а тащить тяжёлую
//! COM-обвязку ради подписи в системной панели — плохой обмен;
//! в README это записано как ограничение, а не как фича.

use std::io::{Read, Write};

/// Кадр Discord IPC: opcode (u32 LE) + длина (u32 LE) + JSON.
pub fn ipc_frame(opcode: u32, json: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + json.len());
    out.extend_from_slice(&opcode.to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(json.as_bytes());
    out
}

pub fn handshake_json(app_id: &str) -> String {
    serde_json::json!({"v": 1, "client_id": app_id}).to_string()
}

pub fn activity_json(pid: u32, details: &str, state: &str, start_unix: i64) -> String {
    serde_json::json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": pid,
            "activity": {
                "details": details,
                "state": state,
                "timestamps": {"start": start_unix}
            }
        },
        "nonce": format!("playdeck-{start_unix}")
    })
    .to_string()
}

fn ipc_paths() -> Vec<std::path::PathBuf> {
    let mut paths = Vec::new();
    if cfg!(windows) {
        for i in 0..10 {
            paths.push(std::path::PathBuf::from(format!(
                r"\\.\pipe\discord-ipc-{i}"
            )));
        }
    } else {
        let base = std::env::var_os("XDG_RUNTIME_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("/tmp"));
        for i in 0..10 {
            paths.push(base.join(format!("discord-ipc-{i}")));
        }
    }
    paths
}

/// Отправить Rich Presence в фоне. Ошибки (Discord не запущен,
/// id неверный) только в лог: игра от этого не страдает.
pub fn set_presence(app_id: &str, details: String, state: String) {
    if app_id.is_empty() {
        return;
    }
    let app_id = app_id.to_string();
    let _ = std::thread::Builder::new()
        .name("playdeck-discord".into())
        .spawn(move || {
            if let Err(e) = set_presence_blocking(&app_id, &details, &state) {
                crate::log::warn(format!("Discord Rich Presence: {e}"));
            }
        });
}

fn set_presence_blocking(app_id: &str, details: &str, state: &str) -> Result<(), String> {
    let mut stream = None;
    for path in ipc_paths() {
        #[cfg(windows)]
        let opened = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path);
        #[cfg(unix)]
        let opened = std::os::unix::net::UnixStream::connect(&path);
        #[cfg(not(any(windows, unix)))]
        let opened: Result<std::fs::File, std::io::Error> =
            Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "ipc"));
        if let Ok(s) = opened {
            stream = Some(s);
            break;
        }
    }
    let mut stream = stream.ok_or("Discord не запущен (IPC не найден)")?;
    stream
        .write_all(&ipc_frame(0, &handshake_json(app_id)))
        .map_err(|e| e.to_string())?;
    // Ответ на handshake (READY) читаем с лимитом, не висим.
    let mut buf = [0u8; 4096];
    let _ = stream.read(&mut buf);
    let activity = activity_json(std::process::id(), details, state, crate::model::now_unix());
    stream
        .write_all(&ipc_frame(1, &activity))
        .map_err(|e| e.to_string())?;
    let _ = stream.read(&mut buf);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipc_framing_and_payloads() {
        let frame = ipc_frame(0, "{}");
        assert_eq!(&frame[0..4], &0u32.to_le_bytes());
        assert_eq!(&frame[4..8], &2u32.to_le_bytes());
        assert_eq!(&frame[8..], b"{}");
        let handshake: serde_json::Value = serde_json::from_str(&handshake_json("123")).unwrap();
        assert_eq!(handshake["client_id"], "123");
        let activity: serde_json::Value =
            serde_json::from_str(&activity_json(42, "Dota 2", "Играет", 100)).unwrap();
        assert_eq!(activity["cmd"], "SET_ACTIVITY");
        assert_eq!(activity["args"]["activity"]["details"], "Dota 2");
    }
}
