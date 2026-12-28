//! Действия с библиотекой на уровне приложения: скан, добавление,
//! запуск, удаление, избранное, контекстное меню, поиск.
//! Сами данные и сохранение — в LibraryService, арт — в ArtService;
//! здесь только оркестрация и обратная связь пользователю (тосты, звук).

use super::services::ScanBundle;
use super::*;

impl PlayDeck {
    pub(super) fn queue_scan(&mut self, manual: bool) {
        // Известные папки Xbox-игр: недоступный диск даст
        // частичный скан, а не «все Xbox-игры удалены».
        let known_xbox_dirs: Vec<PathBuf> = self
            .lib
            .library()
            .games
            .iter()
            .filter(|game| game.source == Source::Xbox)
            .filter_map(|game| game.install_dir.clone())
            .collect();
        if !self.scan.queue(manual, known_xbox_dirs, &self.tasks) && manual {
            self.toast(self.t("toast_scan_running"));
        }
    }

    /// Скан-задача упала/отменена: тихая ошибка с повтором
    /// с геймпада (баннер), библиотека не тронута.
    pub(super) fn apply_scan_failure(&mut self, manual: bool) {
        self.scan_failed = true;
        crate::log::warn("скан библиотек не завершился (задача прервана)");
        if manual {
            self.toast_error(self.t("state_scan_failed"));
            self.feedback_error();
        }
    }

    pub(super) fn apply_scan(&mut self, bundle: ScanBundle, manual: bool) {
        let selected_before = self.selected_id();
        let report = self.lib.apply_scan(bundle);
        if !report.any_source {
            self.scan_failed = true;
            self.partial_scan = false;
            if manual {
                self.toast(self.t("state_no_sources"));
            }
            return;
        }
        self.scan_failed = false;
        // Частичный скан — тихий статус, не ошибка: найденное
        // применено, удаления не делались.
        self.partial_scan = report.partial;
        self.restore_selection(selected_before);
        self.sanitize_covers();
        if report.changed {
            self.queue_missing_covers();
            self.queue_missing_icons();
        }
        if manual {
            self.toast(self.tf(
                "toast_libraries_updated",
                &[
                    ("total", &self.lib.library().games.len().to_string()),
                    ("added", &report.added.to_string()),
                    ("removed", &report.removed.to_string()),
                ],
            ));
        } else if report.added > 0 || report.removed > 0 {
            self.toast(self.tf(
                "toast_libraries_changed",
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
            self.toast(self.tf("toast_games_added", &[("n", &added.to_string())]));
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
        // Защёлка запуска: во время анимации/запуска игры ввод
        // запуска игнорируется полностью, каким бы путём он ни
        // пришёл (Confirm, Enter, клик, двойной клик). Остаточная
        // очередь ввода запускала вторую игру, которую никто
        // не выбирал.
        if self.confirm_launch_latched.is_some() {
            crate::log::warn(format!(
                "запуск проигнорирован: защёлка запуска активна (причина события: {})",
                self.pending_launch_cause
            ));
            self.pending_launch_cause = "ui";
            return;
        }
        // Родительский лимит сессии: запуск закрыт до PIN.
        if crate::product::session_limit_reached(
            self.lib.settings(),
            self.session_started.elapsed().as_secs(),
        ) && !self.parental_unlocked
        {
            self.toast_error(self.t("session_limit_reached"));
            self.open_keyboard_mode(KbMode::ParentalUnlock, String::new());
            return;
        }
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
        self.pending_launch_cause = "диалог подтверждения запуска";
        self.launch_game(&game);
    }

    fn launch_game(&mut self, game: &Game) {
        // Единая точка всех путей запуска: защёлка активна —
        // запуск игнорируется, каким бы событием он ни пришёл.
        if self.confirm_launch_latched.is_some() {
            crate::log::warn(format!(
                "запуск игры «{}» проигнорирован: защёлка запуска активна (причина события: {})",
                game.title, self.pending_launch_cause
            ));
            self.pending_launch_cause = "ui";
            return;
        }
        // Каждый запуск в лог с причиной: какое событие его
        // вызвало. Повторные запуски подряд при лагах должны
        // быть видны и объяснимы по playdeck.log.
        crate::log::info(format!(
            "запуск игры «{}» ({}), причина: {}",
            game.title, game.id, self.pending_launch_cause
        ));
        self.pending_launch_cause = "ui";
        let now_ms = self.started.elapsed().as_millis() as u64;
        if let Err(msg) = self.launch_guard.try_acquire(&game.id, now_ms) {
            // Двойной запуск: человеческий локализованный тост,
            // а не сырой ключ backend.
            let key = if msg == "err_already_launching" {
                "toast_already_launching"
            } else {
                "toast_already_running"
            };
            self.toast_error(self.tf(key, &[("title", &game.title)]));
            self.feedback_error();
            return;
        }
        // Защёлка с самого начала запуска, а не после успеха:
        // анимация запуска и ожидание лаунчера — именно то окно,
        // в которое остаточный ввод запускал вторую игру.
        self.confirm_launch_latched = Some(Instant::now());
        // Очередь событий геймпада, накопленная к этому моменту,
        // сбрасывается: она не должна доиграть после анимации.
        self.pads.drain_events();
        // Pid уже существующих копий exe: наблюдатель за процессом
        // игры не должен принять чужую копию за нашу.
        let will_detach = game.launch_uri.is_some()
            || matches!(game.source, Source::Steam | Source::SteamShortcut);
        // Эффективная цель поиска процесса: exe, а у Steam-игр,
        // где target нет (запуск через steam://), — папка
        // установки. Без этого процесс Steam-игры не находился
        // никогда и кнопке PS нечего было закрывать.
        let process_target: Option<String> = game
            .target
            .clone()
            .filter(|target| !target.contains("://"))
            .or_else(|| {
                game.install_dir
                    .as_ref()
                    .map(|dir| dir.display().to_string())
            });
        let preexisting_pids: Vec<u32> = match (&process_target, will_detach) {
            (Some(target), true) => {
                let processes = crate::proc_watch::list_processes_fresh();
                if target.to_lowercase().ends_with(".exe") {
                    processes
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
                        .collect()
                } else {
                    crate::proc_watch::processes_in_install_dir(&processes, target, &[])
                        .iter()
                        .map(|proc| proc.pid)
                        .collect()
                }
            }
            _ => Vec::new(),
        };
        match launch(game) {
            Ok(launched) => {
                let profile_id = self.lib.profile().id.clone();
                match launched {
                    Launched::Process(child) => {
                        self.launch_guard.mark_running(&game.id);
                        self.child_watcher.add(
                            profile_id,
                            game.id.clone(),
                            game.title.clone(),
                            child,
                            Instant::now(),
                        );
                    }
                    Launched::Detached => {
                        // Игра ушла в лаунчер источника (Epic/Steam/
                        // ярлык): следим за её процессом по exe,
                        // чтобы время в игре считалось для всех
                        // источников одинаково. Несколько игр могут
                        // отслеживаться одновременно.
                        if let Some(target) = &process_target {
                            if game.source != Source::Browser {
                                self.detached_watcher.add(
                                    profile_id,
                                    game.id.clone(),
                                    game.title.clone(),
                                    target.clone(),
                                    preexisting_pids,
                                    Instant::now(),
                                );
                            }
                        }
                    }
                }
                // Снимок достижений до сессии: после выхода
                // сравним и покажем новые (тост + уведомление).
                if let Some(appid) = game.appid {
                    if game.source == Source::Steam {
                        self.achievement_snapshots.insert(
                            game.id.clone(),
                            crate::steam::scan_achievement_details(appid),
                        );
                    }
                }
                // Discord Rich Presence — только со своим id.
                crate::discord::set_presence(
                    &self.lib.settings().discord_app_id.clone(),
                    game.title.clone(),
                    "PlayDeck".into(),
                );
                self.lib.mark_launched(&game.id);
                self.restore_selection(Some(game.id.clone()));
                self.feedback(UiSound::Launch);
                // «Кнопка PS» вооружается от факта запуска, а не
                // от найденного процесса: Steam/Epic могут не
                // отдать процесс наблюдателю (другой exe), и
                // раньше возврат молча не работал. Pid при
                // срабатывании ищем ещё раз по target.
                // Вооружаем только отслеживаемые игры: браузерная
                // игра или игра без цели процесса не создаёт
                // наблюдателя, и вооружение висело бы навсегда
                // (фоновый опрос + ложное running-состояние).
                let trackable = game.source != Source::Browser
                    && (self.child_watcher.is_watching(&game.id)
                        || self.detached_watcher.is_watching(&game.id)
                        || process_target.is_some());
                self.home_armed_game = trackable
                    .then(|| (game.id.clone(), game.title.clone(), process_target.clone()));
                crate::log::info(format!(
                    "кнопка PS: игра «{}» запущена из PlayDeck, возврат {}",
                    game.title,
                    if trackable {
                        "будет вооружён"
                    } else {
                        "не вооружается (игра не отслеживается)"
                    }
                ));
                if self.lib.settings().home_button {
                    // Подсказка называет реальные кнопки этого
                    // геймпада: у Manba One и подобных Guide нет,
                    // есть BACK и START; Xbox — View+Menu,
                    // DualSense — Create+Options.
                    let combo = HomeCombo::from_settings(&self.lib.settings().home_combo);
                    let buttons = match combo {
                        HomeCombo::Guide => "Guide".to_string(),
                        _ => match self.pads.kind {
                            PadKind::Xbox => "View+Menu".to_string(),
                            PadKind::DualSense => "Create+Options".to_string(),
                            _ => "Back+Start".to_string(),
                        },
                    };
                    self.toast(self.tf(
                        "toast_launching_home",
                        &[("title", &game.title), ("buttons", &buttons)],
                    ));
                } else {
                    self.toast(self.tf("toast_launching", &[("title", &game.title)]));
                }
            }
            Err(e) => {
                self.launch_guard.mark_finished(&game.id);
                // Запуск не состоялся: защёлку снимаем, чтобы
                // пользователь мог повторить осознанно.
                self.confirm_launch_latched = None;
                crate::log::error(format!("запуск игры {}: {e}", game.title));
                self.toast_backend_error(&e);
            }
        }
    }

    /// Опрос наблюдателей запущенных игр (несколько одновременно):
    /// завершение засчитывает время профилю запустившего, даже
    /// если активный профиль уже сменился.
    pub(super) fn poll_watchers(&mut self, ctx: &egui::Context, focused: bool) {
        let now = Instant::now();
        let mut events = self.child_watcher.poll(now);
        if !self.detached_watcher.is_empty() {
            let processes = crate::proc_watch::list_processes();
            events.extend(self.detached_watcher.poll(&processes, now));
        }
        for event in events {
            match event {
                crate::proc_watch::WatchEvent::Found {
                    game_id,
                    title,
                    pid,
                    ..
                } => {
                    self.launch_guard.mark_running(&game_id);
                    crate::log::info(format!(
                        "игра {title} запущена (pid {pid}), следим за завершением"
                    ));
                }
                crate::proc_watch::WatchEvent::Finished {
                    profile_id,
                    game_id,
                    title,
                    secs,
                } => {
                    if self
                        .home_armed_game
                        .as_ref()
                        .is_some_and(|(id, _, _)| *id == game_id)
                    {
                        self.home_armed_game = None;
                        crate::log::info(
                            "кнопка PS: игра завершена, возврат будет снят с вооружения",
                        );
                    }
                    self.lib
                        .add_playtime_to_profile(&profile_id, &game_id, secs);
                    self.launch_guard.mark_finished(&game_id);
                    // Новые достижения за сессию — тост и центр
                    // уведомлений. Нет локальных данных — молчим.
                    if let Some(before) = self.achievement_snapshots.remove(&game_id) {
                        let appid = self
                            .lib
                            .library()
                            .games
                            .iter()
                            .find(|g| g.id == game_id)
                            .and_then(|g| g.appid);
                        if let Some(appid) = appid {
                            let after = crate::steam::scan_achievement_details(appid);
                            for achievement in crate::steam::newly_unlocked(&before, &after) {
                                self.toast(
                                    self.tf(
                                        "toast_achievement_new",
                                        &[("name", achievement.title())],
                                    ),
                                );
                                let notif_title = self.tf("notif_achievement", &[("game", &title)]);
                                crate::product::push_notification(
                                    self.lib.library_mut(),
                                    &format!("achievement:{}:{}", game_id, achievement.api_name),
                                    "achievement",
                                    notif_title,
                                    achievement.title().to_string(),
                                );
                            }
                            if !after.is_empty() {
                                let _ = self.lib.save();
                            }
                        }
                    }
                    self.hero_cache = None;
                    self.last_input = Instant::now();
                    crate::log::info(format!(
                        "игра {title} завершена, засчитано {secs} с времени в игре"
                    ));
                    // Игра завершилась любым способом (вручную,
                    // краш, кнопка PS): PlayDeck обязан вернуться
                    // в активный режим. Раньше окно могло остаться
                    // без фокуса, и repaint навсегда уходил в
                    // троттлинг 500 мс (~2-3 fps). Если других игр
                    // не осталось и фокуса нет — поднимаем окно в
                    // fullscreen и включаем watchdog фокуса.
                    if !self.any_game_running() && !focused {
                        self.return_focus_pending_since = Some(Instant::now());
                        self.last_focus_reclaim = Some(Instant::now());
                        crate::log::info(
                            "окно: игра завершена, возвращаем PlayDeck на передний план",
                        );
                        self.bring_to_front(ctx);
                    }
                    ctx.request_repaint();
                }
                crate::proc_watch::WatchEvent::NotFound { game_id, title, .. } => {
                    // Процесс не нашёлся за таймаут: вооружение
                    // кнопки PS снимаем, иначе home_armed_game
                    // висел навсегда (фоновый опрос геймпада и
                    // ложное «игра запущена»). Закрывать всё равно
                    // нечего — pid неизвестен.
                    if self
                        .home_armed_game
                        .as_ref()
                        .is_some_and(|(id, _, _)| *id == game_id)
                    {
                        self.home_armed_game = None;
                    }
                    crate::log::warn(format!(
                        "процесс игры {title} не найден, время в игре не засчитается; \
                         возврат из игры снят с вооружения"
                    ));
                    self.launch_guard.mark_finished(&game_id);
                    ctx.request_repaint();
                }
            }
        }
    }

    /// «Кнопка PS»: пока запущена игра из PlayDeck, удержание
    /// Select+Start (Back+Start / View+Menu / Create+Options;
    /// Guide на Windows gilrs не отдаёт) закрывает игру и
    /// возвращает PlayDeck. Опрос — в фоновом потоке
    /// (HomeWatcher), не в кадре UI: полноэкранная игра
    /// перекрывает окно, и update() на Windows может не
    /// вызываться вовсе. Здесь только синхронизируем
    /// вооружение и забираем срабатывание.
    pub(super) fn poll_home_button(&mut self, ctx: &egui::Context) {
        self.poll_return_restore(ctx);
        // Исход фонового закрытия — тост.
        if let Some((title, rx)) = &self.home_close_rx {
            match rx.try_recv() {
                Ok(outcome) => {
                    let title = title.clone();
                    self.home_close_rx = None;
                    // Игра закрыта (или честно не закрылась) —
                    // только теперь PlayDeck на передний план в
                    // fullscreen. Раньше окно поднималось до
                    // закрытия и висело оконным поверх игры.
                    self.bring_to_front(ctx);
                    if outcome != crate::game_close::CloseOutcome::Failed
                        && self
                            .home_armed_game
                            .as_ref()
                            .is_some_and(|(_, armed_title, _)| *armed_title == title)
                    {
                        self.home_armed_game = None;
                    }
                    crate::log::info(format!(
                        "кнопка PS: закрытие игры «{title}» завершено: {outcome:?}"
                    ));
                    match outcome {
                        crate::game_close::CloseOutcome::Graceful
                        | crate::game_close::CloseOutcome::AlreadyGone => {
                            self.toast(self.tf("toast_game_closed", &[("title", &title)]));
                        }
                        crate::game_close::CloseOutcome::Terminated => {
                            self.toast(self.tf("toast_game_terminated", &[("title", &title)]));
                        }
                        crate::game_close::CloseOutcome::Failed => {
                            self.toast_error(
                                self.tf("toast_game_close_failed", &[("title", &title)]),
                            );
                            self.feedback_error();
                        }
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.home_close_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        // Вооружён, пока игра запущена из PlayDeck: наблюдатель
        // процесса ИЛИ факт запуска (процесс мог не найтись).
        let armed = self.lib.settings().home_button
            && (self.any_game_running() || self.home_armed_game.is_some());
        let combo = armed.then(|| HomeCombo::from_settings(&self.lib.settings().home_combo));
        let wake_ctx = ctx.clone();
        self.home_watcher.sync(
            combo,
            std::sync::Arc::new(move || wake_ctx.request_repaint()),
        );
        if !self.home_watcher.take_fired() {
            return;
        }
        // Диалог подтверждения уже открыт — повторное удержание
        // не должно переоткрывать его поверх.
        if matches!(
            self.dialog,
            Some(Dialog::Confirm {
                action: ConfirmAction::CloseGame { .. },
                ..
            })
        ) {
            crate::log::info("кнопка PS: срабатывание проигнорировано, диалог уже открыт");
            return;
        }
        self.trigger_home_button(ctx);
    }

    /// Срабатывание «кнопки PS»: самая недавно запущенная игра —
    /// цель. Сразу закрыть или сначала диалог — по настройке.
    fn trigger_home_button(&mut self, ctx: &egui::Context) {
        let mut running = self.child_watcher.running();
        running.extend(self.detached_watcher.running());
        running.sort_by_key(|(_, _, _, started)| *started);
        let (game_id, title, pid) = match running.pop() {
            Some((game_id, title, Some(pid), _)) => (game_id, title, Some(pid)),
            _ => {
                // Наблюдатель процесс не нашёл, но игра запускалась
                // из PlayDeck: ищем pid сейчас по target.
                let Some((game_id, title, target)) = self.home_armed_game.clone() else {
                    crate::log::warn("кнопка PS: срабатывание без запущенной игры, игнорируем");
                    return;
                };
                let pid = target.as_deref().and_then(|target| {
                    let processes = crate::proc_watch::list_processes_fresh();
                    crate::proc_watch::find_game_process_any(&processes, target, &[])
                        .map(|proc| proc.pid)
                });
                crate::log::info(format!(
                    "кнопка PS: наблюдатель без процесса, поиск по target дал pid {pid:?}"
                ));
                (game_id, title, pid)
            }
        };
        crate::log::info(format!(
            "кнопка PS: возврат из игры «{title}», pid {pid:?}, действие {}",
            self.lib.settings().home_action
        ));
        self.feedback(UiSound::Enter);
        self.pads.vibrate_light();
        let Some(pid) = pid else {
            self.bring_to_front(ctx);
            // Detached-игра ещё не нашлась в процессах (лаунчер
            // думает): закрывать нечего, честно говорим.
            self.toast_error(self.tf("toast_game_not_found_yet", &[("title", &title)]));
            self.feedback_error();
            // Закрывать нечего и искать больше негде: снимаем
            // вооружение, иначе каждое удержание в интерфейсе
            // будет повторять этот тост.
            self.home_armed_game = None;
            return;
        };
        if self.lib.settings().home_action == "confirm" {
            self.bring_to_front(ctx);
            self.dialog = Some(Dialog::Confirm {
                title: self.tf("dlg_close_game_title", &[("title", &title)]),
                subtitle: self.t("dlg_close_game_sub").to_string(),
                action: ConfirmAction::CloseGame {
                    game_id,
                    pid,
                    title,
                },
            });
            self.dialog_yes = false;
            let origin = self.screen_rect.center();
            self.start_transition(ScreenKind::Dialog, origin);
        } else {
            // Сначала закрыть игру, PlayDeck выйдет вперёд по
            // исходу закрытия (poll_home_button), а не оконным
            // поверх ещё живой игры.
            self.close_running_game(ctx, pid, title);
        }
    }

    /// Закрыть игру в фоне (WM_CLOSE, затем TerminateProcess
    /// дерева). PlayDeck вперёд не выходит, пока игра не
    /// закрылась: исход заберёт poll_home_button и поднимет
    /// окно в fullscreen.
    pub(super) fn close_running_game(&mut self, ctx: &egui::Context, pid: u32, title: String) {
        if self.home_close_rx.is_some() {
            crate::log::info("кнопка PS: закрытие уже идёт, повторное удержание игнорируем");
            return;
        }
        // Папка установки для добивания оторвавшихся процессов
        // Steam-игры: target вооружённой игры, если это папка.
        let install_dir = self
            .home_armed_game
            .as_ref()
            .and_then(|(_, _, target)| target.clone())
            .filter(|target| !target.to_lowercase().ends_with(".exe"));
        crate::log::info(format!(
            "кнопка PS: начинаем закрытие «{title}» pid {pid}, папка {install_dir:?}"
        ));
        let wake_ctx = ctx.clone();
        self.home_close_rx = Some((
            title.clone(),
            crate::game_close::close_game_async(
                pid,
                title,
                install_dir,
                std::sync::Arc::new(move || wake_ctx.request_repaint()),
            ),
        ));
    }

    /// PlayDeck на передний план в полноэкранном режиме.
    /// Последовательность по кадрам (poll_return_restore):
    /// восстановить окно, сбросить fullscreen в winit,
    /// следующим кадром включить заново и забрать foreground
    /// нативно. Одна команда Fullscreen(true) не работала:
    /// winit считал окно уже fullscreen (хотя ОС вывела его
    /// в оконный режим под игрой) и игнорировал её, а Focus
    /// упирался в foreground lock Windows.
    pub(super) fn bring_to_front(&mut self, ctx: &egui::Context) {
        self.pending_return_restore = Some(3);
        self.poll_return_restore(ctx);
        self.last_input = Instant::now();
    }

    fn poll_return_restore(&mut self, ctx: &egui::Context) {
        let Some(step) = self.pending_return_restore else {
            return;
        };
        let want_fullscreen = self.lib.settings().fullscreen || self.lib.settings().kiosk;
        match step {
            3 => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                if want_fullscreen {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(false));
                    // Сброс состояния winit: без него повторный
                    // Fullscreen(true) — no-op.
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                }
                self.pending_return_restore = Some(2);
            }
            2 => {
                if want_fullscreen {
                    if self.lib.settings().monitor_index > 0 {
                        self.apply_monitor(ctx);
                    } else {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(false));
                    }
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                crate::foreground::bring_own_window_to_front();
                self.pending_return_restore = Some(1);
            }
            _ => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                crate::foreground::bring_own_window_to_front();
                self.pending_return_restore = None;
                crate::log::info(format!(
                    "кнопка PS: PlayDeck возвращён на передний план (fullscreen={want_fullscreen})"
                ));
            }
        }
        ctx.request_repaint();
    }

    /// Запуск самообновления после подтверждения в диалоге.
    pub(super) fn start_self_update(&mut self) {
        if self.updates.queue_self_update(&self.tasks) {
            self.toast(self.t("toast_update_downloading"));
        } else {
            self.toast(self.t("toast_update_busy"));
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
            self.tf("toast_hidden_game", &[("title", &game.title)])
        } else {
            self.tf("toast_removed_game", &[("title", &game.title)])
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
            self.tf("toast_favorite_added", &[("title", &title)])
        } else {
            self.tf("toast_favorite_removed", &[("title", &title)])
        });
    }

    // --- Контекстное меню игры ------------------------------------------

    pub(super) fn context_items(&self, game: &Game) -> Vec<ContextItem> {
        let mut items = vec![
            ContextItem::Play,
            ContextItem::Favorite,
            ContextItem::Collection,
            ContextItem::Tag,
        ];
        if game.appid.is_some() && game.source == Source::Steam {
            items.push(ContextItem::Wishlist);
        }
        items.push(ContextItem::PinApp);
        items.push(ContextItem::SaveBackup);
        items.push(ContextItem::Rename);
        items.push(ContextItem::Cover);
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
            ContextItem::Collection => {
                self.context_menu = None;
                self.collection_picker = Some(CollectionPicker {
                    game_id: game.id.clone(),
                    focus: 0,
                });
                self.feedback(UiSound::Enter);
            }
            ContextItem::Tag => {
                self.context_menu = None;
                self.open_keyboard_mode(KbMode::AddTag(game.id.clone()), String::new());
            }
            ContextItem::Wishlist => {
                self.context_menu = None;
                if let Some(appid) = game.appid {
                    self.wishlist_add(appid, game.title.clone());
                }
            }
            ContextItem::PinApp => {
                self.context_menu = None;
                if let Some(entry) = self
                    .lib
                    .library_mut()
                    .games
                    .iter_mut()
                    .find(|g| g.id == game.id)
                {
                    entry.is_app = !entry.is_app;
                }
                let _ = self.lib.save();
                self.refresh_library_meta();
                self.toast(self.t(if game.is_app {
                    "toast_app_removed"
                } else {
                    "toast_app_added"
                }));
            }
            ContextItem::SaveBackup => {
                self.context_menu = None;
                self.open_hub(HubSection::System);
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
                    self.toast_backend_error(&e);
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
            .set_title(self.t("ctx_cover"))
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
                self.toast(self.t("toast_cover_updated"));
            }
            Err(e) => {
                crate::log::error(format!("своя обложка игры {game_id}: {e}"));
                self.toast_backend_error(&e);
            }
        }
    }

    // --- Поиск и экранная клавиатура -------------------------------------

    /// Раскладка поиска: последний ввод пользователя, иначе —
    /// по большинству букв в названиях библиотеки, иначе язык UI.
    pub(super) fn preferred_search_layout_ru(&self) -> bool {
        if let Some(layout_ru) = self.last_search_layout_ru {
            return layout_ru;
        }
        let (mut cyrillic, mut latin) = (0usize, 0usize);
        for game in &self.lib.library().games {
            for ch in game.title.chars() {
                if ('\u{0400}'..='\u{04FF}').contains(&ch) {
                    cyrillic += 1;
                } else if ch.is_ascii_alphabetic() {
                    latin += 1;
                }
            }
        }
        if cyrillic == 0 && latin == 0 {
            self.lang() == Lang::Ru
        } else {
            cyrillic > latin
        }
    }

    pub(super) fn open_search(&mut self) {
        let origin = Pos2::new(self.screen_rect.right() - 256.0, 46.0);
        self.start_transition(ScreenKind::Search, origin);
        self.keyboard = Some(KeyboardState {
            mode: KbMode::Search,
            buffer: String::new(),
            layout_ru: self.preferred_search_layout_ru(),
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
                self.last_search_layout_ru = Some(kb.layout_ru);
                let results = self.search_results(&kb.buffer);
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
                    self.toast_error(self.t("toast_title_empty"));
                    return;
                }
                self.lib.rename_game(&game_id, title.clone());
                self.refresh_library_meta();
                self.feedback(UiSound::Confirm);
                self.toast(self.tf("toast_renamed", &[("title", &title)]));
            }
            KbMode::SettingsSearch => {
                self.settings_query = kb.buffer.trim().to_string();
                self.settings_focus = 0;
                self.settings_scroll_pending = true;
                self.feedback(UiSound::Confirm);
            }
            KbMode::NewCollection => {
                match crate::product::create_collection(self.lib.library_mut(), &kb.buffer) {
                    Ok(_) => {
                        let _ = self.lib.save();
                        self.refresh_library_meta();
                        self.toast(
                            self.tf("toast_collection_created", &[("name", kb.buffer.trim())]),
                        );
                    }
                    Err(e) => self.toast_error(self.t(&e)),
                }
            }
            KbMode::RenameCollection(id) => {
                match crate::product::rename_collection(self.lib.library_mut(), &id, &kb.buffer) {
                    Ok(()) => {
                        let _ = self.lib.save();
                        self.refresh_library_meta();
                        self.feedback(UiSound::Confirm);
                    }
                    Err(e) => self.toast_error(self.t(&e)),
                }
            }
            KbMode::AddTag(game_id) => {
                let added = self
                    .lib
                    .library_mut()
                    .games
                    .iter_mut()
                    .find(|g| g.id == game_id)
                    .map(|game| crate::product::add_tag(game, &kb.buffer))
                    .unwrap_or(false);
                if added {
                    let _ = self.lib.save();
                    self.refresh_library_meta();
                    self.toast(self.tf("toast_tag_added", &[("tag", kb.buffer.trim())]));
                } else {
                    self.toast_error(self.t("toast_tag_exists"));
                }
            }
            KbMode::WishlistAppId => match kb.buffer.trim().parse::<u32>() {
                Ok(appid) if appid > 0 => {
                    self.wishlist_add(appid, format!("Steam {appid}"));
                }
                _ => self.toast_error(self.t("toast_wishlist_bad_appid")),
            },
            KbMode::AppUrl => self.add_app_url(&kb.buffer),
            KbMode::ParentalPin => {
                let pin = kb.buffer.trim();
                if crate::product::pin_is_valid_format(pin) {
                    self.lib.settings_mut().parental_pin_hash = Some(crate::product::pin_hash(pin));
                    self.parental_unlocked = true;
                    self.save_settings_now();
                    self.feedback(UiSound::Confirm);
                } else {
                    self.toast_error(self.t("parental_bad_format"));
                }
            }
            KbMode::ParentalUnlock => {
                if crate::product::pin_matches(self.lib.settings(), kb.buffer.trim()) {
                    self.parental_unlocked = true;
                    self.session_started = Instant::now();
                    self.session_warned = false;
                    self.session_blocked_notified = false;
                    self.feedback(UiSound::Confirm);
                } else {
                    self.toast_error(self.t("parental_wrong_pin"));
                    self.feedback_error();
                }
            }
            KbMode::DiscordAppId => {
                self.lib.settings_mut().discord_app_id = kb
                    .buffer
                    .chars()
                    .filter(|c| c.is_ascii_digit())
                    .take(20)
                    .collect();
                self.save_settings_now();
                self.feedback(UiSound::Confirm);
            }
            KbMode::NewProfile => self.create_profile_from_keyboard(&kb.buffer),
            KbMode::ProfileRename(profile_id) => {
                self.rename_profile_from_keyboard(&profile_id, &kb.buffer)
            }
        }
    }
}
