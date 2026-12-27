use super::*;

impl PlayDeck {
    pub(super) fn queue_scan(&mut self, manual: bool) {
        if self.scan_pending {
            if manual {
                self.toast(match self.lang() {
                    Lang::Ru => "Обновление библиотек уже идёт…",
                    Lang::En => "Library refresh is already running…",
                });
            }
            return;
        }
        self.scan_pending = true;
        let tx = self.scan_tx.clone();
        std::thread::spawn(move || {
            let bundle = ScanBundle {
                steam: steam::scan_installed_games(),
                shortcuts: steam::scan_shortcuts(),
                epic: importers::scan_epic(),
                gog: importers::scan_gog(),
                xbox: importers::scan_xbox(),
            };
            let _ = tx.send((bundle, manual));
        });
    }

    pub(super) fn apply_scan(&mut self, bundle: ScanBundle, manual: bool) {
        self.scan_pending = false;
        self.last_scan = Instant::now();
        let selected_before = self.selected_id();
        let mut added = 0usize;
        let mut removed = 0usize;
        let mut changed = false;
        let mut any_source = false;
        for (sources, found) in [
            (&[Source::Steam][..], bundle.steam),
            (&[Source::SteamShortcut][..], bundle.shortcuts),
            (&[Source::Epic][..], bundle.epic),
            (&[Source::Gog][..], bundle.gog),
            (&[Source::Xbox][..], bundle.xbox),
        ] {
            if let Some(found) = found {
                any_source = true;
                let report = self.library.reconcile_imported(sources, found);
                added += report.added;
                removed += report.removed;
                changed |= report.changed;
            }
        }
        if !any_source {
            if manual {
                self.toast(match self.lang() {
                    Lang::Ru => "Источники игр не найдены на этом компьютере",
                    Lang::En => "No game sources found on this PC",
                });
            }
            return;
        }
        self.library.sort_console();
        self.restore_selection(selected_before);
        self.sanitize_covers();
        self.counts = self.library.counts();
        if changed {
            self.library.save();
            self.queue_missing_covers();
            self.queue_missing_icons();
        }
        if manual {
            self.toast(match self.lang() {
                Lang::Ru => format!(
                    "Библиотеки обновлены: всего игр {}, новых {}, убрано {}",
                    self.library.games.len(),
                    added,
                    removed
                ),
                Lang::En => format!(
                    "Libraries refreshed: {} games, {} new, {} removed",
                    self.library.games.len(),
                    added,
                    removed
                ),
            });
        } else if added > 0 || removed > 0 {
            self.toast(match self.lang() {
                Lang::Ru => format!("Библиотеки: новых игр {added}, убрано {removed}"),
                Lang::En => format!("Libraries: {added} new, {removed} removed"),
            });
        }
    }

    pub(super) fn add_paths(&mut self, paths: Vec<PathBuf>) {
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
            if self.library.upsert(game) {
                added += 1;
            }
        }
        if added > 0 {
            self.library.sort_console();
            self.restore_selection(first_added);
            self.refresh_library_meta();
            self.sync_row_to_selected();
            self.library.save();
            self.queue_missing_icons();
            self.toast(format!("Добавлено игр: {added}"));
        }
    }

    pub(super) fn add_game_dialog(&mut self) {
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter("Игры", &["exe", "lnk", "url", "html", "htm", "bat"])
            .set_title("Добавить игру")
            .pick_files()
        {
            self.add_paths(paths);
        }
    }

    pub(super) fn launch_selected(&mut self) {
        let Some(game) = self.library.games.get(self.selected).cloned() else {
            return;
        };
        let now_ms = self.started.elapsed().as_millis() as u64;
        if let Err(msg) = self.launch_guard.try_acquire(&game.id, now_ms) {
            self.toast(format!("{}: {msg}", game.title));
            return;
        }
        match launch(&game) {
            Ok(launched) => {
                if let Launched::Process(child) = launched {
                    self.launch_guard.mark_running(&game.id);
                    self.running = Some((game.id.clone(), child, Instant::now()));
                }
                if let Some(g) = self.library.games.iter_mut().find(|g| g.id == game.id) {
                    g.last_played = Some(now_unix());
                }
                self.library.sort_console();
                self.restore_selection(Some(game.id.clone()));
                self.library.save();
                self.feedback(UiSound::Launch);
                self.toast(format!("Запускаем: {}", game.title));
            }
            Err(e) => {
                self.launch_guard.mark_finished(&game.id);
                self.toast(e);
            }
        }
    }

    pub(super) fn remove_selected(&mut self) {
        if self.selected >= self.library.games.len() {
            return;
        }
        let game = self.library.games[self.selected].clone();
        let imported = game.source.is_imported();
        if imported {
            // Скрываем: обновление источника её не вернёт, вернуть
            // можно в настройках («Показать скрытые игры»).
            self.library.hide(&game.id);
        } else {
            self.library.games.retain(|g| g.id != game.id);
        }
        self.textures.remove(&game.id);
        self.backdrops.remove(&game.id);
        self.selected = self
            .selected
            .min(self.library.games.len().saturating_sub(1));
        self.settings.selected_game_id = self.selected_id();
        self.mark_settings_dirty();
        self.refresh_library_meta();
        self.sync_row_to_selected();
        self.library.save();
        self.feedback(UiSound::Back);
        self.toast(if imported {
            format!(
                "Скрыто из библиотеки: {} (вернуть — в настройках)",
                game.title
            )
        } else {
            format!("Удалено из библиотеки: {}", game.title)
        });
    }

    pub(super) fn toggle_favorite_selected(&mut self) {
        let Some(game) = self.library.games.get_mut(self.selected) else {
            return;
        };
        game.favorite = !game.favorite;
        let (title, favorite) = (game.title.clone(), game.favorite);
        let selected_id = self.selected_id();
        self.library.save();
        self.refresh_library_meta();
        self.restore_selection(selected_id);
        self.feedback(UiSound::Confirm);
        self.toast(if favorite {
            format!("В избранном: {title}")
        } else {
            format!("Убрано из избранного: {title}")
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
        if let Some(game) = self.library.games.get(self.selected) {
            self.context_menu = Some(ContextMenu {
                game_id: game.id.clone(),
                focus: 0,
            });
            self.feedback(UiSound::Confirm);
        }
    }

    pub(super) fn activate_context_item(&mut self, item: ContextItem) {
        let Some(game) = self.library.games.get(self.selected).cloned() else {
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
                    focus_row: 0,
                    focus_col: 0,
                    in_results: false,
                    result_focus: 0,
                });
            }
            ContextItem::Cover => {
                self.context_menu = None;
                self.change_cover_dialog(&game.id);
            }
            ContextItem::Folder => {
                self.context_menu = None;
                if let Err(e) = open_folder(&game) {
                    self.toast(e);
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
            .add_filter("Картинки", &["jpg", "jpeg", "png", "webp"])
            .set_title("Обложка игры")
            .pick_file()
        else {
            return;
        };
        match exe_icon::install_custom_cover(game_id, &path) {
            Ok(cached) => {
                if let Some(game) = self.library.games.iter_mut().find(|g| g.id == game_id) {
                    game.cover = Some(cached);
                    game.custom_cover = true;
                }
                self.textures.remove(game_id);
                self.cover_img_failed.remove(game_id);
                self.library.save();
                self.feedback(UiSound::Confirm);
                self.toast("Обложка обновлена");
            }
            Err(e) => self.toast(e),
        }
    }

    // --- Поиск и экранная клавиатура -------------------------------------

    pub(super) fn open_search(&mut self) {
        self.keyboard = Some(KeyboardState {
            mode: KbMode::Search,
            buffer: String::new(),
            layout_ru: self.lang() == Lang::Ru,
            focus_row: 0,
            focus_col: 0,
            in_results: false,
            result_focus: 0,
        });
        self.feedback(UiSound::Confirm);
    }

    pub(super) fn close_keyboard(&mut self) {
        self.keyboard = None;
        self.feedback(UiSound::Back);
    }

    /// Завершение ввода: поиск — переход к игре, переименование — сохранить.
    pub(super) fn finish_keyboard(&mut self) {
        let Some(kb) = self.keyboard.take() else {
            return;
        };
        match kb.mode {
            KbMode::Search => {
                let results = search_indices(&self.library.games, &kb.buffer);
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
                    self.toast("Название не может быть пустым");
                    return;
                }
                if let Some(game) = self.library.games.iter_mut().find(|g| g.id == game_id) {
                    game.title = title.clone();
                    game.renamed = true;
                }
                self.library.save();
                self.refresh_library_meta();
                self.feedback(UiSound::Confirm);
                self.toast(format!("Новое название: {title}"));
            }
        }
    }
}

pub(super) fn spawn_cover_download(
    tx: Sender<(String, Option<PathBuf>)>,
    game_id: String,
    appid: u32,
) {
    std::thread::spawn(move || {
        let result = (|| {
            let dir = Library::covers_dir();
            let _ = std::fs::create_dir_all(&dir);
            let dest = dir.join(steam::cover_cache_name(appid));
            if dest.exists() && steam::validate_own_cache_path(&dest, appid) {
                return Some(dest);
            }
            // Только современный hashed-URL после проверки appid в пути.
            let (cover_url, _) = steam::asset_urls(appid)?;
            if !steam::validate_art_url(&cover_url, appid) {
                return None;
            }
            let agent = crate::net::agent();
            let mut resp = agent.get(&cover_url).call().ok()?;
            let bytes = resp.body_mut().read_to_vec().ok()?;
            if bytes.len() > 1024 && std::fs::write(&dest, &bytes).is_ok() {
                Some(dest)
            } else {
                None
            }
        })();
        let _ = tx.send((game_id, result));
    });
}
