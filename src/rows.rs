//! Ряды библиотеки как на PS5. Какие ряды видны и в каком
//! порядке — выбор пользователя (`Settings.library_rows`, список
//! id); по умолчанию только «Все игры» и «Избранное», остальное
//! (продолжить, умные, жанровые, по источникам, коллекции,
//! приложения) включается в настройках. Пустые включённые ряды
//! скрываются. Чистая логика без UI, покрыта тестами; навигация
//! и отрисовка — в app.rs.

#[cfg(test)]
use crate::model::now_unix;
use crate::model::{Collection, Game, Source};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    All,
    Continue,
    Favorites,
    Collection,
    Apps,
    Forgotten,
    AlmostDone,
    Backlog,
    Coop,
    Genre,
    Steam,
    Epic,
    Gog,
    Xbox,
    Local,
    Browser,
}

impl RowKind {
    /// Стабильный id ряда (запоминание между запусками).
    pub fn id(&self) -> &'static str {
        match self {
            RowKind::All => "all",
            RowKind::Continue => "continue",
            RowKind::Favorites => "favorites",
            RowKind::Collection => "collection",
            RowKind::Apps => "apps",
            RowKind::Forgotten => "forgotten",
            RowKind::AlmostDone => "almost_done",
            RowKind::Backlog => "backlog",
            RowKind::Coop => "coop",
            RowKind::Genre => "genre",
            RowKind::Steam => "steam",
            RowKind::Epic => "epic",
            RowKind::Gog => "gog",
            RowKind::Xbox => "xbox",
            RowKind::Local => "local",
            RowKind::Browser => "browser",
        }
    }

    pub fn from_id(id: &str) -> Option<RowKind> {
        [
            RowKind::All,
            RowKind::Continue,
            RowKind::Favorites,
            RowKind::Apps,
            RowKind::Forgotten,
            RowKind::AlmostDone,
            RowKind::Backlog,
            RowKind::Coop,
            RowKind::Steam,
            RowKind::Epic,
            RowKind::Gog,
            RowKind::Xbox,
            RowKind::Local,
            RowKind::Browser,
        ]
        .into_iter()
        .find(|kind| kind.id() == id)
    }

    /// Ключ перевода заголовка ряда (i18n).
    pub fn title_key(&self) -> &'static str {
        match self {
            RowKind::All => "row_all",
            RowKind::Continue => "row_continue",
            RowKind::Favorites => "row_favorites",
            RowKind::Collection => "row_collection",
            RowKind::Apps => "row_apps",
            RowKind::Forgotten => "row_forgotten",
            RowKind::AlmostDone => "row_almost_done",
            RowKind::Backlog => "row_backlog",
            RowKind::Coop => "row_coop",
            RowKind::Genre => "row_genre",
            RowKind::Steam => "row_steam",
            RowKind::Epic => "row_epic",
            RowKind::Gog => "row_gog",
            RowKind::Xbox => "row_xbox",
            RowKind::Local => "row_local",
            RowKind::Browser => "row_browser",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub kind: RowKind,
    /// Стабильный id конкретного ряда: у коллекций и жанров свой
    /// (`collection:<id>`, `genre:<имя>`), у встроенных — id вида.
    pub id: String,
    /// Своё название ряда (коллекция/жанр); `None` — заголовок
    /// берётся из i18n по kind.
    pub title: Option<String>,
    /// Индексы игр в Library.games, в порядке показа.
    pub indices: Vec<usize>,
}

impl Row {
    pub fn new(kind: RowKind, indices: Vec<usize>) -> Self {
        Self {
            id: kind.id().to_string(),
            kind,
            title: None,
            indices,
        }
    }

    pub fn custom(kind: RowKind, id: String, title: String, indices: Vec<usize>) -> Self {
        Self {
            kind,
            id,
            title: Some(title),
            indices,
        }
    }
}

/// Ряды по умолчанию (требование v0.6.3): только «Все игры» и
/// «Избранное». Никакого автоматического распределения, пока
/// пользователь сам не включит ряды в настройках. Старые профили
/// без поля `library_rows` получают ровно этот дефолт.
pub const DEFAULT_LIBRARY_ROWS: [&str; 2] = ["all", "favorites"];

pub fn default_library_rows() -> Vec<String> {
    DEFAULT_LIBRARY_ROWS
        .iter()
        .map(|id| id.to_string())
        .collect()
}

/// Встроенные ряды в каноническом порядке: так они идут в
/// настройках среди выключенных и так строятся до фильтрации.
/// Коллекции (`collection:<id>`) и жанры (`genre:<имя>`) —
/// динамические, в список не входят.
pub const BUILTIN_ROW_IDS: [&str; 14] = [
    "all",
    "favorites",
    "continue",
    "apps",
    "forgotten",
    "almost_done",
    "backlog",
    "coop",
    "steam",
    "epic",
    "gog",
    "xbox",
    "local",
    "browser",
];

/// Потолок списка включённых рядов: защита от раздутого файла
/// настроек, реальный максимум (встроенные + коллекции + жанры)
/// заметно ниже.
const MAX_LIBRARY_ROWS: usize = 64;

/// Привести список включённых рядов из файла к разумному виду:
/// дубли и мусор убрать, id жанров нормализовать к нижнему
/// регистру (так их строит сборка), порядок сохранить. Пустой
/// результат — fallback «Все игры»: библиотека без единого ряда
/// при непустой библиотеке недопустима.
pub fn sanitize_library_rows(rows: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in rows {
        let id = raw.trim();
        let normalized = if BUILTIN_ROW_IDS.contains(&id) {
            Some(id.to_string())
        } else if let Some(rest) = id.strip_prefix("collection:") {
            (!rest.is_empty()).then(|| id.to_string())
        } else if let Some(rest) = id.strip_prefix("genre:") {
            let genre = rest.trim().to_lowercase();
            (!genre.is_empty()).then(|| format!("genre:{genre}"))
        } else {
            None
        };
        if let Some(id) = normalized {
            if !out.contains(&id) {
                out.push(id);
            }
        }
        if out.len() >= MAX_LIBRARY_ROWS {
            break;
        }
    }
    if out.is_empty() {
        out.push("all".to_string());
    }
    out
}

/// Включить/выключить ряд. Включение добавляет ряд в конец
/// списка (порядок в настройках = порядок в библиотеке),
/// выключение убирает. `None` — выключить нельзя: это последний
/// включённый ряд, библиотека не должна остаться без рядов.
pub fn toggle_library_row(visible: &[String], id: &str) -> Option<Vec<String>> {
    if visible.iter().any(|row| row == id) {
        if visible.len() <= 1 {
            return None;
        }
        Some(visible.iter().filter(|row| *row != id).cloned().collect())
    } else {
        let mut next = visible.to_vec();
        next.push(id.to_string());
        Some(next)
    }
}

/// Сдвинуть включённый ряд вверх/вниз на одну позицию.
/// Выключенный ряд и края списка — без изменений.
pub fn move_library_row(visible: &[String], id: &str, delta: isize) -> Vec<String> {
    let mut next = visible.to_vec();
    if let Some(pos) = next.iter().position(|row| row == id) {
        let target = pos as isize + delta;
        if target >= 0 && (target as usize) < next.len() {
            next.swap(pos, target as usize);
        }
    }
    next
}

/// Ряд-кандидат для экрана настроек: все встроенные, все
/// коллекции и жанры, которые реально строятся, плюс ранее
/// включённые жанры, даже если сейчас они пусты/не в топе.
/// Новые коллекции по умолчанию выключены — в `visible` их нет.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowCandidate {
    pub id: String,
    pub kind: RowKind,
    /// Своё название (коллекция/жанр); `None` — i18n по kind.
    pub title: Option<String>,
    /// Сколько игр сейчас в ряду (0 — ряд пуст и в библиотеке скрыт).
    pub count: usize,
    pub enabled: bool,
}

/// Кандидаты в порядке экрана настроек: сначала включённые в
/// порядке библиотеки, затем выключенные в каноническом порядке
/// (встроенные, коллекции, жанры).
pub fn row_candidates(
    games: &[Game],
    collections: &[Collection],
    now: i64,
    visible: &[String],
) -> Vec<RowCandidate> {
    let built = build_all_rows(games, collections, now);
    let built_by_id = |id: &str| built.iter().find(|row| row.id == id);
    let mut candidates: Vec<RowCandidate> = Vec::new();
    let push = |candidate: RowCandidate, candidates: &mut Vec<RowCandidate>| {
        if !candidates.iter().any(|c| c.id == candidate.id) {
            candidates.push(candidate);
        }
    };
    // Включённые — в заданном пользователем порядке.
    for id in visible {
        if let Some(row) = built_by_id(id) {
            push(
                RowCandidate {
                    id: row.id.clone(),
                    kind: row.kind,
                    title: row.title.clone(),
                    count: row.indices.len(),
                    enabled: true,
                },
                &mut candidates,
            );
        } else if let Some(kind) = RowKind::from_id(id) {
            // Встроенный ряд сейчас пуст — кандидат с нулём.
            push(
                RowCandidate {
                    id: id.clone(),
                    kind,
                    title: None,
                    count: 0,
                    enabled: true,
                },
                &mut candidates,
            );
        } else if let Some(collection_id) = id.strip_prefix("collection:") {
            // Удалённую коллекцию не показываем: её id вычистит
            // rebuild_rows. Существующая, но пустая — с нулём.
            if let Some(collection) = collections.iter().find(|c| c.id == collection_id) {
                push(
                    RowCandidate {
                        id: id.clone(),
                        kind: RowKind::Collection,
                        title: Some(collection.name.clone()),
                        count: 0,
                        enabled: true,
                    },
                    &mut candidates,
                );
            }
        } else if let Some(genre) = id.strip_prefix("genre:") {
            // Включённый жанр вне топа/пустой: честный счётчик по
            // членству, название — из id (оригинальный регистр
            // жанра в id не хранится).
            let count = games
                .iter()
                .filter(|g| {
                    !g.is_app
                        && g.extra
                            .genres
                            .iter()
                            .any(|name| name.to_lowercase() == genre)
                })
                .count();
            push(
                RowCandidate {
                    id: id.clone(),
                    kind: RowKind::Genre,
                    title: Some(genre.to_string()),
                    count,
                    enabled: true,
                },
                &mut candidates,
            );
        }
    }
    // Выключенные: встроенные в каноническом порядке.
    for id in BUILTIN_ROW_IDS {
        if visible.iter().any(|row| row == id) {
            continue;
        }
        let kind = RowKind::from_id(id).expect("встроенный id");
        push(
            RowCandidate {
                id: id.to_string(),
                kind,
                title: None,
                count: built_by_id(id).map(|row| row.indices.len()).unwrap_or(0),
                enabled: false,
            },
            &mut candidates,
        );
    }
    // Выключенные коллекции — в порядке коллекций.
    for collection in collections {
        let id = format!("collection:{}", collection.id);
        if visible.contains(&id) {
            continue;
        }
        push(
            RowCandidate {
                count: built_by_id(&id).map(|row| row.indices.len()).unwrap_or(0),
                id,
                kind: RowKind::Collection,
                title: Some(collection.name.clone()),
                enabled: false,
            },
            &mut candidates,
        );
    }
    // Выключенные жанры — только те, что реально строятся (топ).
    for row in built.iter().filter(|row| row.kind == RowKind::Genre) {
        if visible.contains(&row.id) {
            continue;
        }
        push(
            RowCandidate {
                id: row.id.clone(),
                kind: RowKind::Genre,
                title: row.title.clone(),
                count: row.indices.len(),
                enabled: false,
            },
            &mut candidates,
        );
    }
    candidates
}

/// Категория Steam означает игру вдвоём на одном экране?
/// Категории приходят локализованными (appdetails l=russian),
/// поэтому матчим и английские, и русские формулировки.
pub fn is_coop_category(category: &str) -> bool {
    let lower = category.to_lowercase();
    [
        "co-op",
        "coop",
        "shared/split",
        "split screen",
        "shared screen",
        "кооперат",
        "совместн",
        "разделённый экран",
        "разделенный экран",
        "общий экран",
        "один экран",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

pub fn game_is_coop(game: &Game) -> bool {
    game.extra.categories.iter().any(|c| is_coop_category(c))
}

/// Все пользовательские теги библиотеки, по алфавиту.
pub fn all_tags(games: &[Game]) -> Vec<String> {
    let mut tags: Vec<String> = games.iter().flat_map(|g| g.tags.iter().cloned()).collect();
    tags.sort_by_key(|t| t.to_lowercase());
    tags.dedup_by(|a, b| a.to_lowercase() == b.to_lowercase());
    tags
}

/// Сколько игр максимум в ряду «Продолжить».
pub const CONTINUE_LIMIT: usize = 15;

/// Построить ряды с дефолтным набором («Все игры» + «Избранное»).
#[cfg(test)]
pub fn build_rows(games: &[Game]) -> Vec<Row> {
    build_rows_at(games, &[], now_unix(), &default_library_rows())
}

/// Ряды библиотеки по конфигу пользователя: только включённые
/// (`visible` — id в порядке показа), пустые включённые скрыты
/// (в т.ч. пустое «Избранное»: подсказка живёт в настройках
/// рядов, навигация и hero от пустого ряда не страдают).
/// Fallback: если при непустой библиотеке не осталось ни одного
/// ряда (все включённые пусты), показываем «Все игры», а если и
/// он пуст (в библиотеке только приложения) — «Приложения».
pub fn build_rows_at(
    games: &[Game],
    collections: &[Collection],
    now: i64,
    visible: &[String],
) -> Vec<Row> {
    let built = build_all_rows(games, collections, now);
    let mut rows: Vec<Row> = visible
        .iter()
        .filter_map(|id| built.iter().find(|row| &row.id == id).cloned())
        .collect();
    if rows.is_empty() && !games.is_empty() {
        if let Some(row) = built
            .iter()
            .find(|row| row.kind == RowKind::All)
            .or_else(|| built.iter().find(|row| row.kind == RowKind::Apps))
        {
            rows.push(row.clone());
        }
    }
    rows
}

/// Все непустые ряды в каноническом порядке, без фильтра по
/// конфигу: все игры, продолжить, избранное, свои коллекции,
/// закреплённые приложения, умные ряды (забытые / почти
/// пройдено / бэклог), вдвоём на одном экране, топ жанров,
/// затем ряды источников. Приложения (is_app) живут только в
/// своём ряду. Порядок внутри рядов источников — как в
/// библиотеке (sort_console: недавно игравшиеся первыми).
fn build_all_rows(games: &[Game], collections: &[Collection], now: i64) -> Vec<Row> {
    let mut rows = Vec::new();
    let alpha = |a: &usize, b: &usize| {
        games[*a]
            .title
            .to_lowercase()
            .cmp(&games[*b].title.to_lowercase())
    };

    // «Все игры»: недавно игравшиеся первыми, ни разу не
    // запускавшиеся — следом по алфавиту (AllSort::LastPlayed,
    // как сортировка экрана «Все игры»; сам экран-сетка остаётся
    // со своим дефолтом по алфавиту). Для горизонтального ряда
    // недавние важнее алфавита: актуальное — слева без листания.
    let all = all_games_indices_filtered(games, AllSort::LastPlayed, None, None, None);
    if !all.is_empty() {
        rows.push(Row::new(RowKind::All, all));
    }

    let mut continue_indices: Vec<usize> = games
        .iter()
        .enumerate()
        .filter(|(_, g)| !g.is_app && g.last_played.is_some())
        .map(|(i, _)| i)
        .collect();
    continue_indices.sort_by(|&a, &b| {
        games[b]
            .last_played
            .cmp(&games[a].last_played)
            .then_with(|| alpha(&a, &b))
    });
    continue_indices.truncate(CONTINUE_LIMIT);
    if !continue_indices.is_empty() {
        rows.push(Row::new(RowKind::Continue, continue_indices));
    }

    let favorites: Vec<usize> = games
        .iter()
        .enumerate()
        .filter(|(_, g)| !g.is_app && g.favorite)
        .map(|(i, _)| i)
        .collect();
    if !favorites.is_empty() {
        rows.push(Row::new(RowKind::Favorites, favorites));
    }

    // Свои коллекции: порядок игр — как добавляли; игра может
    // быть в нескольких коллекциях.
    for collection in collections {
        let indices: Vec<usize> = collection
            .game_ids
            .iter()
            .filter_map(|id| games.iter().position(|g| &g.id == id && !g.is_app))
            .collect();
        if !indices.is_empty() {
            rows.push(Row::custom(
                RowKind::Collection,
                format!("collection:{}", collection.id),
                collection.name.clone(),
                indices,
            ));
        }
    }

    let apps: Vec<usize> = games
        .iter()
        .enumerate()
        .filter(|(_, g)| g.is_app)
        .map(|(i, _)| i)
        .collect();
    if !apps.is_empty() {
        rows.push(Row::new(RowKind::Apps, apps));
    }

    // Умные ряды. «Забытые»: много часов, но давно не запускали.
    let mut forgotten: Vec<usize> = games
        .iter()
        .enumerate()
        .filter(|(_, g)| {
            !g.is_app
                && g.playtime_secs >= 10 * 3600
                && g.last_played
                    .map(|last| now - last >= 90 * 86_400)
                    .unwrap_or(false)
        })
        .map(|(i, _)| i)
        .collect();
    forgotten.sort_by(|&a, &b| {
        games[b]
            .playtime_secs
            .cmp(&games[a].playtime_secs)
            .then_with(|| alpha(&a, &b))
    });
    forgotten.truncate(15);
    if !forgotten.is_empty() {
        rows.push(Row::new(RowKind::Forgotten, forgotten));
    }

    // «Почти пройдено»: достижения строго выше 80% и не 100%.
    let mut almost: Vec<usize> = games
        .iter()
        .enumerate()
        .filter(|(_, g)| {
            !g.is_app
                && g.extra
                    .achievements_percent()
                    .map(|pct| pct > 80 && pct < 100)
                    .unwrap_or(false)
        })
        .map(|(i, _)| i)
        .collect();
    almost.sort_by(|&a, &b| {
        games[b]
            .extra
            .achievements_percent()
            .cmp(&games[a].extra.achievements_percent())
            .then_with(|| alpha(&a, &b))
    });
    if !almost.is_empty() {
        rows.push(Row::new(RowKind::AlmostDone, almost));
    }

    // «Бэклог»: ни разу не запускали (нет last_played и запусков).
    let mut backlog: Vec<usize> = games
        .iter()
        .enumerate()
        .filter(|(_, g)| !g.is_app && g.last_played.is_none() && g.launch_count == 0)
        .map(|(i, _)| i)
        .collect();
    backlog.sort_by(|&a, &b| alpha(&a, &b));
    backlog.truncate(30);
    if !backlog.is_empty() {
        rows.push(Row::new(RowKind::Backlog, backlog));
    }

    // «Вдвоём на одном экране» по категориям Steam.
    let coop: Vec<usize> = games
        .iter()
        .enumerate()
        .filter(|(_, g)| !g.is_app && game_is_coop(g))
        .map(|(i, _)| i)
        .collect();
    if !coop.is_empty() {
        rows.push(Row::new(RowKind::Coop, coop));
    }

    // Топ жанров: не больше двух рядов, жанр — от трёх игр,
    // ранжирование по суммарному времени в играх жанра.
    {
        use std::collections::HashMap;
        let mut by_genre: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, game) in games.iter().enumerate() {
            if game.is_app {
                continue;
            }
            for genre in &game.extra.genres {
                by_genre.entry(genre.clone()).or_default().push(i);
            }
        }
        let mut genres: Vec<(String, Vec<usize>, u64)> = by_genre
            .into_iter()
            .filter(|(_, indices)| indices.len() >= 3)
            .map(|(genre, mut indices)| {
                indices.sort_by(|&a, &b| {
                    games[b]
                        .playtime_secs
                        .cmp(&games[a].playtime_secs)
                        .then_with(|| alpha(&a, &b))
                });
                indices.truncate(15);
                let weight: u64 = indices.iter().map(|&i| games[i].playtime_secs).sum();
                (genre, indices, weight)
            })
            .collect();
        genres.sort_by(|a, b| {
            b.2.cmp(&a.2)
                .then_with(|| b.1.len().cmp(&a.1.len()))
                .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
        });
        for (genre, indices, _) in genres.into_iter().take(2) {
            rows.push(Row::custom(
                RowKind::Genre,
                format!("genre:{}", genre.to_lowercase()),
                genre,
                indices,
            ));
        }
    }

    for (kind, sources) in [
        (RowKind::Steam, &[Source::Steam, Source::SteamShortcut][..]),
        (RowKind::Epic, &[Source::Epic][..]),
        (RowKind::Gog, &[Source::Gog][..]),
        (RowKind::Xbox, &[Source::Xbox][..]),
        (RowKind::Local, &[Source::Local][..]),
        (RowKind::Browser, &[Source::Browser][..]),
    ] {
        let indices: Vec<usize> = games
            .iter()
            .enumerate()
            .filter(|(_, g)| !g.is_app && sources.contains(&g.source))
            .map(|(i, _)| i)
            .collect();
        if !indices.is_empty() {
            rows.push(Row::new(kind, indices));
        }
    }
    rows
}

/// Новая колонка при перемещении внутри ряда: шаг или прыжок
/// триггерами, без закольцовывания — у края фокус останавливается,
/// как на PS5. Пустой ряд — колонка 0.
pub fn moved_col(col: usize, delta: isize, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    (col as isize + delta).clamp(0, len as isize - 1) as usize
}

/// Запомненная колонка ряда при возврате в него: если ряд с тех пор
/// ужался (игры удалили), колонка прижимается к последнему элементу.
pub fn remembered_col(saved: Option<usize>, len: usize) -> usize {
    saved.unwrap_or(0).min(len.saturating_sub(1))
}

/// Нормализация для поиска: нижний регистр, ё→е, пунктуация —
/// в пробелы, повторные пробелы схлопываются.
pub fn normalize_search(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last_space = true;
    for ch in text.chars() {
        let ch = ch.to_lowercase().next().unwrap_or(ch);
        let ch = if ch == 'ё' { 'е' } else { ch };
        if ch.is_alphanumeric() {
            out.push(ch);
            last_space = false;
        } else if !last_space {
            out.push(' ');
            last_space = true;
        }
    }
    out.trim_end().to_string()
}

/// Транслитерация RU→EN (фонетическая): «дота» → "dota",
/// «ведьмак» → "vedmak". Щ/ю/я — диграфы, ъ/ь опускаются.
pub fn translit_ru_to_en(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        out.push_str(match ch {
            'а' => "a",
            'б' => "b",
            'в' => "v",
            'г' => "g",
            'д' => "d",
            'е' | 'э' => "e",
            'ж' => "zh",
            'з' => "z",
            'и' | 'й' => "i",
            'к' => "k",
            'л' => "l",
            'м' => "m",
            'н' => "n",
            'о' => "o",
            'п' => "p",
            'р' => "r",
            'с' => "s",
            'т' => "t",
            'у' => "u",
            'ф' => "f",
            'х' => "h",
            'ц' => "ts",
            'ч' => "ch",
            'ш' => "sh",
            'щ' => "shch",
            'ъ' | 'ь' => "",
            'ы' => "y",
            'ю' => "yu",
            'я' => "ya",
            other => {
                out.push(other);
                continue;
            }
        });
    }
    out
}

/// Транслитерация EN→RU (фонетическая, жадные диграфы):
/// "dota" → «дота», "shch" → «щ», "witcher" → «витчер».
pub fn translit_en_to_ru(text: &str) -> String {
    const DIGRAPHS: [(&str, char); 10] = [
        ("shch", 'щ'),
        ("zh", 'ж'),
        ("kh", 'х'),
        ("ts", 'ц'),
        ("ch", 'ч'),
        ("sh", 'ш'),
        ("yu", 'ю'),
        ("ya", 'я'),
        ("yo", 'е'),
        ("je", 'е'),
    ];
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let rest: String = chars[i..].iter().collect();
        if let Some((digraph, ru)) = DIGRAPHS.iter().find(|(d, _)| rest.starts_with(d)) {
            out.push(*ru);
            i += digraph.len();
            continue;
        }
        out.push(match chars[i] {
            'a' => 'а',
            'b' => 'б',
            'c' => 'к',
            'd' => 'д',
            'e' => 'е',
            'f' => 'ф',
            'g' => 'г',
            'h' => 'х',
            'i' => 'и',
            'j' => 'й',
            'k' => 'к',
            'l' => 'л',
            'm' => 'м',
            'n' => 'н',
            'o' => 'о',
            'p' => 'п',
            'q' => 'к',
            'r' => 'р',
            's' => 'с',
            't' => 'т',
            'u' => 'у',
            'v' => 'в',
            'w' => 'в',
            'x' => 'х',
            'y' => 'й',
            'z' => 'з',
            other => other,
        });
        i += 1;
    }
    out
}

/// Раскладка клавиатуры RU→EN: «вщеф» набрано вместо "dota"
/// на русской раскладке — и наоборот в layout_en_to_ru.
fn layout_convert(text: &str, ru_to_en: bool) -> String {
    const RU: &str = "йцукенгшщзхъфывапролджэячсмитьбю";
    const EN: &str = "qwertyuiop[]asdfghjkl;'zxcvbnm,.";
    let (from, to) = if ru_to_en { (RU, EN) } else { (EN, RU) };
    text.chars()
        .map(|ch| {
            from.chars()
                .position(|c| c == ch)
                .and_then(|i| to.chars().nth(i))
                .unwrap_or(ch)
        })
        .collect()
}

/// Все разумные прочтения запроса: оригинал, транслит в обе
/// стороны и обе раскладки, с замыканием (раскладка → транслит:
/// "ljnf" — «дота» на английской раскладке — даёт и "dota").
/// Дубли убираются.
pub fn search_variants(text: &str) -> Vec<String> {
    let base = normalize_search(text);
    let mut variants = vec![base];
    for _ in 0..2 {
        let mut next = variants.clone();
        for v in &variants {
            next.push(translit_ru_to_en(v));
            next.push(translit_en_to_ru(v));
            // Раскладка — только для слов от 3 букв: однобуквенный
            // запрос иначе матчится с чужими играми ("a" → «ф»).
            if v.chars().count() >= 3 {
                next.push(normalize_search(&layout_convert(v, true)));
                next.push(normalize_search(&layout_convert(v, false)));
            }
        }
        next.retain(|v| !v.is_empty());
        next.sort();
        next.dedup();
        if next == variants {
            break;
        }
        variants = next;
    }
    variants
}

/// Прочтения названия: оригинал и транслит, но НЕ раскладки —
/// иначе однобуквенный запрос матчится с чужими играми через
/// клавиатурные соответствия букв названия.
fn title_variants(title: &str) -> Vec<String> {
    let base = normalize_search(title);
    let mut variants = vec![
        base.clone(),
        translit_ru_to_en(&base),
        translit_en_to_ru(&base),
    ];
    variants.sort();
    variants.dedup();
    variants
}

/// Поиск по названию с транслитом и раскладками: «дота» находит
/// Dota 2, "dota" — «Доту», «ljrf» (не та раскладка) — тоже.
/// Ранжирование: совпадение с начала названия, затем с начала
/// слова, затем вхождение подстроки. Пустой запрос — все игры.
pub fn search_indices(games: &[Game], query: &str) -> Vec<usize> {
    let query_variants = search_variants(query);
    if query_variants.is_empty() {
        return (0..games.len()).collect();
    }
    let mut prefix: Vec<usize> = Vec::new();
    let mut word_prefix: Vec<usize> = Vec::new();
    let mut contains: Vec<usize> = Vec::new();
    for (i, game) in games.iter().enumerate() {
        let title_variants = title_variants(&game.title);
        let mut rank = None;
        for q in &query_variants {
            for title in &title_variants {
                let r = if title.starts_with(q.as_str()) {
                    Some(0)
                } else if title.split(' ').any(|word| word.starts_with(q.as_str())) {
                    Some(1)
                } else if title.contains(q.as_str()) {
                    Some(2)
                } else {
                    None
                };
                if r.is_some() && (rank.is_none() || r < rank) {
                    rank = r;
                }
            }
            if rank == Some(0) {
                break;
            }
        }
        match rank {
            Some(0) => prefix.push(i),
            Some(1) => word_prefix.push(i),
            Some(_) => contains.push(i),
            None => {}
        }
    }
    prefix.extend(word_prefix);
    prefix.extend(contains);
    prefix
}

/// Сортировка экрана «Все игры».
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AllSort {
    #[default]
    Alpha,
    Playtime,
    LastPlayed,
    Size,
}

impl AllSort {
    pub const ALL: [AllSort; 4] = [
        AllSort::Alpha,
        AllSort::Playtime,
        AllSort::LastPlayed,
        AllSort::Size,
    ];

    pub fn title_key(self) -> &'static str {
        match self {
            AllSort::Alpha => "sort_alpha",
            AllSort::Playtime => "sort_playtime",
            AllSort::LastPlayed => "sort_last_played",
            AllSort::Size => "sort_size",
        }
    }

    pub fn next(self) -> AllSort {
        let i = Self::ALL.iter().position(|s| *s == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

/// Индексы «Всех игр»: фильтр по источнику (`None` — все,
/// Steam включает ярлыки) + сортировка. Алфавит — без учёта
/// регистра и с ё=е; остальные — по убыванию, ничьи по алфавиту.
#[cfg(test)]
pub fn all_games_indices(games: &[Game], sort: AllSort, source: Option<Source>) -> Vec<usize> {
    all_games_indices_filtered(games, sort, source, None, None)
}

/// «Все игры» с фильтрами коллекции и тега поверх источника.
/// Приложения (is_app) в «Все игры» не попадают — у них свой ряд.
pub fn all_games_indices_filtered(
    games: &[Game],
    sort: AllSort,
    source: Option<Source>,
    collection: Option<&Collection>,
    tag: Option<&str>,
) -> Vec<usize> {
    let mut indices: Vec<usize> = games
        .iter()
        .enumerate()
        .filter(|(_, g)| !g.is_app)
        .filter(|(_, g)| {
            collection
                .map(|c| c.game_ids.iter().any(|id| id == &g.id))
                .unwrap_or(true)
        })
        .filter(|(_, g)| {
            tag.map(|want| {
                g.tags
                    .iter()
                    .any(|t| t.to_lowercase() == want.to_lowercase())
            })
            .unwrap_or(true)
        })
        .filter(|(_, g)| match &source {
            None => true,
            Some(Source::Steam) => matches!(g.source, Source::Steam | Source::SteamShortcut),
            Some(want) => &g.source == want,
        })
        .map(|(i, _)| i)
        .collect();
    let alpha = |a: &usize, b: &usize| {
        normalize_search(&games[*a].title).cmp(&normalize_search(&games[*b].title))
    };
    match sort {
        AllSort::Alpha => indices.sort_by(alpha),
        AllSort::Playtime => indices.sort_by(|a, b| {
            games[*b]
                .playtime_secs
                .cmp(&games[*a].playtime_secs)
                .then_with(|| alpha(a, b))
        }),
        AllSort::LastPlayed => indices.sort_by(|a, b| {
            games[*b]
                .last_played
                .cmp(&games[*a].last_played)
                .then_with(|| alpha(a, b))
        }),
        AllSort::Size => indices.sort_by(|a, b| {
            games[*b]
                .size_on_disk
                .unwrap_or(0)
                .cmp(&games[*a].size_on_disk.unwrap_or(0))
                .then_with(|| alpha(a, b))
        }),
    }
    indices
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn library() -> Vec<Game> {
        let mut cyber = Game::steam(1091500, "Cyberpunk 2077".into());
        cyber.last_played = Some(300);
        cyber.favorite = true;
        let mut dota = Game::steam(570, "Dota 2".into());
        dota.last_played = Some(500);
        let hades = Game::steam(1145350, "Hades II".into());
        let mut local = Game::local(PathBuf::from("/games/apex.exe"));
        local.title = "Apex Ridge".into();
        local.last_played = Some(100);
        let browser = Game::browser("https://krunker.io/".into(), Some("Krunker".into()));
        let epic = Game::imported(Source::Epic, "fortnite", "Fortnite".into());
        let shortcut = Game::imported(Source::SteamShortcut, "42", "Emulator".into());
        vec![cyber, dota, hades, local, browser, epic, shortcut]
    }

    fn ids(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|r| r.id.as_str()).collect()
    }

    #[test]
    fn default_rows_are_all_and_favorites_only() {
        let games = library();
        // Дефолт v0.6.3: только «Все игры» и «Избранное», без
        // автоматического распределения по источникам/умным рядам.
        let rows = build_rows(&games);
        assert_eq!(ids(&rows), vec!["all", "favorites"]);
        // «Все игры»: недавно игравшиеся первыми (Dota 500,
        // Cyberpunk 300, Apex 100), не запускавшиеся — по алфавиту.
        assert_eq!(rows[0].indices, vec![1, 0, 3, 6, 5, 2, 4]);
        assert_eq!(rows[1].indices, vec![0]);
    }

    #[test]
    fn enabled_rows_follow_config_order_and_hide_empty() {
        let games = library();
        // Порядок конфига = порядок в библиотеке, пустые (GOG,
        // Xbox) скрыты даже будучи включёнными.
        let visible: Vec<String> = [
            "browser",
            "continue",
            "gog",
            "favorites",
            "backlog",
            "steam",
            "xbox",
            "epic",
            "local",
        ]
        .iter()
        .map(|id| id.to_string())
        .collect();
        let rows = build_rows_at(&games, &[], 0, &visible);
        assert_eq!(
            ids(&rows),
            vec![
                "browser",
                "continue",
                "favorites",
                "backlog",
                "steam",
                "epic",
                "local"
            ]
        );
        // Продолжить: Dota (500), Cyberpunk (300), Apex (100).
        assert_eq!(rows[1].indices, vec![1, 0, 3]);
        // Steam-ряд включает не-Steam ярлык.
        assert_eq!(rows[4].indices, vec![0, 1, 2, 6]);
    }

    #[test]
    fn empty_favorites_hidden_and_fallback_keeps_a_row() {
        let mut games = library();
        games[0].favorite = false;
        // Пустое включённое «Избранное» скрыто, остаётся один ряд.
        let rows = build_rows(&games);
        assert_eq!(ids(&rows), vec!["all"]);
        // Включено только пустое избранное — fallback «Все игры»,
        // библиотека без рядов не остаётся.
        let rows = build_rows_at(&games, &[], 0, &["favorites".to_string()]);
        assert_eq!(ids(&rows), vec!["all"]);
        // В библиотеке только приложения: «Все игры» пуст,
        // fallback — ряд приложений.
        let mut app = Game::local(PathBuf::from("/apps/discord.exe"));
        app.title = "Discord".into();
        app.is_app = true;
        let rows = build_rows(&[app]);
        assert_eq!(ids(&rows), vec!["apps"]);
        // Совсем пустая библиотека — рядов нет.
        assert!(build_rows(&[]).is_empty());
    }

    #[test]
    fn sanitize_toggle_and_move_library_rows() {
        // Дубли/мусор убраны, жанр нормализован, порядок сохранён.
        assert_eq!(
            sanitize_library_rows(vec![
                " steam ".into(),
                "steam".into(),
                "мусор".into(),
                "genre:RPG".into(),
                "collection:".into(),
                "collection:c1".into(),
                "genre:".into(),
            ]),
            vec!["steam", "genre:rpg", "collection:c1"]
        );
        // Пустой/полностью мусорный список — fallback «Все игры».
        assert_eq!(sanitize_library_rows(vec![]), vec!["all"]);
        assert_eq!(sanitize_library_rows(vec!["нет".into()]), vec!["all"]);
        // Toggle: включение — в конец, последний ряд не выключить.
        let visible = default_library_rows();
        assert_eq!(
            toggle_library_row(&visible, "steam").unwrap(),
            vec!["all", "favorites", "steam"]
        );
        assert_eq!(
            toggle_library_row(&visible, "all").unwrap(),
            vec!["favorites"]
        );
        assert_eq!(toggle_library_row(&["all".to_string()], "all"), None);
        // Move: своп с соседом, края и выключенные — без изменений.
        let visible: Vec<String> = ["all", "favorites", "steam"]
            .iter()
            .map(|id| id.to_string())
            .collect();
        assert_eq!(move_library_row(&visible, "steam", -1)[1], "steam");
        assert_eq!(move_library_row(&visible, "all", -1), visible);
        assert_eq!(move_library_row(&visible, "epic", 1), visible);
    }

    #[test]
    fn search_is_case_insensitive_and_prefers_prefix() {
        let games = library();
        assert_eq!(search_indices(&games, "cyber"), vec![0]);
        assert_eq!(search_indices(&games, "A"), vec![3, 1, 2, 6]);
        assert!(search_indices(&games, "zzz").is_empty());
        assert_eq!(search_indices(&games, "  ").len(), games.len());
    }

    #[test]
    fn navigation_clamps_at_edges_without_wrapping() {
        // Шаг внутри ряда и прыжок триггерами (±5).
        assert_eq!(moved_col(0, 1, 10), 1);
        assert_eq!(moved_col(0, -1, 10), 0);
        assert_eq!(moved_col(9, 1, 10), 9);
        assert_eq!(moved_col(3, 5, 10), 8);
        assert_eq!(moved_col(8, 5, 10), 9);
        assert_eq!(moved_col(2, -5, 10), 0);
        // Один элемент и пустой ряд не паникуют.
        assert_eq!(moved_col(0, 1, 1), 0);
        assert_eq!(moved_col(0, 1, 0), 0);
        // Запомненная колонка прижимается, если ряд ужался.
        assert_eq!(remembered_col(Some(7), 10), 7);
        assert_eq!(remembered_col(Some(7), 3), 2);
        assert_eq!(remembered_col(None, 3), 0);
        assert_eq!(remembered_col(Some(7), 0), 0);
    }

    #[test]
    fn continue_row_is_capped_and_search_handles_cyrillic() {
        let mut games = Vec::new();
        for i in 0..(CONTINUE_LIMIT + 5) {
            let mut game = Game::steam(1000 + i as u32, format!("Игра {i}"));
            game.last_played = Some(i as i64);
            games.push(game);
        }
        let rows = build_rows_at(&games, &[], 0, &["continue".to_string()]);
        assert_eq!(rows[0].kind, RowKind::Continue);
        assert_eq!(rows[0].indices.len(), CONTINUE_LIMIT);
        // Самая недавняя — первая.
        assert_eq!(rows[0].indices[0], CONTINUE_LIMIT + 4);
        // Поиск без учёта регистра работает и по кириллице.
        assert_eq!(search_indices(&games, "ИГРА 3"), vec![3]);
        assert!(build_rows(&[]).is_empty());
    }

    #[test]
    fn search_translit_and_layout_both_ways() {
        let games = library();
        // RU-запрос находит EN-название и наоборот.
        assert_eq!(search_indices(&games, "дота"), vec![1]);
        assert_eq!(search_indices(&games, "киберпанк"), Vec::<usize>::new());
        assert_eq!(search_indices(&games, "cyber"), vec![0]);
        // Не та раскладка: "ljnf" — «дота» на английской
        // клавиатуре, «вщеф» — dota на русской.
        assert_eq!(search_indices(&games, "ljnf"), vec![1]);
        assert_eq!(search_indices(&games, "вщеф"), vec![1]);
        let ru_games = vec![Game::steam(1, "Ведьмак 3".into())];
        assert_eq!(search_indices(&ru_games, "vedmak"), vec![0]);
        assert_eq!(search_indices(&ru_games, "ведьмак"), vec![0]);
        assert_eq!(translit_ru_to_en("щука"), "shchuka");
        assert_eq!(translit_en_to_ru("shchuka"), "щука");
    }

    #[test]
    fn all_games_sort_and_filter() {
        let mut games = library();
        games[0].playtime_secs = 100;
        games[1].playtime_secs = 900;
        games[0].size_on_disk = Some(50);
        games[2].size_on_disk = Some(900);
        let alpha = all_games_indices(&games, AllSort::Alpha, None);
        assert_eq!(games[alpha[0]].title, "Apex Ridge");
        let by_time = all_games_indices(&games, AllSort::Playtime, None);
        assert_eq!(by_time[0], 1);
        let by_size = all_games_indices(&games, AllSort::Size, None);
        assert_eq!(by_size[0], 2);
        let steam = all_games_indices(&games, AllSort::Alpha, Some(Source::Steam));
        assert_eq!(steam.len(), 4); // 3 Steam + ярлык
        let local = all_games_indices(&games, AllSort::Alpha, Some(Source::Local));
        assert_eq!(local, vec![3]);
        assert_eq!(AllSort::Alpha.next(), AllSort::Playtime);
    }

    #[test]
    fn row_ids_round_trip() {
        for kind in [
            RowKind::All,
            RowKind::Continue,
            RowKind::Favorites,
            RowKind::Apps,
            RowKind::Forgotten,
            RowKind::AlmostDone,
            RowKind::Backlog,
            RowKind::Coop,
            RowKind::Steam,
            RowKind::Epic,
            RowKind::Gog,
            RowKind::Xbox,
            RowKind::Local,
            RowKind::Browser,
        ] {
            assert_eq!(RowKind::from_id(kind.id()), Some(kind));
        }
        assert_eq!(RowKind::from_id("нет"), None);
    }

    #[test]
    fn smart_rows_collections_apps_coop_and_genres() {
        let now = 1_800_000_000i64;
        let mut forgotten = Game::steam(1, "Forgotten".into());
        forgotten.playtime_secs = 50 * 3600;
        forgotten.last_played = Some(now - 200 * 86_400);
        forgotten.extra.genres = vec!["RPG".into()];
        let mut almost = Game::steam(2, "Almost".into());
        almost.last_played = Some(now - 86_400);
        almost.extra.achievements_unlocked = Some(9);
        almost.extra.achievements_total = Some(10);
        almost.extra.genres = vec!["RPG".into()];
        almost.extra.categories = vec!["Shared/Split Screen Co-op".into()];
        let mut backlog = Game::steam(3, "Backlog".into());
        backlog.extra.genres = vec!["RPG".into()];
        let mut app = Game::local(PathBuf::from("/apps/discord.exe"));
        app.title = "Discord".into();
        app.is_app = true;
        let games = vec![forgotten, almost, backlog, app];
        let collections = vec![Collection {
            id: "c1".into(),
            name: "Вечером".into(),
            game_ids: vec!["steam:2".into(), "steam:1".into()],
        }];
        // Коллекция по умолчанию выключена: в дефолтных рядах её нет.
        let default_rows = build_rows_at(&games, &collections, now, &default_library_rows());
        assert!(default_rows.iter().all(|r| r.id != "collection:c1"));
        // Включённые явно — все умные/коллекция/приложения/жанр.
        let visible: Vec<String> = [
            "collection:c1",
            "apps",
            "forgotten",
            "almost_done",
            "backlog",
            "coop",
            "genre:rpg",
            "local",
        ]
        .iter()
        .map(|id| id.to_string())
        .collect();
        let rows = build_rows_at(&games, &collections, now, &visible);
        let by_id = |id: &str| rows.iter().find(|r| r.id == id).map(|r| r.indices.clone());
        assert_eq!(by_id("collection:c1"), Some(vec![1, 0]));
        assert_eq!(by_id("apps"), Some(vec![3]));
        assert_eq!(by_id("forgotten"), Some(vec![0]));
        assert_eq!(by_id("almost_done"), Some(vec![1]));
        assert_eq!(by_id("backlog"), Some(vec![2]));
        assert_eq!(by_id("coop"), Some(vec![1]));
        assert_eq!(by_id("genre:rpg").map(|v| v.len()), Some(3));
        // Приложение не попадает в «Все игры» и локальный ряд.
        assert!(!all_games_indices(&games, AllSort::Alpha, None).contains(&3));
        assert!(by_id("local").is_none());
        // Фильтры коллекции/тега.
        let mut tagged = games.clone();
        tagged[0].tags = vec!["кооп".into()];
        assert_eq!(
            all_games_indices_filtered(&tagged, AllSort::Alpha, None, None, Some("Кооп")),
            vec![0]
        );
        assert_eq!(
            all_games_indices_filtered(&games, AllSort::Alpha, None, Some(&collections[0]), None)
                .len(),
            2
        );
        assert!(is_coop_category("Кооператив"));
        assert!(!is_coop_category("Single-player"));
    }

    #[test]
    fn candidates_enabled_first_then_disabled_canonical() {
        let games = library();
        let collections = vec![Collection {
            id: "c1".into(),
            name: "Вечером".into(),
            game_ids: vec!["steam:570".into()],
        }];
        // Включены избранное + жанр, которого сейчас нет:
        // жанр остаётся кандидатом с нулём, коллекция выключена
        // по умолчанию, встроенные — все, даже пустые (GOG).
        let visible: Vec<String> = ["favorites", "genre:стратегия"]
            .iter()
            .map(|id| id.to_string())
            .collect();
        let candidates = row_candidates(&games, &collections, 0, &visible);
        assert_eq!(candidates[0].id, "favorites");
        assert!(candidates[0].enabled && candidates[0].count == 1);
        assert_eq!(candidates[1].id, "genre:стратегия");
        assert!(candidates[1].enabled && candidates[1].count == 0);
        assert_eq!(candidates[2].id, "all");
        assert!(!candidates[2].enabled);
        let collection = candidates
            .iter()
            .find(|c| c.id == "collection:c1")
            .expect("коллекция в кандидатах");
        assert!(!collection.enabled && collection.count == 1);
        assert_eq!(collection.title.as_deref(), Some("Вечером"));
        let gog = candidates.iter().find(|c| c.id == "gog").unwrap();
        assert!(!gog.enabled && gog.count == 0);
        // Удалённая коллекция в кандидаты не попадает.
        let visible = vec!["collection:gone".to_string(), "all".to_string()];
        let candidates = row_candidates(&games, &collections, 0, &visible);
        assert!(candidates.iter().all(|c| c.id != "collection:gone"));
    }
}
