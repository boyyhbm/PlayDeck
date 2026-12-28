use std::path::PathBuf;
use std::process::Command;

/// Inter Tight + Unbounded (both SIL OFL 1.1, see
/// assets/fonts/InterTight-OFL.txt and assets/fonts/Unbounded-OFL.txt).
/// Inter Tight is the neutral console UI face (Regular / SemiBold /
/// ExtraBold, full Cyrillic); Unbounded Bold is the display face for
/// the hero title, the game screen title and the PLAYDECK wordmark
/// only. The font binaries are not committed; pinned static weights
/// are fetched from Google Fonts at build time (or reused from
/// assets/fonts if present).
///
/// Every font is verified against a pinned SHA-256 (third tuple item):
/// a cached or local copy whose hash does not match is re-downloaded,
/// and a download whose hash does not match fails the build instead of
/// silently embedding a corrupted or substituted font. The hashes were
/// taken from a fresh download of the pinned URLs below; when bumping
/// a font version, update URL and hash together.
const FONTS: [(&str, &str, &str); 4] = [
    (
        "InterTight-Regular.ttf",
        "https://fonts.gstatic.com/s/intertight/v9/NGSnv5HMAFg6IuGlBNMjxJEL2VmU3NS7Z2mjDw-qXA.ttf",
        "27350bc95b961b9b4e1a80d872f49e903fe727f290f6b2a079e67ceb1685fb1f",
    ),
    (
        "InterTight-SemiBold.ttf",
        "https://fonts.gstatic.com/s/intertight/v9/NGSnv5HMAFg6IuGlBNMjxJEL2VmU3NS7Z2mj0QiqXA.ttf",
        "a40a1fdc93cadcbb0e3ba16d6010988118a1a3add06a097330b09cb41c2b8d45",
    ),
    (
        "InterTight-ExtraBold.ttf",
        "https://fonts.gstatic.com/s/intertight/v9/NGSnv5HMAFg6IuGlBNMjxJEL2VmU3NS7Z2mjjwiqXA.ttf",
        "a6906a10c53fe29b0d05a73ce2404f3dfdd6b87cda063daf7e628c5ea207a805",
    ),
    (
        "Unbounded-Bold.ttf",
        "https://fonts.gstatic.com/s/unbounded/v12/Yq6F-LOTXCb04q32xlpat-6uR42XTqtG6__2040.ttf",
        "0587b7ea8407976e5feda03dcba410dde297fa203ae115eb1098d64186efef5c",
    ),
];

/// SHA-256 hex digest of a file, or None if it cannot be read.
/// Implemented here (FIPS 180-4) so the build needs no extra
/// dependency just to verify three pinned font files.
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a_2f98,
        0x7137_4491,
        0xb5c0_fbcf,
        0xe9b5_dba5,
        0x3956_c25b,
        0x59f1_11f1,
        0x923f_82a4,
        0xab1c_5ed5,
        0xd807_aa98,
        0x1283_5b01,
        0x2431_85be,
        0x550c_7dc3,
        0x72be_5d74,
        0x80de_b1fe,
        0x9bdc_06a7,
        0xc19b_f174,
        0xe49b_69c1,
        0xefbe_4786,
        0x0fc1_9dc6,
        0x240c_a1cc,
        0x2de9_2c6f,
        0x4a74_84aa,
        0x5cb0_a9dc,
        0x76f9_88da,
        0x983e_5152,
        0xa831_c66d,
        0xb003_27c8,
        0xbf59_7fc7,
        0xc6e0_0bf3,
        0xd5a7_9147,
        0x06ca_6351,
        0x1429_2967,
        0x27b7_0a85,
        0x2e1b_2138,
        0x4d2c_6dfc,
        0x5338_0d13,
        0x650a_7354,
        0x766a_0abb,
        0x81c2_c92e,
        0x9272_2c85,
        0xa2bf_e8a1,
        0xa81a_664b,
        0xc24b_8b70,
        0xc76c_51a3,
        0xd192_e819,
        0xd699_0624,
        0xf40e_3585,
        0x106a_a070,
        0x19a4_c116,
        0x1e37_6c08,
        0x2748_774c,
        0x34b0_bcb5,
        0x391c_0cb3,
        0x4ed8_aa4a,
        0x5b9c_ca4f,
        0x682e_6ff3,
        0x748f_82ee,
        0x78a5_636f,
        0x84c8_7814,
        0x8cc7_0208,
        0x90be_fffa,
        0xa450_6ceb,
        0xbef9_a3f7,
        0xc671_78f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for block in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in w.iter_mut().take(16).enumerate() {
            *word = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, value) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(value);
        }
    }
    h.iter().map(|word| format!("{word:08x}")).collect()
}

fn file_matches(path: &PathBuf, expected_sha256: &str) -> bool {
    std::fs::read(path)
        .map(|bytes| sha256_hex(&bytes) == expected_sha256)
        .unwrap_or(false)
}

/// Метаданные сборки для проверки обновлений (src/updates.rs).
///
/// Релизы PlayDeck публикует workflow с тегом `v<run_number>` —
/// это номер запуска GitHub Actions, а не семвер, поэтому exe
/// должен знать собственный номер сборки: в CI он приходит из
/// `GITHUB_RUN_NUMBER` и совпадает с тегом релиза, который этот
/// же запуск опубликует. Локальная сборка номера не имеет
/// (честный пустой fallback) — тогда проверка обновлений
/// сравнивает дату публикации релиза с датой сборки. Дата и
/// git SHA встраиваются всегда, когда доступны.
fn emit_build_info() {
    println!("cargo:rerun-if-env-changed=GITHUB_RUN_NUMBER");
    println!("cargo:rerun-if-env-changed=GITHUB_SHA");
    // Дата сборки не должна протухать при пересборке после pull:
    // main.rs/Cargo.toml — прокси «код обновился». В CI сборка
    // всегда чистая, дата точная.
    println!("cargo:rerun-if-changed=src/main.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    if PathBuf::from(".git/HEAD").exists() {
        println!("cargo:rerun-if-changed=.git/HEAD");
    }
    let number = std::env::var("GITHUB_RUN_NUMBER")
        .ok()
        .filter(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_digit()))
        .unwrap_or_default();
    let sha = std::env::var("GITHUB_SHA")
        .ok()
        .filter(|v| v.len() >= 7 && v.chars().all(|c| c.is_ascii_hexdigit()))
        .map(|v| v[..12.min(v.len())].to_string())
        .or_else(|| {
            let out = Command::new("git")
                .args(["rev-parse", "--short=12", "HEAD"])
                .output()
                .ok()?;
            if !out.status.success() {
                return None;
            }
            let sha = String::from_utf8(out.stdout).ok()?.trim().to_string();
            (!sha.is_empty()).then_some(sha)
        })
        .unwrap_or_else(|| "unknown".to_string());
    let built_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    println!("cargo:rustc-env=PLAYDECK_BUILD_NUMBER={number}");
    println!("cargo:rustc-env=PLAYDECK_BUILD_TIME_UNIX={built_at}");
    println!("cargo:rustc-env=PLAYDECK_GIT_SHA={sha}");
}

fn main() {
    emit_build_info();
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    for (name, url, sha256) in FONTS {
        println!("cargo:rerun-if-changed=assets/fonts/{name}");
        let out = out_dir.join(name);
        // Already fetched earlier and intact — nothing to do.
        if file_matches(&out, sha256) {
            continue;
        }
        let local = PathBuf::from("assets/fonts").join(name);
        if local.exists() {
            if file_matches(&local, sha256) {
                std::fs::copy(&local, &out).expect("copy local font");
                continue;
            }
            println!(
                "cargo:warning={name} in assets/fonts does not match the pinned SHA-256, \
                 re-downloading instead of embedding it"
            );
        }
        // Download to a temp name and verify before it becomes the
        // font the binary embeds: a truncated or substituted file
        // must fail the build, not ship.
        let tmp = out_dir.join(format!("{name}.download"));
        // Таймауты: сборка не должна висеть на сети бесконечно.
        let status = Command::new("curl")
            .args([
                "-fsSL",
                "--connect-timeout",
                "10",
                "--max-time",
                "60",
                "--retry",
                "2",
                "-o",
            ])
            .arg(&tmp)
            .arg(url)
            .status()
            .expect("run curl to download font");
        assert!(status.success(), "downloading {name} failed");
        if !file_matches(&tmp, sha256) {
            let got = std::fs::read(&tmp)
                .map(|bytes| sha256_hex(&bytes))
                .unwrap_or_else(|_| "<unreadable>".into());
            let _ = std::fs::remove_file(&tmp);
            panic!(
                "{name} SHA-256 mismatch: expected {sha256}, got {got}. \
                 Refusing to embed an unverified font; if Google Fonts \
                 republished it, update the URL and hash in build.rs together."
            );
        }
        std::fs::rename(&tmp, &out).expect("move verified font into OUT_DIR");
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
        let last = chunk.len() < 65535
            || chunk.as_ptr() as usize + chunk.len() >= raw.as_ptr() as usize + raw.len();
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
    // Решение — по TARGET, а не по хосту сборки: при кросс-сборке
    // Linux -> Windows иконка тоже должна встроиться. Раньше
    // #[cfg(windows)] в build.rs означал хост, и кросс-сборка
    // молча теряла иконку. winres поэтому безусловная
    // build-dependency (на не-Windows target просто не зовётся).
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let ico_path = out_dir.join("playdeck.ico");
    std::fs::write(&ico_path, make_ico()).expect("write playdeck.ico");
    let mut res = winres::WindowsResource::new();
    res.set_icon(ico_path.to_str().unwrap());
    res.set("ProductName", "PlayDeck");
    res.set("FileDescription", "PlayDeck — твоя приставка");
    res.set("CompanyName", "PlayDeck");
    if let Err(e) = res.compile() {
        println!("cargo:warning=winres: {e}");
    }
}
