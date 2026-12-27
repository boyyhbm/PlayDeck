//! Иконка локальной игры из exe (Windows PE-ресурсы) и валидация
//! пользовательской обложки.
//!
//! Извлечение: разбираем PE вручную (без внешних крейтов), находим
//! ресурсы RT_ICON, берём самую большую картинку. Современные иконки
//! хранят PNG — он сохраняется как есть; классические DIB
//! (BITMAPINFOHEADER + XOR/AND маски) конвертируются в PNG через
//! крейт image. На Linux/macOS честный фолбэк: `None`, карточка
//! покажет генеративный градиент с буквой, как раньше.

use std::path::{Path, PathBuf};

/// Максимальный размер файла пользовательской обложки.
pub const MAX_COVER_BYTES: u64 = 20 * 1024 * 1024;

/// Проверить картинку обложки: существует, не гигантская, реально
/// декодируется как изображение разумных размеров. Возвращает
/// расширение для кэша ("jpg"/"png"/"webp").
pub fn validate_cover_image(path: &Path) -> Result<&'static str, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("Не удалось прочитать файл: {e}"))?;
    if meta.len() == 0 || meta.len() > MAX_COVER_BYTES {
        return Err("Картинка пустая или больше 20 МБ".into());
    }
    let reader = image::ImageReader::open(path)
        .map_err(|e| format!("Не удалось открыть картинку: {e}"))?
        .with_guessed_format()
        .map_err(|e| format!("Не удалось определить формат: {e}"))?;
    let format = reader.format();
    let (w, h) = reader
        .into_dimensions()
        .map_err(|_| "Файл не является картинкой (нужен JPG, PNG или WebP)".to_string())?;
    if w < 50 || h < 50 || w > 8000 || h > 8000 {
        return Err(format!("Неподходящий размер картинки: {w}×{h}"));
    }
    Ok(match format {
        Some(image::ImageFormat::Png) => "png",
        Some(image::ImageFormat::WebP) => "webp",
        _ => "jpg",
    })
}

/// Стабильный короткий хэш строки (FNV-1a) для имён файлов кэша.
pub fn stable_hash(text: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in text.bytes() {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

/// Имя файла пользовательской обложки в кэше PlayDeck.
pub fn custom_cover_name(game_id: &str, ext: &str) -> String {
    format!("custom_{}.{ext}", stable_hash(game_id))
}

/// Путь валиден как пользовательская обложка, только если лежит в
/// кэше PlayDeck и называется по хэшу именно этой игры — чужая
/// картинка не подставится, как и с артом Steam.
pub fn validate_custom_cover_path(path: &Path, game_id: &str) -> bool {
    let normalized = path.display().to_string().replace('\\', "/");
    let Some(name) = normalized.rsplit('/').next() else {
        return false;
    };
    ["jpg", "png", "webp"]
        .iter()
        .any(|ext| name == custom_cover_name(game_id, ext))
}

/// Скопировать выбранную пользователем картинку в кэш PlayDeck
/// после валидации. Возвращает путь в кэше.
pub fn install_custom_cover(game_id: &str, source: &Path) -> Result<PathBuf, String> {
    let ext = validate_cover_image(source)?;
    let dir = crate::model::Library::covers_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(custom_cover_name(game_id, ext));
    std::fs::copy(source, &dest).map_err(|e| format!("Не удалось сохранить обложку: {e}"))?;
    // Копия обязана проходить ту же проверку, что и при загрузке.
    if !validate_custom_cover_path(&dest, game_id) || validate_cover_image(&dest).is_err() {
        let _ = std::fs::remove_file(&dest);
        return Err("Обложка не прошла проверку".into());
    }
    Ok(dest)
}

/// Извлечь иконку из exe в кэш обложек. `None` — иконки нет или
/// платформа не Windows (честный фолбэк на градиент).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn extract_exe_icon(game_id: &str, exe_path: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let bytes = std::fs::read(exe_path).ok()?;
        let png = largest_icon_png(&bytes)?;
        // Проверяем, что результат реально декодируется.
        image::load_from_memory(&png).ok()?;
        let dir = crate::model::Library::covers_dir();
        std::fs::create_dir_all(&dir).ok()?;
        let dest = dir.join(format!("icon_{}.png", stable_hash(game_id)));
        std::fs::write(&dest, &png).ok()?;
        Some(dest)
    }
    #[cfg(not(windows))]
    {
        let _ = (game_id, exe_path);
        None
    }
}

// --- Разбор PE-ресурсов ---------------------------------------------------
// Используется на Windows и в unit-тестах на любой платформе.

#[cfg_attr(not(windows), allow(dead_code))]
fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        bytes.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

#[cfg_attr(not(windows), allow(dead_code))]
fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

#[cfg_attr(not(windows), allow(dead_code))]
struct Section {
    virtual_address: u32,
    virtual_size: u32,
    raw_offset: u32,
    raw_size: u32,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Section {
    fn rva_to_offset(&self, rva: u32) -> Option<usize> {
        let size = self.virtual_size.max(self.raw_size);
        if rva >= self.virtual_address && rva < self.virtual_address + size {
            Some((self.raw_offset + (rva - self.virtual_address)) as usize)
        } else {
            None
        }
    }
}

/// Все картинки RT_ICON из PE: (размер в байтах, данные).
#[cfg_attr(not(windows), allow(dead_code))]
fn icon_resources(bytes: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    // DOS-заголовок: "MZ", e_lfanew по смещению 0x3C.
    if bytes.get(0..2) != Some(b"MZ") {
        return out;
    }
    let Some(pe_offset) = read_u32(bytes, 0x3C).map(|v| v as usize) else {
        return out;
    };
    if bytes.get(pe_offset..pe_offset + 4) != Some(b"PE\0\0") {
        return out;
    }
    let coff = pe_offset + 4;
    let Some(section_count) = read_u16(bytes, coff + 2) else {
        return out;
    };
    let Some(optional_size) = read_u16(bytes, coff + 16) else {
        return out;
    };
    let optional = coff + 20;
    let Some(magic) = read_u16(bytes, optional) else {
        return out;
    };
    // PE32 (0x10B): data directories с +96; PE32+ (0x20B): с +112.
    let dirs_offset = optional + if magic == 0x20B { 112 } else { 96 };
    // Каталог ресурсов — индекс 2.
    let Some(resource_rva) = read_u32(bytes, dirs_offset + 2 * 8) else {
        return out;
    };
    if resource_rva == 0 {
        return out;
    }
    let sections_offset = optional + optional_size as usize;
    let mut sections = Vec::new();
    for i in 0..section_count as usize {
        let at = sections_offset + i * 40;
        let (Some(vsize), Some(vaddr), Some(raw_size), Some(raw_offset)) = (
            read_u32(bytes, at + 8),
            read_u32(bytes, at + 12),
            read_u32(bytes, at + 16),
            read_u32(bytes, at + 20),
        ) else {
            continue;
        };
        sections.push(Section {
            virtual_address: vaddr,
            virtual_size: vsize,
            raw_offset,
            raw_size,
        });
    }
    let rva_to_offset = |rva: u32| sections.iter().find_map(|s| s.rva_to_offset(rva));
    let Some(resource_base) = rva_to_offset(resource_rva) else {
        return out;
    };
    collect_icons(
        bytes,
        resource_base,
        resource_base,
        0,
        &rva_to_offset,
        &mut out,
    );
    out
}

/// Рекурсивный обход дерева ресурсов: уровень 0 — тип (RT_ICON = 3),
/// дальше имя и язык, в листе — IMAGE_RESOURCE_DATA_ENTRY.
#[cfg_attr(not(windows), allow(dead_code))]
fn collect_icons<'a>(
    bytes: &'a [u8],
    base: usize,
    dir_offset: usize,
    level: usize,
    rva_to_offset: &dyn Fn(u32) -> Option<usize>,
    out: &mut Vec<&'a [u8]>,
) {
    if level > 3 {
        return;
    }
    let (Some(named), Some(ids)) = (
        read_u16(bytes, dir_offset + 12),
        read_u16(bytes, dir_offset + 14),
    ) else {
        return;
    };
    let count = named as usize + ids as usize;
    for i in 0..count {
        let entry = dir_offset + 16 + i * 8;
        let (Some(name), Some(target)) = (read_u32(bytes, entry), read_u32(bytes, entry + 4))
        else {
            continue;
        };
        // На верхнем уровне нужны только иконки (RT_ICON = 3),
        // группы иконок (RT_GROUP_ICON = 14) пропускаем: сами
        // картинки лежат отдельными RT_ICON.
        if level == 0 && name & 0x7FFF_FFFF != 3 {
            continue;
        }
        if target & 0x8000_0000 != 0 {
            let sub = base + (target & 0x7FFF_FFFF) as usize;
            collect_icons(bytes, base, sub, level + 1, rva_to_offset, out);
        } else {
            let data_entry = base + target as usize;
            let (Some(data_rva), Some(size)) =
                (read_u32(bytes, data_entry), read_u32(bytes, data_entry + 4))
            else {
                continue;
            };
            if let Some(offset) = rva_to_offset(data_rva) {
                if let Some(data) = bytes.get(offset..offset + size as usize) {
                    out.push(data);
                }
            }
        }
    }
}

/// Самая большая иконка exe как PNG: PNG-иконки отдаются как есть,
/// DIB конвертируется. Предпочитаем самую большую по площади.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn largest_icon_png(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut best: Option<(u32, Vec<u8>)> = None;
    for data in icon_resources(bytes) {
        let converted = if data.starts_with(&[0x89, b'P', b'N', b'G']) {
            image::load_from_memory(data)
                .ok()
                .map(|img| (img.width() * img.height(), data.to_vec()))
        } else {
            dib_to_png(data)
        };
        if let Some((area, png)) = converted {
            if best.as_ref().map(|(a, _)| area > *a).unwrap_or(true) {
                best = Some((area, png));
            }
        }
    }
    best.map(|(_, png)| png)
}

/// DIB иконки (BITMAPINFOHEADER, высота удвоена: XOR + AND маски)
/// в PNG. Поддерживаются 32- и 24-битные иконки — подавляющее
/// большинство; палитровые честно пропускаются.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn dib_to_png(data: &[u8]) -> Option<(u32, Vec<u8>)> {
    let header_size = read_u32(data, 0)? as usize;
    if header_size < 40 {
        return None;
    }
    let width = read_u32(data, 4)? as i32;
    let height2 = read_u32(data, 8)? as i32;
    let planes = read_u16(data, 12)?;
    let bpp = read_u16(data, 14)?;
    if width <= 0 || height2 <= 0 || planes != 1 || !matches!(bpp, 24 | 32) {
        return None;
    }
    let height = height2 / 2;
    if height <= 0 || width > 1024 || height > 1024 {
        return None;
    }
    let (w, h) = (width as u32, height as u32);
    let bytes_per_pixel = (bpp / 8) as usize;
    // Строки DIB выровнены на 4 байта и идут снизу вверх.
    let row_stride = (w as usize * bytes_per_pixel + 3) & !3;
    let xor_offset = header_size;
    let and_offset = xor_offset + row_stride * h as usize;
    let and_stride = (w as usize).div_ceil(32) * 4;
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    let mut any_alpha = false;
    for y in 0..h as usize {
        let src_row = h as usize - 1 - y;
        for x in 0..w as usize {
            let src = xor_offset + src_row * row_stride + x * bytes_per_pixel;
            let pixel = data.get(src..src + bytes_per_pixel)?;
            let (b, g, r) = (pixel[0], pixel[1], pixel[2]);
            let mut a = if bpp == 32 { pixel[3] } else { 255 };
            if a != 0 {
                any_alpha = true;
            }
            // AND-маска: бит 1 — прозрачный пиксель (для иконок
            // без альфа-канала это единственный источник прозрачности).
            if a == 255 || bpp == 24 {
                let mask_byte = data.get(and_offset + src_row * and_stride + x / 8);
                if let Some(mask) = mask_byte {
                    if mask & (0x80 >> (x % 8)) != 0 && !any_alpha {
                        a = 0;
                    }
                }
            }
            let dst = (y * w as usize + x) * 4;
            rgba[dst..dst + 4].copy_from_slice(&[r, g, b, a]);
        }
    }
    // 32-битные иконки старого образца могут иметь нулевую альфу
    // везде: тогда полагаемся только на AND-маску, уже применённую
    // выше лишь при any_alpha == false в момент чтения; если альфы
    // не было вовсе, непрозрачные пиксели остались с a=0 — чиним.
    if bpp == 32 && !any_alpha {
        for chunk in rgba.as_chunks_mut::<4>().0 {
            if chunk[3] == 0 {
                // Отличаем «прозрачно по маске» нельзя задним числом:
                // такие иконки редки, делаем всё непрозрачным.
                chunk[3] = 255;
            }
        }
    }
    let img = image::RgbaImage::from_raw(w, h, rgba)?;
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some((w * h, png))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_cover_names_are_per_game() {
        let a = custom_cover_name("steam:570", "png");
        let b = custom_cover_name("steam:730", "png");
        assert_ne!(a, b);
        assert!(validate_custom_cover_path(
            Path::new(&format!("/cfg/covers/{a}")),
            "steam:570"
        ));
        assert!(!validate_custom_cover_path(
            Path::new(&format!("/cfg/covers/{a}")),
            "steam:730"
        ));
    }

    #[test]
    fn validate_cover_image_rejects_garbage() {
        let dir = std::env::temp_dir().join(format!("playdeck-cover-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let bad = dir.join("bad.jpg");
        std::fs::write(&bad, b"not an image at all").unwrap();
        assert!(validate_cover_image(&bad).is_err());
        // Настоящий PNG 100x150 проходит.
        let good = dir.join("good.png");
        image::RgbaImage::from_pixel(100, 150, image::Rgba([10, 20, 30, 255]))
            .save(&good)
            .unwrap();
        assert_eq!(validate_cover_image(&good).unwrap(), "png");
        // Слишком маленькая картинка отклоняется.
        let tiny = dir.join("tiny.png");
        image::RgbaImage::from_pixel(10, 10, image::Rgba([0, 0, 0, 255]))
            .save(&tiny)
            .unwrap();
        assert!(validate_cover_image(&tiny).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Синтетический 32-битный DIB 2x2: красный/зелёный/синий/прозрачный.
    fn dib_fixture() -> Vec<u8> {
        let mut data = Vec::new();
        data.extend_from_slice(&40u32.to_le_bytes()); // header size
        data.extend_from_slice(&2i32.to_le_bytes()); // width
        data.extend_from_slice(&4i32.to_le_bytes()); // height * 2
        data.extend_from_slice(&1u16.to_le_bytes()); // planes
        data.extend_from_slice(&32u16.to_le_bytes()); // bpp
        data.extend_from_slice(&[0u8; 24]); // остальные поля заголовка
                                            // XOR-маска снизу вверх, BGRA: нижний ряд, затем верхний.
                                            // Нижний: синий, прозрачный. Верхний: красный, зелёный.
        for px in [
            [255, 0, 0, 255], // синий (B=255)
            [0, 0, 0, 0],     // прозрачный
            [0, 0, 255, 255], // красный (R=255)
            [0, 255, 0, 255], // зелёный (G=255)
        ] {
            data.extend_from_slice(&px);
        }
        // AND-маска: 2 строки по 4 байта, всё непрозрачно.
        data.extend_from_slice(&[0u8; 8]);
        data
    }

    #[test]
    fn dib_icon_converts_to_png_with_alpha() {
        let (area, png) = dib_to_png(&dib_fixture()).expect("png");
        assert_eq!(area, 4);
        let img = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(img.get_pixel(0, 0).0, [255, 0, 0, 255]); // красный сверху слева
        assert_eq!(img.get_pixel(1, 0).0, [0, 255, 0, 255]);
        assert_eq!(img.get_pixel(0, 1).0, [0, 0, 255, 255]);
        assert_eq!(img.get_pixel(1, 1).0[3], 0); // прозрачный
        assert!(dib_to_png("мусор".as_bytes()).is_none());
    }

    #[test]
    fn pe_without_resources_yields_no_icon() {
        assert!(largest_icon_png(b"MZ").is_none());
        assert!(largest_icon_png(b"not a PE file at all").is_none());
    }
}
