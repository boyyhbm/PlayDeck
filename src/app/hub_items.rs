//! Пункты разделов хаба «Ещё» (логика — hub.rs).

use super::hub::{format_date, HubAction, HubItem};
use super::*;
use crate::product;
use crate::system_ctl;

impl PlayDeck {
    /// Пункты текущего раздела. Собираются при навигации и
    /// отрисовке из живых данных профиля.
    pub(super) fn hub_items(&mut self, section: HubSection) -> Vec<HubItem> {
        if let Some((cached_section, at, items)) = &self.hub_items_cache {
            if *cached_section == section && at.elapsed() < Duration::from_millis(500) {
                return items.clone();
            }
        }
        let items = self.build_hub_items(section);
        self.hub_items_cache = Some((section, Instant::now(), items.clone()));
        items
    }

    fn build_hub_items(&self, section: HubSection) -> Vec<HubItem> {
        let library = self.lib.library();
        match section {
            HubSection::Collections => {
                let mut items = vec![HubItem::new(
                    self.t("collection_new").into(),
                    "+".into(),
                    HubAction::NewCollection,
                )];
                if library.collections.is_empty() {
                    items.push(HubItem::info(
                        self.t("collection_empty").into(),
                        String::new(),
                    ));
                }
                for collection in &library.collections {
                    items.push(HubItem::new(
                        collection.name.clone(),
                        self.tf(
                            "collection_games",
                            &[("n", &collection.game_ids.len().to_string())],
                        ),
                        HubAction::Collection(collection.id.clone()),
                    ));
                }
                items.push(HubItem::info(self.t("tags_title").into(), String::new()));
                let tags = crate::rows::all_tags(&library.games);
                if tags.is_empty() {
                    items.push(HubItem::info(self.t("tags_empty").into(), String::new()));
                }
                for tag in tags {
                    let count = library
                        .games
                        .iter()
                        .filter(|g| g.tags.iter().any(|t| t == &tag))
                        .count();
                    items.push(HubItem::new(
                        format!("#{tag}"),
                        count.to_string(),
                        HubAction::Tag(tag),
                    ));
                }
                items
            }
            HubSection::Apps => {
                let mut items = vec![
                    HubItem::new(
                        self.t("apps_add_exe").into(),
                        "+".into(),
                        HubAction::AddAppExe,
                    ),
                    HubItem::new(
                        self.t("apps_add_url").into(),
                        "+".into(),
                        HubAction::AddAppUrl,
                    ),
                ];
                let apps: Vec<&Game> = library.games.iter().filter(|g| g.is_app).collect();
                if apps.is_empty() {
                    items.push(HubItem::info(self.t("apps_empty").into(), String::new()));
                }
                for app in apps {
                    items.push(HubItem::new(
                        app.title.clone(),
                        app.target.clone().unwrap_or_default(),
                        HubAction::App(app.id.clone()),
                    ));
                }
                items
            }
            HubSection::Stats => {
                let report = product::profile_report(library);
                let mut items = vec![
                    HubItem::info(
                        self.t("stats_total_games").into(),
                        report.total_games.to_string(),
                    ),
                    HubItem::info(
                        self.t("stats_total_time").into(),
                        format_playtime(self.lang(), report.total_playtime_secs),
                    ),
                    HubItem::info(
                        self.t("stats_launches").into(),
                        report.total_launches.to_string(),
                    ),
                    HubItem::info(
                        self.t("stats_favorites").into(),
                        report.favorites.to_string(),
                    ),
                ];
                if report.achievements_total > 0 {
                    items.push(HubItem::info(
                        self.tf(
                            "stats_achievements",
                            &[
                                ("done", &report.achievements_unlocked.to_string()),
                                ("total", &report.achievements_total.to_string()),
                                ("games", &report.achievements_games.to_string()),
                            ],
                        ),
                        String::new(),
                    ));
                }
                items.push(HubItem::info(self.t("stats_top").into(), String::new()));
                for (title, secs, launches) in &report.top_games {
                    items.push(HubItem::info(
                        title.clone(),
                        format!("{} · {}×", format_playtime(self.lang(), *secs), launches),
                    ));
                }
                items.push(HubItem::info(self.t("stats_monthly").into(), String::new()));
                if report.monthly.is_empty() {
                    items.push(HubItem::info(
                        self.t("stats_no_history").into(),
                        String::new(),
                    ));
                }
                let max_secs = report.monthly.iter().map(|(_, s)| *s).max().unwrap_or(1);
                for (month, secs) in &report.monthly {
                    let bar_len = ((*secs as f64 / max_secs as f64) * 24.0).round() as usize;
                    items.push(HubItem::info(
                        format_date(*month),
                        format!(
                            "{} {}",
                            "—".repeat(bar_len.max(1)),
                            format_playtime(self.lang(), *secs)
                        ),
                    ));
                }
                items.push(HubItem::info(self.t("stats_yearly").into(), String::new()));
                for (year, secs, best) in &report.yearly {
                    items.push(HubItem::info(
                        self.tf(
                            "stats_year_line",
                            &[
                                ("year", &year.to_string()),
                                ("time", &format_playtime(self.lang(), *secs)),
                                ("game", best.as_deref().unwrap_or("—")),
                            ],
                        ),
                        String::new(),
                    ));
                }
                items
            }
            HubSection::Gallery => {
                // Галерея рисуется сеткой отдельно (hub_draw).
                vec![HubItem::info(self.t("hub_gallery").into(), String::new())]
            }
            HubSection::Wishlist => {
                let mut items = vec![
                    HubItem::new(
                        self.t("wishlist_add_appid").into(),
                        "+".into(),
                        HubAction::WishlistAddAppId,
                    ),
                    HubItem::new(
                        self.t("wishlist_add_selected").into(),
                        "+".into(),
                        HubAction::WishlistAddSelected,
                    ),
                    HubItem::new(
                        self.t("wishlist_refresh").into(),
                        "↻".into(),
                        HubAction::StoreRefresh,
                    ),
                ];
                if library.wishlist.is_empty() {
                    items.push(HubItem::info(
                        self.t("wishlist_empty").into(),
                        String::new(),
                    ));
                }
                for item in &library.wishlist {
                    let mut value = match &item.price_final {
                        Some(price) if item.discount_percent > 0 => format!(
                            "{} · {}",
                            price,
                            self.tf(
                                "wishlist_discount",
                                &[("pct", &item.discount_percent.to_string())]
                            )
                        ),
                        Some(price) => price.clone(),
                        None => self.t("wishlist_no_price").into(),
                    };
                    if let Some(fetched) = item.fetched_unix {
                        value.push_str(&format!(
                            " · {}",
                            self.tf("wishlist_cached", &[("date", &format_date(fetched))])
                        ));
                    }
                    if let Some(news) = &item.news_title {
                        value.push_str(&format!(" · {news}"));
                    }
                    items.push(HubItem::new(
                        item.title.clone(),
                        value,
                        HubAction::WishlistItem(item.appid),
                    ));
                }
                items.push(HubItem::info(
                    self.t("epic_free_title").into(),
                    library
                        .epic_fetched_unix
                        .map(|at| self.tf("wishlist_cached", &[("date", &format_date(at))]))
                        .unwrap_or_default(),
                ));
                if library.epic_free.is_empty() {
                    items.push(HubItem::info(
                        self.t("epic_free_empty").into(),
                        String::new(),
                    ));
                }
                for (index, game) in library.epic_free.iter().enumerate() {
                    items.push(HubItem::new(
                        game.title.clone(),
                        game.ends_unix
                            .map(|ends| self.tf("epic_free_until", &[("date", &format_date(ends))]))
                            .unwrap_or_default(),
                        HubAction::EpicItem(index),
                    ));
                }
                items
            }
            HubSection::Notifications => {
                let mut items = vec![HubItem::new(
                    self.t("notif_mark_all").into(),
                    self.tf(
                        "notif_unread",
                        &[("n", &product::unread_notifications(library).to_string())],
                    ),
                    HubAction::NotifMarkAll,
                )];
                if library.notifications.is_empty() {
                    items.push(HubItem::info(self.t("notif_empty").into(), String::new()));
                }
                for notification in library.notifications.iter().rev() {
                    items.push(HubItem::new(
                        format!(
                            "{}{}",
                            if notification.read { "" } else { "● " },
                            notification.title
                        ),
                        format!(
                            "{} · {}",
                            format_date(notification.created_unix),
                            notification.body
                        ),
                        HubAction::Notification(notification.id.clone()),
                    ));
                }
                items
            }
            HubSection::Storage => {
                let report = product::storage_report(library);
                let mut items = vec![HubItem::info(
                    self.tf(
                        "storage_total",
                        &[(
                            "size",
                            &format_size_or_empty(self.lang(), report.total_bytes),
                        )],
                    ),
                    if report.unknown_size > 0 {
                        self.tf(
                            "storage_unknown",
                            &[("n", &report.unknown_size.to_string())],
                        )
                    } else {
                        String::new()
                    },
                )];
                for (id, title, bytes, _) in report.biggest.iter().take(30) {
                    items.push(HubItem::new(
                        title.clone(),
                        format_size_or_empty(self.lang(), *bytes),
                        HubAction::StorageGame(id.clone()),
                    ));
                }
                items
            }
            HubSection::System => {
                let settings = self.lib.settings();
                let volume_value = match system_ctl::system_volume() {
                    Some(volume) => format!("{volume}%"),
                    None => self.t("control_volume_unavailable").into(),
                };
                let pad_value = match (&self.pads.name, self.pads.power) {
                    (Some(name), Some(power)) => {
                        format!("{name} · {}", power.label(self.lang() == Lang::Ru))
                    }
                    (Some(name), None) => {
                        format!("{name} · {}", self.t("control_pad_unknown"))
                    }
                    _ => self.t("pad_none").into(),
                };
                let remote_value = match &self.remote_server {
                    Some(server) => format!("{} · PIN {}", server.url, server.pin),
                    None => self.t("remote_off").into(),
                };
                let selected = library.games.get(self.selected);
                let backup_config = selected
                    .and_then(|game| library.save_backups.iter().find(|b| b.game_id == game.id));
                vec![
                    HubItem::new(
                        self.t("control_volume").into(),
                        volume_value,
                        HubAction::VolumeSystem,
                    ),
                    HubItem::new(
                        self.t("control_ui_volume").into(),
                        format!("{}%", (settings.sound_volume * 100.0).round() as i32),
                        HubAction::VolumeUi,
                    ),
                    HubItem::new(
                        self.t("control_audio_output").into(),
                        system_ctl::audio_outputs()
                            .first()
                            .map(|(_, label)| label.clone())
                            .unwrap_or_else(|| self.t("control_volume_unavailable").into()),
                        HubAction::AudioOutput,
                    ),
                    HubItem::info(
                        self.t("control_hdr").into(),
                        self.t("control_hdr_unavailable").into(),
                    ),
                    HubItem::info(self.t("control_pad").into(), pad_value),
                    HubItem::new(
                        self.t("screensaver").into(),
                        if settings.screensaver_minutes == 0 {
                            self.t("screensaver_off").into()
                        } else {
                            self.tf(
                                "power_timer_min",
                                &[("n", &settings.screensaver_minutes.to_string())],
                            )
                        },
                        HubAction::Screensaver,
                    ),
                    HubItem::new(
                        self.t("remote_title").into(),
                        remote_value,
                        HubAction::RemoteToggle,
                    ),
                    HubItem::info(self.t("remote_hint").into(), String::new()),
                    HubItem::new(
                        self.t("parental_title").into(),
                        if product::parental_enabled(settings) {
                            self.t("on").into()
                        } else {
                            self.t("off").into()
                        },
                        HubAction::ParentalSet,
                    ),
                    HubItem::info(self.t("parental_honest").into(), String::new()),
                    HubItem::new(
                        self.t("parental_disable").into(),
                        String::new(),
                        HubAction::ParentalDisable,
                    ),
                    HubItem::new(
                        self.t("session_limit").into(),
                        if settings.session_limit_minutes == 0 {
                            self.t("screensaver_off").into()
                        } else {
                            self.tf(
                                "power_timer_min",
                                &[("n", &settings.session_limit_minutes.to_string())],
                            )
                        },
                        HubAction::SessionLimit,
                    ),
                    HubItem::new(
                        self.tf(
                            "save_backup_title",
                            &[("name", selected.map(|g| g.title.as_str()).unwrap_or("—"))],
                        ),
                        backup_config
                            .map(|config| config.save_dir.display().to_string())
                            .unwrap_or_else(|| self.t("save_backup_none").into()),
                        HubAction::SaveChoose,
                    ),
                    HubItem::new(
                        self.t("save_backup_now").into(),
                        backup_config
                            .and_then(|config| config.last_backup_unix)
                            .map(|at| self.tf("save_backup_last", &[("date", &format_date(at))]))
                            .unwrap_or_default(),
                        HubAction::SaveNow,
                    ),
                    HubItem::new(
                        self.t("save_backup_restore").into(),
                        String::new(),
                        HubAction::SaveRestore,
                    ),
                    HubItem::new(
                        self.t("export_profile").into(),
                        String::new(),
                        HubAction::ExportProfile,
                    ),
                    HubItem::new(
                        self.t("import_profile").into(),
                        String::new(),
                        HubAction::ImportProfile,
                    ),
                    HubItem::new(
                        self.t("discord_title").into(),
                        if settings.discord_app_id.is_empty() {
                            self.t("discord_off").into()
                        } else {
                            settings.discord_app_id.clone()
                        },
                        HubAction::DiscordId,
                    ),
                    HubItem::new(
                        self.t("gallery_clear_backdrop").into(),
                        settings.custom_backdrop.clone().unwrap_or_default(),
                        HubAction::ClearBackdrop,
                    ),
                ]
            }
        }
    }
}
