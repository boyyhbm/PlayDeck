//! Знак PlayDeck, рисуемый кодом: скруглённый квадрат с градиентом
//! «полночь → фиолет → электрик», свечением и белым треугольником Play.
//! Используется для иконки окна, boot-анимации (тот же знак) и,
//! через `include!` в build.rs, для .ico внутри exe на Windows.

/// RGBA-пиксели иконки заданного размера (квадрат), со сглаживанием
/// через суперсэмплинг 4×.
pub fn render(size: usize) -> Vec<u8> {
    let ss = 4usize;
    let big = size * ss;
    let mut acc = vec![[0u32; 4]; size * size];
    for y in 0..big {
        for x in 0..big {
            let px = shade(x as f32 / big as f32, y as f32 / big as f32);
            let cell = &mut acc[(y / ss) * size + (x / ss)];
            for (sum, value) in cell.iter_mut().zip(px) {
                *sum += value as u32;
            }
        }
    }
    let n = (ss * ss) as u32;
    let mut out = Vec::with_capacity(size * size * 4);
    for cell in acc {
        for sum in cell {
            out.push((sum / n) as u8);
        }
    }
    out
}

fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// Цвет в точке (u, v) ∈ [0,1]².
fn shade(u: f32, v: f32) -> [u8; 4] {
    // Скруглённый квадрат с небольшим полем.
    let (cx, cy) = (u - 0.5, v - 0.5);
    let half = 0.47f32;
    let radius = 0.21f32;
    let qx = cx.abs() - (half - radius);
    let qy = cy.abs() - (half - radius);
    let sdf = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius;
    if sdf > 0.0 {
        return [0, 0, 0, 0];
    }

    // Диагональный градиент: глубокий синий → фиолет → электрик.
    let t = (u * 0.65 + (1.0 - v) * 0.55).clamp(0.0, 1.0);
    let deep = [8.0, 12.0, 34.0];
    let violet = [88.0, 40.0, 168.0];
    let electric = [38.0, 140.0, 255.0];
    let mut col = if t < 0.55 {
        mix3(deep, violet, t / 0.55)
    } else {
        mix3(violet, electric, (t - 0.55) / 0.45)
    };

    // Мягкое свечение в правом верхнем углу.
    let glow_d = ((u - 0.82).powi(2) + (v - 0.14).powi(2)).sqrt();
    let glow = (1.0 - (glow_d / 0.75).clamp(0.0, 1.0)).powi(2) * 90.0;
    col[0] += glow * 0.55;
    col[1] += glow * 0.75;
    col[2] += glow;

    // Тонкое кольцо-орбита вокруг знака.
    let ring_d = (cx.powi(2) + cy.powi(2)).sqrt();
    if (ring_d - 0.335).abs() < 0.008 {
        col = mix3(col, [190.0, 220.0, 255.0], 0.55);
    }

    // Белый треугольник Play со скруглёнными углами (SDF треугольника).
    let p = [cx - 0.015, cy];
    let tri = triangle_sdf(p, [-0.13, -0.165], [-0.13, 0.165], [0.185, 0.0]) - 0.028;
    if tri < 0.0 {
        // Лёгкий градиент внутри знака + тень под ним уже в фоне.
        let tt = (v).clamp(0.0, 1.0);
        col = mix3([255.0, 255.0, 255.0], [205.0, 226.0, 255.0], tt);
    }

    // Внутренняя кромка света сверху.
    if sdf > -0.012 && v < 0.5 {
        col = mix3(col, [220.0, 235.0, 255.0], 0.35);
    }

    [
        col[0].clamp(0.0, 255.0) as u8,
        col[1].clamp(0.0, 255.0) as u8,
        col[2].clamp(0.0, 255.0) as u8,
        255,
    ]
}

fn triangle_sdf(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> f32 {
    let edge = |p: [f32; 2], a: [f32; 2], b: [f32; 2]| -> f32 {
        let pa = [p[0] - a[0], p[1] - a[1]];
        let ba = [b[0] - a[0], b[1] - a[1]];
        let h = ((pa[0] * ba[0] + pa[1] * ba[1]) / (ba[0] * ba[0] + ba[1] * ba[1])).clamp(0.0, 1.0);
        let d = [pa[0] - ba[0] * h, pa[1] - ba[1] * h];
        (d[0] * d[0] + d[1] * d[1]).sqrt()
    };
    let sign = |p: [f32; 2], a: [f32; 2], b: [f32; 2]| -> f32 {
        (p[0] - b[0]) * (a[1] - b[1]) - (a[0] - b[0]) * (p[1] - b[1])
    };
    let d = edge(p, a, b).min(edge(p, b, c)).min(edge(p, c, a));
    let inside = sign(p, a, b) > 0.0 && sign(p, b, c) > 0.0 && sign(p, c, a) > 0.0
        || sign(p, a, b) < 0.0 && sign(p, b, c) < 0.0 && sign(p, c, a) < 0.0;
    if inside {
        -d
    } else {
        d
    }
}

/// Монохромный вариант знака: один цвет на прозрачном фоне —
/// для favicon, README, установщика и «О программе», где градиент
/// неуместен. Форма та же: скруглённый квадрат, кольцо-орбита и
/// треугольник Play вырезаны прозрачностью.
pub fn render_mono(size: usize, fg: [u8; 3]) -> Vec<u8> {
    let ss = 4usize;
    let big = size * ss;
    let mut acc = vec![0u32; size * size];
    for y in 0..big {
        for x in 0..big {
            let (u, v) = (x as f32 / big as f32, y as f32 / big as f32);
            let (cx, cy) = (u - 0.5, v - 0.5);
            let half = 0.47f32;
            let radius = 0.21f32;
            let qx = cx.abs() - (half - radius);
            let qy = cy.abs() - (half - radius);
            let sdf =
                (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius;
            if sdf > 0.0 {
                continue;
            }
            // Треугольник и кольцо — вырезы.
            let tri = triangle_sdf(
                [cx - 0.015, cy],
                [-0.13, -0.165],
                [-0.13, 0.165],
                [0.185, 0.0],
            ) - 0.028;
            let ring_d = (cx.powi(2) + cy.powi(2)).sqrt();
            if tri < 0.0 || (ring_d - 0.335).abs() < 0.010 {
                continue;
            }
            acc[(y / ss) * size + (x / ss)] += 255;
        }
    }
    let n = (ss * ss) as u32;
    let mut out = Vec::with_capacity(size * size * 4);
    for sum in acc {
        out.extend_from_slice(&[fg[0], fg[1], fg[2], (sum / n) as u8]);
    }
    out
}

/// SVG того же монохромного знака (для README/favicon): текст,
/// генерируется кодом, бинарник в репозиторий не нужен.
#[cfg(test)]
pub fn mono_svg(fg: &str) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\"><defs><mask id=\"cut\"><rect x=\"3\" y=\"3\" width=\"94\" height=\"94\" rx=\"21\" fill=\"#fff\"/><circle cx=\"50\" cy=\"50\" r=\"33.5\" fill=\"none\" stroke=\"#000\" stroke-width=\"1.8\"/><path d=\"M38 34 L38 66 L69 50 Z\" fill=\"#000\" stroke=\"#000\" stroke-width=\"5\" stroke-linejoin=\"round\"/></mask></defs><rect x=\"3\" y=\"3\" width=\"94\" height=\"94\" rx=\"21\" fill=\"{fg}\" mask=\"url(#cut)\"/></svg>
"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mono_icon_is_single_color_with_cutouts() {
        let rgba = render_mono(64, [10, 20, 30]);
        assert_eq!(rgba.len(), 64 * 64 * 4);
        // Все непрозрачные пиксели — ровно один цвет.
        for px in rgba.as_chunks::<4>().0 {
            if px[3] > 200 {
                assert_eq!(&px[0..3], &[10, 20, 30]);
            }
        }
        // Центр треугольника вырезан (прозрачен), угол вне квадрата тоже.
        let center = (32 * 64 + 32) * 4;
        assert!(rgba[center + 3] < 128, "треугольник должен быть вырезом");
        assert_eq!(rgba[3], 0);
        // Тело квадрата непрозрачно.
        let body = (10 * 64 + 10) * 4;
        assert!(rgba[body + 3] > 200);
        assert!(mono_svg("#111").contains("<svg"));
    }
}
