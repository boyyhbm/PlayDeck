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
use crate::tasks::{CancellationToken, Priority, TaskFailure, TaskKind, TaskPool};
use eframe::egui::{self, TextureHandle};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};

/// Загруженный фон одной игры: кадры-текстуры + описание и жанры.
pub(crate) struct LoadedBackdrop {
    pub frames: Vec<TextureHandle>,
    /// Размытые копии кадров (предобработка) под оверлеями.
    pub blurred: Vec<TextureHandle>,
    /// Средняя яркость каждого кадра — адаптивное затемнение.
    pub brightness: Vec<f32>,
    pub description: Option<String>,
    pub genres: Vec<String>,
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
    decode_failed: HashSet<String>,
    /// Игры, для которых задача уже в очереди/работе (по видам).
    download_pending: HashSet<String>,
    decode_pending: HashSet<String>,
    backdrop_pending: HashSet<String>,
    icon_pending: HashSet<String>,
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
            decode_failed: HashSet::new(),
            download_pending: HashSet::new(),
            decode_pending: HashSet::new(),
            backdrop_pending: HashSet::new(),
            icon_pending: HashSet::new(),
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
        self.backdrops.insert(game_id, backdrop);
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
        self.download_pending.contains(game_id) || self.decode_pending.contains(game_id)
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
        if self.decode_pending.contains(game_id) || self.decode_failed.contains(game_id) {
            return None;
        }
        let tx = self.tx.clone();
        let generation = self.generation;
        let id = game_id.to_string();
        let path = cover.clone();
        let submitted = tasks.submit(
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
        );
        if submitted {
            self.decode_pending.insert(game_id.to_string());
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
        for game in &library.games {
            if game.cover.is_some() {
                continue;
            }
            let Some(appid) = game.appid else { continue };
            if self.download_pending.contains(&game.id) {
                continue;
            }
            let priority = if priority_game == Some(game.id.as_str()) {
                Priority::High
            } else {
                Priority::Normal
            };
            let tx = self.tx.clone();
            let generation = self.generation;
            let id = game.id.clone();
            let submitted = tasks.submit(
                TaskKind::CoverDownload,
                priority,
                Some(format!("cover-dl:{id}")),
                move |token| {
                    let result = download_cover(appid, token);
                    let (path, failure) = match result {
                        Ok(path) => (Some(path), None),
                        Err(failure) => (None, Some(failure)),
                    };
                    if !matches!(failure, Some(TaskFailure::Cancelled)) {
                        let _ =
                            tx.send((generation, ArtEvent::CoverDownloaded { game_id: id, path }));
                    }
                    match failure {
                        None => Ok(()),
                        Some(failure) => Err(failure),
                    }
                },
            );
            if submitted {
                self.download_pending.insert(game.id.clone());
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
                if self.icon_pending.contains(&game.id) {
                    continue;
                }
                let tx = self.tx.clone();
                let generation = self.generation;
                let id = game.id.clone();
                let exe = PathBuf::from(target);
                let submitted = tasks.submit(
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
                );
                if submitted {
                    self.icon_pending.insert(game.id.clone());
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
        tasks: &TaskPool,
    ) {
        if self.backdrops.contains_key(game_id) || self.backdrop_pending.contains(game_id) {
            return;
        }
        let tx = self.tx.clone();
        let generation = self.generation;
        let id = game_id.to_string();
        let submitted = tasks.submit(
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
                let data = backdrop::fetch(appid);
                let empty =
                    data.frames.is_empty() && data.description.is_none() && data.genres.is_empty();
                let _ = tx.send((generation, ArtEvent::BackdropLoaded { game_id: id, data }));
                if empty {
                    Err(format!("Steam не отдал арт фона для appid {appid}").into())
                } else {
                    Ok(())
                }
            },
        );
        if submitted {
            self.backdrop_pending.insert(game_id.to_string());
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
        let stale_backdrops: Vec<String> = self
            .backdrop_pending
            .iter()
            .filter(|id| !keep_backdrops.contains(*id))
            .cloned()
            .collect();
        for id in &stale_backdrops {
            self.backdrop_pending.remove(id);
        }
        let stale_decodes: Vec<String> = self
            .decode_pending
            .iter()
            .filter(|id| !keep_covers.contains(*id))
            .cloned()
            .collect();
        for id in &stale_decodes {
            self.decode_pending.remove(id);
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
        self.decode_failed.clear();
        self.download_pending.clear();
        self.decode_pending.clear();
        self.backdrop_pending.clear();
        self.icon_pending.clear();
    }

    /// LRU-выгрузка: в VRAM остаются фоны и обложки из окон keep_*.
    pub(crate) fn evict(
        &mut self,
        keep_backdrops: &HashSet<String>,
        keep_covers: &HashSet<String>,
    ) {
        self.backdrops.retain(|id, _| keep_backdrops.contains(id));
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
    pub(crate) fn poll(&mut self) -> Vec<ArtEvent> {
        let mut events = Vec::new();
        while let Ok((generation, event)) = self.rx.try_recv() {
            if generation != self.generation {
                continue;
            }
            match &event {
                ArtEvent::CoverDownloaded { game_id, .. } => {
                    self.download_pending.remove(game_id);
                }
                ArtEvent::CoverDecoded { game_id, image } => {
                    self.decode_pending.remove(game_id);
                    if image.is_none() {
                        self.decode_failed.insert(game_id.clone());
                    }
                }
                ArtEvent::BackdropLoaded { game_id, .. } => {
                    self.backdrop_pending.remove(game_id);
                }
                ArtEvent::IconReady { game_id, .. } => {
                    self.icon_pending.remove(game_id);
                }
            }
            events.push(event);
        }
        events
    }
}

/// Скачать обложку Steam-игры в кэш. Только современный hashed-URL
/// после проверки appid в пути (гарантия правильных обложек).
fn download_cover(appid: u32, token: &CancellationToken) -> Result<PathBuf, TaskFailure> {
    let dir = Library::covers_dir();
    let _ = std::fs::create_dir_all(&dir);
    let dest = dir.join(steam::cover_cache_name(appid));
    if dest.exists() && steam::validate_own_cache_path(&dest, appid) {
        return Ok(dest);
    }
    if token.is_cancelled() {
        return Err(TaskFailure::Cancelled);
    }
    let (cover_url, _) = steam::asset_urls(appid)
        .ok_or_else(|| TaskFailure::from(format!("Steam API не отдал арт для appid {appid}")))?;
    if !steam::validate_art_url(&cover_url, appid) {
        return Err(format!("URL арта не соответствует appid {appid}: {cover_url}").into());
    }
    if token.is_cancelled() {
        return Err(TaskFailure::Cancelled);
    }
    let agent = crate::net::agent();
    let mut resp = agent
        .get(&cover_url)
        .call()
        .map_err(|e| TaskFailure::from(format!("скачивание обложки appid {appid}: {e}")))?;
    let bytes = resp
        .body_mut()
        .read_to_vec()
        .map_err(|e| TaskFailure::from(format!("чтение обложки appid {appid}: {e}")))?;
    if bytes.len() <= 1024 {
        return Err(format!("обложка appid {appid} подозрительно мала").into());
    }
    std::fs::write(&dest, &bytes)
        .map_err(|e| TaskFailure::from(format!("запись обложки {}: {e}", dest.display())))?;
    Ok(dest)
}
