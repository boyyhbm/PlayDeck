//! KeyValues Steam: текстовый (VDF/ACF) и бинарный
//! (shortcuts/stats) — разрезано из steam.rs.

use std::collections::BTreeMap;

/// A parsed KeyValues node: either a leaf string or a nested object.
#[derive(Clone, Debug, PartialEq)]
pub enum Kv {
    Str(String),
    Obj(BTreeMap<String, Kv>),
}

impl Kv {
    pub fn get(&self, key: &str) -> Option<&Kv> {
        match self {
            Kv::Obj(map) => map
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v),
            Kv::Str(_) => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Kv::Str(s) => Some(s),
            Kv::Obj(_) => None,
        }
    }

    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(Kv::as_str)
    }
}

/// Parse Valve KeyValues text: `"key" "value"` pairs and `"key" { ... }` blocks.
/// Предел вложенности KeyValues: битый/враждебный файл с тысячами
/// `{` не должен переполнять стек рекурсивного парсера.
pub const MAX_KV_DEPTH: usize = 32;

pub fn parse_keyvalues(text: &str) -> Kv {
    let tokens = tokenize(text);
    let mut pos = 0;
    parse_block(&tokens, &mut pos, 0)
}

fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {}
            '/' if chars.peek() == Some(&'/') => {
                // line comment
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            '{' | '}' => tokens.push(c.to_string()),
            '"' => {
                let mut s = String::new();
                let mut escaped = false;
                for c in chars.by_ref() {
                    if escaped {
                        s.push(match c {
                            'n' => '\n',
                            't' => '\t',
                            other => other,
                        });
                        escaped = false;
                    } else if c == '\\' {
                        escaped = true;
                    } else if c == '"' {
                        break;
                    } else {
                        s.push(c);
                    }
                }
                tokens.push(s);
            }
            _ => {
                // bare token
                let mut s = String::new();
                s.push(c);
                while let Some(&next) = chars.peek() {
                    if next.is_whitespace() || next == '{' || next == '}' {
                        break;
                    }
                    s.push(chars.next().unwrap());
                }
                tokens.push(s);
            }
        }
    }
    tokens
}

fn parse_block(tokens: &[String], pos: &mut usize, depth: usize) -> Kv {
    let mut map = BTreeMap::new();
    if depth > MAX_KV_DEPTH {
        // Слишком глубоко: пропускаем блок целиком, не рекурсируя.
        let mut braces = 1usize;
        while *pos < tokens.len() && braces > 0 {
            match tokens[*pos].as_str() {
                "{" => braces += 1,
                "}" => braces -= 1,
                _ => {}
            }
            *pos += 1;
        }
        return Kv::Obj(map);
    }
    while *pos < tokens.len() {
        let key = tokens[*pos].clone();
        if key == "}" {
            *pos += 1;
            if depth > 0 {
                break;
            }
            continue;
        }
        *pos += 1;
        if *pos >= tokens.len() {
            break;
        }
        if tokens[*pos] == "{" {
            *pos += 1;
            let value = parse_block(tokens, pos, depth + 1);
            map.insert(key, value);
        } else {
            let value = tokens[*pos].clone();
            *pos += 1;
            map.insert(key, Kv::Str(value));
        }
    }
    Kv::Obj(map)
}

// --- shortcuts.vdf: бинарный KeyValues -----------------------------------

#[derive(Clone, Debug, PartialEq)]
pub(super) enum BinKv {
    Str(String),
    Int(i64),
    Obj(Vec<(String, BinKv)>),
}

impl BinKv {
    pub(super) fn get(&self, key: &str) -> Option<&BinKv> {
        match self {
            BinKv::Obj(entries) => entries
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v),
            _ => None,
        }
    }
    pub(super) fn as_str(&self) -> Option<&str> {
        match self {
            BinKv::Str(s) => Some(s),
            _ => None,
        }
    }
    pub(super) fn as_int(&self) -> Option<i64> {
        match self {
            BinKv::Int(i) => Some(*i),
            BinKv::Str(s) => s.parse().ok(),
            _ => None,
        }
    }
}

fn read_cstring(bytes: &[u8], pos: &mut usize) -> Option<String> {
    let start = *pos;
    while *pos < bytes.len() && bytes[*pos] != 0 {
        *pos += 1;
    }
    if *pos >= bytes.len() {
        return None;
    }
    let text = String::from_utf8_lossy(&bytes[start..*pos]).into_owned();
    *pos += 1; // нуль-терминатор
    Some(text)
}

/// Бинарный KeyValues: тип-байт + имя + значение; 0x08 — конец объекта.
/// Поддерживаются типы, которые реально пишет Steam в shortcuts.vdf
/// (объект, строка, int32, float32, uint64, int64).
pub(super) fn parse_binary_kv(bytes: &[u8], pos: &mut usize) -> Option<Vec<(String, BinKv)>> {
    parse_binary_kv_depth(bytes, pos, 0)
}

fn parse_binary_kv_depth(
    bytes: &[u8],
    pos: &mut usize,
    depth: usize,
) -> Option<Vec<(String, BinKv)>> {
    if depth > MAX_KV_DEPTH {
        return None;
    }
    let mut entries = Vec::new();
    loop {
        let kind = *bytes.get(*pos)?;
        *pos += 1;
        if kind == 0x08 {
            return Some(entries);
        }
        let name = read_cstring(bytes, pos)?;
        let value = match kind {
            0x00 => BinKv::Obj(parse_binary_kv_depth(bytes, pos, depth + 1)?),
            0x01 => BinKv::Str(read_cstring(bytes, pos)?),
            0x02 => {
                let raw: [u8; 4] = bytes.get(*pos..*pos + 4)?.try_into().ok()?;
                *pos += 4;
                BinKv::Int(i32::from_le_bytes(raw) as i64)
            }
            0x03 => {
                // float32 — для ярлыков не нужен, пропускаем.
                *pos += 4;
                BinKv::Int(0)
            }
            0x07 | 0x0A => {
                let raw: [u8; 8] = bytes.get(*pos..*pos + 8)?.try_into().ok()?;
                *pos += 8;
                BinKv::Int(i64::from_le_bytes(raw))
            }
            _ => return None,
        };
        entries.push((name, value));
    }
}
