//! DualSense напрямую через HID (v0.6.6).
//!
//! Зачем: gilrs на Windows ходит в Windows.Gaming.Input, а WGI
//! DualSense по Bluetooth часто вообще не показывает (по USB
//! обычно виден). Без DS4Windows/Steam Input геймпад в PlayDeck
//! отсутствовал. Здесь — второй бэкенд: читаем HID-отчёты
//! DualSense сами (USB report 0x01 и Bluetooth report 0x31 с
//! CRC32), парсим в те же кнопки/оси, что отдаёт gilrs, и
//! вливаем в общий список геймпадов (дедуп в pads.rs: если
//! gilrs DualSense уже видит, HID-копия подавляется).
//!
//! Один читающий поток на приложение раздаёт снимки состояния
//! подписчикам (UI-опрос и фоновый наблюдатель «кнопки PS»):
//! открывать одно HID-устройство дважды не нужно. На
//! не-Windows платформах gilrs DualSense видит сам, поэтому
//! бэкенд — заглушка без потока.

use gilrs::Button;
use std::collections::HashSet;
use std::sync::mpsc::Receiver;
use std::sync::{Mutex, OnceLock};

/// Sony DualSense / DualSense Edge.
#[cfg_attr(not(windows), allow(dead_code))]
pub const SONY_VID: u16 = 0x054C;
#[cfg_attr(not(windows), allow(dead_code))]
pub const DUALSENSE_PIDS: [u16; 2] = [0x0CE6, 0x0DF2];

/// Снимок состояния DualSense из HID-отчёта, в терминах gilrs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DualSenseState {
    pub pressed: HashSet<Button>,
    /// Стики в конвенции gilrs: x вправо, y вверх, -1..=1.
    pub left_stick: (f32, f32),
    pub right_stick: (f32, f32),
    /// Аналоговые триггеры L2/R2, 0..=1.
    pub triggers: (f32, f32),
}

/// CRC32 (IEEE) с сидом: Bluetooth-отчёты DualSense защищены
/// CRC с сидом 0xA1 перед данными (hid-playstation).
#[cfg_attr(not(windows), allow(dead_code))]
fn crc32_seeded(seed: u8, data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for byte in std::iter::once(&seed).chain(data.iter()) {
        crc ^= *byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

#[cfg_attr(not(windows), allow(dead_code))]
fn axis(value: u8) -> f32 {
    ((value as f32 - 128.0) / 127.0).clamp(-1.0, 1.0)
}

/// Парсинг HID-отчёта DualSense.
///
/// USB: report 0x01, 64 байта, общая часть со сдвигом 1.
/// Bluetooth: report 0x31, 78 байт, общая часть со сдвигом 2
/// (report_id + seq_tag), последние 4 байта — CRC32 с сидом
/// 0xA1. Общая часть: x, y, rx, ry, z (L2), rz (R2), seq,
/// buttons[4] (hat+фигуры, плечи/Create/Options/стики, PS/
/// тачпад/mute, резерв).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn parse_report(data: &[u8]) -> Option<DualSenseState> {
    let common: &[u8] = match data.first() {
        Some(0x01) if data.len() >= 11 => &data[1..],
        Some(0x31) if data.len() == 78 => {
            let expected = u32::from_le_bytes(data[74..78].try_into().ok()?);
            if crc32_seeded(0xA1, &data[..74]) != expected {
                return None;
            }
            &data[2..]
        }
        _ => return None,
    };
    if common.len() < 11 {
        return None;
    }
    let mut pressed = HashSet::new();
    // Hat switch: 0=вверх, далее по часовой, 8=нейтраль.
    let hat = common[7] & 0x0F;
    let (up, right, down, left) = match hat {
        0 => (true, false, false, false),
        1 => (true, true, false, false),
        2 => (false, true, false, false),
        3 => (false, true, true, false),
        4 => (false, false, true, false),
        5 => (false, false, true, true),
        6 => (false, false, false, true),
        7 => (true, false, false, true),
        _ => (false, false, false, false),
    };
    for (on, button) in [
        (up, Button::DPadUp),
        (right, Button::DPadRight),
        (down, Button::DPadDown),
        (left, Button::DPadLeft),
        (common[7] & 0x10 != 0, Button::West),         // Square
        (common[7] & 0x20 != 0, Button::South),        // Cross
        (common[7] & 0x40 != 0, Button::East),         // Circle
        (common[7] & 0x80 != 0, Button::North),        // Triangle
        (common[8] & 0x01 != 0, Button::LeftTrigger),  // L1
        (common[8] & 0x02 != 0, Button::RightTrigger), // R1
        (common[8] & 0x04 != 0, Button::LeftTrigger2), // L2
        (common[8] & 0x08 != 0, Button::RightTrigger2), // R2
        (common[8] & 0x10 != 0, Button::Select),       // Create
        (common[8] & 0x20 != 0, Button::Start),        // Options
        (common[8] & 0x40 != 0, Button::LeftThumb),
        (common[8] & 0x80 != 0, Button::RightThumb),
        // PS-кнопка: по HID она видна (в отличие от Guide через
        // WGI/XInput), мапим в Mode — комбинация Guide на
        // DualSense реально заработает.
        (common[9] & 0x01 != 0, Button::Mode),
    ] {
        if on {
            pressed.insert(button);
        }
    }
    Some(DualSenseState {
        pressed,
        // HID y растёт вниз, gilrs y — вверх.
        left_stick: (axis(common[0]), -axis(common[1])),
        right_stick: (axis(common[2]), -axis(common[3])),
        triggers: (common[4] as f32 / 255.0, common[5] as f32 / 255.0),
    })
}

type Snapshot = Option<DualSenseState>;
type Subscribers = Vec<std::sync::mpsc::Sender<Snapshot>>;

fn hub() -> &'static Mutex<Subscribers> {
    static HUB: OnceLock<Mutex<Subscribers>> = OnceLock::new();
    HUB.get_or_init(|| Mutex::new(Vec::new()))
}

#[cfg_attr(not(windows), allow(dead_code))]
fn broadcast(snapshot: &Snapshot) {
    if let Ok(mut subscribers) = hub().lock() {
        subscribers.retain(|tx| tx.send(snapshot.clone()).is_ok());
    }
}

/// Подписаться на снимки DualSense-HID. `None` — устройство
/// отключилось/не найдено, `Some(state)` — очередной отчёт.
/// Поток-читатель запускается при первой подписке (Windows).
pub fn subscribe() -> Receiver<Snapshot> {
    let (tx, rx) = std::sync::mpsc::channel();
    let first = {
        let mut subscribers = hub().lock().unwrap_or_else(|e| e.into_inner());
        let first = subscribers.is_empty();
        subscribers.push(tx);
        first
    };
    if first {
        start_reader();
    }
    rx
}

#[cfg(windows)]
fn start_reader() {
    let spawned = std::thread::Builder::new()
        .name("playdeck-dualsense-hid".into())
        .spawn(reader_loop);
    if let Err(e) = spawned {
        crate::log::error(format!(
            "DualSense HID: не удалось запустить поток чтения: {e}"
        ));
    }
}

#[cfg(not(windows))]
fn start_reader() {
    // На Linux/macOS gilrs видит DualSense сам (evdev/IOKit),
    // второй бэкенд не нужен и устройство не открываем.
}

#[cfg(windows)]
fn reader_loop() {
    use std::time::Duration;
    let mut announced = false;
    loop {
        let api = match hidapi::HidApi::new() {
            Ok(api) => api,
            Err(e) => {
                crate::log::warn(format!("DualSense HID: hidapi не инициализировался: {e}"));
                std::thread::sleep(Duration::from_secs(5));
                continue;
            }
        };
        let device_info = api.device_list().find(|info| {
            info.vendor_id() == SONY_VID
                && DUALSENSE_PIDS.contains(&info.product_id())
                // Игровой интерфейс: usage page 1, usage 5.
                // Если прошивка отдаёт нули — не отсекаем.
                && (info.usage() == 0 || info.usage() == 0x05)
        });
        let Some(info) = device_info else {
            if announced {
                announced = false;
                broadcast(&None);
                crate::log::info("DualSense HID: устройство пропало из перечисления");
            }
            std::thread::sleep(Duration::from_secs(2));
            continue;
        };
        let path = info.path().to_owned();
        let product = info.product_string().unwrap_or("DualSense").to_string();
        let device = match api.open_path(&path) {
            Ok(device) => device,
            Err(e) => {
                crate::log::warn(format!("DualSense HID: не удалось открыть {product}: {e}"));
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
        };
        // Bluetooth: без запроса feature report 0x05 DualSense
        // шлёт упрощённые отчёты; запрос включает полный
        // report 0x31 (так делают SDL/DS4Windows). Ошибка не
        // фатальна: USB и так шлёт полные отчёты.
        let mut feature = [0u8; 41];
        feature[0] = 0x05;
        match device.get_feature_report(&mut feature) {
            Ok(_) => crate::log::info(format!(
                "DualSense HID: открыт {product}, полные отчёты запрошены"
            )),
            Err(e) => crate::log::warn(format!(
                "DualSense HID: открыт {product}, feature report 0x05 не отдался ({e}); \
                 по Bluetooth могут идти упрощённые отчёты"
            )),
        }
        announced = true;
        let mut buf = [0u8; 78];
        let mut bad_reports = 0u32;
        loop {
            match device.read_timeout(&mut buf, 250) {
                Ok(0) => continue,
                Ok(len) => match parse_report(&buf[..len]) {
                    Some(state) => {
                        bad_reports = 0;
                        broadcast(&Some(state));
                    }
                    None => {
                        bad_reports += 1;
                        if bad_reports == 1 || bad_reports % 500 == 0 {
                            crate::log::warn(format!(
                                "DualSense HID: непонятный отчёт id={:#04x} len={len} \
                                 (#{bad_reports}), пропускаем",
                                buf[0]
                            ));
                        }
                    }
                },
                Err(e) => {
                    crate::log::info(format!(
                        "DualSense HID: чтение оборвалось ({e}), устройство отключено?"
                    ));
                    broadcast(&None);
                    announced = false;
                    break;
                }
            }
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usb_report() -> Vec<u8> {
        let mut data = vec![0u8; 64];
        data[0] = 0x01;
        // Стики в центре, триггеры отпущены, hat нейтраль.
        data[1] = 128;
        data[2] = 128;
        data[3] = 128;
        data[4] = 128;
        data[8] = 0x08;
        data
    }

    #[test]
    fn usb_neutral_report() {
        let state = parse_report(&usb_report()).expect("USB отчёт парсится");
        assert!(state.pressed.is_empty());
        assert!(state.left_stick.0.abs() < 0.01 && state.left_stick.1.abs() < 0.01);
        assert_eq!(state.triggers, (0.0, 0.0));
    }

    #[test]
    fn usb_buttons_and_axes() {
        let mut data = usb_report();
        data[1] = 255; // левый стик вправо
        data[2] = 0; // и вверх (HID y вниз)
        data[5] = 255; // L2 полностью
        data[8] = 0x02 | 0x20 | 0x80; // hat вправо + Cross + Triangle
        data[9] = 0x10 | 0x20 | 0x02; // Create + Options + R1
        data[10] = 0x01; // PS
        let state = parse_report(&data).unwrap();
        assert!(state.left_stick.0 > 0.99 && state.left_stick.1 > 0.99);
        assert_eq!(state.triggers.0, 1.0);
        for button in [
            Button::DPadRight,
            Button::South,
            Button::North,
            Button::Select,
            Button::Start,
            Button::RightTrigger,
            Button::Mode,
        ] {
            assert!(state.pressed.contains(&button), "нет кнопки {button:?}");
        }
        // Create+Options — та самая комбинация возврата.
        assert!(crate::gamepad::HomeCombo::SelectStart.held(&state.pressed));
    }

    #[test]
    fn bluetooth_report_with_crc() {
        // BT: 0x31 + seq_tag + общая часть (как USB без id) +
        // резерв + CRC32 с сидом 0xA1.
        let usb = usb_report();
        let mut data = vec![0u8; 78];
        data[0] = 0x31;
        data[1] = 0x00; // seq_tag
        data[2..65].copy_from_slice(&usb[1..64]);
        data[2 + 7] = 0x04 | 0x40; // hat вниз + Circle
        data[2 + 8] = 0x10 | 0x20; // Create + Options
        let crc = crc32_seeded(0xA1, &data[..74]);
        data[74..78].copy_from_slice(&crc.to_le_bytes());
        let state = parse_report(&data).expect("BT отчёт с верным CRC парсится");
        assert!(state.pressed.contains(&Button::DPadDown));
        assert!(state.pressed.contains(&Button::East));
        assert!(crate::gamepad::HomeCombo::SelectStart.held(&state.pressed));
        // Битый CRC — отчёт отбрасывается целиком.
        data[74] ^= 0xFF;
        assert!(parse_report(&data).is_none());
    }

    #[test]
    fn unknown_reports_rejected() {
        assert!(parse_report(&[]).is_none());
        assert!(parse_report(&[0x01, 1, 2]).is_none());
        assert!(parse_report(&[0x31; 78]).is_none());
        assert!(parse_report(&[0x02; 64]).is_none());
    }

    #[test]
    fn hat_diagonals() {
        let mut data = usb_report();
        data[8] = 0x01; // вверх-вправо
        let state = parse_report(&data).unwrap();
        assert!(state.pressed.contains(&Button::DPadUp));
        assert!(state.pressed.contains(&Button::DPadRight));
        data[8] = 0x07; // вверх-влево
        let state = parse_report(&data).unwrap();
        assert!(state.pressed.contains(&Button::DPadUp));
        assert!(state.pressed.contains(&Button::DPadLeft));
    }
}
