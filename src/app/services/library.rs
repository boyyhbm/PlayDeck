//! Сервис библиотеки: профили и данные активного профиля.
//!
//! Приложение никогда не трогает файлы напрямую: библиотека,
//! настройки, избранное и статистика активного профиля живут здесь,
//! мутации сразу сохраняются в `profiles.json` (атомарно, с бэкапом).

use super::ScanBundle;
use crate::backdrop;
use crate::model::{now_unix, Counts, Game, Library, Settings, Source};
use crate::profiles::{profile_stats, Profile, ProfileStats, ProfilesFile};
use std::path::PathBuf;

/// Итог применения скана источников к библиотеке профиля.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ScanReport {
    pub added: usize,
    pub removed: usize,
    pub changed: bool,
    /// Нашёлся хотя бы один источник игр на компьютере.
    pub any_source: bool,
    /// Хотя бы один источник сканировался частично (диск/папка
    /// недоступны): удаления не делались, UI показывает тихий
    /// статус вместо ошибки.
    pub partial: bool,
}

pub(crate) struct LibraryService {
    profiles: ProfilesFile,
    counts: Counts,
}

impl LibraryService {
    /// Сервис из готовых профилей (сценарные тесты: in_memory).
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn from_profiles(profiles: ProfilesFile) -> Self {
        let counts = profiles.active().library.counts();
        Self { profiles, counts }
    }

    /// Загрузить профили (с миграцией данных v0.3 при первом запуске).
    pub(crate) fn load() -> (Self, Option<String>) {
        let (profiles, warning) = ProfilesFile::load_with_warning();
        let counts = profiles.active().library.counts();
        (Self { profiles, counts }, warning)
    }

    // --- Активный профиль и его данные --------------------------------

    pub(crate) fn profile(&self) -> &Profile {
        self.profiles.active()
    }

    pub(crate) fn profiles(&self) -> &[Profile] {
        &self.profiles.profiles
    }

    pub(crate) fn library(&self) -> &Library {
        &self.profiles.active().library
    }

    pub(crate) fn library_mut(&mut self) -> &mut Library {
        &mut self.profiles.active_mut().library
    }

    pub(crate) fn settings(&self) -> &Settings {
        &self.profiles.active().settings
    }

    pub(crate) fn settings_mut(&mut self) -> &mut Settings {
        &mut self.profiles.active_mut().settings
    }

    pub(crate) fn counts(&self) -> Counts {
        self.counts
    }

    pub(crate) fn refresh_counts(&mut self) {
        self.counts = self.library().counts();
    }

    /// Сохранить профили (библиотеку и настройки всех профилей).
    pub(crate) fn save(&mut self) -> Result<(), String> {
        self.refresh_counts();
        self.profiles.save()
    }

    /// Немедленная запись профилей: выход, удаление, перезапуск
    /// после обновления — там, где debounce-очередь может не
    /// успеть до завершения процесса.
    pub(crate) fn save_sync(&mut self) -> Result<(), String> {
        self.refresh_counts();
        self.profiles.save_sync()
    }

    /// Клон библиотеки активного профиля (фоновая очистка кэша
    /// арта работает со снимком, не блокируя UI).
    pub(crate) fn library_clone(&self) -> Library {
        self.library().clone()
    }

    /// После очистки кэша арта: сбросить пути обложек, файлов
    /// которых больше нет (свои обложки сохраняются), и сохранить.
    pub(crate) fn apply_cache_clear(&mut self) -> usize {
        let cleared = crate::cache::apply_cache_clear(self.library_mut());
        if cleared > 0 {
            let _ = self.save();
        }
        cleared
    }

    pub(crate) fn stats_for(&self, profile: &Profile) -> ProfileStats {
        profile_stats(&profile.library, |game| {
            game.appid.map(backdrop::cached_genres).unwrap_or_default()
        })
    }

    // --- Управление профилями ------------------------------------------

    /// Переключиться на профиль и сохранить выбор. Приложение после
    /// этого перестраивает UI и сбрасывает арт (см. ArtService::reset).
    pub(crate) fn switch_profile(&mut self, id: &str) -> bool {
        if self.profiles.switch_to(id) {
            let _ = self.save(); // ошибка сохранения уже залогирована
            crate::log::info(format!(
                "активный профиль: {} ({})",
                self.profile().name,
                self.profile().id
            ));
            true
        } else {
            false
        }
    }

    pub(crate) fn create_profile(&mut self, name: &str) -> Option<String> {
        let id = self.profiles.create(name)?;
        let _ = self.save(); // ошибка сохранения уже залогирована
        Some(id)
    }

    pub(crate) fn rename_profile(&mut self, id: &str, name: &str) -> bool {
        if self.profiles.rename(id, name) {
            let _ = self.save(); // ошибка сохранения уже залогирована
            true
        } else {
            false
        }
    }

    pub(crate) fn cycle_profile_color(&mut self, id: &str, delta: i32) -> bool {
        if self.profiles.cycle_color(id, delta) {
            let _ = self.save(); // ошибка сохранения уже залогирована
            true
        } else {
            false
        }
    }

    pub(crate) fn delete_profile(&mut self, id: &str) -> bool {
        if self.profiles.delete(id) {
            // Удаление — save_sync: профиль не должен воскреснуть
            // из debounce-очереди при быстром выходе.
            let _ = self.save_sync();
            true
        } else {
            false
        }
    }

    // --- Мутации библиотеки ---------------------------------------------

    /// Применить результат скана источников через
    /// `Library::reconcile_scan`: полный скан сверяет удаления,
    /// частичный только добавляет/обновляет найденное и ничего
    /// не удаляет, отсутствующий источник не трогается.
    /// Сохраняет, только если что-то изменилось.
    pub(crate) fn apply_scan(&mut self, bundle: ScanBundle) -> ScanReport {
        let mut report = ScanReport {
            any_source: bundle.any_found(),
            partial: bundle.any_partial(),
            ..ScanReport::default()
        };
        for (sources, outcome) in [
            (&[Source::Steam][..], bundle.steam),
            (&[Source::SteamShortcut][..], bundle.shortcuts),
            (&[Source::Epic][..], bundle.epic),
            (&[Source::Gog][..], bundle.gog),
            (&[Source::Xbox][..], bundle.xbox),
        ] {
            let result = self.library_mut().reconcile_scan(sources, outcome);
            report.added += result.added;
            report.removed += result.removed;
            report.changed |= result.changed;
            report.partial |= result.partial;
        }
        if !report.any_source {
            return report;
        }
        self.library_mut().sort_console();
        if report.changed {
            let _ = self.save(); // ошибка сохранения уже залогирована
        } else {
            self.refresh_counts();
        }
        report
    }

    /// Добавить игры по путям (перетаскивание, диалог выбора):
    /// exe/lnk/html/bat — локальные, .url — браузерные.
    /// Возвращает (сколько добавлено, id первой добавленной).
    pub(crate) fn add_paths(&mut self, paths: Vec<PathBuf>) -> (usize, Option<String>) {
        let mut added = 0;
        let mut first_added: Option<String> = None;
        for path in paths {
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let game = match ext.as_str() {
                "url" => {
                    let text = std::fs::read_to_string(&path).unwrap_or_default();
                    let url = text
                        .lines()
                        .find_map(|l| l.strip_prefix("URL="))
                        .map(|u| u.trim().to_string());
                    match url {
                        Some(url) => Game::browser(
                            url,
                            path.file_stem().map(|s| s.to_string_lossy().into_owned()),
                        ),
                        None => continue,
                    }
                }
                "exe" | "lnk" | "html" | "htm" | "bat" => Game::local(path),
                _ => continue,
            };
            if first_added.is_none() {
                first_added = Some(game.id.clone());
            }
            if self.library_mut().upsert(game) {
                added += 1;
            }
        }
        if added > 0 {
            self.library_mut().sort_console();
            let _ = self.save(); // ошибка сохранения уже залогирована
        }
        (added, first_added)
    }

    /// Добавить браузерную игру по URL (форма «Добавить игру»).
    pub(crate) fn add_browser_game(&mut self, url: String, title: Option<String>) -> String {
        let game = Game::browser(url, title);
        let id = game.id.clone();
        self.library_mut().upsert(game);
        self.library_mut().sort_console();
        let _ = self.save(); // ошибка сохранения уже залогирована
        id
    }

    /// Убрать игру: импортированная скрывается (перескан не вернёт),
    /// локальная/браузерная удаляется. Возвращает, была ли игра
    /// импортированной; `None` — игры с таким id нет.
    pub(crate) fn remove_game(&mut self, id: &str) -> Option<bool> {
        let game = self.library().games.iter().find(|g| g.id == id)?;
        let imported = game.source.is_imported();
        if imported {
            self.library_mut().hide(id);
        } else {
            self.library_mut().games.retain(|g| g.id != id);
        }
        // Удаление — save_sync, как и удаление профиля.
        let _ = self.save_sync();
        Some(imported)
    }

    /// Переключить избранное. Возвращает (название, теперь в избранном).
    pub(crate) fn toggle_favorite(&mut self, id: &str) -> Option<(String, bool)> {
        let game = self.library_mut().games.iter_mut().find(|g| g.id == id)?;
        game.favorite = !game.favorite;
        let result = (game.title.clone(), game.favorite);
        let _ = self.save(); // ошибка сохранения уже залогирована
        Some(result)
    }

    pub(crate) fn rename_game(&mut self, id: &str, title: String) -> bool {
        match self.library_mut().games.iter_mut().find(|g| g.id == id) {
            Some(game) => {
                game.title = title;
                game.renamed = true;
                let _ = self.save(); // ошибка сохранения уже залогирована
                true
            }
            None => false,
        }
    }

    pub(crate) fn set_custom_cover(&mut self, id: &str, cover: PathBuf) -> bool {
        match self.library_mut().games.iter_mut().find(|g| g.id == id) {
            Some(game) => {
                game.cover = Some(cover);
                game.custom_cover = true;
                let _ = self.save(); // ошибка сохранения уже залогирована
                true
            }
            None => false,
        }
    }

    /// Обложка из фоновой загрузки. С `only_if_missing` не трогает
    /// существующую и пользовательскую обложку (иконки из exe).
    pub(crate) fn set_cover_path(
        &mut self,
        id: &str,
        cover: PathBuf,
        only_if_missing: bool,
    ) -> bool {
        match self.library_mut().games.iter_mut().find(|g| g.id == id) {
            Some(game) if !only_if_missing || (game.cover.is_none() && !game.custom_cover) => {
                game.cover = Some(cover);
                let _ = self.save(); // ошибка сохранения уже залогирована
                true
            }
            _ => false,
        }
    }

    /// Зафиксировать запуск: время, счётчик, порядок «продолжить».
    pub(crate) fn mark_launched(&mut self, id: &str) {
        if let Some(game) = self.library_mut().games.iter_mut().find(|g| g.id == id) {
            game.last_played = Some(now_unix());
            game.launch_count += 1;
        }
        self.library_mut().sort_console();
        let _ = self.save(); // ошибка сохранения уже залогирована
    }

    /// Подтвердить первый запуск вручную добавленной игры.
    pub(crate) fn mark_trusted(&mut self, id: &str) {
        if let Some(game) = self.library_mut().games.iter_mut().find(|g| g.id == id) {
            game.trusted = true;
        }
        let _ = self.save(); // ошибка сохранения уже залогирована
    }

    /// Засчитать время игры профилю, который её запустил (игра
    /// могла завершиться уже после смены активного профиля).
    pub(crate) fn add_playtime_to_profile(
        &mut self,
        profile_id: &str,
        game_id: &str,
        secs: u64,
    ) -> bool {
        let credited = self
            .profiles
            .add_playtime_to_profile(profile_id, game_id, secs, now_unix());
        if credited {
            let _ = self.save();
        }
        credited
    }

    /// Заменить активный профиль импортом из файла (подтверждение
    /// уже получено в UI). Сохранение немедленное.
    pub(crate) fn replace_active_profile(&mut self, export: crate::product::ProfileExport) {
        let profile = self.profiles.active_mut();
        profile.name = export.name;
        profile.color_index = export.color_index;
        profile.library = export.library;
        profile.settings = export.settings;
        profile.settings.migrate_and_sanitize();
        let _ = self.save_sync();
    }

    /// Вернуть все скрытые игры (подтянутся при следующем скане).
    pub(crate) fn unhide_all(&mut self) -> usize {
        let n = self.library_mut().unhide_all();
        if n > 0 {
            let _ = self.save(); // ошибка сохранения уже залогирована
        }
        n
    }
}
