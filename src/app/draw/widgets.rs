//! Общие виджеты отрисовки: картинки с Ken Burns, градиенты,
//! бейджи кнопок геймпада, единый язык фокуса и сетка контента.

use super::super::*;
use crate::theme::{layout, radius};

/// Запечённый спрайт радиального свечения 256×256: альфа —
/// плавное затухание (1-f)^1.8 плюс попиксельный дизер ±2
/// против кольцевого бэндинга на тёмном фоне. Кэшируется в
/// egui-контексте, как шумовой тайл фона.
fn glow_texture(painter: &egui::Painter) -> TextureHandle {
    let ctx = painter.ctx().clone();
    let id = egui::Id::new("playdeck-radial-glow");
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return tex;
    }
    const SIZE: usize = 256;
    let mut rgba = Vec::with_capacity(SIZE * SIZE * 4);
    let mut state: u32 = 0x9e37_79b9;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = (x as f32 + 0.5) / SIZE as f32 * 2.0 - 1.0;
            let dy = (y as f32 + 0.5) / SIZE as f32 * 2.0 - 1.0;
            let f = (dx * dx + dy * dy).sqrt().min(1.0);
            // xorshift32: детерминированный дизер без зависимостей.
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let jitter = (state % 5) as i16 - 2;
            let a = ((1.0 - f).powf(1.8) * 255.0) as i16 + jitter;
            rgba.extend_from_slice(&[255, 255, 255, a.clamp(0, 255) as u8]);
        }
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([SIZE, SIZE], &rgba);
    let tex = ctx.load_texture("playdeck-radial-glow", image, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    tex
}

/// Радиальное свечение запечённым спрайтом: восьмиугольный фан
/// из 9 вершин вместо меша 10×44 с тригонометрией на вершину
/// каждый кадр (3–5 вызовов на экран). Срезанные углы квадрата
/// лежат там, где альфа спрайта уже ~0, поэтому силуэт тот же,
/// а fill-rate ниже, чем у полного квада.
pub(in crate::app) fn radial_glow(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    color: Color32,
    peak: u8,
) {
    if peak == 0 || radius <= 0.0 {
        return;
    }
    let tex = glow_texture(painter);
    let tint = alpha(color, peak);
    let mut mesh = egui::epaint::Mesh::with_texture(tex.id());
    mesh.vertices.push(egui::epaint::Vertex {
        pos: center,
        uv: Pos2::new(0.5, 0.5),
        color: tint,
    });
    const SEGMENTS: usize = 8;
    for seg in 0..SEGMENTS {
        let ang = seg as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
        let dir = Vec2::new(ang.cos(), ang.sin());
        mesh.vertices.push(egui::epaint::Vertex {
            pos: center + dir * radius,
            uv: Pos2::new(0.5 + dir.x * 0.5, 0.5 + dir.y * 0.5),
            color: tint,
        });
    }
    for seg in 0..SEGMENTS as u32 {
        let next = (seg + 1) % SEGMENTS as u32;
        mesh.indices.extend_from_slice(&[0, 1 + seg, 1 + next]);
    }
    painter.add(Shape::mesh(mesh));
}

/// Центрированная колонка контента внутри экрана: на 16:9 почти
/// весь экран с боковыми полями, на ultrawide ограничена по
/// ширине с симметричными полями (не прижата влево), фон при
/// этом рисуется на весь `rect`. Все зоны главного экрана
/// (топбар, hero, ряды, подсказки) выравниваются по этой колонке.
pub(in crate::app) fn content_rect(rect: Rect) -> Rect {
    let gutter = if rect.width() >= 1400.0 {
        layout::GUTTER
    } else {
        layout::GUTTER_NARROW
    };
    let w = (rect.width() - gutter * 2.0).clamp(320.0, layout::CONTENT_MAX_W);
    Rect::from_min_size(
        Pos2::new(rect.center().x - w / 2.0, rect.top()),
        Vec2::new(w, rect.height()),
    )
}

/// Геометрия библиотеки: hero сверху, два полных ряда карточек
/// ниже, панель подсказок у нижнего края. Считается от высоты
/// экрана, поэтому второй ряд целиком виден и на 1080, и на
/// логических 768 (1366×768 после авто-масштаба — те же ~1080
/// по высоте, уже по ширине), и при пользовательском масштабе.
pub(super) struct LibraryLayout {
    pub content: Rect,
    /// Верх первого видимого ряда (заголовок).
    pub rows_top: f32,
    /// Низ области рядов: над панелью подсказок.
    pub rows_bottom: f32,
    pub card_w: f32,
    pub card_h: f32,
    /// Высота блока ряда: заголовок + карточка + зазор.
    pub block_h: f32,
    pub title_h: f32,
    pub gap: f32,
}

pub(super) fn library_layout(rect: Rect) -> LibraryLayout {
    let content = content_rect(rect);
    let h = rect.height();
    // Панель подсказок: 60 высотой, 18 от низа, зазор 16 над ней.
    let rows_bottom = rect.bottom() - 94.0;
    // Hero занимает верхние ~37.5% высоты; ряды делят остаток
    // ровно на два полных блока, карточка не выше премиального
    // максимума — лишнее место уходит в воздух над рядами.
    // Заголовок ряда + резерв под подъём выбранной карточки и её
    // кольцо фокуса: при 34 карточка с кольцом заезжала на низ
    // заголовка («Все игры» частично перекрывалась карточкой).
    let title_h = 46.0;
    // gap — горизонтальный между карточками; вертикальный зазор
    // блока меньше, чтобы карточка была крупнее.
    let gap = 20.0;
    let avail = rows_bottom - (rect.top() + h * 0.375);
    let block_h = (avail / 2.0).clamp(196.0, title_h + 268.0 + 14.0);
    let card_h = (block_h - title_h - 14.0).max(120.0);
    // Портретная обложка 2:3; на узком экране карточка уже,
    // чтобы в ряд помещалось хотя бы шесть игр.
    let card_w = (card_h * 2.0 / 3.0).min((content.width() - gap * 5.0) / 6.0);
    let rows_top = rows_bottom - block_h * 2.0;
    LibraryLayout {
        content,
        rows_top,
        rows_bottom,
        card_w,
        card_h,
        block_h,
        title_h,
        gap,
    }
}

/// Единый язык фокуса для карточек, кнопок hero, иконок топбара
/// и экранов: мягкое акцентное гало + кольцо акцентом + тонкая
/// внутренняя кромка. Масштаб/подъём элемента делает вызывающий
/// (анимация у каждого своя), кольцо всегда одинаковое.
/// `radius` — радиус самого элемента, кольцо строится вокруг.
pub(in crate::app) fn focus_ring(painter: &egui::Painter, rect: Rect, radius: u8, theme: Theme) {
    focus_ring_strength(painter, rect, radius as f32, theme, 1.0);
}

/// То же кольцо с силой 0..=1 для анимированного фокуса карточек:
/// гало и кольцо проявляются вместе с подъёмом, а не вспыхивают.
pub(super) fn focus_ring_strength(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    theme: Theme,
    strength: f32,
) {
    let s = strength.clamp(0.0, 1.0);
    if s <= 0.01 {
        return;
    }
    let a = |v: f32| (v * s) as u8;
    // Гало: две ступени обводкой снаружи, чтобы край растворялся,
    // а не обрывался. Именно обводкой: заливка expand-прямоугольника
    // тонировала сам элемент акцентом (фокусная карточка меняла цвет).
    painter.rect_stroke(
        rect.expand(7.0),
        radius::corner(radius + 7.0),
        Stroke::new(
            9.0_f32,
            alpha(theme.accent, a(if theme.light { 30.0 } else { 40.0 })),
        ),
        egui::StrokeKind::Outside,
    );
    painter.rect_stroke(
        rect.expand(4.5),
        radius::corner(radius + 4.5),
        Stroke::new(
            5.0_f32,
            alpha(theme.accent, a(if theme.light { 48.0 } else { 60.0 })),
        ),
        egui::StrokeKind::Outside,
    );
    // Кольцо акцентом снаружи элемента; в высококонтрастном
    // режиме толще и с дополнительной кромкой.
    painter.rect_stroke(
        rect.expand(2.5),
        radius::corner(radius + 2.5),
        Stroke::new(
            if theme.high_contrast {
                4.0_f32
            } else {
                2.5_f32
            },
            alpha(theme.accent, a(255.0)),
        ),
        egui::StrokeKind::Outside,
    );
    if theme.high_contrast {
        painter.rect_stroke(
            rect.expand(6.0),
            radius::corner(radius + 6.0),
            Stroke::new(2.0_f32, alpha(theme.ink, a(255.0))),
            egui::StrokeKind::Outside,
        );
    }
    // Тонкая светлая/тёмная кромка по краю элемента отделяет
    // кольцо от арта любого цвета.
    painter.rect_stroke(
        rect,
        radius::corner(radius),
        Stroke::new(1.0_f32, alpha(theme.ink, a(150.0))),
        egui::StrokeKind::Inside,
    );
}

/// Запечённый спрайт мягкой тени 128×128: альфа — затухание от
/// SDF скруглённого прямоугольника (внутри — плато, снаружи —
/// smoothstep к нулю на поле спрайта). Кэшируется в контексте.
fn shadow_texture(painter: &egui::Painter) -> TextureHandle {
    let ctx = painter.ctx().clone();
    let id = egui::Id::new("playdeck-soft-shadow");
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return tex;
    }
    const SIZE: usize = 128;
    // Поле размытия и радиус углов в долях спрайта: силуэт тени
    // занимает центральную часть, края растворяются.
    const MARGIN: f32 = 0.18;
    const CORNER: f32 = 0.14;
    let mut rgba = Vec::with_capacity(SIZE * SIZE * 4);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let px = (x as f32 + 0.5) / SIZE as f32;
            let py = (y as f32 + 0.5) / SIZE as f32;
            // SDF скруглённого прямоугольника [MARGIN, 1-MARGIN]^2.
            let qx = (px - 0.5).abs() - (0.5 - MARGIN - CORNER);
            let qy = (py - 0.5).abs() - (0.5 - MARGIN - CORNER);
            let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
            let sdf = outside + qx.max(qy).min(0.0) - CORNER;
            // 1 внутри силуэта, 0 на расстоянии MARGIN снаружи.
            let a = smoothstep((1.0 - (sdf / MARGIN).clamp(0.0, 1.0)).clamp(0.0, 1.0));
            rgba.extend_from_slice(&[255, 255, 255, (a * 255.0) as u8]);
        }
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([SIZE, SIZE], &rgba);
    let tex = ctx.load_texture("playdeck-soft-shadow", image, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    tex
}

/// Мягкая тень панели/карточки одним запечённым спрайтом вместо
/// трёх слоёв rounded-rect на каждый элемент (карточки, пилюли,
/// панели — десятки форм тесселяции на кадр). Спрайт растягивается
/// на rect с полем размытия и сдвигом вниз; углы при растяжении
/// эллиптичны, но размытие это скрывает. На светлой теме тень
/// холодная и прозрачнее (см. Theme::shadow).
pub(in crate::app) fn soft_shadow(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    theme: Theme,
    strength: f32,
) {
    let base = theme.shadow.a() as f32 * strength.clamp(0.0, 1.5);
    if base < 1.0 {
        return;
    }
    let _ = radius;
    let tex = shadow_texture(painter);
    // 9-slice: поле размытия фиксированное в пикселях, а не в
    // долях rect — иначе широкая пилюля получила бы ореол на
    // пол-экрана вбок. Силуэт спрайта совпадает с rect, сдвиг
    // тени вниз — 8 px.
    const MARGIN_PX: f32 = 18.0;
    let rect = rect.translate(Vec2::new(0.0, 8.0));
    let xs = [
        rect.left() - MARGIN_PX,
        rect.left(),
        rect.right(),
        rect.right() + MARGIN_PX,
    ];
    let ys = [
        rect.top() - MARGIN_PX,
        rect.top(),
        rect.bottom(),
        rect.bottom() + MARGIN_PX,
    ];
    let uvs = [0.0, 0.18, 0.82, 1.0];
    let tint = alpha(theme.shadow, (base * 0.92) as u8);
    let mut mesh = egui::epaint::Mesh::with_texture(tex.id());
    for (j, &y) in ys.iter().enumerate() {
        for (i, &x) in xs.iter().enumerate() {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: Pos2::new(x, y),
                uv: Pos2::new(uvs[i], uvs[j]),
                color: tint,
            });
        }
    }
    for j in 0..3u32 {
        for i in 0..3u32 {
            let a = j * 4 + i;
            mesh.indices
                .extend_from_slice(&[a, a + 1, a + 5, a, a + 5, a + 4]);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// Детерминированный хэш названия (FNV-1a + финализатор):
/// палитра и паттерн заглушки стабильны между запусками, но
/// соседние игры не получают одинаковую картинку.
pub(in crate::app) fn title_hash(title: &str) -> u32 {
    let mut hash: u32 = 2166136261;
    for b in title.bytes() {
        hash ^= b as u32;
        hash = hash.wrapping_mul(16777619);
    }
    // Splitmix-финализатор: младшие биты FNV слишком регулярны
    // для выбора палитры по модулю.
    hash ^= hash >> 16;
    hash = hash.wrapping_mul(0x7feb_352d);
    hash ^= hash >> 15;
    hash
}

/// Монограмма обложки-заглушки: инициалы значимых слов, цифра
/// из названия сохраняется («Dota 2» → D2, «The Witcher 3» → W3,
/// «Counter-Strike 2» → CS). Одна буква выглядит бедно, полная
/// монограмма — как логотип.
pub(in crate::app) fn cover_monogram(title: &str) -> String {
    // Монограмма считается каждый кадр на каждой заглушке
    // (split + to_lowercase по словам): кэш по хэшу названия
    // с верификацией текста, ограниченный сбросом целиком.
    thread_local! {
        static CACHE: std::cell::RefCell<std::collections::HashMap<u32, (String, String)>> =
            std::cell::RefCell::new(std::collections::HashMap::new());
    }
    let hash = title_hash(title);
    if let Some(hit) = CACHE.with(|c| {
        c.borrow()
            .get(&hash)
            .filter(|(text, _)| text == title)
            .map(|(_, mono)| mono.clone())
    }) {
        return hit;
    }
    let mono = cover_monogram_uncached(title);
    CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        if cache.len() >= 512 {
            cache.clear();
        }
        cache.insert(hash, (title.to_string(), mono.clone()));
    });
    mono
}

fn cover_monogram_uncached(title: &str) -> String {
    const SKIP: [&str; 6] = ["the", "a", "an", "of", "and", "игра"];
    let words: Vec<&str> = title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let mut letters: Vec<char> = words
        .iter()
        .filter(|w| !SKIP.contains(&w.to_lowercase().as_str()))
        .filter_map(|w| w.chars().next())
        .filter(|c| c.is_alphabetic())
        .take(2)
        .collect();
    if letters.len() < 2 {
        // Одна буква + цифра названия, если есть.
        if let Some(digit) = words
            .iter()
            .filter(|w| w.chars().count() == 1)
            .filter_map(|w| w.chars().next())
            .find(|c| c.is_ascii_digit())
        {
            letters.push(digit);
        }
    }
    if letters.is_empty() {
        return "▶".to_string();
    }
    letters.iter().collect::<String>().to_uppercase()
}

/// Картинка «cover» на весь прямоугольник с Ken Burns и параллаксом
/// (parallax — сдвиг центра в UV, см. parallax_offset).
/// UV-окно cover-картинки с Ken Burns и параллаксом.
fn cover_uv(rect: Rect, tex: &TextureHandle, phase: f32, dir: f32, parallax: f32) -> Option<Rect> {
    let img = tex.size_vec2();
    if img.x <= 0.0 || img.y <= 0.0 || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return None;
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
    Some(Rect::from_center_size(
        Pos2::new(cx, cy),
        Vec2::new(uv_w, uv_h),
    ))
}

pub(in crate::app) fn draw_cover_image(
    painter: &egui::Painter,
    rect: Rect,
    tex: &TextureHandle,
    alpha_u8: u8,
    phase: f32,
    dir: f32,
    parallax: f32,
) {
    let Some(uv) = cover_uv(rect, tex, phase, dir, parallax) else {
        return;
    };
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

/// Акцентная зона арта выбранной игры: верхняя правая часть
/// экрана, края растворяются в фон темы (см.
/// draw_cover_image_masked). Библиотека и экран игры делят одну
/// геометрию, чтобы арт не прыгал при переходе между ними.
pub(in crate::app) fn accent_zone(rect: Rect) -> Rect {
    let layout = library_layout(rect);
    Rect::from_min_max(
        Pos2::new(rect.left() + rect.width() * 0.34, rect.top()),
        Pos2::new(rect.right(), layout.rows_top + rect.height() * 0.06),
    )
}

/// Cover-картинка в акцентной зоне с мягким растворением левого
/// и нижнего краёв в фон темы (как арт игры в PS5): сетка вершин,
/// альфа каждой — произведение smoothstep-рамп слева и снизу.
/// Правый и верхний края уходят за экран без шва. Зона заметно
/// меньше экрана, поэтому fill-rate ниже полноэкранного фона.
pub(in crate::app) fn draw_cover_image_masked(
    painter: &egui::Painter,
    rect: Rect,
    tex: &TextureHandle,
    alpha_u8: u8,
    phase: f32,
    dir: f32,
    parallax: f32,
) {
    let Some(uv) = cover_uv(rect, tex, phase, dir, parallax) else {
        return;
    };
    // Растворение: слева — 55% ширины зоны, снизу — 60% высоты.
    // Арт читается акцентом справа сверху и полностью исчезает
    // к hero-тексту слева и к рядам снизу.
    const COLS: usize = 20;
    const ROWS: usize = 12;
    let mut mesh = egui::epaint::Mesh::with_texture(tex.id());
    for j in 0..=ROWS {
        let fy = j as f32 / ROWS as f32;
        // 1 сверху, 0 у нижнего края зоны.
        let bottom = smoothstep(((1.0 - fy) / 0.60).clamp(0.0, 1.0));
        for i in 0..=COLS {
            let fx = i as f32 / COLS as f32;
            let left = smoothstep((fx / 0.55).clamp(0.0, 1.0));
            let a = (alpha_u8 as f32 * left * bottom).round() as u8;
            mesh.vertices.push(egui::epaint::Vertex {
                pos: Pos2::new(
                    rect.left() + rect.width() * fx,
                    rect.top() + rect.height() * fy,
                ),
                uv: Pos2::new(uv.left() + uv.width() * fx, uv.top() + uv.height() * fy),
                color: Color32::from_rgba_unmultiplied(255, 255, 255, a),
            });
        }
    }
    for j in 0..ROWS {
        for i in 0..COLS {
            let base = (j * (COLS + 1) + i) as u32;
            let stride = (COLS + 1) as u32;
            mesh.indices.extend_from_slice(&[
                base,
                base + 1,
                base + stride,
                base + 1,
                base + stride + 1,
                base + stride,
            ]);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// Градиент по четырём углам с дизерингом: сетка вершин с
/// детерминированным дрожанием альфы ±3 ломает бэндинг плавных
/// вуалей на тёмном фоне (полосы на 8-битной панели), не
/// добавляя видимого зерна. Углы: [левый-верх, правый-верх,
/// правый-низ, левый-низ].
pub(in crate::app) fn gradient_rect(painter: &egui::Painter, rect: Rect, corners: [Color32; 4]) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    // Мелкие прямоугольники не нуждаются в плотной сетке.
    let cols = ((rect.width() / 96.0) as usize).clamp(2, 18);
    let rows = ((rect.height() / 80.0) as usize).clamp(2, 12);
    let lerp = |a: Color32, b: Color32, t: f32| {
        let c = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
        Color32::from_rgba_unmultiplied(
            c(a.r(), b.r()),
            c(a.g(), b.g()),
            c(a.b(), b.b()),
            c(a.a(), b.a()),
        )
    };
    let mut mesh = egui::epaint::Mesh::default();
    for j in 0..=rows {
        let fy = j as f32 / rows as f32;
        for i in 0..=cols {
            let fx = i as f32 / cols as f32;
            let top = lerp(corners[0], corners[1], fx);
            let bottom = lerp(corners[3], corners[2], fx);
            let mut color = lerp(top, bottom, fy);
            // Дрожание только внутри: края остаются точными,
            // стыки соседних градиентов не расходятся.
            if i > 0 && i < cols && j > 0 && j < rows && color.a() > 8 {
                let mut h =
                    (i as u32).wrapping_mul(0x9e37_79b1) ^ (j as u32).wrapping_mul(0x85eb_ca6b);
                h ^= h >> 13;
                h = h.wrapping_mul(0xc2b2_ae35);
                h ^= h >> 16;
                let jitter = (h % 7) as i16 - 3;
                let a = (color.a() as i16 + jitter).clamp(0, 255) as u8;
                color = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a);
            }
            mesh.vertices.push(egui::epaint::Vertex {
                pos: Pos2::new(
                    rect.left() + rect.width() * fx,
                    rect.top() + rect.height() * fy,
                ),
                uv: Pos2::ZERO,
                color,
            });
        }
    }
    let stride = (cols + 1) as u32;
    for j in 0..rows as u32 {
        for i in 0..cols as u32 {
            let a = j * stride + i;
            mesh.indices.extend_from_slice(&[
                a,
                a + 1,
                a + stride + 1,
                a,
                a + stride + 1,
                a + stride,
            ]);
        }
    }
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
                semibold(type_scale::MICRO),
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
    // Кэш результата по (хэш текста, шрифт, ширина): без него
    // каждый кадр — бинарный поиск с layout_no_wrap и аллокацией
    // строки-кандидата на шаг, на каждой карточке/строке списка.
    // Ширина округляется вниз до целого пикселя: результат не
    // вылезает за исходную ширину, а ключ стабилен при анимации
    // масштаба карточки. Цвет в ключ не входит — на ширину не
    // влияет. Кэш ограничен сбросом целиком.
    type EllipsizeCache = std::collections::HashMap<(u32, u32, u32, i32), (String, String)>;
    thread_local! {
        static CACHE: std::cell::RefCell<EllipsizeCache> =
            std::cell::RefCell::new(std::collections::HashMap::new());
    }
    let max_w = max_w.floor().max(0.0);
    let family = match &font_id.family {
        egui::FontFamily::Proportional => 0u32,
        egui::FontFamily::Monospace => 1,
        egui::FontFamily::Name(name) => title_hash(name) | 2,
    };
    let key = (
        title_hash(text),
        font_id.size.to_bits(),
        family,
        max_w as i32,
    );
    if let Some(hit) = CACHE.with(|c| {
        c.borrow()
            .get(&key)
            .filter(|(cached_text, _)| cached_text == text)
            .map(|(_, result)| result.clone())
    }) {
        return hit;
    }
    let result = ellipsize_uncached(painter, text, font_id, color, max_w);
    CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        if cache.len() >= 1024 {
            cache.clear();
        }
        cache.insert(key, (text.to_string(), result.clone()));
    });
    result
}

fn ellipsize_uncached(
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

/// Фирменный оттенок источника для кольца бейджа: источник
/// узнаётся по цвету и глифу, текст «Steam» на карточке не нужен.
fn source_tint(source: &Source) -> Color32 {
    match source {
        Source::Steam | Source::SteamShortcut => Color32::from_rgb(102, 192, 244),
        Source::Epic => Color32::from_rgb(230, 233, 240),
        Source::Gog => Color32::from_rgb(196, 140, 255),
        Source::Xbox => Color32::from_rgb(82, 214, 110),
        Source::Local => Color32::from_rgb(255, 196, 92),
        Source::Browser => Color32::from_rgb(92, 224, 208),
    }
}

/// Круглый бейдж источника в углу карточки/заглушки: тёмное
/// стекло, кольцо фирменного оттенка, глиф. На светлой теме
/// стекло остаётся тёмным — бейдж живёт поверх обложки, а не
/// поверх фона темы.
pub(in crate::app) fn draw_source_badge(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    source: &Source,
    theme: Theme,
) {
    let _ = theme;
    painter.circle_filled(
        center + Vec2::new(0.0, 2.0),
        radius,
        alpha(Color32::BLACK, 90),
    );
    painter.circle_filled(center, radius, alpha(Color32::from_rgb(10, 13, 22), 178));
    painter.circle_stroke(
        center,
        radius - 0.75,
        Stroke::new(1.5_f32, alpha(source_tint(source), 220)),
    );
    painter.text(
        center + Vec2::new(0.0, 0.5),
        Align2::CENTER_CENTER,
        source_glyph(source),
        extrabold(radius * 0.92),
        Color32::WHITE,
    );
}

/// Подложка под текстом поверх фона: стеклянная пилюля
/// поверхности темы с волосяной обводкой и мягкой тенью, чтобы
/// текст читался на любом кадре и в обеих темах.
pub(in crate::app) fn text_backdrop(painter: &egui::Painter, rect: Rect, theme: Theme, a: u8) {
    let r = (rect.height() / 2.0).min(radius::CHIP);
    soft_shadow(painter, rect, r, theme, 0.45);
    painter.rect_filled(rect, radius::corner(r), alpha(theme.surface, a));
    painter.rect_stroke(
        rect,
        radius::corner(r),
        Stroke::new(1.0_f32, theme.border),
        egui::StrokeKind::Inside,
    );
}
