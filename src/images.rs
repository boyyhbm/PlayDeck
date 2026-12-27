//! Декодирование картинок в фоне с даунскейлом до нужного размера.
//! UI-поток никогда не декодирует JPEG/PNG: обложки и кадры фона
//! приходят готовыми `ColorImage` из фоновых потоков и сразу
//! превращаются в текстуры. Полноразмерные исходники в VRAM не попадают.

use eframe::egui::ColorImage;
use std::path::Path;

/// Максимальный размер обложки в текстуре (карточка 172×258, запас на HiDPI).
pub const COVER_MAX: (u32, u32) = (360, 540);
/// Максимальный размер кадра фона в текстуре.
pub const BACKDROP_MAX: (u32, u32) = (1920, 1080);

/// Декодировать файл и ужать до max_w×max_h с сохранением пропорций.
/// Вызывать только из фонового потока.
pub fn decode_downscaled(path: &Path, max_w: u32, max_h: u32) -> Option<ColorImage> {
    let img = image::open(path).ok()?;
    let img = if img.width() > max_w || img.height() > max_h {
        img.thumbnail(max_w, max_h)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    Some(ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        rgba.as_raw(),
    ))
}
