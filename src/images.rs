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

/// Кадр фона с предобработкой: резкий кадр, его размытая копия
/// (под настройками/поиском/экраном игры) и средняя яркость
/// (для адаптивного затемнения под текстом). Всё считается в
/// фоновом потоке при декодировании, UI только создаёт текстуры.
pub struct ProcessedFrame {
    pub image: ColorImage,
    pub blurred: ColorImage,
    /// Средняя относительная яркость 0..=1.
    pub brightness: f32,
}

/// Средняя яркость RGBA-пикселей (выборка каждый 16-й пиксель).
pub fn average_brightness(rgba: &[u8]) -> f32 {
    let mut sum = 0.0f32;
    let mut count = 0usize;
    for px in rgba.as_chunks::<4>().0.iter().step_by(16) {
        sum += crate::theme::luminance(px[0], px[1], px[2]);
        count += 1;
    }
    if count == 0 {
        0.0
    } else {
        sum / count as f32
    }
}

/// Декодировать кадр фона с блюром и яркостью. Блюр — даунскейл
/// до 192px по ширине + box blur: при растяжении на весь экран
/// даёт мягкий фон без тяжёлого гауссова прохода по 1080p.
pub fn decode_backdrop_frame(path: &Path) -> Option<ProcessedFrame> {
    let img = image::open(path).ok()?;
    let img = if img.width() > BACKDROP_MAX.0 || img.height() > BACKDROP_MAX.1 {
        img.thumbnail(BACKDROP_MAX.0, BACKDROP_MAX.1)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    let brightness = average_brightness(rgba.as_raw());
    let (w, h) = rgba.dimensions();
    let image = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
    let small = image::imageops::thumbnail(&rgba, 192, 108);
    let blurred_img = image::imageops::blur(&small, 6.0);
    let (bw, bh) = blurred_img.dimensions();
    let blurred =
        ColorImage::from_rgba_unmultiplied([bw as usize, bh as usize], blurred_img.as_raw());
    Some(ProcessedFrame {
        image,
        blurred,
        brightness,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brightness_of_black_and_white() {
        assert!(average_brightness(&[0, 0, 0, 255]).abs() < 0.001);
        assert!((average_brightness(&[255, 255, 255, 255]) - 1.0).abs() < 0.001);
        assert_eq!(average_brightness(&[]), 0.0);
        let mid = average_brightness(&[128, 128, 128, 255]);
        assert!(mid > 0.1 && mid < 0.4, "средний серый: {mid}");
    }
}
