//! Ряды библиотеки как на PS5: «Продолжить», «Избранное», затем
//! ряды по источникам. Пустые ряды скрываются. Чистая логика без UI,
//! покрыта тестами; навигация и отрисовка — в app.rs.

use crate::model::{Game, Source};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Continue,
    Favorites,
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
            RowKind::Continue => "continue",
            RowKind::Favorites => "favorites",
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
            RowKind::Continue,
            RowKind::Favorites,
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
            RowKind::Continue => "row_continue",
            RowKind::Favorites => "row_favorites",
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
    /// Индексы игр в Library.games, в порядке показа.
    pub indices: Vec<usize>,
}

/// Сколько игр максимум в ряду «Продолжить».
pub const CONTINUE_LIMIT: usize = 15;

/// Построить ряды. Порядок внутри рядов источников — как в библиотеке
/// (sort_console: недавно игравшиеся первыми), «Продолжить» — строго
/// по последнему запуску, «Избранное» — сначала недавние, затем по алфавиту.
pub fn build_rows(games: &[Game]) -> Vec<Row> {
    let mut rows = Vec::new();

    let mut continue_indices: Vec<usize> = games
        .iter()
        .enumerate()
        .filter(|(_, g)| g.last_played.is_some())
        .map(|(i, _)| i)
        .collect();
    continue_indices.sort_by(|&a, &b| {
        games[b]
            .last_played
            .cmp(&games[a].last_played)
            .then_with(|| {
                games[a]
                    .title
                    .to_lowercase()
                    .cmp(&games[b].title.to_lowercase())
            })
    });
    continue_indices.truncate(CONTINUE_LIMIT);
    if !continue_indices.is_empty() {
        rows.push(Row {
            kind: RowKind::Continue,
            indices: continue_indices,
        });
    }

    let favorites: Vec<usize> = games
        .iter()
        .enumerate()
        .filter(|(_, g)| g.favorite)
        .map(|(i, _)| i)
        .collect();
    if !favorites.is_empty() {
        rows.push(Row {
            kind: RowKind::Favorites,
            indices: favorites,
        });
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
            .filter(|(_, g)| sources.contains(&g.source))
            .map(|(i, _)| i)
            .collect();
        if !indices.is_empty() {
            rows.push(Row { kind, indices });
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

/// Поиск по названию: без учёта регистра, сначала совпадения с начала
/// названия, затем вхождения подстроки. Пустой запрос — все игры.
pub fn search_indices(games: &[Game], query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return (0..games.len()).collect();
    }
    let mut starts: Vec<usize> = Vec::new();
    let mut contains: Vec<usize> = Vec::new();
    for (i, game) in games.iter().enumerate() {
        let title = game.title.to_lowercase();
        if title.starts_with(&query) {
            starts.push(i);
        } else if title.contains(&query) {
            contains.push(i);
        }
    }
    starts.extend(contains);
    starts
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

    #[test]
    fn rows_hide_empty_and_order_continue_by_recency() {
        let games = library();
        let rows = build_rows(&games);
        let kinds: Vec<RowKind> = rows.iter().map(|r| r.kind).collect();
        // GOG и Xbox пусты — рядов нет.
        assert_eq!(
            kinds,
            vec![
                RowKind::Continue,
                RowKind::Favorites,
                RowKind::Steam,
                RowKind::Epic,
                RowKind::Local,
                RowKind::Browser
            ]
        );
        // Продолжить: Dota (500), Cyberpunk (300), Apex (100).
        assert_eq!(rows[0].indices, vec![1, 0, 3]);
        assert_eq!(rows[1].indices, vec![0]);
        // Steam-ряд включает не-Steam ярлык.
        assert_eq!(rows[2].indices, vec![0, 1, 2, 6]);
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
        let rows = build_rows(&games);
        assert_eq!(rows[0].kind, RowKind::Continue);
        assert_eq!(rows[0].indices.len(), CONTINUE_LIMIT);
        // Самая недавняя — первая.
        assert_eq!(rows[0].indices[0], CONTINUE_LIMIT + 4);
        // Поиск без учёта регистра работает и по кириллице.
        assert_eq!(search_indices(&games, "ИГРА 3"), vec![3]);
        assert!(build_rows(&[]).is_empty());
    }

    #[test]
    fn row_ids_round_trip() {
        for kind in [
            RowKind::Continue,
            RowKind::Favorites,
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
}
