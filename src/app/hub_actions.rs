//! Действия хаба: магазин, пульт, питание, бэкапы, экспорт.

use super::*;
use crate::product;
use crate::system_ctl::{self, PowerAction};

impl PlayDeck {
    pub(super) fn open_keyboard_mode(&mut self, mode: KbMode, buffer: String) {
        self.keyboard = Some(KeyboardState {
            mode,
            buffer,
            layout_ru: self.lang() == Lang::Ru,
            focus_row: 1,
            focus_col: 0,
            in_results: false,
            result_focus: 0,
            result_cols: 7,
        });
        self.feedback(UiSound::Enter);
    }

    /// Родительский барьер: true — можно продолжать; false —
    /// открыт ввод PIN (действие повторить после разблокировки).
    pub(super) fn parental_gate(&mut self) -> bool {
        if product::parental_enabled(self.lib.settings()) && !self.parental_unlocked {
            self.open_keyboard_mode(KbMode::ParentalUnlock, String::new());
            false
        } else {
            true
        }
    }

    pub(super) fn gallery_set_backdrop(&mut self, index: usize) {
        let path = self
            .hub
            .as_ref()
            .and_then(|hub| hub.gallery.get(index))
            .map(|shot| shot.path.display().to_string());
        if let Some(path) = path {
            self.lib.settings_mut().custom_backdrop = Some(path);
            self.custom_backdrop_tex = None;
            self.save_settings_now();
            self.toast(self.t("toast_backdrop_set"));
            self.feedback(UiSound::Confirm);
        }
    }

    pub(super) fn add_app_exe_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Apps", &["exe", "lnk", "bat", "html", "htm"])
            .set_title(self.t("apps_add_exe"))
            .pick_file()
        else {
            return;
        };
        let mut game = Game::local(path);
        game.is_app = true;
        game.trusted = true;
        let title = game.title.clone();
        self.lib.library_mut().upsert(game);
        self.lib.library_mut().sort_console();
        let _ = self.lib.save();
        self.refresh_library_meta();
        self.toast(self.tf("toast_app_added", &[("name", &title)]));
    }

    pub(super) fn add_app_url(&mut self, url: &str) {
        let url = url.trim();
        if url.is_empty() {
            self.toast_error(self.t("form_url_empty"));
            return;
        }
        let url = if url.contains("://") {
            url.to_string()
        } else {
            format!("https://{url}")
        };
        if let Err(e) = validate_web_url(&url) {
            self.toast_backend_error(&e);
            return;
        }
        let mut game = Game::browser(url, None);
        game.is_app = true;
        game.trusted = true;
        let title = game.title.clone();
        self.lib.library_mut().upsert(game);
        self.lib.library_mut().sort_console();
        let _ = self.lib.save();
        self.refresh_library_meta();
        self.toast(self.tf("toast_app_added", &[("name", &title)]));
    }

    pub(super) fn wishlist_add(&mut self, appid: u32, title: String) {
        let library = self.lib.library_mut();
        if !library.wishlist.iter().any(|item| item.appid == appid) {
            library.wishlist.push(crate::model::WishlistItem {
                appid,
                title: title.clone(),
                ..Default::default()
            });
        }
        let _ = self.lib.save();
        self.toast(self.tf("toast_wishlist_added", &[("name", &title)]));
        self.queue_store_refresh();
    }

    /// Фоновое обновление цен вишлиста и Epic. Офлайн: кэш с
    /// датой остаётся, тост честно говорит о недоступности.
    pub(super) fn queue_store_refresh(&mut self) {
        if self.store_rx.is_some() {
            return;
        }
        let appids: Vec<u32> = self
            .lib
            .library()
            .wishlist
            .iter()
            .map(|item| item.appid)
            .collect();
        let (tx, rx) = std::sync::mpsc::channel();
        self.store_rx = Some(rx);
        std::thread::Builder::new()
            .name("playdeck-store".into())
            .spawn(move || {
                let mut wishlist = Vec::new();
                let mut errors = 0;
                for appid in appids {
                    match crate::store_net::fetch_wishlist_item(appid) {
                        Ok(item) => wishlist.push(item),
                        Err(_) => errors += 1,
                    }
                }
                let epic = match crate::store_net::fetch_epic_free() {
                    Ok(games) => Some(games),
                    Err(_) => {
                        errors += 1;
                        None
                    }
                };
                let _ = tx.send(StoreUpdate {
                    wishlist,
                    epic,
                    errors,
                });
            })
            .ok();
    }

    pub(super) fn poll_store(&mut self) {
        let Some(rx) = &self.store_rx else { return };
        let Ok(update) = rx.try_recv() else { return };
        self.store_rx = None;
        let mut changed = false;
        for fresh in update.wishlist {
            if let Some(item) = self
                .lib
                .library_mut()
                .wishlist
                .iter_mut()
                .find(|item| item.appid == fresh.appid)
            {
                let old_discount = item.discount_percent;
                *item = fresh.clone();
                changed = true;
                if fresh.discount_percent > old_discount && fresh.discount_percent > 0 {
                    let title = self.tf(
                        "notif_discount",
                        &[
                            ("pct", &fresh.discount_percent.to_string()),
                            ("name", &fresh.title),
                        ],
                    );
                    product::push_notification(
                        self.lib.library_mut(),
                        &format!("discount:{}:{}", fresh.appid, fresh.discount_percent),
                        "discount",
                        title,
                        fresh.price_final.clone().unwrap_or_default(),
                    );
                }
            }
        }
        if let Some(epic) = update.epic {
            let known: Vec<String> = self
                .lib
                .library()
                .epic_free
                .iter()
                .map(|g| g.title.clone())
                .collect();
            for game in &epic {
                if !known.contains(&game.title) {
                    let title = self.tf("notif_epic_free", &[("name", &game.title)]);
                    product::push_notification(
                        self.lib.library_mut(),
                        &format!("epic:{}", game.title),
                        "epic_free",
                        title,
                        String::new(),
                    );
                }
            }
            self.lib.library_mut().epic_free = epic;
            self.lib.library_mut().epic_fetched_unix = Some(now_unix());
            changed = true;
        }
        if changed {
            let _ = self.lib.save();
        }
        if !self.store_quiet {
            if update.errors > 0 && !changed {
                self.toast_error(self.t("toast_store_offline"));
            } else if update.errors == 0 {
                self.toast(self.t("toast_store_updated"));
            }
        }
        self.store_quiet = false;
    }

    pub(super) fn toggle_remote(&mut self) {
        if self.remote_server.is_some() {
            self.remote_server = None;
            self.lib.settings_mut().remote_enabled = false;
            self.save_settings_now();
            self.toast(self.t("remote_off"));
        } else {
            match crate::remote::start_remote() {
                Ok(server) => {
                    let label = format!("{} · PIN {}", server.url, server.pin);
                    self.remote_server = Some(server);
                    self.lib.settings_mut().remote_enabled = true;
                    self.save_settings_now();
                    self.toast(label);
                }
                Err(e) => self.toast_error(e),
            }
        }
        self.feedback(UiSound::Confirm);
    }

    /// Команды телефона-пульта из фонового HTTP-сервера.
    pub(super) fn poll_remote(&mut self, ctx: &egui::Context) {
        let mut commands = Vec::new();
        if let Some(server) = &self.remote_server {
            while let Ok(command) = server.rx.try_recv() {
                commands.push(command);
            }
        }
        for command in commands {
            self.last_input = Instant::now();
            self.screensaver_active = false;
            match command {
                crate::remote::RemoteCommand::Nav(action) => {
                    let nav = match action.as_str() {
                        "left" => Some(Nav::Left),
                        "right" => Some(Nav::Right),
                        "up" => Some(Nav::Up),
                        "down" => Some(Nav::Down),
                        "confirm" => Some(Nav::Confirm),
                        "back" => Some(Nav::Back),
                        "menu" => Some(Nav::Menu),
                        "search" => Some(Nav::Search),
                        _ => None,
                    };
                    if let Some(nav) = nav {
                        self.handle_nav(nav, ctx);
                    }
                }
                crate::remote::RemoteCommand::Text(text) => {
                    if let Some(kb) = &mut self.keyboard {
                        kb.buffer = text;
                        kb.result_focus = 0;
                    } else {
                        self.open_search();
                        if let Some(kb) = &mut self.keyboard {
                            kb.buffer = text;
                        }
                    }
                }
            }
        }
    }

    pub(super) fn export_profile_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("JSON", &["json"])
            .set_file_name("playdeck-profile.json")
            .set_title(self.t("export_profile"))
            .save_file()
        else {
            return;
        };
        match product::export_profile_json(self.lib.profile()) {
            Ok(json) => match std::fs::write(&path, json) {
                Ok(()) => self.toast(self.t("toast_profile_exported")),
                Err(e) => self.toast_error(e.to_string()),
            },
            Err(e) => self.toast_error(e),
        }
    }

    pub(super) fn import_profile_dialog(&mut self) {
        if !self.parental_gate() {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("JSON", &["json"])
            .set_title(self.t("import_profile"))
            .pick_file()
        else {
            return;
        };
        let Ok(text) = std::fs::read_to_string(&path) else {
            self.toast_error(self.t("err_import_not_profile"));
            return;
        };
        match product::parse_profile_export(&text) {
            Ok(export) => {
                self.open_dialog(Dialog::Confirm {
                    title: self.t("import_confirm_title").into(),
                    subtitle: self.tf(
                        "import_confirm_sub",
                        &[
                            ("name", &export.name),
                            ("n", &export.library.games.len().to_string()),
                        ],
                    ),
                    action: ConfirmAction::ImportProfile(path),
                });
            }
            Err(e) => self.toast_error(self.t(&e)),
        }
    }

    pub(super) fn save_choose_folder(&mut self) {
        let Some(game) = self.lib.library().games.get(self.selected).cloned() else {
            return;
        };
        let Some(dir) = rfd::FileDialog::new()
            .set_title(self.t("save_backup_choose"))
            .pick_folder()
        else {
            return;
        };
        let library = self.lib.library_mut();
        match library
            .save_backups
            .iter_mut()
            .find(|b| b.game_id == game.id)
        {
            Some(config) => config.save_dir = dir,
            None => library.save_backups.push(crate::model::SaveBackupConfig {
                game_id: game.id.clone(),
                save_dir: dir,
                last_backup_unix: None,
                last_backup_path: None,
            }),
        }
        let _ = self.lib.save();
        self.feedback(UiSound::Confirm);
    }

    pub(super) fn save_backup_now(&mut self) {
        let Some(game) = self.lib.library().games.get(self.selected).cloned() else {
            return;
        };
        let Some(config) = self
            .lib
            .library()
            .save_backups
            .iter()
            .find(|b| b.game_id == game.id)
            .cloned()
        else {
            self.toast_error(self.t("save_backup_none"));
            return;
        };
        match crate::save_backup::make_backup(&game.id, &config.save_dir) {
            Ok((path, report)) => {
                if let Some(config) = self
                    .lib
                    .library_mut()
                    .save_backups
                    .iter_mut()
                    .find(|b| b.game_id == game.id)
                {
                    config.last_backup_unix = Some(now_unix());
                    config.last_backup_path = Some(path);
                }
                let _ = self.lib.save();
                self.toast(self.tf(
                    "toast_save_backup_done",
                    &[("n", &report.files.to_string())],
                ));
            }
            Err(e) => self.toast_error(self.t(&e)),
        }
    }

    /// Исполнение подтверждённого действия (Dialog::Confirm).
    pub(super) fn execute_confirm(&mut self, action: ConfirmAction, ctx: &egui::Context) {
        match action {
            ConfirmAction::DeleteCollection(id) => {
                product::delete_collection(self.lib.library_mut(), &id);
                let _ = self.lib.save();
                self.refresh_library_meta();
                self.toast(self.t("toast_collection_deleted"));
            }
            ConfirmAction::DeleteTag(tag) => {
                for game in &mut self.lib.library_mut().games {
                    product::remove_tag(game, &tag);
                }
                let _ = self.lib.save();
                self.refresh_library_meta();
            }
            ConfirmAction::SteamUninstall(appid) => {
                let uri = product::steam_uninstall_uri(appid);
                if let Err(e) = crate::launch::open_url(&uri) {
                    self.toast_backend_error(&e);
                }
            }
            ConfirmAction::RestoreSave(game_id) => {
                let config = self
                    .lib
                    .library()
                    .save_backups
                    .iter()
                    .find(|b| b.game_id == game_id)
                    .cloned();
                let backup = crate::save_backup::list_backups(&game_id)
                    .into_iter()
                    .find(|path| {
                        !path
                            .file_name()
                            .map(|n| n.to_string_lossy().starts_with("pre-restore"))
                            .unwrap_or(false)
                    });
                match (config, backup) {
                    (Some(config), Some(backup)) => {
                        match crate::save_backup::restore_backup(
                            &game_id,
                            &config.save_dir,
                            &backup,
                        ) {
                            Ok(_) => self.toast(self.t("toast_save_restored")),
                            Err(e) => self.toast_error(self.t(&e)),
                        }
                    }
                    _ => self.toast_error(self.t("err_backup_missing")),
                }
            }
            ConfirmAction::ImportProfile(path) => {
                let parsed = std::fs::read_to_string(&path)
                    .map_err(|_| "err_import_not_profile".to_string())
                    .and_then(|text| product::parse_profile_export(&text));
                match parsed {
                    Ok(export) => {
                        self.lib.replace_active_profile(export);
                        self.refresh_library_meta();
                        self.restore_selection(None);
                        self.toast(self.t("toast_profile_imported"));
                    }
                    Err(e) => self.toast_error(self.t(&e)),
                }
            }
            ConfirmAction::Power(action) => self.execute_power_action(action, ctx),
            ConfirmAction::CloseGame { pid, title, .. } => {
                // Диалог уже вывел PlayDeck вперёд; fullscreen
                // и foreground восстановит исход закрытия.
                self.close_running_game(ctx, pid, title);
            }
            ConfirmAction::DeleteApp(id) => {
                self.lib.library_mut().games.retain(|g| g.id != id);
                product::forget_game(self.lib.library_mut(), &id);
                let _ = self.lib.save_sync();
                self.refresh_library_meta();
                self.toast(self.t("toast_app_removed"));
            }
        }
    }

    // --- Меню питания ---------------------------------------------------

    pub(super) fn open_power_menu(&mut self) {
        self.power_menu = Some(PowerMenu {
            focus: 0,
            timer_minutes: 0,
        });
        let origin = Pos2::new(self.screen_rect.right() - 26.0, 46.0);
        self.start_transition(ScreenKind::Power, origin);
        self.feedback(UiSound::Enter);
    }

    /// Пункты меню питания: действия + таймер + отмена таймера.
    pub(super) fn power_items(&self) -> Vec<(String, String)> {
        let mut items: Vec<(String, String)> = PowerAction::ALL
            .iter()
            .map(|action| (self.t(action.title_key()).into(), String::new()))
            .collect();
        let timer = self
            .power_menu
            .as_ref()
            .map(|menu| menu.timer_minutes)
            .unwrap_or(0);
        items.push((
            self.t("power_timer").into(),
            if timer == 0 {
                self.t("power_timer_off").into()
            } else {
                self.tf("power_timer_min", &[("n", &timer.to_string())])
            },
        ));
        items.push((self.t("power_timer_cancel").into(), String::new()));
        items
    }

    pub(super) fn handle_power_nav(&mut self, nav: Nav, ctx: &egui::Context) {
        let Some(menu) = &self.power_menu else { return };
        let focus = menu.focus;
        let total = PowerAction::ALL.len() + 2;
        let timer_index = PowerAction::ALL.len();
        match nav {
            Nav::Up => {
                if focus == 0 {
                    self.bump_edge(0.0, -1.0);
                } else if let Some(menu) = &mut self.power_menu {
                    menu.focus = focus - 1;
                    self.feedback(UiSound::Move);
                }
            }
            Nav::Down => {
                if focus + 1 >= total {
                    self.bump_edge(0.0, 1.0);
                } else if let Some(menu) = &mut self.power_menu {
                    menu.focus = focus + 1;
                    self.feedback(UiSound::Move);
                }
            }
            Nav::Left | Nav::Right if focus == timer_index => {
                const STEPS: [u32; 6] = [0, 15, 30, 60, 90, 120];
                let current = STEPS
                    .iter()
                    .position(|s| {
                        *s == self
                            .power_menu
                            .as_ref()
                            .map(|m| m.timer_minutes)
                            .unwrap_or(0)
                    })
                    .unwrap_or(0);
                let delta = if nav == Nav::Right { 1isize } else { -1 };
                let next = (current as isize + delta).clamp(0, STEPS.len() as isize - 1);
                if let Some(menu) = &mut self.power_menu {
                    menu.timer_minutes = STEPS[next as usize];
                }
                self.feedback(UiSound::Move);
            }
            Nav::Confirm => {
                if focus < PowerAction::ALL.len() {
                    let action = PowerAction::ALL[focus];
                    self.power_menu = None;
                    match action {
                        PowerAction::ExitApp => self.open_dialog(Dialog::Power),
                        PowerAction::Lock => self.execute_power_action(action, ctx),
                        _ => {
                            self.open_dialog(Dialog::Confirm {
                                title: self.tf(
                                    "power_confirm_title",
                                    &[("action", self.t(action.title_key()))],
                                ),
                                subtitle: self.t("power_confirm_sub").into(),
                                action: ConfirmAction::Power(action),
                            });
                        }
                    }
                } else if focus == timer_index {
                    let minutes = self
                        .power_menu
                        .as_ref()
                        .map(|m| m.timer_minutes)
                        .unwrap_or(0);
                    if minutes == 0 {
                        self.bump_edge(0.0, 0.0);
                    } else {
                        match system_ctl::schedule_shutdown(minutes) {
                            Ok(()) => {
                                self.power_menu = None;
                                self.toast(
                                    self.tf(
                                        "toast_power_timer_set",
                                        &[("n", &minutes.to_string())],
                                    ),
                                );
                            }
                            Err(e) => self.toast_error(self.t(&e)),
                        }
                    }
                } else {
                    match system_ctl::cancel_shutdown_timer() {
                        Ok(()) => self.toast(self.t("toast_power_timer_cancelled")),
                        Err(e) => self.toast_error(self.t(&e)),
                    }
                }
            }
            Nav::Back => {
                self.power_menu = None;
                self.start_close_veil();
                self.feedback(UiSound::Back);
            }
            _ => {}
        }
    }

    pub(super) fn execute_power_action(&mut self, action: PowerAction, ctx: &egui::Context) {
        // Данные сохраняем до сна/выключения.
        self.save_settings_now();
        let _ = self.lib.save_sync();
        match system_ctl::execute_power(action) {
            Ok(()) => {
                if matches!(action, PowerAction::Shutdown | PowerAction::Restart) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Err(e) => {
                crate::log::error(format!("питание {action:?}: {e}"));
                self.toast_error(self.t(&e));
                self.feedback_error();
            }
        }
    }

    // --- Выбор коллекции из контекстного меню ---------------------------

    pub(super) fn handle_collection_picker_nav(&mut self, nav: Nav) {
        let Some(picker) = &self.collection_picker else {
            return;
        };
        let total = self.lib.library().collections.len() + 1;
        let focus = picker.focus.min(total - 1);
        match nav {
            Nav::Up => {
                if focus == 0 {
                    self.bump_edge(0.0, -1.0);
                } else if let Some(picker) = &mut self.collection_picker {
                    picker.focus = focus - 1;
                    self.feedback(UiSound::Move);
                }
            }
            Nav::Down => {
                if focus + 1 >= total {
                    self.bump_edge(0.0, 1.0);
                } else if let Some(picker) = &mut self.collection_picker {
                    picker.focus = focus + 1;
                    self.feedback(UiSound::Move);
                }
            }
            Nav::Confirm => {
                let game_id = picker.game_id.clone();
                if focus == 0 {
                    self.collection_picker = None;
                    self.open_keyboard_mode(KbMode::NewCollection, String::new());
                    // Новая коллекция создастся пустой; игра
                    // добавляется повторным выбором — честно и
                    // без скрытого состояния.
                    return;
                }
                let Some(collection) = self.lib.library().collections.get(focus - 1).cloned()
                else {
                    self.collection_picker = None;
                    return;
                };
                let game_title = self
                    .lib
                    .library()
                    .games
                    .iter()
                    .find(|g| g.id == game_id)
                    .map(|g| g.title.clone())
                    .unwrap_or_default();
                let now_in =
                    product::toggle_in_collection(self.lib.library_mut(), &collection.id, &game_id)
                        .unwrap_or(false);
                let _ = self.lib.save();
                self.refresh_library_meta();
                self.toast(self.tf(
                    if now_in {
                        "toast_in_collection"
                    } else {
                        "toast_out_collection"
                    },
                    &[("game", &game_title), ("name", &collection.name)],
                ));
                self.feedback(UiSound::Confirm);
            }
            Nav::Back => {
                self.collection_picker = None;
                self.feedback(UiSound::Back);
            }
            _ => {}
        }
    }
}
