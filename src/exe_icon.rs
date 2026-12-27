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
    // Формат — строго JPEG/PNG/WebP по содержимому, а не «всё
    // остальное считаем jpg».
    match format {
        Some(image::ImageFormat::Png) => Ok("png"),
        Some(image::ImageFormat::WebP) => Ok("webp"),
        Some(image::ImageFormat::Jpeg) => Ok("jpg"),
        _ => Err("Файл не является картинкой (нужен JPG, PNG или WebP)".into()),
    }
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
    let bytes = std::fs::read(source).map_err(|e| format!("Не удалось прочитать обложку: {e}"))?;
    crate::cache::write_art_atomic(&dest, &bytes)
        .map_err(|e| format!("Не удалось сохранить обложку: {e}"))?;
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
        // B13: exe не читается целиком в память (игры весят гигабайты):
        // заголовки и ресурсы читаются через seek с лимитами.
        let mut file = std::fs::File::open(exe_path).ok()?;
        let png = largest_icon_png_reader(&mut file)?;
        // Проверяем, что результат реально декодируется (с лимитами).
        crate::images::decode_memory_limited(&png)?;
        let dir = crate::model::Library::covers_dir();
        std::fs::create_dir_all(&dir).ok()?;
        let dest = dir.join(format!("icon_{}.png", stable_hash(game_id)));
        crate::cache::write_art_atomic(&dest, &png).ok()?;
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

/// Пределы разбора PE-ресурсов: враждебный/битый exe не должен
/// заставить нас читать гигабайты или крутиться по циклам дерева.
#[cfg_attr(not(windows), allow(dead_code))]
const MAX_PE_SECTIONS: usize = 96;
#[cfg_attr(not(windows), allow(dead_code))]
const MAX_RESOURCE_ENTRIES_PER_DIR: usize = 1024;
#[cfg_attr(not(windows), allow(dead_code))]
const MAX_RESOURCE_NODES: usize = 4096;
#[cfg_attr(not(windows), allow(dead_code))]
const MAX_ICON_BYTES: u64 = 4 * 1024 * 1024;
#[cfg_attr(not(windows), allow(dead_code))]
const MAX_ICONS: usize = 64;
#[cfg_attr(not(windows), allow(dead_code))]
const MAX_RESOURCE_DEPTH: usize = 4;

/// Читатель диапазонов файла через seek: только нужные байты,
/// каждый диапазон ограничен вызывающим.
#[cfg_attr(not(windows), allow(dead_code))]
struct RangeReader<'a, R: std::io::Read + std::io::Seek> {
    inner: &'a mut R,
    file_len: u64,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl<R: std::io::Read + std::io::Seek> RangeReader<'_, R> {
    fn read_range(&mut self, offset: u64, len: u64) -> Option<Vec<u8>> {
        if offset.checked_add(len)? > self.file_len {
            return None;
        }
        self.inner.seek(std::io::SeekFrom::Start(offset)).ok()?;
        let mut buf = vec![0u8; len as usize];
        self.inner.read_exact(&mut buf).ok()?;
        Some(buf)
    }
    fn u16_at(&mut self, offset: u64) -> Option<u16> {
        let b = self.read_range(offset, 2)?;
        Some(u16::from_le_bytes(b.try_into().ok()?))
    }
    fn u32_at(&mut self, offset: u64) -> Option<u32> {
        let b = self.read_range(offset, 4)?;
        Some(u32::from_le_bytes(b.try_into().ok()?))
    }
}

/// Все картинки RT_ICON из PE через seek-чтение с лимитами.
#[cfg_attr(not(windows), allow(dead_code))]
fn icon_resources_reader<R: std::io::Read + std::io::Seek>(reader: &mut R) -> Vec<Vec<u8>> {
    let file_len = match reader.seek(std::io::SeekFrom::End(0)) {
        Ok(len) => len,
        Err(_) => return Vec::new(),
    };
    let mut r = RangeReader {
        inner: reader,
        file_len,
    };
    let mut out = Vec::new();
    // DOS-заголовок: "MZ", e_lfanew по смещению 0x3C.
    if r.read_range(0, 2).as_deref() != Some(b"MZ") {
        return out;
    }
    let Some(pe_offset) = r.u32_at(0x3C).map(|v| v as u64) else {
        return out;
    };
    if pe_offset > 16 * 1024 * 1024 {
        return out; // заголовок не может жить так глубоко
    }
    if r.read_range(pe_offset, 4).as_deref() != Some(b"PE\0\0") {
        return out;
    }
    let coff = pe_offset + 4;
    let Some(section_count) = r.u16_at(coff + 2).map(|v| v as usize) else {
        return out;
    };
    if section_count > MAX_PE_SECTIONS {
        return out;
    }
    let Some(optional_size) = r.u16_at(coff + 16).map(|v| v as u64) else {
        return out;
    };
    let optional = coff + 20;
    let Some(magic) = r.u16_at(optional) else {
        return out;
    };
    let dirs_offset = optional + if magic == 0x20B { 112 } else { 96 };
    let Some(resource_rva) = r.u32_at(dirs_offset + 2 * 8) else {
        return out;
    };
    if resource_rva == 0 {
        return out;
    }
    let sections_offset = optional + optional_size;
    let mut sections = Vec::new();
    for i in 0..section_count {
        let at = sections_offset + (i as u64) * 40;
        let (Some(vsize), Some(vaddr), Some(raw_size), Some(raw_offset)) = (
            r.u32_at(at + 8),
            r.u32_at(at + 12),
            r.u32_at(at + 16),
            r.u32_at(at + 20),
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
    let rva_to_offset = |rva: u32| {
        sections
            .iter()
            .find_map(|s| s.rva_to_offset(rva))
            .map(|v| v as u64)
    };
    let Some(resource_base) = rva_to_offset(resource_rva) else {
        return out;
    };
    let mut visited = std::collections::HashSet::new();
    let mut nodes = 0usize;
    collect_icons_reader(
        &mut r,
        resource_base,
        resource_base,
        0,
        &rva_to_offset,
        &mut visited,
        &mut nodes,
        &mut out,
    );
    out
}

/// Рекурсивный обход дерева ресурсов с лимитами глубины, числа
/// узлов/записей и защитой от циклов (visited по смещению каталога).
#[cfg_attr(not(windows), allow(dead_code))]
#[allow(clippy::too_many_arguments)]
fn collect_icons_reader<R: std::io::Read + std::io::Seek>(
    r: &mut RangeReader<R>,
    base: u64,
    dir_offset: u64,
    level: usize,
    rva_to_offset: &dyn Fn(u32) -> Option<u64>,
    visited: &mut std::collections::HashSet<u64>,
    nodes: &mut usize,
    out: &mut Vec<Vec<u8>>,
) {
    if level > MAX_RESOURCE_DEPTH || out.len() >= MAX_ICONS {
        return;
    }
    *nodes += 1;
    if *nodes > MAX_RESOURCE_NODES || !visited.insert(dir_offset) {
        return;
    }
    let (Some(named), Some(ids)) = (r.u16_at(dir_offset + 12), r.u16_at(dir_offset + 14)) else {
        return;
    };
    let count = named as usize + ids as usize;
    if count > MAX_RESOURCE_ENTRIES_PER_DIR {
        return;
    }
    for i in 0..count {
        if out.len() >= MAX_ICONS {
            return;
        }
        let entry = dir_offset + 16 + (i as u64) * 8;
        let (Some(name), Some(target)) = (r.u32_at(entry), r.u32_at(entry + 4)) else {
            continue;
        };
        if level == 0 && name & 0x7FFF_FFFF != 3 {
            continue; // только RT_ICON
        }
        if target & 0x8000_0000 != 0 {
            let sub = base + (target & 0x7FFF_FFFF) as u64;
            collect_icons_reader(r, base, sub, level + 1, rva_to_offset, visited, nodes, out);
        } else {
            let data_entry = base + target as u64;
            let (Some(data_rva), Some(size)) = (r.u32_at(data_entry), r.u32_at(data_entry + 4))
            else {
                continue;
            };
            if size as u64 > MAX_ICON_BYTES || size == 0 {
                continue;
            }
            if let Some(offset) = rva_to_offset(data_rva) {
                if let Some(data) = r.read_range(offset, size as u64) {
                    out.push(data);
                }
            }
        }
    }
}

/// Самая большая иконка exe как PNG из seek-читателя.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn largest_icon_png_reader<R: std::io::Read + std::io::Seek>(
    reader: &mut R,
) -> Option<Vec<u8>> {
    let mut best: Option<(u32, Vec<u8>)> = None;
    for data in icon_resources_reader(reader) {
        let converted = if data.starts_with(&[0x89, b'P', b'N', b'G']) {
            crate::images::decode_memory_limited(&data)
                .map(|img| (img.width() * img.height(), data.clone()))
        } else {
            dib_to_png(&data)
        };
        if let Some((area, png)) = converted {
            if best.as_ref().map(|(a, _)| area > *a).unwrap_or(true) {
                best = Some((area, png));
            }
        }
    }
    best.map(|(_, png)| png)
}

/// Самая большая иконка из байтов PE (тесты и мелкие файлы):
/// тот же ограниченный разбор через Cursor.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn largest_icon_png(bytes: &[u8]) -> Option<Vec<u8>> {
    largest_icon_png_reader(&mut std::io::Cursor::new(bytes))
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

    /// Минимальный PE32+ с одной секцией ресурсов по RVA 0x1000,
    /// файловая секция по смещению 0x200.
    fn pe_fixture(resource_bytes: &[u8]) -> Vec<u8> {
        let mut pe = vec![0u8; 0x200];
        pe[0] = b'M';
        pe[1] = b'Z';
        pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        let coff = 0x84;
        pe[coff + 2..coff + 4].copy_from_slice(&1u16.to_le_bytes()); // sections
        pe[coff + 16..coff + 18].copy_from_slice(&240u16.to_le_bytes()); // optional size
        let optional = coff + 20;
        pe[optional..optional + 2].copy_from_slice(&0x20Bu16.to_le_bytes()); // PE32+
        let dirs = optional + 112;
        pe[dirs + 16..dirs + 20].copy_from_slice(&0x1000u32.to_le_bytes()); // resource RVA
        let section = optional + 240;
        pe[section + 8..section + 12].copy_from_slice(&0x1000u32.to_le_bytes()); // vsize
        pe[section + 12..section + 16].copy_from_slice(&0x1000u32.to_le_bytes()); // vaddr
        pe[section + 16..section + 20].copy_from_slice(&0x1000u32.to_le_bytes()); // raw size
        pe[section + 20..section + 24].copy_from_slice(&0x200u32.to_le_bytes()); // raw offset
        pe.extend_from_slice(resource_bytes);
        pe.resize(0x200 + 0x1000, 0);
        pe
    }

    fn resource_dir(entries: &[(u32, u32)]) -> Vec<u8> {
        let mut dir = vec![0u8; 16];
        dir[14..16].copy_from_slice(&(entries.len() as u16).to_le_bytes());
        for (name, target) in entries {
            dir.extend_from_slice(&name.to_le_bytes());
            dir.extend_from_slice(&target.to_le_bytes());
        }
        dir
    }

    #[test]
    fn pe_resource_cycle_is_bounded() {
        // Корень -> подкаталог -> обратно в корень: цикл не вешает разбор.
        let mut resources = resource_dir(&[(3, 0x8000_0018)]);
        resources.resize(0x18, 0);
        resources.extend(resource_dir(&[(1, 0x8000_0000)]));
        let pe = pe_fixture(&resources);
        assert!(largest_icon_png(&pe).is_none());
        // Гигантское число записей в каталоге отклоняется целиком.
        let mut resources = vec![0u8; 16];
        resources[14..16].copy_from_slice(&u16::MAX.to_le_bytes());
        let pe = pe_fixture(&resources);
        assert!(largest_icon_png(&pe).is_none());
    }

    #[test]
    fn pe_png_icon_extracted_via_seek_reader() {
        // PNG-иконка 48x48 в ресурсах: root(RT_ICON) -> name -> lang -> data.
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(48, 48, image::Rgba([10, 200, 10, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let png_offset_in_section = 0x100u32;
        let mut resources = Vec::new();
        resources.extend(resource_dir(&[(3, 0x8000_0018)])); // 0x00 root
        resources.resize(0x18, 0);
        resources.extend(resource_dir(&[(1, 0x8000_0030)])); // 0x18 name
        resources.resize(0x30, 0);
        resources.extend(resource_dir(&[(0x409, 0x48)])); // 0x30 lang -> data entry 0x48
        resources.resize(0x48, 0);
        // IMAGE_RESOURCE_DATA_ENTRY: RVA, size, codepage, reserved.
        resources.extend_from_slice(&(0x1000 + png_offset_in_section).to_le_bytes());
        resources.extend_from_slice(&(png.len() as u32).to_le_bytes());
        resources.extend_from_slice(&[0u8; 8]);
        resources.resize(png_offset_in_section as usize, 0);
        resources.extend_from_slice(&png);
        let pe = pe_fixture(&resources);
        let extracted = largest_icon_png(&pe).expect("иконка извлечена");
        assert_eq!(extracted, png);
        // Тот же разбор из файла через seek (как в проде на Windows).
        let dir = std::env::temp_dir().join(format!("playdeck-pe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("game.exe");
        std::fs::write(&path, &pe).unwrap();
        let mut file = std::fs::File::open(&path).unwrap();
        assert_eq!(largest_icon_png_reader(&mut file).unwrap(), png);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pe_without_resources_yields_no_icon() {
        assert!(largest_icon_png(b"MZ").is_none());
        assert!(largest_icon_png(b"not a PE file at all").is_none());
    }
}
