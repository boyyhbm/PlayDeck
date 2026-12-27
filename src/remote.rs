//! Телефон-пульт по LAN (этап 3, пункт 18): локальный HTTP-сервер
//! на std `TcpListener`, без новых зависимостей. Телефон открывает
//! URL из PlayDeck, вводит PIN с экрана ТВ и шлёт навигацию и
//! текст (в поиск/переименование). QR-библиотеки в проекте нет,
//! поэтому честно показываем URL + PIN, а не рисуем фейковый QR.
//!
//! Безопасность: сервер слушает только пока включён в настройках,
//! каждая команда требует PIN (6 цифр, новый на каждый запуск
//! сервера), после 10 неверных PIN — пауза. Это LAN-пульт, а не
//! интернет-сервис: наружу порт пробрасывать не надо.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub enum RemoteCommand {
    /// left/right/up/down/confirm/back/menu/search
    Nav(String),
    /// Текст с телефона: в открытый поиск/переименование, иначе
    /// открывает поиск с этим текстом.
    Text(String),
}

pub struct RemoteServer {
    pub url: String,
    pub pin: String,
    pub rx: Receiver<RemoteCommand>,
    stop: Arc<AtomicBool>,
    addr: std::net::SocketAddr,
}

impl Drop for RemoteServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Разбудить accept(), чтобы поток завершился.
        let wake = std::net::SocketAddr::from(([127, 0, 0, 1], self.addr.port()));
        let _ = TcpStream::connect_timeout(&wake, Duration::from_millis(200));
    }
}

/// LAN-адрес машины (UDP-трюк без отправки пакетов наружу).
pub fn lan_ip() -> Option<String> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    socket.local_addr().ok().map(|a| a.ip().to_string())
}

fn generate_pin() -> String {
    // PIN не криптографический секрет, а барьер от случайных
    // соседей по Wi-Fi; источник энтропии — время+pid+адрес.
    let seed = format!(
        "{}:{}:{:x}",
        crate::model::now_unix(),
        std::process::id(),
        seed_marker as *const () as usize
    );
    let hash = crate::sha256::sha256_hex(seed.as_bytes());
    let digits: String = hash
        .chars()
        .filter(|c| c.is_ascii_digit())
        .take(6)
        .collect();
    format!("{digits:0<6}")
}

fn seed_marker() {}

struct Guard {
    failures: u32,
    locked_until: Option<Instant>,
}

impl Guard {
    fn check(&mut self, pin: &str, expected: &str) -> bool {
        if let Some(until) = self.locked_until {
            if Instant::now() < until {
                return false;
            }
            self.locked_until = None;
            self.failures = 0;
        }
        if pin == expected {
            self.failures = 0;
            true
        } else {
            self.failures += 1;
            if self.failures >= 10 {
                self.locked_until = Some(Instant::now() + Duration::from_secs(60));
                crate::log::warn("пульт: 10 неверных PIN, пауза 60 с");
            }
            false
        }
    }
}

pub fn start_remote() -> Result<RemoteServer, String> {
    let listener = TcpListener::bind("0.0.0.0:0").map_err(|e| format!("пульт: {e}"))?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    let pin = generate_pin();
    let (tx, rx) = channel::<RemoteCommand>();
    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    let thread_pin = pin.clone();
    std::thread::Builder::new()
        .name("playdeck-remote".into())
        .spawn(move || serve(listener, thread_pin, tx, thread_stop))
        .map_err(|e| e.to_string())?;
    let host = lan_ip().unwrap_or_else(|| "127.0.0.1".into());
    Ok(RemoteServer {
        url: format!("http://{host}:{}/", addr.port()),
        pin,
        rx,
        stop,
        addr,
    })
}

fn serve(listener: TcpListener, pin: String, tx: Sender<RemoteCommand>, stop: Arc<AtomicBool>) {
    let guard = Arc::new(Mutex::new(Guard {
        failures: 0,
        locked_until: None,
    }));
    for stream in listener.incoming() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let Ok(stream) = stream else { continue };
        let pin = pin.clone();
        let tx = tx.clone();
        let guard = Arc::clone(&guard);
        // Каждое соединение — свой поток: зависший телефон не
        // блокирует пульт целиком. Таймауты чтения обязательны.
        let _ = std::thread::spawn(move || handle(stream, &pin, &tx, &guard));
    }
}

fn handle(mut stream: TcpStream, pin: &str, tx: &Sender<RemoteCommand>, guard: &Arc<Mutex<Guard>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 2048];
    // Читаем заголовки + тело по Content-Length, лимит 16 КБ.
    let request = loop {
        match stream.read(&mut chunk) {
            Ok(0) => break String::from_utf8_lossy(&buf).into_owned(),
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.len() > 16_384 {
                    break String::from_utf8_lossy(&buf).into_owned();
                }
                let text = String::from_utf8_lossy(&buf).into_owned();
                if let Some(split) = text.find("\r\n\r\n") {
                    let headers = &text[..split];
                    let content_length = headers
                        .lines()
                        .find_map(|line| {
                            line.to_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|v| v.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if text.len() >= split + 4 + content_length {
                        break text;
                    }
                }
            }
            Err(_) => return,
        }
    };
    let mut parts = request.splitn(2, "\r\n\r\n");
    let head = parts.next().unwrap_or("");
    let body = parts.next().unwrap_or("");
    let first_line = head.lines().next().unwrap_or("");
    let response = if first_line.starts_with("GET / ") || first_line.starts_with("GET / HTTP") {
        http_response("200 OK", "text/html; charset=utf-8", PAGE)
    } else if first_line.starts_with("POST /cmd") {
        let fields = parse_form(body);
        let given_pin = fields.get("pin").cloned().unwrap_or_default();
        let allowed = guard
            .lock()
            .map(|mut g| g.check(&given_pin, pin))
            .unwrap_or(false);
        if !allowed {
            http_response("403 Forbidden", "text/plain", "wrong pin")
        } else if let Some(action) = fields.get("action") {
            let command = if action == "text" {
                RemoteCommand::Text(fields.get("text").cloned().unwrap_or_default())
            } else {
                RemoteCommand::Nav(action.clone())
            };
            let _ = tx.send(command);
            http_response("200 OK", "text/plain", "ok")
        } else {
            http_response("400 Bad Request", "text/plain", "no action")
        }
    } else {
        http_response("404 Not Found", "text/plain", "not found")
    };
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
    // Корректное закрытие: FIN после ответа и дочитывание хвоста
    // запроса, иначе ядро шлёт RST и клиент теряет ответ.
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
    let mut sink = [0u8; 1024];
    while matches!(stream.read(&mut sink), Ok(n) if n > 0) {}
}

fn http_response(status: &str, content_type: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// application/x-www-form-urlencoded -> поля.
pub fn parse_form(body: &str) -> std::collections::HashMap<String, String> {
    body.split('&')
        .filter_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            Some((percent_decode(key), percent_decode(value)))
        })
        .collect()
}

pub fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(byte) => {
                        out.push(byte);
                        i += 3;
                    }
                    Err(_) => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

const PAGE: &str = r#"<!DOCTYPE html>
<html lang="ru"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>PlayDeck Remote</title>
<style>
body{font-family:system-ui,sans-serif;background:#0b1020;color:#fff;margin:0;padding:20px;text-align:center}
input{font-size:20px;padding:12px;border-radius:12px;border:1px solid #445;background:#141b33;color:#fff;width:80%;max-width:340px;margin:6px}
button{font-size:22px;padding:18px 0;border-radius:16px;border:0;background:#1d2a4d;color:#fff;width:30%;margin:4px;cursor:pointer}
button:active{background:#2f6fed}
.wide{width:94%;max-width:420px}
#status{min-height:24px;color:#9fb4dd}
</style></head><body>
<h1>PlayDeck</h1>
<input id="pin" inputmode="numeric" placeholder="PIN с экрана" maxlength="6">
<div>
<button onclick="cmd('up')">↑</button>
</div><div>
<button onclick="cmd('left')">←</button>
<button onclick="cmd('confirm')">OK</button>
<button onclick="cmd('right')">→</button>
</div><div>
<button onclick="cmd('down')">↓</button>
</div><div>
<button onclick="cmd('back')">Назад</button>
<button onclick="cmd('menu')">Меню</button>
<button onclick="cmd('search')">Поиск</button>
</div>
<input id="text" placeholder="Текст в поиск / переименование">
<button class="wide" onclick="sendText()">Отправить текст</button>
<p id="status"></p>
<script>
const pin=()=>document.getElementById('pin').value.trim();
async function post(params){
  const r=await fetch('/cmd',{method:'POST',headers:{'Content-Type':'application/x-www-form-urlencoded'},body:new URLSearchParams(params)});
  document.getElementById('status').textContent=r.ok?'Готово':'Неверный PIN';
}
function cmd(action){post({pin:pin(),action});}
function sendText(){post({pin:pin(),action:'text',text:document.getElementById('text').value});}
</script></body></html>"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_parsing_and_percent_decode() {
        let fields = parse_form("pin=123456&action=text&text=%D0%B4%D0%BE%D1%82%D0%B0+2");
        assert_eq!(fields["pin"], "123456");
        assert_eq!(fields["text"], "дота 2");
        assert_eq!(percent_decode("a%zzb"), "a%zzb");
    }

    #[test]
    fn pin_guard_locks_after_ten_failures() {
        let mut guard = Guard {
            failures: 0,
            locked_until: None,
        };
        for _ in 0..10 {
            assert!(!guard.check("000000", "123456"));
        }
        // Даже верный PIN во время паузы не проходит.
        assert!(!guard.check("123456", "123456"));
        let mut guard = Guard {
            failures: 0,
            locked_until: None,
        };
        assert!(guard.check("123456", "123456"));
    }

    #[test]
    fn server_round_trip_over_http() {
        let server = start_remote().unwrap();
        assert_eq!(server.pin.len(), 6);
        // GET / отдаёт страницу пульта.
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], server.addr.port()));
        let mut stream = TcpStream::connect(addr).unwrap();
        stream
            .write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n")
            .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(response.contains("PlayDeck"));
        // POST с верным PIN доставляет команду.
        let body = format!("pin={}&action=confirm", server.pin);
        let mut stream = TcpStream::connect(addr).unwrap();
        stream
            .write_all(
                format!(
                    "POST /cmd HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(response.contains("200"));
        assert_eq!(
            server.rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            RemoteCommand::Nav("confirm".into())
        );
        // Неверный PIN — 403 и никакой команды.
        let body = "pin=000000&action=confirm";
        let mut stream = TcpStream::connect(addr).unwrap();
        stream
            .write_all(
                format!(
                    "POST /cmd HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(response.contains("403"));
    }
}
