//! Ряды библиотеки и карточки игр.
use super::super::*;
use super::widgets::*;
use crate::theme::radius;

/// Палитры заглушек обложек: (глубокий, свечение, акцент).
/// Двенадцать разных характеров вместо шести похожих
/// фиолетово-коричневых: соседние игры выглядят по-разному.
const COVER_PALETTES: [(Color32, Color32, Color32); 12] = [
    // Синий неон
    (
        Color32::from_rgb(8, 16, 40),
        Color32::from_rgb(24, 74, 168),
        Color32::from_rgb(84, 176, 255),
    ),
    // Слива
    (
        Color32::from_rgb(28, 10, 40),
        Color32::from_rgb(104, 38, 152),
        Color32::from_rgb(206, 128, 255),
    ),
    // Малина
    (
        Color32::from_rgb(38, 8, 24),
        Color32::from_rgb(156, 28, 84),
        Color32::from_rgb(255, 106, 180),
    ),
    // Медь
    (
        Color32::from_rgb(36, 16, 8),
        Color32::from_rgb(164, 76, 32),
        Color32::from_rgb(255, 166, 88),
    ),
    // Янтарь
    (
        Color32::from_rgb(34, 24, 6),
        Color32::from_rgb(152, 108, 24),
        Color32::from_rgb(255, 204, 84),
    ),
    // Лес
    (
        Color32::from_rgb(8, 30, 18),
        Color32::from_rgb(22, 112, 62),
        Color32::from_rgb(96, 228, 140),
    ),
    // Бирюза
    (
        Color32::from_rgb(4, 30, 34),
        Color32::from_rgb(10, 118, 122),
        Color32::from_rgb(72, 232, 216),
    ),
    // Индиго
    (
        Color32::from_rgb(14, 12, 44),
        Color32::from_rgb(52, 48, 168),
        Color32::from_rgb(132, 140, 255),
    ),
    // Графит с серебром
    (
        Color32::from_rgb(16, 19, 26),
        Color32::from_rgb(62, 74, 96),
        Color32::from_rgb(190, 206, 230),
    ),
    // Бордо
    (
        Color32::from_rgb(36, 8, 14),
        Color32::from_rgb(140, 30, 44),
        Color32::from_rgb(255, 110, 110),
    ),
    // Олива
    (
        Color32::from_rgb(26, 30, 10),
        Color32::from_rgb(96, 116, 34),
        Color32::from_rgb(196, 226, 110),
    ),
    // Лёд
    (
        Color32::from_rgb(8, 26, 42),
        Color32::from_rgb(28, 110, 164),
        Color32::from_rgb(140, 224, 255),
    ),
];

impl PlayDeck {
    /// Ряды как на PS5: «Продолжить», «Избранное», источники.
    /// В области рядов всегда целиком видны два ряда (геометрия
    /// из library_layout), вертикальная прокрутка анимируется
    /// за фокусом, контент центрирован по колонке.
    pub(in crate::app) fn draw_rows(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        accent: Color32,
        dt: f32,
    ) {
        let painter = ui.painter().clone();
        let layout = library_layout(rect);
        let content = layout.content;
        let left = content.left();
        let rows_top = layout.rows_top;
        let rows_bottom = layout.rows_bottom;
        let card_w = layout.card_w;
        let card_h = layout.card_h;
        let gap = layout.gap;
        let title_h = layout.title_h;
        let block_h = layout.block_h;

        // Анимация вертикальной прокрутки к фокусному ряду.
        let target = self.row_focus as f32;
        let speed = if self.lib.settings().reduce_motion {
            1.0
        } else {
            1.0 - (-dt * 8.0).exp()
        };
        self.rows_scroll += (target - self.rows_scroll) * speed;
        if (target - self.rows_scroll).abs() < 0.002 {
            self.rows_scroll = target;
        }

        // Сводка библиотеки и подсказка «ещё ряды» — пилюлями
        // справа от заголовка фокусного ряда, по краю колонки.
        let mut header_right = content.right();
        if content.width() > 1100.0 {
            // Сводка по источникам меняется только при рескане:
            // кэш по счётчикам вместо vec+format+join каждый кадр.
            let counts = self.lib.counts();
            let lang = self.lang();
            type SummaryKey = (usize, usize, usize, usize, usize, usize, bool);
            thread_local! {
                static SUMMARY: std::cell::RefCell<Option<(SummaryKey, String)>> =
                    const { std::cell::RefCell::new(None) };
            }
            let key = (
                counts.steam,
                counts.epic,
                counts.gog,
                counts.xbox,
                counts.local,
                counts.browser,
                lang == Lang::Ru,
            );
            let summary = SUMMARY.with(|cache| {
                if let Some((cached_key, text)) = &*cache.borrow() {
                    if *cached_key == key {
                        return text.clone();
                    }
                }
                let mut parts = vec![format!("Steam: {}", counts.steam)];
                if counts.epic > 0 {
                    parts.push(format!("Epic: {}", counts.epic));
                }
                if counts.gog > 0 {
                    parts.push(format!("GOG: {}", counts.gog));
                }
                if counts.xbox > 0 {
                    parts.push(format!("Xbox: {}", counts.xbox));
                }
                parts.push(format!("{}: {}", tr(lang, "row_local"), counts.local));
                parts.push(format!("{}: {}", tr(lang, "row_browser"), counts.browser));
                let text = parts.join("  ·  ");
                *cache.borrow_mut() = Some((key, text.clone()));
                text
            });
            let summary_w = painter
                .layout_no_wrap(
                    summary.clone(),
                    tabular(type_scale::BODY_SMALL),
                    self.theme.muted,
                )
                .size()
                .x;
            let pill = Rect::from_min_size(
                Pos2::new(header_right - summary_w - 36.0, rows_top),
                Vec2::new(summary_w + 36.0, 34.0),
            );
            text_backdrop(&painter, pill, self.theme, 145);
            painter.text(
                pill.center(),
                Align2::CENTER_CENTER,
                summary,
                tabular(type_scale::BODY_SMALL),
                alpha(self.theme.ink, 222),
            );
            header_right = pill.left() - 12.0;
        }
        // Видимая пара — фокусный ряд и следующий: подсказка
        // только если есть ряд за пределами этой пары (при двух
        // рядах по умолчанию «внизу ещё ряды» была ложной).
        if self.row_focus + 2 < self.rows.len() {
            let label = format!("↓ {}", self.t("more_rows_below"));
            let w = painter
                .layout_no_wrap(label.clone(), semibold(type_scale::CAPTION), accent)
                .size()
                .x;
            let pill = Rect::from_min_size(
                Pos2::new(header_right - w - 32.0, rows_top),
                Vec2::new(w + 32.0, 34.0),
            );
            text_backdrop(&painter, pill, self.theme, 145);
            painter.rect_stroke(
                pill,
                radius::pill(34.0),
                Stroke::new(1.0_f32, alpha(accent, 160)),
                egui::StrokeKind::Inside,
            );
            painter.text(
                pill.center(),
                Align2::CENTER_CENTER,
                label,
                semibold(type_scale::CAPTION),
                accent,
            );
        }

        // Чистка пружин карточек: держим только ряды рядом с
        // фокусом, иначе карта растёт со всей библиотекой.
        if self.card_anim.len() > 192 {
            let keep: Vec<u32> = self
                .rows
                .iter()
                .enumerate()
                .filter(|(idx, _)| idx.abs_diff(self.row_focus) <= 1)
                .map(|(_, row)| title_hash(&row.id))
                .collect();
            self.card_anim.retain(|key, _| keep.contains(&key.0));
        }
        // Карточки клипятся по колонке контента: на ultrawide ряд
        // не уезжает в симметричные поля.
        let clip = painter.with_clip_rect(Rect::from_min_max(
            Pos2::new(content.left() - 18.0, rows_top - 8.0),
            Pos2::new(content.right() + 18.0, rows_bottom + 6.0),
        ));

        for row_idx in 0..self.rows.len() {
            // Ряд забираем из вектора на время отрисовки и
            // возвращаем: клон ряда с 350 индексами каждый кадр
            // был чистой аллокацией. Пустой ряд-заглушка на месте.
            let row = std::mem::replace(
                &mut self.rows[row_idx],
                Row::new(crate::rows::RowKind::Continue, Vec::new()),
            );
            let block_y = rows_top + (row_idx as f32 - self.rows_scroll) * block_h;
            if block_y + block_h < rows_top - 10.0 || block_y > rows_bottom {
                self.rows[row_idx] = row;
                continue;
            }
            let focused_row = row_idx == self.row_focus;
            let title_size = if focused_row {
                type_scale::HEADING * 0.86
            } else {
                type_scale::SUBHEADING
            };
            let title_text = row
                .title
                .clone()
                .unwrap_or_else(|| self.t(row.kind.title_key()).to_string());
            let title_w = clip
                .layout_no_wrap(title_text.clone(), extrabold(title_size), self.theme.ink)
                .size()
                .x;
            // Счётчик «1 из 8» акцентной пилюлей — читается сразу,
            // а не серым мелким текстом поверх арта.
            let counter = if focused_row {
                let col = row
                    .indices
                    .iter()
                    .position(|&i| i == self.selected)
                    .unwrap_or(0);
                Some(format!(
                    "{} {} {}",
                    col + 1,
                    self.t("of"),
                    row.indices.len()
                ))
            } else {
                None
            };
            let counter_w = counter
                .as_ref()
                .map(|c| {
                    clip.layout_no_wrap(
                        c.clone(),
                        tabular(type_scale::CAPTION),
                        self.theme.on_accent,
                    )
                    .size()
                    .x + 28.0
                })
                .unwrap_or(0.0);
            text_backdrop(
                &clip,
                Rect::from_min_size(
                    Pos2::new(left - 16.0, block_y - 1.0),
                    Vec2::new(title_w + counter_w + 48.0, 32.0),
                ),
                self.theme,
                if focused_row { 150 } else { 105 },
            );
            // Акцентная риска у фокусного ряда.
            if focused_row {
                clip.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(left - 16.0, block_y + 5.0),
                        Vec2::new(4.0, 20.0),
                    ),
                    radius::corner(2.0),
                    accent,
                );
            }
            clip.text(
                Pos2::new(left, block_y + 15.0),
                Align2::LEFT_CENTER,
                title_text,
                extrabold(title_size),
                alpha(self.theme.ink, if focused_row { 255 } else { 185 }),
            );
            if let Some(counter) = counter {
                let pill = Rect::from_min_size(
                    Pos2::new(left + title_w + 16.0, block_y),
                    Vec2::new(counter_w, 30.0),
                );
                clip.rect_filled(pill, radius::pill(30.0), accent);
                clip.text(
                    pill.center(),
                    Align2::CENTER_CENTER,
                    counter,
                    tabular(type_scale::CAPTION),
                    self.theme.on_accent,
                );
            }

            // Горизонтальная прокрутка ряда за выбранной карточкой.
            let col = row
                .indices
                .iter()
                .position(|&i| i == self.selected)
                .unwrap_or_else(|| self.row_cols.get(row.id.as_str()).copied().unwrap_or(0));
            let total_w = row.indices.len() as f32 * (card_w + gap) - gap;
            let max_scroll = (total_w - content.width()).max(0.0);
            let target_scroll = (col as f32 * (card_w + gap) - (content.width() - card_w) * 0.36)
                .clamp(0.0, max_scroll);
            let scroll_entry = self
                .row_scrolls
                .entry(row.id.as_str().to_string())
                .or_insert(target_scroll);
            *scroll_entry += (target_scroll - *scroll_entry) * speed;
            if (target_scroll - *scroll_entry).abs() < 0.5 {
                *scroll_entry = target_scroll;
            }
            let scroll = *scroll_entry;

            let cards_y = block_y + title_h;
            for (col_idx, &game_idx) in row.indices.iter().enumerate() {
                let x = left + col_idx as f32 * (card_w + gap) - scroll;
                if x + card_w < content.left() - 40.0 || x > content.right() + 40.0 {
                    continue;
                }
                // Один фокус: кольцо/подъём только когда фокус в
                // библиотеке, а не в топбаре/баннере/действиях.
                let is_selected = focused_row
                    && game_idx == self.selected
                    && self.focus_zone == FocusZone::Library;
                // Пружина по (ряд, игра): одна игра в нескольких
                // рядах не дёргает карточку в соседнем ряду.
                // Ключ — хэш id ряда + индекс, без format! на карточку.
                let anim_key = (title_hash(&row.id), game_idx);
                let anim_entry = self.card_anim.entry(anim_key).or_insert((0.0, 0.0));
                let anim_target = if is_selected { 1.0 } else { 0.0 };
                if self.lib.settings().reduce_motion {
                    *anim_entry = (anim_target, 0.0);
                } else {
                    *anim_entry = spring_step(anim_entry.0, anim_entry.1, anim_target, dt);
                }
                // Overshoot пружины — в масштаб; кольцо/подъём
                // прижимаются к 0..=1.
                let spring = anim_entry.0;
                let a = spring.clamp(0.0, 1.0);
                let scale = 1.0 + spring.clamp(-0.2, 1.15) * 0.06;
                let w = card_w * scale;
                let h = card_h * scale;
                let bump = if is_selected {
                    self.edge_bump_offset()
                } else {
                    Vec2::ZERO
                };
                let card = Rect::from_min_size(
                    // Подъём ограничен резервом title_h: карточка и
                    // кольцо фокуса не заезжают на заголовок ряда.
                    Pos2::new(x - (w - card_w) / 2.0, cards_y - a * 4.0) + bump,
                    Vec2::new(w, h),
                );
                let resp = self.draw_card(
                    ui,
                    &clip,
                    card,
                    game_idx,
                    a,
                    accent,
                    egui::Id::new(("card", row_idx, game_idx)),
                );
                if resp.secondary_clicked() {
                    self.row_focus = row_idx;
                    self.set_selected(game_idx);
                    self.focus_zone = FocusZone::Library;
                    self.open_context();
                } else if resp.clicked() {
                    let now = Instant::now();
                    let double = matches!(self.last_click, Some((idx, at)) if idx == game_idx && now.duration_since(at).as_millis() < 450);
                    let was_selected = self.selected == game_idx && self.row_focus == row_idx;
                    self.row_focus = row_idx;
                    self.set_selected(game_idx);
                    self.focus_zone = FocusZone::Library;
                    self.last_click = Some((game_idx, now));
                    if double {
                        self.pending_launch_cause = "двойной клик мыши";
                        self.launch_selected();
                    } else if was_selected {
                        // Клик по выбранной карточке — экран игры.
                        self.open_game_screen();
                    }
                } else if resp.hovered()
                    && self.hover_select()
                    && (self.selected != game_idx || self.row_focus != row_idx)
                {
                    self.row_focus = row_idx;
                    self.set_selected(game_idx);
                    self.focus_zone = FocusZone::Library;
                }
            }
            self.rows[row_idx] = row;
        }
    }

    /// Заглушка обложки как спроектированная «коробка»: палитра и
    /// геометрический паттерн по хэшу названия, монограмма вместо
    /// одной буквы, типографика названия внизу. Текста источника
    /// нет — его показывает бейдж в углу карточки.
    pub(in crate::app) fn draw_cover_placeholder(
        &self,
        painter: &egui::Painter,
        card: Rect,
        game: &Game,
        large: bool,
    ) {
        let hash = title_hash(&game.title);
        let (deep, glow, acc) = COVER_PALETTES[(hash as usize) % COVER_PALETTES.len()];
        let pattern = (hash >> 8) % 5;
        let r = if large {
            radius::CARD_LARGE
        } else {
            radius::CARD
        };
        // Градиент одним мешем по строкам с inset по скруглению
        // углов: раньше 7 rect-форм + паттерн десятками форм на
        // карточку — тесселяция egui дороже самой отрисовки.
        // Теперь заглушка — 2 меша (градиент + паттерн) и текст.
        const BANDS: usize = 7;
        let mut mesh = egui::epaint::Mesh::default();
        for step in 0..=BANDS {
            let f = step as f32 / BANDS as f32;
            let c = mix(glow, deep, f.powf(1.15));
            let y = card.top() + card.height() * f;
            let dy = (y - card.top()).min(card.bottom() - y);
            let inset = if dy < r {
                r - (r * r - (r - dy) * (r - dy)).max(0.0).sqrt()
            } else {
                0.0
            };
            for x in [card.left() + inset, card.right() - inset] {
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: Pos2::new(x, y),
                    uv: Pos2::ZERO,
                    color: c,
                });
            }
            if step > 0 {
                let a = (step as u32 - 1) * 2;
                mesh.indices
                    .extend_from_slice(&[a, a + 1, a + 3, a, a + 3, a + 2]);
            }
        }
        painter.add(Shape::mesh(mesh));
        // Паттерн внутри рамки: не выходит за скругления углов.
        // Весь паттерн — один меш квадов/вееров вместо формы на
        // каждую точку/полосу/дугу.
        let inner = card.shrink(r * 0.55);
        let clipped = painter.with_clip_rect(inner);
        let mut mesh = egui::epaint::Mesh::default();
        let quad = |mesh: &mut egui::epaint::Mesh, pts: [Pos2; 4], color: Color32| {
            let base = mesh.vertices.len() as u32;
            for pos in pts {
                mesh.vertices.push(egui::epaint::Vertex {
                    pos,
                    uv: Pos2::ZERO,
                    color,
                });
            }
            mesh.indices
                .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        };
        match pattern {
            0 => {
                // Диагональные полосы квадами вдоль направления.
                let stripe = alpha(acc, 42);
                let dir = Vec2::new(card.height() * 0.6, -card.height()).normalized();
                let normal = Vec2::new(-dir.y, dir.x) * (card.width() * 0.035);
                let mut offset = -card.height();
                while offset < card.width() {
                    let a = Pos2::new(card.left() + offset, card.bottom());
                    let b = a + dir * (card.height() * 1.17);
                    quad(
                        &mut mesh,
                        [a - normal, a + normal, b + normal, b - normal],
                        stripe,
                    );
                    offset += card.width() * 0.30;
                }
            }
            1 => {
                // Концентрические дуги из верхнего угла: лента
                // квадов по четверти окружности.
                let center = Pos2::new(card.right(), card.top());
                for i in 1..=5 {
                    let radius = card.width() * 0.32 * i as f32;
                    const STEPS: usize = 20;
                    for step in 0..STEPS {
                        let a0 = step as f32 / STEPS as f32 * std::f32::consts::FRAC_PI_2;
                        let a1 = (step + 1) as f32 / STEPS as f32 * std::f32::consts::FRAC_PI_2;
                        let p =
                            |ang: f32, rad: f32| center + Vec2::new(-ang.cos(), ang.sin()) * rad;
                        quad(
                            &mut mesh,
                            [
                                p(a0, radius - 1.0),
                                p(a0, radius + 1.0),
                                p(a1, radius + 1.0),
                                p(a1, radius - 1.0),
                            ],
                            alpha(acc, 66),
                        );
                    }
                }
            }
            2 => {
                // Сетка точек шестиугольными веерами.
                let step = card.width() / 6.0;
                let mut y = card.top() + step * 0.7;
                while y < card.bottom() - step * 0.4 {
                    let mut x = card.left() + step * 0.7;
                    while x < card.right() - step * 0.4 {
                        let center = Pos2::new(x, y);
                        let base = mesh.vertices.len() as u32;
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: center,
                            uv: Pos2::ZERO,
                            color: alpha(acc, 74),
                        });
                        for seg in 0..6 {
                            let ang = seg as f32 / 6.0 * std::f32::consts::TAU;
                            mesh.vertices.push(egui::epaint::Vertex {
                                pos: center + Vec2::new(ang.cos(), ang.sin()) * 2.6,
                                uv: Pos2::ZERO,
                                color: alpha(acc, 74),
                            });
                        }
                        for seg in 0..6u32 {
                            mesh.indices.extend_from_slice(&[
                                base,
                                base + 1 + seg,
                                base + 1 + (seg + 1) % 6,
                            ]);
                        }
                        x += step;
                    }
                    y += step;
                }
            }
            3 => {
                // Диагональный раскол: тёмная половина + грань.
                quad(
                    &mut mesh,
                    [
                        inner.left_bottom(),
                        inner.right_top(),
                        inner.right_bottom(),
                        inner.right_bottom(),
                    ],
                    alpha(deep, 150),
                );
                let dir = (inner.right_top() - inner.left_bottom()).normalized();
                let normal = Vec2::new(-dir.y, dir.x) * 1.25;
                quad(
                    &mut mesh,
                    [
                        inner.left_bottom() - normal,
                        inner.left_bottom() + normal,
                        inner.right_top() + normal,
                        inner.right_top() - normal,
                    ],
                    alpha(acc, 190),
                );
            }
            _ => {
                // Горизонтальные «полки» разной длины.
                for i in 0..6 {
                    let y = card.top() + card.height() * (0.10 + i as f32 * 0.13);
                    let w = card.width() * (0.34 + ((hash >> (i * 3)) % 5) as f32 * 0.11);
                    let rect = Rect::from_min_size(
                        Pos2::new(card.left() + card.width() * 0.09, y),
                        Vec2::new(w, 3.0),
                    );
                    quad(
                        &mut mesh,
                        [
                            rect.left_top(),
                            rect.right_top(),
                            rect.right_bottom(),
                            rect.left_bottom(),
                        ],
                        alpha(acc, 84),
                    );
                }
            }
        }
        clipped.add(Shape::mesh(mesh));
        // Силуэт-геометрия: большой круг свечения за монограммой.
        clipped.circle_filled(
            Pos2::new(card.center().x, card.top() + card.height() * 0.36),
            card.width() * 0.34,
            alpha(acc, 54),
        );
        clipped.circle_stroke(
            Pos2::new(card.center().x, card.top() + card.height() * 0.36),
            card.width() * 0.34,
            Stroke::new(1.5_f32, alpha(acc, 120)),
        );
        // Монограмма: контурная тень + белый знак.
        let monogram = cover_monogram(&game.title);
        let mono_size = (if monogram.chars().count() > 1 {
            card.width() * 0.36
        } else {
            card.width() * 0.48
        })
        .min(if large { 150.0 } else { 92.0 });
        let mono_pos = Pos2::new(card.center().x, card.top() + card.height() * 0.36);
        clipped.text(
            mono_pos + Vec2::new(2.5, 3.5),
            Align2::CENTER_CENTER,
            &monogram,
            extrabold(mono_size),
            alpha(deep, 210),
        );
        clipped.text(
            mono_pos,
            Align2::CENTER_CENTER,
            &monogram,
            extrabold(mono_size),
            alpha(Color32::WHITE, 246),
        );
        // Типографика: название в две строки внизу, над ним
        // акцентная черта.
        let pad = card.width() * 0.10;
        let title_font = extrabold((card.width() * 0.118).clamp(type_scale::MICRO, 31.0));
        // Название максимум в две строки с многоточием, а не
        // обрезкой клипом посреди слова.
        let mut shown_title = game.title.clone();
        let mut galley = clipped.layout(
            shown_title.clone(),
            title_font.clone(),
            Color32::WHITE,
            card.width() - pad * 2.0,
        );
        if galley.rows.len() > 2 {
            shown_title = ellipsize(
                &clipped,
                &game.title,
                title_font.clone(),
                Color32::WHITE,
                (card.width() - pad * 2.0) * 1.85,
            );
            galley = clipped.layout(
                shown_title,
                title_font,
                Color32::WHITE,
                card.width() - pad * 2.0,
            );
        }
        let lines = galley.rows.len().min(2);
        let height = galley.size().y / galley.rows.len().max(1) as f32 * lines as f32;
        // Резерв под полоску достижений/обновления внизу:
        // текст её не пересекает.
        let bar_reserve = if game.extra.update_bytes.is_some()
            || game.extra.install_incomplete
            || game
                .extra
                .achievements_percent()
                .map(|pct| pct > 0)
                .unwrap_or(false)
        {
            18.0
        } else {
            0.0
        };
        let title_y = card.bottom() - height - card.height() * 0.075 - bar_reserve;
        clipped.rect_filled(
            Rect::from_min_size(
                Pos2::new(card.left() + pad, title_y - 14.0),
                Vec2::new(card.width() * 0.22, 3.5),
            ),
            radius::corner(1.75),
            acc,
        );
        let text_clip = clipped.with_clip_rect(Rect::from_min_size(
            Pos2::new(card.left() + pad, title_y),
            Vec2::new(card.width() - pad * 2.0, height + 4.0),
        ));
        text_clip.galley(
            Pos2::new(card.left() + pad, title_y),
            galley,
            Color32::WHITE,
        );
        // Внутренняя кромка: карточка выглядит предметом, а не
        // плоской заливкой.
        painter.rect_stroke(
            card,
            radius::corner(r),
            Stroke::new(1.0_f32, alpha(Color32::WHITE, 34)),
            egui::StrokeKind::Inside,
        );
    }

    /// Одна карточка игры в ряду. Чистая, как на PS5: обложка,
    /// бейдж источника, звезда избранного и полоска прогресса;
    /// названия и «Steam» под обложкой нет — выбранную игру
    /// называет hero-блок.
    /// Рисует карточку и возвращает её Response: клик/ховер
    /// обрабатывает вызывающий экран по своей фокусной модели
    /// (ряды библиотеки и сетка «Всех игр» различаются).
    #[allow(clippy::too_many_arguments)]
    pub(in crate::app) fn draw_card(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        card: Rect,
        game_idx: usize,
        a: f32,
        accent: Color32,
        id: egui::Id,
    ) -> egui::Response {
        let r = radius::CARD + a * 2.0;
        // Глубина: мягкая тень, у фокусной глубже.
        soft_shadow(painter, card, r, self.theme, 0.75 + a * 0.65);
        let dim = (208.0 + 47.0 * a) as u8;
        // Без клонов на карточку в горячем пути: id/cover клонируем
        // только если текстуры ещё нет и надо ставить декод.
        let (source, favorite, update_bar, achievements_pct) = {
            let game = &self.lib.library().games[game_idx];
            (
                game.source.clone(),
                game.favorite,
                game.extra.update_bytes.is_some() || game.extra.install_incomplete,
                game.extra.achievements_percent(),
            )
        };
        let tex = {
            let game = &self.lib.library().games[game_idx];
            match self.art.texture(&game.id) {
                Some(tex) => Some(tex),
                None => {
                    let game_id = game.id.clone();
                    let cover = game.cover.clone();
                    self.texture_for(&game_id, cover.as_ref())
                }
            }
        };
        let game_id = &self.lib.library().games[game_idx].id;
        match tex {
            Some(tex) => {
                draw_rounded_image(painter, card, r, &tex, Color32::from_rgb(dim, dim, dim));
                painter.rect_stroke(
                    card,
                    radius::corner(r),
                    Stroke::new(1.0_f32, alpha(Color32::WHITE, 30)),
                    egui::StrokeKind::Inside,
                );
            }
            None if self.art.is_cover_pending(game_id) || self.scan.is_pending() => {
                // Скелетон карточки при скане/загрузке обложки:
                // пульсирующая подложка и силуэт названия.
                let pulse = if self.lib.settings().reduce_motion {
                    34
                } else {
                    (34.0
                        + 22.0
                            * (self.started.elapsed().as_secs_f32() * 3.2 + game_idx as f32 * 0.7)
                                .sin()) as u8
                };
                painter.rect_filled(card, radius::corner(r), alpha(self.theme.ink, pulse));
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(card.left() + 14.0, card.bottom() - 44.0),
                        Vec2::new(card.width() * 0.62, 14.0),
                    ),
                    radius::corner(7.0),
                    alpha(self.theme.ink, pulse + 26),
                );
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(card.left() + 14.0, card.bottom() - 24.0),
                        Vec2::new(card.width() * 0.4, 10.0),
                    ),
                    radius::corner(5.0),
                    alpha(self.theme.ink, pulse + 16),
                );
            }
            None => {
                let game = &self.lib.library().games[game_idx];
                self.draw_cover_placeholder(painter, card, game, false);
            }
        }
        // Бейдж источника иконкой вместо текста на каждой карточке.
        draw_source_badge(
            painter,
            Pos2::new(card.left() + 23.0, card.top() + 23.0),
            14.5,
            &source,
            self.theme,
        );
        if favorite {
            let center = Pos2::new(card.right() - 23.0, card.top() + 23.0);
            painter.circle_filled(
                center + Vec2::new(0.0, 2.0),
                14.5,
                alpha(Color32::BLACK, 90),
            );
            painter.circle_filled(center, 14.5, alpha(Color32::from_rgb(10, 13, 22), 178));
            painter.circle_stroke(
                center,
                13.75,
                Stroke::new(1.5_f32, alpha(self.theme.favorite, 220)),
            );
            painter.text(
                center + Vec2::new(0.0, 0.5),
                Align2::CENTER_CENTER,
                "★",
                tabular(type_scale::CAPTION),
                self.theme.warning,
            );
        }
        // Полоска внизу: обновление — предупреждающая, иначе
        // прогресс достижений акцентом.
        if update_bar {
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(card.left() + 12.0, card.bottom() - 10.0),
                    Vec2::new(card.width() - 24.0, 4.5),
                ),
                radius::corner(2.25),
                self.theme.warning,
            );
        } else if let Some(pct) = achievements_pct {
            if pct > 0 {
                let bar = Rect::from_min_size(
                    Pos2::new(card.left() + 12.0, card.bottom() - 10.0),
                    Vec2::new(card.width() - 24.0, 4.5),
                );
                painter.rect_filled(bar, radius::corner(2.25), alpha(Color32::BLACK, 130));
                painter.rect_filled(
                    Rect::from_min_size(bar.min, Vec2::new(bar.width() * pct as f32 / 100.0, 4.5)),
                    radius::corner(2.25),
                    accent,
                );
            }
        }
        // Единый фокус: кольцо акцентом с гало поверх карточки;
        // упор в край добавляет пульс кольца.
        let ring_strength = if a > 0.5 {
            (a + self.edge_bump_pulse() * 0.35).clamp(0.0, 1.0)
        } else {
            a
        };
        focus_ring_strength(painter, card, r, self.theme, ring_strength);
        ui.interact(card, id, Sense::click())
    }
}
