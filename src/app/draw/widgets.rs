//! Общие виджеты отрисовки: картинки с Ken Burns, градиенты,
//! бейджи кнопок геймпада.

use super::super::*;

/// Картинка «cover» на весь прямоугольник с Ken Burns и параллаксом
/// (parallax — сдвиг центра в UV, см. parallax_offset).
pub(in crate::app) fn draw_cover_image(
    painter: &egui::Painter,
    rect: Rect,
    tex: &TextureHandle,
    alpha_u8: u8,
    phase: f32,
    dir: f32,
    parallax: f32,
) {
    let img = tex.size_vec2();
    if img.x <= 0.0 || img.y <= 0.0 {
        return;
    }
    let rect_aspect = rect.width() / rect.height();
    let img_aspect = img.x / img.y;
    let (mut uv_w, mut uv_h) = if img_aspect > rect_aspect {
        (rect_aspect / img_aspect, 1.0)
    } else {
        (1.0, img_aspect / rect_aspect)
    };
    let zoom = ken_burns_zoom(phase, dir);
    uv_w /= zoom;
    uv_h /= zoom;
    let pan = ken_burns_pan(phase, dir);
    let cx = (0.5 + pan + parallax).clamp(uv_w / 2.0, 1.0 - uv_w / 2.0);
    let cy = (0.46 + pan * 0.4).clamp(uv_h / 2.0, 1.0 - uv_h / 2.0);
    let uv = Rect::from_center_size(Pos2::new(cx, cy), Vec2::new(uv_w, uv_h));
    let color = Color32::from_rgba_unmultiplied(255, 255, 255, alpha_u8);
    let mut mesh = egui::epaint::Mesh::with_texture(tex.id());
    for (pos, uv_pos) in [
        (rect.left_top(), uv.left_top()),
        (rect.right_top(), uv.right_top()),
        (rect.right_bottom(), uv.right_bottom()),
        (rect.left_bottom(), uv.left_bottom()),
    ] {
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv: uv_pos,
            color,
        });
    }
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(Shape::mesh(mesh));
}

pub(in crate::app) fn gradient_rect(painter: &egui::Painter, rect: Rect, corners: [Color32; 4]) {
    let mut mesh = egui::epaint::Mesh::default();
    for (pos, color) in [
        (rect.left_top(), corners[0]),
        (rect.right_top(), corners[1]),
        (rect.right_bottom(), corners[2]),
        (rect.left_bottom(), corners[3]),
    ] {
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv: Pos2::ZERO,
            color,
        });
    }
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(Shape::mesh(mesh));
}

pub(in crate::app) fn draw_rounded_image(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    tex: &TextureHandle,
    tint: Color32,
) {
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let corners = [
        (Pos2::new(rect.right() - r, rect.top() + r), -90.0f32),
        (Pos2::new(rect.right() - r, rect.bottom() - r), 0.0),
        (Pos2::new(rect.left() + r, rect.bottom() - r), 90.0),
        (Pos2::new(rect.left() + r, rect.top() + r), 180.0),
    ];
    let mut mesh = egui::epaint::Mesh::with_texture(tex.id());
    let uv_of = |pos: Pos2| {
        Pos2::new(
            (pos.x - rect.left()) / rect.width(),
            (pos.y - rect.top()) / rect.height(),
        )
    };
    mesh.vertices.push(egui::epaint::Vertex {
        pos: rect.center(),
        uv: Pos2::new(0.5, 0.5),
        color: tint,
    });
    let steps = 6;
    for (center, start_deg) in corners {
        for s in 0..=steps {
            let ang = (start_deg + 90.0 * s as f32 / steps as f32).to_radians();
            let pos = Pos2::new(center.x + r * ang.cos(), center.y + r * ang.sin());
            mesh.vertices.push(egui::epaint::Vertex {
                pos,
                uv: uv_of(pos),
                color: tint,
            });
        }
    }
    let n = mesh.vertices.len() as u32;
    for i in 1..n {
        let next = if i + 1 < n { i + 1 } else { 1 };
        mesh.indices.extend_from_slice(&[0, i, next]);
    }
    painter.add(Shape::mesh(mesh));
}

/// Круглый цветной бейдж кнопки геймпада (Xbox A/B/X/Y или символы
/// DualSense ✕○□△ в фирменных цветах). Без геймпада — нейтральный
/// бейдж с клавишей клавиатуры.
pub(in crate::app) fn draw_button_badge(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    kind: PadKind,
    button: Option<Button>,
    keyboard_label: &str,
    theme: Theme,
) {
    draw_button_badge_styled(
        painter,
        center,
        radius,
        kind,
        button,
        keyboard_label,
        false,
        theme,
    )
}

/// `on_light` — бейдж на белой кнопке: клавиатурная пилюля тёмная,
/// иначе белый Enter на белом не читается.
#[allow(clippy::too_many_arguments)]
pub(in crate::app) fn draw_button_badge_styled(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    kind: PadKind,
    button: Option<Button>,
    keyboard_label: &str,
    on_light: bool,
    theme: Theme,
) {
    match (kind, button) {
        (PadKind::None, _) | (_, None) => {
            // Клавиша клавиатуры: широкая пилюля вместо круга.
            let w = (keyboard_label.chars().count() as f32 * 8.0 + 18.0).max(radius * 2.0);
            let rect = Rect::from_center_size(center, Vec2::new(w, radius * 2.0));
            let (fill, stroke, text) = if on_light {
                // На залитой кнопке фокуса пилюля контрастная.
                (
                    alpha(theme.on_focus, 235),
                    alpha(theme.on_focus, 90),
                    theme.focus_fill,
                )
            } else {
                (alpha(theme.ink, 30), alpha(theme.ink, 140), theme.ink)
            };
            painter.rect_filled(rect, CornerRadius::same(radius as u8), fill);
            painter.rect_stroke(
                rect,
                CornerRadius::same(radius as u8),
                Stroke::new(1.2_f32, stroke),
                egui::StrokeKind::Inside,
            );
            painter.text(
                center,
                Align2::CENTER_CENTER,
                keyboard_label,
                semibold(12.5),
                text,
            );
        }
        (kind, Some(button)) => {
            let (r, g, b) = button_color(kind, button);
            let fill = Color32::from_rgb(r, g, b);
            // Тень и объём: тёмная подложка со сдвигом, блик сверху.
            painter.circle_filled(
                center + Vec2::new(0.0, 2.5),
                radius,
                alpha(Color32::BLACK, 140),
            );
            painter.circle_filled(center, radius, fill);
            painter.circle_filled(
                center + Vec2::new(-radius * 0.32, -radius * 0.38),
                radius * 0.42,
                alpha(Color32::WHITE, 52),
            );
            painter.circle_stroke(
                center,
                radius,
                Stroke::new(1.0_f32, alpha(Color32::WHITE, 90)),
            );
            let glyph = button_label(kind, button);
            // Жёлтая Y и розовая □ — тёмный глиф для контраста.
            let glyph_color = if matches!(button, Button::North) && kind != PadKind::DualSense {
                Color32::from_rgb(40, 30, 0)
            } else {
                Color32::WHITE
            };
            painter.text(
                center + Vec2::new(0.0, 0.5),
                Align2::CENTER_CENTER,
                glyph,
                extrabold(if glyph.chars().count() > 1 {
                    radius * 0.72
                } else {
                    radius * 1.05
                }),
                glyph_color,
            );
        }
    }
}

/// Ширина бейджа (для раскладки подсказок).
pub(in crate::app) fn badge_width(kind: PadKind, keyboard_label: &str, radius: f32) -> f32 {
    if kind == PadKind::None {
        (keyboard_label.chars().count() as f32 * 8.0 + 18.0).max(radius * 2.0)
    } else {
        radius * 2.0
    }
}

/// Ужать текст многоточием под ширину (ellipsis вместо обрезки
/// клипом): бинарный поиск по числу символов.
pub(in crate::app) fn ellipsize(
    painter: &egui::Painter,
    text: &str,
    font_id: FontId,
    color: Color32,
    max_w: f32,
) -> String {
    if painter
        .layout_no_wrap(text.to_string(), font_id.clone(), color)
        .size()
        .x
        <= max_w
    {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let candidate: String = chars[..mid].iter().collect::<String>() + "…";
        if painter
            .layout_no_wrap(candidate, font_id.clone(), color)
            .size()
            .x
            <= max_w
        {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>() + "…"
}

/// Иконка источника одной буквой/знаком для бейджа карточки:
/// текст источника на каждой карточке больше не нужен (PS5-стиль).
pub(in crate::app) fn source_glyph(source: &Source) -> &'static str {
    match source {
        Source::Steam | Source::SteamShortcut => "S",
        Source::Epic => "E",
        Source::Gog => "G",
        Source::Xbox => "X",
        Source::Local => "⌂",
        Source::Browser => "◎",
    }
}

/// Круглый бейдж источника в углу карточки/заглушки.
pub(in crate::app) fn draw_source_badge(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    source: &Source,
    theme: Theme,
) {
    painter.circle_filled(center, radius, alpha(theme.scrim, 165));
    painter.circle_stroke(center, radius, Stroke::new(1.0_f32, alpha(theme.ink, 110)));
    painter.text(
        center,
        Align2::CENTER_CENTER,
        source_glyph(source),
        extrabold(radius * 0.95),
        theme.ink,
    );
}

/// Подложка под текстом поверх фона: полупрозрачная пилюля темы,
/// чтобы текст читался на любом кадре.
pub(in crate::app) fn text_backdrop(painter: &egui::Painter, rect: Rect, theme: Theme, a: u8) {
    painter.rect_filled(
        rect,
        CornerRadius::same((rect.height() / 2.0).min(18.0) as u8),
        alpha(theme.scrim, a),
    );
}
