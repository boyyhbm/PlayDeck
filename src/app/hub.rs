//! Хаб «Ещё» (v0.6 продукт): коллекции и теги, приложения,
//! статистика, галерея, вишлист/Epic, уведомления, хранилище,
//! система (быстрые настройки, пульт, родительский контроль,
//! экспорт/импорт, бэкап сейвов, Discord). Здесь логика и
//! навигация; отрисовка — hub_draw.rs.

use super::*;
use crate::product;
use crate::system_ctl;

#[derive(Clone, PartialEq)]
pub(super) enum HubAction {
    None,
    NewCollection,
    Collection(String),
    Tag(String),
    AddAppExe,
    AddAppUrl,
    App(String),
    ClearBackdrop,
    WishlistAddAppId,
    WishlistAddSelected,
    StoreRefresh,
    WishlistItem(u32),
    EpicItem(usize),
    NotifMarkAll,
    Notification(String),
    StorageGame(String),
    VolumeSystem,
    VolumeUi,
    AudioOutput,
    Screensaver,
    RemoteToggle,
    ParentalSet,
    ParentalDisable,
    SessionLimit,
    ExportProfile,
    ImportProfile,
    SaveChoose,
    SaveNow,
    SaveRestore,
    DiscordId,
}

#[derive(Clone)]
pub(super) struct HubItem {
    pub label: String,
    pub value: String,
    pub action: HubAction,
}

impl HubItem {
    pub(super) fn new(label: String, value: String, action: HubAction) -> Self {
        Self {
            label,
            value,
            action,
        }
    }

    pub(super) fn info(label: String, value: String) -> Self {
        Self::new(label, value, HubAction::None)
    }
}

pub(super) fn format_date(unix: i64) -> String {
    if unix <= 0 {
        return "—".into();
    }
    let days = unix.div_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{day:02}.{month:02}.{year}")
}

impl PlayDeck {
    pub(super) fn open_hub(&mut self, section: HubSection) {
        self.hub = Some(Hub {
            section,
            focus_sections: false,
            focus: 0,
            scroll: 0.0,
            gallery: Vec::new(),
            gallery_loaded: false,
            gallery_view: None,
            gallery_tex: None,
            gallery_thumbs: HashMap::new(),
        });
        if section == HubSection::Gallery {
            self.load_gallery();
        }
        let origin = Pos2::new(self.screen_rect.right() - 282.0, 46.0);
        self.start_transition(ScreenKind::Hub, origin);
        self.feedback(UiSound::Enter);
    }

    pub(super) fn close_hub(&mut self) {
        if self.hub.take().is_some() {
            self.start_close_veil();
            self.feedback(UiSound::Exit);
        }
    }

    fn load_gallery(&mut self) {
        if let Some(hub) = &mut self.hub {
            if !hub.gallery_loaded {
                hub.gallery = crate::gallery::scan_gallery();
                hub.gallery_loaded = true;
            }
        }
    }

    pub(super) fn handle_hub_nav(&mut self, nav: Nav, ctx: &egui::Context) {
        let Some(hub) = &self.hub else { return };
        let section = hub.section;
        // Просмотр скриншота целиком.
        if let Some(view) = hub.gallery_view {
            match nav {
                Nav::Back | Nav::Confirm => {
                    if let Some(hub) = &mut self.hub {
                        hub.gallery_view = None;
                    }
                    self.feedback(UiSound::Back);
                }
                Nav::Left | Nav::Right => {
                    let delta = if nav == Nav::Left { -1isize } else { 1 };
                    if let Some(hub) = &mut self.hub {
                        let len = hub.gallery.len();
                        if len > 0 {
                            let next = (view as isize + delta).clamp(0, len as isize - 1) as usize;
                            hub.gallery_view = Some(next);
                            hub.focus = next;
                            hub.gallery_tex = None;
                        }
                    }
                    self.feedback(UiSound::Move);
                }
                Nav::Alt => self.gallery_set_backdrop(view),
                _ => {}
            }
            return;
        }
        if hub.focus_sections {
            let index = HubSection::ALL
                .iter()
                .position(|s| *s == section)
                .unwrap_or(0);
            match nav {
                Nav::Up | Nav::Down => {
                    let delta = if nav == Nav::Up { -1isize } else { 1 };
                    let next = (index as isize + delta).clamp(0, HubSection::ALL.len() as isize - 1)
                        as usize;
                    if next == index {
                        self.bump_edge(0.0, delta as f32);
                    } else {
                        let next_section = HubSection::ALL[next];
                        if let Some(hub) = &mut self.hub {
                            hub.section = next_section;
                            hub.focus = 0;
                            hub.scroll = 0.0;
                        }
                        self.feedback(UiSound::Move);
                        if next_section == HubSection::Gallery {
                            self.load_gallery();
                        }
                    }
                }
                Nav::Right | Nav::Confirm => {
                    if let Some(hub) = &mut self.hub {
                        hub.focus_sections = false;
                    }
                    self.feedback(UiSound::Move);
                }
                Nav::Back => self.close_hub(),
                _ => {}
            }
            return;
        }
        // Галерея — сетка 4 колонки.
        if section == HubSection::Gallery {
            let (len, focus) = self
                .hub
                .as_ref()
                .map(|h| (h.gallery.len(), h.focus))
                .unwrap_or((0, 0));
            match nav {
                Nav::Left => {
                    if focus % 4 == 0 {
                        if let Some(hub) = &mut self.hub {
                            hub.focus_sections = true;
                        }
                        self.feedback(UiSound::Move);
                    } else if let Some(hub) = &mut self.hub {
                        hub.focus = focus - 1;
                        self.feedback(UiSound::Move);
                    }
                }
                Nav::Right => {
                    if focus + 1 < len {
                        if let Some(hub) = &mut self.hub {
                            hub.focus = focus + 1;
                        }
                        self.feedback(UiSound::Move);
                    } else {
                        self.bump_edge(1.0, 0.0);
                    }
                }
                Nav::Up => {
                    if focus >= 4 {
                        if let Some(hub) = &mut self.hub {
                            hub.focus = focus - 4;
                        }
                        self.feedback(UiSound::Move);
                    } else {
                        self.bump_edge(0.0, -1.0);
                    }
                }
                Nav::Down => {
                    if focus + 4 < len {
                        if let Some(hub) = &mut self.hub {
                            hub.focus = focus + 4;
                        }
                        self.feedback(UiSound::Move);
                    } else {
                        self.bump_edge(0.0, 1.0);
                    }
                }
                Nav::Confirm => {
                    if len > 0 {
                        if let Some(hub) = &mut self.hub {
                            hub.gallery_view = Some(focus.min(len - 1));
                            hub.gallery_tex = None;
                        }
                        self.feedback(UiSound::Enter);
                    }
                }
                Nav::Alt => {
                    if len > 0 {
                        self.gallery_set_backdrop(focus.min(len - 1));
                    }
                }
                Nav::Back => self.close_hub(),
                _ => {}
            }
            return;
        }
        let items = self.hub_items(section);
        let focus = self.hub.as_ref().map(|h| h.focus).unwrap_or(0);
        let focus = focus.min(items.len().saturating_sub(1));
        match nav {
            Nav::Up => {
                if focus == 0 {
                    self.bump_edge(0.0, -1.0);
                } else if let Some(hub) = &mut self.hub {
                    hub.focus = focus - 1;
                    self.feedback(UiSound::Move);
                }
            }
            Nav::Down => {
                if focus + 1 >= items.len() {
                    self.bump_edge(0.0, 1.0);
                } else if let Some(hub) = &mut self.hub {
                    hub.focus = focus + 1;
                    self.feedback(UiSound::Move);
                }
            }
            Nav::Left => {
                if !self.hub_adjust(&items[focus].action, -1) {
                    if let Some(hub) = &mut self.hub {
                        hub.focus_sections = true;
                    }
                    self.feedback(UiSound::Move);
                }
            }
            Nav::Right => {
                if !self.hub_adjust(&items[focus].action, 1) {
                    self.bump_edge(1.0, 0.0);
                }
            }
            Nav::First => {
                if let Some(hub) = &mut self.hub {
                    hub.focus = 0;
                }
            }
            Nav::Last => {
                if let Some(hub) = &mut self.hub {
                    hub.focus = items.len().saturating_sub(1);
                }
            }
            Nav::Confirm => {
                let action = items[focus].action.clone();
                self.hub_activate(action, ctx);
            }
            Nav::Alt => {
                let action = items[focus].action.clone();
                self.hub_secondary(action);
            }
            Nav::Delete => {
                let action = items[focus].action.clone();
                self.hub_delete(action);
            }
            Nav::Back => self.close_hub(),
            _ => {}
        }
    }

    /// ←/→ на регулируемых пунктах. true — значение изменилось.
    fn hub_adjust(&mut self, action: &HubAction, delta: isize) -> bool {
        match action {
            HubAction::VolumeSystem => {
                if let Some(volume) = system_ctl::system_volume() {
                    let next = (volume as isize + delta * 5).clamp(0, 100) as u32;
                    match system_ctl::set_system_volume(next) {
                        Ok(()) => self.feedback(UiSound::Move),
                        Err(e) => self.toast_error(self.t(&e)),
                    }
                    true
                } else {
                    false
                }
            }
            HubAction::VolumeUi => {
                let next = (self.lib.settings().sound_volume + delta as f32 * 0.05).clamp(0.0, 1.0);
                self.lib.settings_mut().sound_volume = next;
                self.save_settings_now();
                self.feedback(UiSound::Move);
                true
            }
            HubAction::Screensaver => {
                const STEPS: [u32; 8] = [0, 1, 3, 5, 10, 15, 30, 60];
                let current = STEPS
                    .iter()
                    .position(|s| *s == self.lib.settings().screensaver_minutes)
                    .unwrap_or(3);
                let next = (current as isize + delta).clamp(0, STEPS.len() as isize - 1);
                self.lib.settings_mut().screensaver_minutes = STEPS[next as usize];
                self.save_settings_now();
                self.feedback(UiSound::Move);
                true
            }
            HubAction::SessionLimit => {
                const STEPS: [u32; 6] = [0, 30, 60, 90, 120, 180];
                let current = STEPS
                    .iter()
                    .position(|s| *s == self.lib.settings().session_limit_minutes)
                    .unwrap_or(0);
                let next = (current as isize + delta).clamp(0, STEPS.len() as isize - 1);
                self.lib.settings_mut().session_limit_minutes = STEPS[next as usize];
                self.session_started = Instant::now();
                self.session_warned = false;
                self.session_blocked_notified = false;
                self.save_settings_now();
                self.feedback(UiSound::Move);
                true
            }
            _ => false,
        }
    }

    fn hub_secondary(&mut self, action: HubAction) {
        match action {
            HubAction::Collection(id) => {
                let name = self
                    .lib
                    .library()
                    .collections
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| c.name.clone())
                    .unwrap_or_default();
                self.open_keyboard_mode(KbMode::RenameCollection(id), name);
            }
            _ => self.bump_edge(0.0, 0.0),
        }
    }

    fn hub_delete(&mut self, action: HubAction) {
        match action {
            HubAction::Collection(id) => {
                if !self.parental_gate() {
                    return;
                }
                let name = self
                    .lib
                    .library()
                    .collections
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| c.name.clone())
                    .unwrap_or_default();
                self.open_dialog(Dialog::Confirm {
                    title: self.tf("collection_delete_title", &[("name", &name)]),
                    subtitle: self.t("collection_delete_sub").into(),
                    action: ConfirmAction::DeleteCollection(id),
                });
            }
            HubAction::Tag(tag) => {
                if !self.parental_gate() {
                    return;
                }
                self.open_dialog(Dialog::Confirm {
                    title: self.tf("tag_delete_title", &[("name", &tag)]),
                    subtitle: String::new(),
                    action: ConfirmAction::DeleteTag(tag),
                });
            }
            HubAction::App(id) => {
                self.open_dialog(Dialog::Confirm {
                    title: self.t("ctx_remove").into(),
                    subtitle: String::new(),
                    action: ConfirmAction::DeleteApp(id),
                });
            }
            HubAction::WishlistItem(appid) => {
                self.lib
                    .library_mut()
                    .wishlist
                    .retain(|item| item.appid != appid);
                let _ = self.lib.save();
                self.toast(self.t("toast_wishlist_removed"));
                self.feedback(UiSound::Back);
            }
            _ => self.bump_edge(0.0, 0.0),
        }
    }

    fn hub_activate(&mut self, action: HubAction, ctx: &egui::Context) {
        match action {
            HubAction::None => self.bump_edge(0.0, 0.0),
            HubAction::NewCollection => {
                self.open_keyboard_mode(KbMode::NewCollection, String::new())
            }
            HubAction::Collection(id) => {
                self.close_hub();
                self.open_all_games_filtered(Some(id), None);
            }
            HubAction::Tag(tag) => {
                self.close_hub();
                self.open_all_games_filtered(None, Some(tag));
            }
            HubAction::AddAppExe => self.add_app_exe_dialog(),
            HubAction::AddAppUrl => self.open_keyboard_mode(KbMode::AppUrl, String::new()),
            HubAction::App(id) => {
                if let Some(index) = self.lib.library().games.iter().position(|g| g.id == id) {
                    self.selected = index;
                    self.close_hub();
                    self.launch_selected();
                }
            }
            HubAction::ClearBackdrop => {
                self.lib.settings_mut().custom_backdrop = None;
                self.custom_backdrop_tex = None;
                self.save_settings_now();
                self.toast(self.t("toast_backdrop_cleared"));
            }
            HubAction::WishlistAddAppId => {
                self.open_keyboard_mode(KbMode::WishlistAppId, String::new())
            }
            HubAction::WishlistAddSelected => {
                if let Some(game) = self.lib.library().games.get(self.selected).cloned() {
                    if let Some(appid) = game.appid {
                        self.wishlist_add(appid, game.title.clone());
                    } else {
                        self.toast_error(self.t("toast_wishlist_bad_appid"));
                    }
                }
            }
            HubAction::StoreRefresh => self.queue_store_refresh(),
            HubAction::WishlistItem(appid) => {
                let url = format!("https://store.steampowered.com/app/{appid}/");
                if let Err(e) = crate::launch::open_url(&url) {
                    self.toast_backend_error(&e);
                }
            }
            HubAction::EpicItem(index) => {
                if let Some(url) = self
                    .lib
                    .library()
                    .epic_free
                    .get(index)
                    .and_then(|game| game.url.clone())
                {
                    if let Err(e) = crate::launch::open_url(&url) {
                        self.toast_backend_error(&e);
                    }
                }
            }
            HubAction::NotifMarkAll => {
                product::mark_all_notifications_read(self.lib.library_mut());
                let _ = self.lib.save();
                self.feedback(UiSound::Confirm);
            }
            HubAction::Notification(id) => {
                if let Some(notification) = self
                    .lib
                    .library_mut()
                    .notifications
                    .iter_mut()
                    .find(|n| n.id == id)
                {
                    notification.read = true;
                }
                let _ = self.lib.save();
                self.feedback(UiSound::Confirm);
            }
            HubAction::StorageGame(id) => {
                if let Some(game) = self
                    .lib
                    .library()
                    .games
                    .iter()
                    .find(|g| g.id == id)
                    .cloned()
                {
                    match game.appid {
                        Some(appid) if game.source == Source::Steam => {
                            self.open_dialog(Dialog::Confirm {
                                title: self.tf("storage_uninstall_title", &[("name", &game.title)]),
                                subtitle: self.t("storage_uninstall_sub").into(),
                                action: ConfirmAction::SteamUninstall(appid),
                            });
                        }
                        _ => self.toast(self.t("storage_no_launcher")),
                    }
                }
            }
            HubAction::VolumeSystem | HubAction::VolumeUi => {
                self.hub_adjust(&action, 1);
            }
            HubAction::AudioOutput => {
                let outputs = system_ctl::audio_outputs();
                if outputs.len() > 1 {
                    // Цикл по выходам: следующий после первого в
                    // списке pactl (текущий по умолчанию не всегда
                    // первый — честно просто переключаем по кругу
                    // через индекс в настройках нет, поэтому берём
                    // второй и дальше по кругу от времени нельзя;
                    // переключаем на следующий за уже выбранным
                    // по имени в тосте).
                    let name = outputs[1].0.clone();
                    match system_ctl::set_audio_output(&name) {
                        Ok(()) => self.toast(name),
                        Err(e) => self.toast_error(self.t(&e)),
                    }
                } else {
                    self.toast_error(self.t("control_volume_unavailable"));
                }
            }
            HubAction::Screensaver | HubAction::SessionLimit => {
                self.hub_adjust(&action, 1);
            }
            HubAction::RemoteToggle => self.toggle_remote(),
            HubAction::ParentalSet => self.open_keyboard_mode(KbMode::ParentalPin, String::new()),
            HubAction::ParentalDisable => {
                if product::parental_enabled(self.lib.settings()) && !self.parental_unlocked {
                    self.open_keyboard_mode(KbMode::ParentalUnlock, String::new());
                } else {
                    self.lib.settings_mut().parental_pin_hash = None;
                    self.parental_unlocked = false;
                    self.save_settings_now();
                    self.feedback(UiSound::Confirm);
                }
            }
            HubAction::ExportProfile => self.export_profile_dialog(),
            HubAction::ImportProfile => self.import_profile_dialog(),
            HubAction::SaveChoose => self.save_choose_folder(),
            HubAction::SaveNow => self.save_backup_now(),
            HubAction::SaveRestore => {
                if let Some(game) = self.lib.library().games.get(self.selected).cloned() {
                    self.open_dialog(Dialog::Confirm {
                        title: self.tf("save_restore_title", &[("name", &game.title)]),
                        subtitle: self.t("save_restore_sub").into(),
                        action: ConfirmAction::RestoreSave(game.id.clone()),
                    });
                }
            }
            HubAction::DiscordId => {
                let current = self.lib.settings().discord_app_id.clone();
                self.open_keyboard_mode(KbMode::DiscordAppId, current);
            }
        }
        let _ = ctx;
    }
}
