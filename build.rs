use std::path::PathBuf;
use std::process::Command;

/// Onest (SIL OFL 1.1, see assets/fonts/OFL.txt) — a typeface designed
/// for Cyrillic, used for the whole Russian console UI. The font
/// binaries are not committed; pinned static weights are fetched from
/// Google Fonts at build time (or reused from assets/fonts if present).
const FONTS: [(&str, &str); 3] = [
    (
        "Onest-Regular.ttf",
        "https://fonts.gstatic.com/s/onest/v11/gNMZW3F-SZuj7zOT0IfSjTS16cPh9R-Zsg.ttf",
    ),
    (
        "Onest-SemiBold.ttf",
        "https://fonts.gstatic.com/s/onest/v11/gNMZW3F-SZuj7zOT0IfSjTS16cPhKxiZsg.ttf",
    ),
    (
        "Onest-ExtraBold.ttf",
        "https://fonts.gstatic.com/s/onest/v11/gNMZW3F-SZuj7zOT0IfSjTS16cPhdRiZsg.ttf",
    ),
];

fn main() {
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    for (name, url) in FONTS {
        println!("cargo:rerun-if-changed=assets/fonts/{name}");
        let out = out_dir.join(name);
        let local = PathBuf::from("assets/fonts").join(name);
        if local.exists() {
            std::fs::copy(&local, &out).expect("copy local font");
            continue;
        }
        if out.exists() && std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0) > 50_000 {
            continue;
        }
        let status = Command::new("curl")
            .args(["-fsSL", "-o"])
            .arg(&out)
            .arg(url)
            .status()
            .expect("run curl to download Onest font");
        assert!(status.success(), "downloading {name} failed");
    }
    embed_windows_icon();
}

// --- Иконка приложения -------------------------------------------------
// Знак рисуется тем же кодом, что и в рантайме (src/icon.rs), кодируется
// в PNG/ICO прямо здесь и встраивается в exe через winres. Бинарная .ico
// в репозиторий не коммитится. Только Windows-цель; на Linux — no-op.

#[allow(dead_code)]
#[path = "src/icon.rs"]
mod icon;

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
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

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

/// Минимальный PNG-кодировщик (zlib без сжатия, stored-блоки).
fn encode_png(size: usize, rgba: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(size * (size * 4 + 1));
    for y in 0..size {
        raw.push(0); // фильтр None
        raw.extend_from_slice(&rgba[y * size * 4..(y + 1) * size * 4]);
    }
    let mut zlib = vec![0x78, 0x01];
    for chunk in raw.chunks(65535) {
        let last = chunk.len() < 65535 || chunk.as_ptr() as usize + chunk.len() >= raw.as_ptr() as usize + raw.len();
        zlib.push(if last { 1 } else { 0 });
        let len = chunk.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(chunk);
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let chunk = |kind: &[u8; 4], data: &[u8]| -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let mut crc_data = kind.to_vec();
        crc_data.extend_from_slice(data);
        out.extend_from_slice(&crc32(&crc_data).to_be_bytes());
        out
    };
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(size as u32).to_be_bytes());
    ihdr.extend_from_slice(&(size as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8 бит, RGBA
    let mut png = vec![137, 80, 78, 71, 13, 10, 26, 10];
    png.extend(chunk(b"IHDR", &ihdr));
    png.extend(chunk(b"IDAT", &zlib));
    png.extend(chunk(b"IEND", &[]));
    png
}

/// ICO с PNG-кадрами всех нужных размеров.
fn make_ico() -> Vec<u8> {
    let sizes = [16usize, 24, 32, 48, 64, 128, 256];
    let pngs: Vec<Vec<u8>> = sizes
        .iter()
        .map(|&s| encode_png(s, &icon::render(s)))
        .collect();
    let mut ico = Vec::new();
    ico.extend_from_slice(&0u16.to_le_bytes()); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // type: icon
    ico.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + sizes.len() * 16;
    for (i, &size) in sizes.iter().enumerate() {
        ico.push(if size >= 256 { 0 } else { size as u8 });
        ico.push(if size >= 256 { 0 } else { size as u8 });
        ico.push(0); // палитра
        ico.push(0); // reserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // planes
        ico.extend_from_slice(&32u16.to_le_bytes()); // bpp
        ico.extend_from_slice(&(pngs[i].len() as u32).to_le_bytes());
        ico.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += pngs[i].len();
    }
    for png in pngs {
        ico.extend_from_slice(&png);
    }
    ico
}

fn embed_windows_icon() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let ico_path = out_dir.join("playdeck.ico");
    std::fs::write(&ico_path, make_ico()).expect("write playdeck.ico");
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon(ico_path.to_str().unwrap());
        res.set("ProductName", "PlayDeck");
        res.set("FileDescription", "PlayDeck — твоя приставка");
        res.set("CompanyName", "PlayDeck");
        if let Err(e) = res.compile() {
            println!("cargo:warning=winres: {e}");
        }
    }
}
