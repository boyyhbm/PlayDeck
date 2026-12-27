//! Действия с библиотекой на уровне приложения: скан, добавление,
//! запуск, удаление, избранное, контекстное меню, поиск.
//! Сами данные и сохранение — в LibraryService, арт — в ArtService;
//! здесь только оркестрация и обратная связь пользователю (тосты, звук).

use super::services::ScanBundle;
use super::*;

impl PlayDeck {
    pub(super) fn queue_scan(&mut self, manual: bool) {
        if !self.scan.queue(manual, &self.tasks) && manual {
            self.toast(self.t("scan_already_running"));
        }
    }

    pub(super) fn apply_scan(&mut self, bundle: ScanBundle, manual: bool) {
        let selected_before = self.selected_id();
        let report = self.lib.apply_scan(bundle);
        if !report.any_source {
            self.scan_failed = true;
            if manual {
                self.toast(self.t("no_sources_found"));
            }
            return;
        }
        self.scan_failed = false;
        self.restore_selection(selected_before);
        self.sanitize_covers();
        if report.changed {
            self.queue_missing_covers();
            self.queue_missing_icons();
        }
        if manual {
            self.toast(self.tf(
                "libraries_updated",
                &[
                    ("total", &self.lib.library().games.len().to_string()),
                    ("added", &report.added.to_string()),
                    ("removed", &report.removed.to_string()),
                ],
            ));
        } else if report.added > 0 || report.removed > 0 {
            self.toast(self.tf(
                "libraries_changed",
                &[
                    ("added", &report.added.to_string()),
                    ("removed", &report.removed.to_string()),
                ],
            ));
        }
    }

    pub(super) fn add_paths(&mut self, paths: Vec<PathBuf>) {
        let (added, first_added) = self.lib.add_paths(paths);
        if added > 0 {
            self.restore_selection(first_added);
            self.refresh_library_meta();
            self.sync_row_to_selected();
            self.queue_missing_icons();
            self.toast(self.tf("games_added", &[("n", &added.to_string())]));
        }
    }

    pub(super) fn add_game_dialog(&mut self) {
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter(
                self.t("filter_games"),
                &["exe", "lnk", "url", "html", "htm", "bat"],
            )
            .set_title(self.t("add_game"))
            .pick_files()
        {
            self.add_paths(paths);
        }
    }

    pub(super) fn launch_selected(&mut self) {
        let Some(game) = self.lib.library().games.get(self.selected).cloned() else {
            return;
        };
        // Безопасность запуска: первый запуск вручную добавленной
        // игры и запуск из временной папки — с подтверждением и
        // полным путём в диалоге.
        if let Some(reason) = launch_confirmation(&game, &system_temp_dirs()) {
            self.dialog = Some(Dialog::LaunchConfirm {
                game_id: game.id.clone(),
                reason,
            });
            self.dialog_yes = false;
            return;
        }
        self.launch_game(&game);
    }

    /// Пользователь подтвердил запуск в диалоге безопасности.
    pub(super) fn confirm_launch(&mut self, game_id: &str) {
        let Some(game) = self
            .lib
            .library()
            .games
            .iter()
            .find(|g| g.id == game_id)
            .cloned()
        else {
            return;
        };
        // Первый запуск подтверждён — больше не спрашиваем
        // (временная папка всё равно спросит в следующий раз).
        if !game.trusted {
            self.lib.mark_trusted(game_id);
        }
        self.launch_game(&game);
    }

    fn launch_game(&mut self, game: &Game) {
        let now_ms = self.started.elapsed().as_millis() as u64;
        if let Err(msg) = self.launch_guard.try_acquire(&game.id, now_ms) {
            self.toast_error(format!("{}: {msg}", game.title));
            return;
        }
        // Pid уже существующих копий exe: наблюдатель за процессом
        // игры не должен принять чужую копию за нашу.
        let will_detach = game.launch_uri.is_some()
            || matches!(game.source, Source::Steam | Source::SteamShortcut);
        let preexisting_pids: Vec<u32> = match (&game.target, will_detach) {
            (Some(target), true) => crate::proc_watch::list_processes()
                .iter()
                .filter(|proc| {
                    proc.exe_name.to_lowercase()
                        == target
                            .replace('\\', "/")
                            .rsplit('/')
                            .next()
                            .unwrap_or("")
                            .to_lowercase()
                })
                .map(|proc| proc.pid)
                .collect(),
            _ => Vec::new(),
        };
        match launch(game) {
            Ok(launched) => {
                match launched {
                    Launched::Process(child) => {
                        self.launch_guard.mark_running(&game.id);
                        self.running = Some((game.id.clone(), child, Instant::now()));
                    }
                    Launched::Detached => {
                        // Игра ушла в лаунчер источника (Epic/Steam/
                        // ярлык): следим за её процессом по exe,
                        // чтобы время в игре считалось для всех
                        // источников одинаково.
                        if let Some(target) = &game.target {
                            let is_exe =
                                target.to_lowercase().ends_with(".exe") || !target.contains("://");
                            if is_exe && game.source != Source::Browser {
                                if self.detached_watch.is_some() {
                                    crate::log::warn(
                                        "наблюдение за предыдущей игрой прервано новым запуском",
                                    );
                                }
                                self.detached_watch = Some(DetachedWatch {
                                    game_id: game.id.clone(),
                                    title: game.title.clone(),
                                    target: target.clone(),
                                    launched_at: Instant::now(),
                                    pid: None,
                                    found_at: None,
                                    preexisting_pids,
                                    last_poll: Instant::now() - Duration::from_secs(10),
                                });
                            }
                        }
                    }
                }
                self.lib.mark_launched(&game.id);
                self.restore_selection(Some(game.id.clone()));
                self.feedback(UiSound::Launch);
                self.toast(self.tf("launching_game", &[("title", &game.title)]));
            }
            Err(e) => {
                self.launch_guard.mark_finished(&game.id);
                crate::log::error(format!("запуск игры {}: {e}", game.title));
                self.toast_error(self.t(&e).to_string());
            }
        }
    }

    /// Опрос наблюдателя за игрой из лаунчера: найти процесс,
    /// дождаться завершения, засчитать время в игре.
    pub(super) fn poll_detached_watch(&mut self) {
        let Some(watch) = &mut self.detached_watch else {
            return;
        };
        if watch.last_poll.elapsed() < Duration::from_secs(2) {
            return;
        }
        watch.last_poll = Instant::now();
        let processes = crate::proc_watch::list_processes();
        match watch.pid {
            None => {
                // Лаунчеру нужно время: ищем процесс до 2 минут.
                if watch.launched_at.elapsed() > Duration::from_secs(120) {
                    crate::log::warn(format!(
                        "процесс игры {} не найден за 2 минуты, время в игре не засчитается",
                        watch.title
                    ));
                    let game_id = watch.game_id.clone();
                    self.detached_watch = None;
                    self.launch_guard.mark_finished(&game_id);
                    return;
                }
                if let Some(found) = crate::proc_watch::find_game_process(
                    &processes,
                    &watch.target.clone(),
                    &watch.preexisting_pids.clone(),
                ) {
                    watch.pid = Some(found.pid);
                    watch.found_at = Some(Instant::now());
                    let game_id = watch.game_id.clone();
                    self.launch_guard.mark_running(&game_id);
                    crate::log::info(format!(
                        "игра {} запущена (pid {}), следим за завершением",
                        watch.title, found.pid
                    ));
                }
            }
            Some(pid) => {
                if !crate::proc_watch::process_alive(&processes, pid) {
                    let secs = watch.found_at.map(|at| at.elapsed().as_secs()).unwrap_or(0);
                    let game_id = watch.game_id.clone();
                    let title = watch.title.clone();
                    self.detached_watch = None;
                    self.lib.add_playtime(&game_id, secs);
                    self.launch_guard.mark_finished(&game_id);
                    self.hero_cache = None;
                    self.last_input = Instant::now();
                    crate::log::info(format!(
                        "игра {title} завершена, засчитано {secs} с времени в игре"
                    ));
                }
            }
        }
    }

    /// Запуск самообновления после подтверждения в диалоге.
    pub(super) fn start_self_update(&mut self) {
        if self.updates.queue_self_update(&self.tasks) {
            self.toast(self.t("self_update_downloading"));
        } else {
            self.toast(self.t("self_update_busy"));
        }
    }

    pub(super) fn remove_selected(&mut self) {
        let Some(game) = self.lib.library().games.get(self.selected).cloned() else {
            return;
        };
        let Some(imported) = self.lib.remove_game(&game.id) else {
            return;
        };
        self.art.remove_game(&game.id);
        self.selected = self
            .selected
            .min(self.lib.library().games.len().saturating_sub(1));
        self.lib.settings_mut().selected_game_id = self.selected_id();
        self.mark_settings_dirty();
        self.refresh_library_meta();
        self.sync_row_to_selected();
        self.feedback(UiSound::Back);
        self.toast(if imported {
            self.tf("hidden_from_library", &[("title", &game.title)])
        } else {
            self.tf("removed_from_library", &[("title", &game.title)])
        });
    }

    pub(super) fn toggle_favorite_selected(&mut self) {
        let Some(game_id) = self.selected_id() else {
            return;
        };
        let Some((title, favorite)) = self.lib.toggle_favorite(&game_id) else {
            return;
        };
        let selected_id = self.selected_id();
        self.refresh_library_meta();
        self.restore_selection(selected_id);
        self.feedback(UiSound::Confirm);
        self.toast(if favorite {
            self.tf("added_to_favorites", &[("title", &title)])
        } else {
            self.tf("removed_from_favorites", &[("title", &title)])
        });
    }

    // --- Контекстное меню игры ------------------------------------------

    pub(super) fn context_items(&self, game: &Game) -> Vec<ContextItem> {
        let mut items = vec![
            ContextItem::Play,
            ContextItem::Favorite,
            ContextItem::Rename,
            ContextItem::Cover,
        ];
        if game.source != Source::Browser && (game.install_dir.is_some() || game.target.is_some()) {
            items.push(ContextItem::Folder);
        }
        items.push(ContextItem::Remove);
        items
    }

    pub(super) fn open_context(&mut self) {
        if let Some(game) = self.lib.library().games.get(self.selected) {
            self.context_menu = Some(ContextMenu {
                game_id: game.id.clone(),
                focus: 0,
            });
            let origin = Pos2::new(
                self.screen_rect.left() + 150.0,
                self.screen_rect.bottom() - 260.0,
            );
            self.start_transition(ScreenKind::Menu, origin);
            self.feedback(UiSound::Enter);
        }
    }

    pub(super) fn activate_context_item(&mut self, item: ContextItem) {
        let Some(game) = self.lib.library().games.get(self.selected).cloned() else {
            self.context_menu = None;
            return;
        };
        match item {
            ContextItem::Play => {
                self.context_menu = None;
                self.launch_selected();
            }
            ContextItem::Favorite => {
                self.context_menu = None;
                self.toggle_favorite_selected();
            }
            ContextItem::Rename => {
                self.context_menu = None;
                self.keyboard = Some(KeyboardState {
                    mode: KbMode::Rename(game.id.clone()),
                    buffer: game.title.clone(),
                    layout_ru: self.lang() == Lang::Ru,
                    focus_row: 1,
                    focus_col: 0,
                    in_results: false,
                    result_focus: 0,
                    result_cols: 7,
                });
            }
            ContextItem::Cover => {
                self.context_menu = None;
                self.change_cover_dialog(&game.id);
            }
            ContextItem::Folder => {
                self.context_menu = None;
                if let Err(e) = open_folder(&game) {
                    crate::log::warn(format!("открытие папки игры {}: {e}", game.title));
                    self.toast_error(self.t(&e).to_string());
                }
            }
            ContextItem::Remove => {
                self.context_menu = None;
                self.open_dialog(Dialog::Remove);
            }
        }
    }

    pub(super) fn change_cover_dialog(&mut self, game_id: &str) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter(self.t("filter_images"), &["jpg", "jpeg", "png", "webp"])
            .set_title(self.t("cover_dialog_title"))
            .pick_file()
        else {
            return;
        };
        match exe_icon::install_custom_cover(game_id, &path) {
            Ok(cached) => {
                self.lib.set_custom_cover(game_id, cached);
                self.art.remove_texture(game_id);
                self.art.clear_decode_failed(game_id);
                self.feedback(UiSound::Confirm);
                self.toast(self.t("cover_updated"));
            }
            Err(e) => {
                crate::log::error(format!("своя обложка игры {game_id}: {e}"));
                self.toast_error(self.t(&e).to_string());
            }
        }
    }

    // --- Поиск и экранная клавиатура -------------------------------------

    pub(super) fn open_search(&mut self) {
        let origin = Pos2::new(self.screen_rect.right() - 256.0, 46.0);
        self.start_transition(ScreenKind::Search, origin);
        self.keyboard = Some(KeyboardState {
            mode: KbMode::Search,
            buffer: String::new(),
            layout_ru: self.lang() == Lang::Ru,
            focus_row: 1,
            focus_col: 0,
            in_results: false,
            result_focus: 0,
            result_cols: 7,
        });
        self.feedback(UiSound::Enter);
    }

    pub(super) fn close_keyboard(&mut self) {
        self.keyboard = None;
        self.start_close_veil();
        self.feedback(UiSound::Exit);
    }

    /// Завершение ввода: поиск — переход к игре, переименование —
    /// сохранить, имя профиля — создать/переименовать профиль.
    pub(super) fn finish_keyboard(&mut self) {
        let Some(kb) = self.keyboard.take() else {
            return;
        };
        match kb.mode {
            KbMode::Search => {
                let results = search_indices(&self.lib.library().games, &kb.buffer);
                if let Some(&game_idx) =
                    results.get(kb.result_focus.min(results.len().saturating_sub(1)))
                {
                    self.set_selected(game_idx);
                    self.sync_row_to_selected();
                    self.focus_zone = FocusZone::Library;
                }
                self.feedback(UiSound::Confirm);
            }
            KbMode::Rename(game_id) => {
                let title = kb.buffer.trim().to_string();
                if title.is_empty() {
                    self.toast_error(self.t("title_empty"));
                    return;
                }
                self.lib.rename_game(&game_id, title.clone());
                self.refresh_library_meta();
                self.feedback(UiSound::Confirm);
                self.toast(self.tf("renamed_to", &[("title", &title)]));
            }
            KbMode::SettingsSearch => {
                self.settings_query = kb.buffer.trim().to_string();
                self.settings_focus = 0;
                self.settings_scroll_pending = true;
                self.feedback(UiSound::Confirm);
            }
            KbMode::NewProfile => self.create_profile_from_keyboard(&kb.buffer),
            KbMode::ProfileRename(profile_id) => {
                self.rename_profile_from_keyboard(&profile_id, &kb.buffer)
            }
        }
    }
}
