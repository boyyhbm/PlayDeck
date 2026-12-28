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
            let mut parts = vec![format!("Steam: {}", self.lib.counts().steam)];
            if self.lib.counts().epic > 0 {
                parts.push(format!("Epic: {}", self.lib.counts().epic));
            }
            if self.lib.counts().gog > 0 {
                parts.push(format!("GOG: {}", self.lib.counts().gog));
            }
            if self.lib.counts().xbox > 0 {
                parts.push(format!("Xbox: {}", self.lib.counts().xbox));
            }
            parts.push(format!(
                "{}: {}",
                self.t("row_local"),
                self.lib.counts().local
            ));
            parts.push(format!(
                "{}: {}",
                self.t("row_browser"),
                self.lib.counts().browser
            ));
            let summary = parts.join("  ·  ");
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
        if self.row_focus + 1 < self.rows.len() {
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
        // Приоритет последнего ввода явный: ховер выбирает только
        // когда последний ввод — мышь и она реально двигалась.
        let hover_select_allowed = self.mouse_moved
            && self.last_input_kind == InputKind::Mouse
            && self.last_pad_nav.elapsed() > Duration::from_millis(600);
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
                    Pos2::new(left - 16.0, block_y),
                    Vec2::new(title_w + counter_w + 48.0, 32.0),
                ),
                self.theme,
                if focused_row { 150 } else { 105 },
            );
            // Акцентная риска у фокусного ряда.
            if focused_row {
                clip.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(left - 16.0, block_y + 7.0),
                        Vec2::new(4.0, 20.0),
                    ),
                    radius::corner(2.0),
                    accent,
                );
            }
            clip.text(
                Pos2::new(left, block_y + 16.0),
                Align2::LEFT_CENTER,
                title_text,
                extrabold(title_size),
                alpha(self.theme.ink, if focused_row { 255 } else { 185 }),
            );
            if let Some(counter) = counter {
                let pill = Rect::from_min_size(
                    Pos2::new(left + title_w + 16.0, block_y + 1.0),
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
                    Pos2::new(x - (w - card_w) / 2.0, cards_y - a * 6.0) + bump,
                    Vec2::new(w, h),
                );
                self.draw_card(
                    ui,
                    &clip,
                    card,
                    game_idx,
                    a,
                    accent,
                    hover_select_allowed,
                    row_idx,
                );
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
        // Градиент полосами с округлёнными только крайними:
        // силуэт карточки круглый, как у настоящей обложки.
        const BANDS: usize = 7;
        for step in 0..BANDS {
            let f = step as f32 / (BANDS - 1) as f32;
            let c = mix(glow, deep, f.powf(1.15));
            let y0 = card.top() + card.height() * step as f32 / BANDS as f32;
            let y1 = card.top() + card.height() * (step + 1) as f32 / BANDS as f32 + 1.0;
            let corners = CornerRadius {
                nw: if step == 0 { r as u8 } else { 0 },
                ne: if step == 0 { r as u8 } else { 0 },
                sw: if step == BANDS - 1 { r as u8 } else { 0 },
                se: if step == BANDS - 1 { r as u8 } else { 0 },
            };
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(card.left(), y0), Pos2::new(card.right(), y1)),
                corners,
                c,
            );
        }
        // Паттерн внутри рамки: не выходит за скругления углов.
        let inner = card.shrink(r * 0.55);
        let clipped = painter.with_clip_rect(inner);
        match pattern {
            0 => {
                // Диагональные полосы.
                let stripe = alpha(acc, 42);
                let mut offset = -card.height();
                while offset < card.width() {
                    clipped.line_segment(
                        [
                            Pos2::new(card.left() + offset, card.bottom()),
                            Pos2::new(card.left() + offset + card.height() * 0.6, card.top()),
                        ],
                        Stroke::new(card.width() * 0.07, stripe),
                    );
                    offset += card.width() * 0.30;
                }
            }
            1 => {
                // Концентрические дуги из верхнего угла.
                for i in 1..=5 {
                    clipped.circle_stroke(
                        Pos2::new(card.right(), card.top()),
                        card.width() * 0.32 * i as f32,
                        Stroke::new(2.0_f32, alpha(acc, 66)),
                    );
                }
            }
            2 => {
                // Сетка точек.
                let step = card.width() / 6.0;
                let mut y = card.top() + step * 0.7;
                while y < card.bottom() - step * 0.4 {
                    let mut x = card.left() + step * 0.7;
                    while x < card.right() - step * 0.4 {
                        clipped.circle_filled(Pos2::new(x, y), 2.6, alpha(acc, 74));
                        x += step;
                    }
                    y += step;
                }
            }
            3 => {
                // Диагональный раскол: тёмная половина + акцентная грань.
                let mut mesh = egui::epaint::Mesh::default();
                for (pos, color) in [
                    (inner.left_bottom(), alpha(deep, 150)),
                    (inner.right_top(), alpha(deep, 150)),
                    (inner.right_bottom(), alpha(deep, 150)),
                ] {
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos,
                        uv: Pos2::ZERO,
                        color,
                    });
                }
                mesh.indices.extend_from_slice(&[0, 1, 2]);
                clipped.add(Shape::mesh(mesh));
                clipped.line_segment(
                    [inner.left_bottom(), inner.right_top()],
                    Stroke::new(2.5_f32, alpha(acc, 190)),
                );
            }
            _ => {
                // Горизонтальные «полки» разной длины.
                for i in 0..6 {
                    let y = card.top() + card.height() * (0.10 + i as f32 * 0.13);
                    let w = card.width() * (0.34 + ((hash >> (i * 3)) % 5) as f32 * 0.11);
                    clipped.rect_filled(
                        Rect::from_min_size(
                            Pos2::new(card.left() + card.width() * 0.09, y),
                            Vec2::new(w, 3.0),
                        ),
                        radius::corner(1.5),
                        alpha(acc, 84),
                    );
                }
            }
        }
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
    #[allow(clippy::too_many_arguments)]
    pub(in crate::app) fn draw_card(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        card: Rect,
        game_idx: usize,
        a: f32,
        accent: Color32,
        hover_select_allowed: bool,
        row_idx: usize,
    ) {
        let r = radius::CARD + a * 2.0;
        // Глубина: мягкая тень, у фокусной глубже.
        soft_shadow(painter, card, r, self.theme, 0.75 + a * 0.65);
        let dim = (208.0 + 47.0 * a) as u8;
        // Без клона всей игры на карточку: только нужные поля.
        let (game_id, cover, source, favorite, update_bar, achievements_pct) = {
            let game = &self.lib.library().games[game_idx];
            (
                game.id.clone(),
                game.cover.clone(),
                game.source.clone(),
                game.favorite,
                game.extra.update_bytes.is_some() || game.extra.install_incomplete,
                game.extra.achievements_percent(),
            )
        };
        let tex = self.texture_for(&game_id, cover.as_ref());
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
            None if self.art.is_cover_pending(&game_id) || self.scan.is_pending() => {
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
        let resp = ui.interact(
            card,
            egui::Id::new(("card", row_idx, game_idx)),
            Sense::click(),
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
                self.launch_selected();
            } else if was_selected {
                // Клик по выбранной карточке — экран игры.
                self.open_game_screen();
            }
        }
        if resp.hovered()
            && hover_select_allowed
            && (self.selected != game_idx || self.row_focus != row_idx)
        {
            self.row_focus = row_idx;
            self.set_selected(game_idx);
            self.focus_zone = FocusZone::Library;
        }
    }
}
