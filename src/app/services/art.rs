//! Сервис арта: текстуры обложек и фонов, их загрузка и кэш.
//!
//! Владеет текстурами в VRAM и очередями фоновой работы (скачивание
//! обложек, декодирование, hero-арт и скриншоты, иконки из exe).
//! Сама работа ставится в общий пул задач с приоритетами и
//! дедупликацией по ключу; результаты приходят событиями из `poll()`.
//!
//! Поколение (`generation`) защищает от чужих результатов при смене
//! профиля: задачи прошлого профиля отменяются, а успевшие
//! завершиться результаты с другим поколением отбрасываются.

use crate::backdrop::{self, BackdropData};
use crate::exe_icon;
use crate::images::{decode_downscaled, COVER_MAX};
use crate::model::Library;
#[cfg(windows)]
use crate::model::Source;
use crate::steam;
use crate::tasks::{Priority, TaskFailure, TaskKind, TaskPool};
use eframe::egui::{self, TextureHandle};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Загруженный фон одной игры: кадры-текстуры + описание и жанры.
pub(crate) struct LoadedBackdrop {
    /// Все кадры (hero + скриншоты) или только hero соседа.
    pub full: bool,
    pub frames: Vec<TextureHandle>,
    /// Размытые копии кадров (предобработка) под оверлеями.
    pub blurred: Vec<TextureHandle>,
    /// Средняя яркость каждого кадра — адаптивное затемнение.
    pub brightness: Vec<f32>,
    pub description: Option<String>,
    pub genres: Vec<String>,
}

/// Pending-набор с токенами: completion-колбэк задачи снимает
/// только свою запись. Без токена старый колбэк (отмена +
/// повторная постановка той же игры) снёс бы pending новой
/// задачи, и UI решил бы, что арт уже не грузится.
type PendingSet = Arc<Mutex<HashMap<String, u64>>>;

fn pending_contains(set: &PendingSet, game_id: &str) -> bool {
    set.lock().map(|m| m.contains_key(game_id)).unwrap_or(false)
}

fn pending_insert(set: &PendingSet, game_id: &str, token: u64) {
    if let Ok(mut map) = set.lock() {
        map.insert(game_id.to_string(), token);
    }
}

fn pending_remove_token(set: &PendingSet, game_id: &str, token: u64) {
    if let Ok(mut map) = set.lock() {
        if map.get(game_id) == Some(&token) {
            map.remove(game_id);
        }
    }
}

fn pending_ids(set: &PendingSet) -> Vec<String> {
    set.lock()
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default()
}

fn pending_remove(set: &PendingSet, game_id: &str) {
    if let Ok(mut map) = set.lock() {
        map.remove(game_id);
    }
}

fn pending_clear(set: &PendingSet) {
    if let Ok(mut map) = set.lock() {
        map.clear();
    }
}

/// Результат фоновой арт-задачи для приложения.
pub(crate) enum ArtEvent {
    CoverDownloaded {
        game_id: String,
        path: Option<PathBuf>,
    },
    CoverDecoded {
        game_id: String,
        image: Option<egui::ColorImage>,
    },
    BackdropLoaded {
        game_id: String,
        data: BackdropData,
        full: bool,
    },
    // На не-Windows иконки из exe не извлекаются, вариант не строится.
    #[cfg_attr(not(windows), allow(dead_code))]
    IconReady {
        game_id: String,
        path: Option<PathBuf>,
    },
}

pub(crate) struct ArtService {
    textures: HashMap<String, TextureHandle>,
    backdrops: HashMap<String, LoadedBackdrop>,
    /// Порядок загрузки фонов для LRU: держим последние 6,
    /// а не только ±1 — листание туда-обратно не пере­декодирует.
    backdrop_order: VecDeque<String>,
    /// Негативный кэш фона: Steam не отдал арт — не дёргать
    /// сеть каждый кадр, повтор через TTL.
    backdrop_failed: Arc<Mutex<HashMap<String, Instant>>>,
    /// Негативный кэш скачивания обложек (тот же TTL).
    cover_failed: Arc<Mutex<HashMap<String, Instant>>>,
    decode_failed: HashSet<String>,
    /// Игры, для которых задача уже в очереди/работе (по видам).
    /// Сбрасываются в completion-колбэках пула (паника/отмена/
    /// shutdown тоже), а не по событиям poll.
    download_pending: PendingSet,
    decode_pending: PendingSet,
    backdrop_pending: PendingSet,
    icon_pending: PendingSet,
    next_pending_token: u64,
    generation: u64,
    tx: Sender<(u64, ArtEvent)>,
    rx: Receiver<(u64, ArtEvent)>,
}

impl ArtService {
    pub(crate) fn new() -> Self {
        let (tx, rx) = channel();
        Self {
            textures: HashMap::new(),
            backdrops: HashMap::new(),
            backdrop_order: VecDeque::new(),
            backdrop_failed: Arc::new(Mutex::new(HashMap::new())),
            cover_failed: Arc::new(Mutex::new(HashMap::new())),
            decode_failed: HashSet::new(),
            download_pending: Arc::new(Mutex::new(HashMap::new())),
            decode_pending: Arc::new(Mutex::new(HashMap::new())),
            backdrop_pending: Arc::new(Mutex::new(HashMap::new())),
            icon_pending: Arc::new(Mutex::new(HashMap::new())),
            next_pending_token: 1,
            generation: 0,
            tx,
            rx,
        }
    }

    // --- Доступ к текстурам ---------------------------------------------

    pub(crate) fn texture(&self, game_id: &str) -> Option<TextureHandle> {
        self.textures.get(game_id).cloned()
    }

    pub(crate) fn backdrop(&self, game_id: &str) -> Option<&LoadedBackdrop> {
        self.backdrops.get(game_id)
    }

    pub(crate) fn insert_texture(&mut self, game_id: String, tex: TextureHandle) {
        self.textures.insert(game_id, tex);
    }

    pub(crate) fn insert_backdrop(&mut self, game_id: String, backdrop: LoadedBackdrop) {
        self.backdrop_order.retain(|id| id != &game_id);
        self.backdrop_order.push_back(game_id.clone());
        self.backdrops.insert(game_id, backdrop);
    }

    pub(crate) fn backdrop_is_full(&self, game_id: &str) -> bool {
        self.backdrops.get(game_id).map(|b| b.full).unwrap_or(false)
    }

    pub(crate) fn remove_texture(&mut self, game_id: &str) {
        self.textures.remove(game_id);
    }

    pub(crate) fn remove_game(&mut self, game_id: &str) {
        self.textures.remove(game_id);
        self.backdrops.remove(game_id);
        self.decode_failed.remove(game_id);
    }

    /// Обложка ещё скачивается/декодируется — карточка показывает
    /// скелетон, а не заглушку «нет обложки».
    pub(crate) fn is_cover_pending(&self, game_id: &str) -> bool {
        pending_contains(&self.download_pending, game_id)
            || pending_contains(&self.decode_pending, game_id)
    }

    /// Полный сброс текстур/фонов (очистка кэша арта): файлы
    /// удалены с диска, держать их в VRAM и показывать нельзя.
    pub(crate) fn clear_all_textures(&mut self) {
        self.textures.clear();
        self.backdrops.clear();
        self.backdrop_order.clear();
        self.decode_failed.clear();
        if let Ok(mut failed) = self.backdrop_failed.lock() {
            failed.clear();
        }
    }

    fn fresh_token(&mut self) -> u64 {
        let token = self.next_pending_token;
        self.next_pending_token = self.next_pending_token.wrapping_add(1).max(1);
        token
    }

    pub(crate) fn clear_decode_failed(&mut self, game_id: &str) {
        self.decode_failed.remove(game_id);
    }

    /// Текстура обложки, если уже декодирована; иначе ставит
    /// декодирование в пул (высокий приоритет: карточка на экране)
    /// и возвращает `None` — рисуется плейсхолдер.
    pub(crate) fn request_texture(
        &mut self,
        game_id: &str,
        cover: Option<&PathBuf>,
        tasks: &TaskPool,
    ) -> Option<TextureHandle> {
        if let Some(tex) = self.texture(game_id) {
            return Some(tex);
        }
        let cover = cover?;
        if pending_contains(&self.decode_pending, game_id) || self.decode_failed.contains(game_id) {
            return None;
        }
        let tx = self.tx.clone();
        let generation = self.generation;
        let id = game_id.to_string();
        let done_id = id.clone();
        let path = cover.clone();
        let pending = self.decode_pending.clone();
        let token_id = self.fresh_token();
        let submitted = tasks.submit_with_completion(
            TaskKind::CoverDecode,
            Priority::High,
            Some(format!("cover-decode:{id}")),
            move |token| {
                if token.is_cancelled() {
                    return Err(TaskFailure::Cancelled);
                }
                let image = decode_downscaled(&path, COVER_MAX.0, COVER_MAX.1);
                let failed = image.is_none();
                let _ = tx.send((generation, ArtEvent::CoverDecoded { game_id: id, image }));
                if failed {
                    Err(format!("не удалось декодировать обложку {}", path.display()).into())
                } else {
                    Ok(())
                }
            },
            move |_outcome| pending_remove_token(&pending, &done_id, token_id),
        );
        if submitted {
            pending_insert(&self.decode_pending, game_id, token_id);
        }
        None
    }

    // --- Очереди фоновой работы ------------------------------------------

    /// Поставить скачивание недостающих Steam-обложек. Обложка
    /// выбранной игры — с высоким приоритетом, остальные — обычным.
    pub(crate) fn queue_missing_covers(
        &mut self,
        library: &Library,
        priority_game: Option<&str>,
        tasks: &TaskPool,
    ) {
        // Не вся библиотека разом: 350 недостающих обложек при
        // старте — шторм сети/лога/сохранений. Берём ближайшие к
        // выбранной (порядок библиотеки), остальные подтянутся
        // при листании/следующем скане.
        const MAX_COVER_QUEUE: usize = 24;
        let center = priority_game
            .and_then(|id| library.games.iter().position(|g| g.id == id))
            .unwrap_or(0);
        let mut missing: Vec<(usize, &crate::model::Game)> = library
            .games
            .iter()
            .enumerate()
            .filter(|(_, g)| g.cover.is_none() && g.appid.is_some())
            .collect();
        missing.sort_by_key(|(idx, _)| idx.abs_diff(center));
        let mut queued = 0usize;
        for (_, game) in missing {
            if queued >= MAX_COVER_QUEUE {
                break;
            }
            let Some(appid) = game.appid else { continue };
            if pending_contains(&self.download_pending, &game.id) {
                continue;
            }
            if let Ok(failed) = self.cover_failed.lock() {
                if let Some(at) = failed.get(&game.id) {
                    if at.elapsed() < Duration::from_secs(15 * 60) {
                        continue;
                    }
                }
            }
            queued += 1;
            let priority = if priority_game == Some(game.id.as_str()) {
                Priority::High
            } else {
                Priority::Normal
            };
            let tx = self.tx.clone();
            let generation = self.generation;
            let id = game.id.clone();
            let done_id = id.clone();
            let pending = self.download_pending.clone();
            let failed = self.cover_failed.clone();
            let fail_id = game.id.clone();
            let token_id = self.fresh_token();
            let submitted = tasks.submit_with_completion(
                TaskKind::CoverDownload,
                priority,
                Some(format!("cover-dl:{id}")),
                move |token| {
                    // Скачивание — backend steam::download_cover
                    // (валидация appid/URL/байтов, атомарная запись);
                    // локальной копии логики в app больше нет.
                    let cancelled = || token.is_cancelled();
                    match steam::download_cover(appid, &cancelled) {
                        Ok(path) => {
                            let _ = tx.send((
                                generation,
                                ArtEvent::CoverDownloaded {
                                    game_id: id,
                                    path: Some(path),
                                },
                            ));
                            Ok(())
                        }
                        Err(message) => {
                            if token.is_cancelled() {
                                return Err(TaskFailure::Cancelled);
                            }
                            let _ = tx.send((
                                generation,
                                ArtEvent::CoverDownloaded {
                                    game_id: id,
                                    path: None,
                                },
                            ));
                            Err(TaskFailure::Error(message))
                        }
                    }
                },
                move |outcome| {
                    pending_remove_token(&pending, &done_id, token_id);
                    if matches!(outcome, crate::tasks::TaskOutcome::Failed(_)) {
                        if let Ok(mut map) = failed.lock() {
                            map.insert(fail_id, Instant::now());
                        }
                    }
                },
            );
            if submitted {
                pending_insert(&self.download_pending, &game.id, token_id);
            }
        }
    }

    /// Иконки локальных игр из exe (Windows; на других платформах
    /// извлечение честно возвращает None и очередь не строится).
    pub(crate) fn queue_missing_icons(&mut self, library: &Library, tasks: &TaskPool) {
        #[cfg(windows)]
        {
            for game in &library.games {
                if game.cover.is_some() || game.custom_cover {
                    continue;
                }
                if !matches!(
                    game.source,
                    Source::Local
                        | Source::Epic
                        | Source::Gog
                        | Source::Xbox
                        | Source::SteamShortcut
                ) {
                    continue;
                }
                let Some(target) = &game.target else { continue };
                if !target.to_lowercase().ends_with(".exe") {
                    continue;
                }
                if pending_contains(&self.icon_pending, &game.id) {
                    continue;
                }
                let tx = self.tx.clone();
                let generation = self.generation;
                let id = game.id.clone();
                let done_id = id.clone();
                let exe = PathBuf::from(target);
                let pending = self.icon_pending.clone();
                let token_id = self.fresh_token();
                let submitted = tasks.submit_with_completion(
                    TaskKind::Icon,
                    Priority::Low,
                    Some(format!("icon:{id}")),
                    move |token| {
                        if token.is_cancelled() {
                            return Err(TaskFailure::Cancelled);
                        }
                        let icon = exe_icon::extract_exe_icon(&id, &exe);
                        let _ = tx.send((
                            generation,
                            ArtEvent::IconReady {
                                game_id: id,
                                path: icon,
                            },
                        ));
                        // Отсутствие иконки в exe — обычное дело, не ошибка.
                        Ok(())
                    },
                    move |_outcome| pending_remove_token(&pending, &done_id, token_id),
                );
                if submitted {
                    pending_insert(&self.icon_pending, &game.id, token_id);
                }
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (library, tasks);
        }
    }

    /// Фоновая загрузка фона игры (hero-арт + скриншоты из Steam);
    /// выбранная игра — высокий приоритет, соседи — обычный.
    pub(crate) fn ensure_backdrop(
        &mut self,
        game_id: &str,
        appid: u32,
        priority: bool,
        full: bool,
        tasks: &TaskPool,
    ) {
        if pending_contains(&self.backdrop_pending, game_id) {
            return;
        }
        if self.backdrops.contains_key(game_id) && (!full || self.backdrop_is_full(game_id)) {
            return;
        }
        // Негативный кэш: недавняя неудача — не спамим сеть и лог
        // каждый кадр (офлайн/нет арта = бесконечный ретрай раньше).
        if let Ok(failed) = self.backdrop_failed.lock() {
            if let Some(at) = failed.get(game_id) {
                if at.elapsed() < Duration::from_secs(15 * 60) {
                    return;
                }
            }
        }
        let tx = self.tx.clone();
        let generation = self.generation;
        let id = game_id.to_string();
        let done_id = id.clone();
        let pending = self.backdrop_pending.clone();
        let failed = self.backdrop_failed.clone();
        let fail_id = game_id.to_string();
        let token_id = self.fresh_token();
        let submitted = tasks.submit_with_completion(
            TaskKind::Backdrop,
            if priority {
                Priority::High
            } else {
                Priority::Normal
            },
            Some(format!("backdrop:{id}")),
            move |token| {
                if token.is_cancelled() {
                    return Err(TaskFailure::Cancelled);
                }
                let cancelled = || token.is_cancelled();
                let data = if full {
                    backdrop::fetch_cancellable(appid, &cancelled)
                } else {
                    backdrop::fetch_hero_cancellable(appid, &cancelled)
                };
                if token.is_cancelled() {
                    return Err(TaskFailure::Cancelled);
                }
                // Пустой результат не кэшируем и не шлём событием:
                // иначе «нет арта» закрепилось бы до смены профиля,
                // а повторная попытка никогда не случилась бы.
                if data.is_empty() {
                    return Err(format!("Steam не отдал арт фона для appid {appid}").into());
                }
                let _ = tx.send((
                    generation,
                    ArtEvent::BackdropLoaded {
                        game_id: id,
                        data,
                        full,
                    },
                ));
                Ok(())
            },
            move |outcome| {
                pending_remove_token(&pending, &done_id, token_id);
                if matches!(outcome, crate::tasks::TaskOutcome::Failed(_)) {
                    if let Ok(mut map) = failed.lock() {
                        map.insert(fail_id, Instant::now());
                    }
                }
            },
        );
        if submitted {
            pending_insert(&self.backdrop_pending, game_id, token_id);
        }
    }

    // --- Отмена устаревшего и сброс ---------------------------------------

    /// Отменить ещё не нужные задачи арта далёких от фокуса игр:
    /// фоны и декодирование вне окон `keep_*`. Скачивание обложек
    /// не отменяется — обложки нужны всей библиотеке.
    pub(crate) fn cancel_stale(
        &mut self,
        keep_backdrops: &HashSet<String>,
        keep_covers: &HashSet<String>,
        tasks: &TaskPool,
    ) {
        let stale_backdrops: Vec<String> = pending_ids(&self.backdrop_pending)
            .into_iter()
            .filter(|id| !keep_backdrops.contains(id))
            .collect();
        for id in &stale_backdrops {
            pending_remove(&self.backdrop_pending, id);
        }
        let stale_decodes: Vec<String> = pending_ids(&self.decode_pending)
            .into_iter()
            .filter(|id| !keep_covers.contains(id))
            .collect();
        for id in &stale_decodes {
            pending_remove(&self.decode_pending, id);
        }
        if !stale_backdrops.is_empty() || !stale_decodes.is_empty() {
            tasks.cancel_where(|key| {
                key.strip_prefix("backdrop:")
                    .map(|id| stale_backdrops.iter().any(|s| s == id))
                    .unwrap_or(false)
                    || key
                        .strip_prefix("cover-decode:")
                        .map(|id| stale_decodes.iter().any(|s| s == id))
                        .unwrap_or(false)
            });
        }
    }

    /// Полный сброс при смене профиля: отменяем все арт-задачи,
    /// чистим текстуры и поднимаем поколение, чтобы поздние
    /// результаты прошлого профиля не применились к новому.
    pub(crate) fn reset_for_profile_switch(&mut self, tasks: &TaskPool) {
        self.generation += 1;
        tasks.cancel_where(|key| {
            key.starts_with("cover-dl:")
                || key.starts_with("cover-decode:")
                || key.starts_with("backdrop:")
                || key.starts_with("icon:")
        });
        self.textures.clear();
        self.backdrops.clear();
        self.backdrop_order.clear();
        self.decode_failed.clear();
        if let Ok(mut failed) = self.backdrop_failed.lock() {
            failed.clear();
        }
        pending_clear(&self.download_pending);
        pending_clear(&self.decode_pending);
        pending_clear(&self.backdrop_pending);
        pending_clear(&self.icon_pending);
    }

    /// LRU-выгрузка: в VRAM остаются фоны и обложки из окон keep_*.
    pub(crate) fn evict(
        &mut self,
        keep_backdrops: &HashSet<String>,
        keep_covers: &HashSet<String>,
    ) {
        // LRU: окно keep + последние загруженные, всего до 6
        // фонов. Раньше держались только ±1 и каждый шаг
        // выбрасывал соседа, которого тут же декодировали заново.
        const MAX_BACKDROPS: usize = 6;
        let mut keep: HashSet<String> = keep_backdrops.clone();
        for id in self.backdrop_order.iter().rev() {
            if keep.len() >= MAX_BACKDROPS {
                break;
            }
            keep.insert(id.clone());
        }
        self.backdrops.retain(|id, _| keep.contains(id));
        self.backdrop_order.retain(|id| keep.contains(id));
        if !keep_covers.is_empty() {
            self.textures.retain(|id, _| keep_covers.contains(id));
        }
    }

    /// Валидация обложек библиотеки: чужие/устаревшие пути арта
    /// отбрасываются и перекачиваются, а не показываются.
    /// Гарантия правильных обложек — см. steam::validate_*.
    pub(crate) fn sanitize_covers(&mut self, library: &mut Library) {
        for game in &mut library.games {
            // Пользовательская обложка валидна только по хэшу своей игры.
            if game.custom_cover {
                let valid = game
                    .cover
                    .as_ref()
                    .map(|cover| exe_icon::validate_custom_cover_path(cover, &game.id))
                    .unwrap_or(false);
                if !valid {
                    crate::log::warn(format!(
                        "пользовательская обложка игры {} не прошла проверку, сброшена",
                        game.id
                    ));
                    game.cover = None;
                    game.custom_cover = false;
                    self.textures.remove(&game.id);
                }
                continue;
            }
            if let (Some(appid), Some(cover)) = (game.appid, &game.cover) {
                if !steam::validate_cover_path(cover, appid) {
                    crate::log::warn(format!(
                        "обложка игры {} не соответствует appid {appid}, будет перекачана",
                        game.id
                    ));
                    game.cover = None;
                    self.textures.remove(&game.id);
                }
            }
        }
    }

    // --- Результаты --------------------------------------------------------

    /// Забрать готовые результаты. События прошлого поколения
    /// (прошлого профиля) отбрасываются.
    /// Не больше limit событий за кадр: шторм готового арта не
    /// должен ронять один кадр десятками сохранений/перестроек.
    pub(crate) fn poll_limited(&mut self, limit: usize) -> Vec<ArtEvent> {
        let mut events = Vec::new();
        while events.len() < limit {
            let Ok((generation, event)) = self.rx.try_recv() else {
                break;
            };
            if generation != self.generation {
                continue;
            }
            // Pending снимают completion-колбэки задач; здесь
            // только учёт неудачных декодирований.
            if let ArtEvent::CoverDecoded { game_id, image } = &event {
                if image.is_none() {
                    self.decode_failed.insert(game_id.clone());
                }
            }
            events.push(event);
        }
        events
    }
}
