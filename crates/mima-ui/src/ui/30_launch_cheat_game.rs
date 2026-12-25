impl AppState {
    fn launch_cheat_game(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(path) = self.cheat_selected.clone() else {
            self.toast(ToastKind::Error, "Add a game folder first", cx);
            return;
        };
        let root = PathBuf::from(&path);
        if !root.is_dir() {
            self.toast(
                ToastKind::Error,
                format!("Game folder not found: {path}"),
                cx,
            );
            return;
        }
        let Some(entry) = self.cheat_games.iter().find(|g| g.path == path).cloned() else {
            return;
        };
        if !entry.raw && !self.bwrap_available {
            let msg = "Offline/sandbox launch is disabled: Bubblewrap not found. Install bubblewrap or switch Mode to Raw.";
            self.log(format!("Cheats launch blocked: {msg}"));
            self.toast(ToastKind::Error, msg, cx);
            return;
        }
        let Some(exe_rel) = entry
            .executable
            .clone()
            .or_else(|| self.cheat_executables.first().cloned())
        else {
            self.toast(
                ToastKind::Error,
                "No executable selected. Open Launch options and choose an .exe, .sh, .py, or native launcher.",
                cx,
            );
            return;
        };
        let exe_path = root.join(&exe_rel);
        let own_prefix = self.cheat_own_prefix(&path, &entry.name);
        let launch_prefix = if entry.use_own_prefix {
            own_prefix
        } else {
            self.settings.games_prefix.clone()
        };
        let request = mima_core::launcher::LaunchRequest {
            game_dir: root.clone(),
            executable: exe_path,
            args: Vec::new(),
            locale: entry.locale.clone(),
            online: entry.online,
            raw: entry.raw,
            prefix: Some(launch_prefix),
            bwrap: mima_core::launcher::BwrapOptions {
                writable_home: entry.bw_writable_home,
                share_tmp: entry.bw_share_tmp,
                x11_socket: entry.bw_x11,
                runtime_dir: entry.bw_runtime,
                unshare_pid: entry.bw_unshare_pid,
                new_session: entry.bw_new_session,
                die_with_parent: entry.bw_die_with_parent,
                unshare_ipc: entry.bw_unshare_ipc,
                unshare_uts: entry.bw_unshare_uts,
            },
        };
        match mima_core::launcher::spawn_game(&request) {
            Ok(spawned) => {
                let log_file = spawned.log_file.clone();
                mima_core::launcher::append_log_note(
                    &log_file,
                    &format!("[Mima] Launching {exe_rel} ({}).", spawned.command),
                );
                self.cheat_last_launch = None;
                self.cheat_game_process = Some(CheatGameProcess {
                    game_path: path.clone(),
                    executable: exe_rel.clone(),
                    child: spawned.child,
                    pid: spawned.pid,
                    log_file: log_file.clone(),
                    started_at: std::time::Instant::now(),
                    phase: CheatLaunchPhase::Starting,
                    window_title: None,
                    closing_at: None,
                    kill_sent: false,
                    kill_targets: Vec::new(),
                });
                self.log(format!(
                    "Cheats: launched {exe_rel} (pid {}) — log {}",
                    spawned.pid,
                    log_file.display()
                ));
                self.toast(ToastKind::Info, format!("Launched {exe_rel}"), cx);
            }
            Err(e) => {
                self.log(format!("Cheats launch failed: {e}"));
                self.toast(ToastKind::Error, format!("Launch failed: {e}"), cx);
            }
        }
        cx.notify();
    }

    fn close_cheat_game(&mut self, cx: &mut gpui::Context<Self>) {
        let info = {
            let Some(proc) = self.cheat_game_process.as_mut() else {
                return;
            };
            if proc.closing_at.is_some() {
                return;
            }
            // Snapshot the whole descendant tree before signalling anything:
            // --new-session puts children in separate sessions/groups, and
            // once the outer bwrap exits surviving descendants get reparented
            // to init.
            let targets = mima_core::launcher::process_tree(proc.pid);
            mima_core::launcher::signal_process_tree(&targets, libc::SIGTERM);
            let pid = proc.pid as i32;
            unsafe {
                libc::kill(pid, libc::SIGTERM);
                libc::kill(-pid, libc::SIGTERM);
            }
            proc.kill_targets = targets;
            proc.closing_at = Some(std::time::Instant::now());
            (proc.pid, proc.executable.clone())
        };
        self.log(format!("Cheats: closing {} (pid {})", info.1, info.0));
        cx.notify();
    }

    /// Poll the launched game process once per UI tick: detect the game window
    /// (Starting… → Running), clear state when it exits, report early exits
    /// with log tail, and SIGKILL every tracked descendant if closing stalls.
    fn poll_cheat_game_process(&mut self, cx: &mut gpui::Context<Self>) {
        let mut exited: Option<(
            String,
            String,
            std::process::ExitStatus,
            u32,
            bool,
            CheatLaunchPhase,
            PathBuf,
        )> = None;
        let mut poll_error: Option<String> = None;
        let mut window_event: Option<String> = None;
        let mut state_changed = false;
        if let Some(proc) = self.cheat_game_process.as_mut() {
            match proc.child.try_wait() {
                Ok(Some(status)) => {
                    exited = Some((
                        proc.game_path.clone(),
                        proc.executable.clone(),
                        status,
                        proc.pid,
                        proc.closing_at.is_some(),
                        proc.phase,
                        proc.log_file.clone(),
                    ));
                }
                Ok(None) => {
                    if let Some(started) = proc.closing_at {
                        if started.elapsed() >= std::time::Duration::from_secs(2)
                            && !proc.kill_sent
                        {
                            let mut all = proc.kill_targets.clone();
                            for target in mima_core::launcher::process_tree(proc.pid) {
                                if !all.iter().any(|t| t.pid == target.pid) {
                                    all.push(target);
                                }
                            }
                            mima_core::launcher::signal_process_tree(&all, libc::SIGKILL);
                            let pid = proc.pid as i32;
                            unsafe {
                                libc::kill(pid, libc::SIGKILL);
                                libc::kill(-pid, libc::SIGKILL);
                            }
                            proc.kill_targets = all;
                            proc.kill_sent = true;
                            state_changed = true;
                        }
                    } else if proc.phase == CheatLaunchPhase::Starting {
                        if let Some(title) =
                            mima_core::launcher::detect_game_window(proc.pid)
                        {
                            proc.phase = CheatLaunchPhase::Running;
                            proc.window_title = Some(title.clone());
                            window_event = Some(title);
                            state_changed = true;
                        } else if proc.started_at.elapsed() >= CHEAT_WINDOW_TIMEOUT {
                            proc.phase = CheatLaunchPhase::RunningNoWindow;
                            state_changed = true;
                        }
                    }
                }
                Err(e) => {
                    poll_error = Some(format!("cannot poll game process: {e}"));
                }
            }
        }
        if let Some(title) = window_event {
            self.log(format!("Cheats: game window appeared — {title}"));
        }
        if let Some(err) = poll_error {
            if let Some(proc) = self.cheat_game_process.take() {
                let _ = proc.log_file;
            }
            self.log(format!("Cheats: {err}"));
            self.toast(ToastKind::Error, err, cx);
            cx.notify();
            return;
        }
        if let Some((
            game_path,
            exe,
            status,
            pid,
            requested_close,
            phase,
            log_file,
        )) = exited
        {
            self.cheat_game_process = None;
            let detail = match status.code() {
                Some(code) => format!("exit code {code}"),
                None => "terminated".into(),
            };
            if requested_close {
                self.cheat_last_launch = None;
                let message = format!("Game closed: {exe}");
                self.log(format!("Cheats: {message} (pid {pid})"));
                self.toast(ToastKind::Info, message, cx);
            } else {
                let early = phase == CheatLaunchPhase::Starting;
                let failed = !status.success();
                if early || failed {
                    let (heading, sentence) = if early && failed {
                        (
                            "Game exited before opening a window",
                            format!("{exe} exited before a window appeared ({detail})"),
                        )
                    } else if early {
                        (
                            "Game exited before opening a window",
                            format!("{exe} exited before a window appeared ({detail})"),
                        )
                    } else {
                        (
                            "Game exited with an error",
                            format!("{exe} exited with {detail}"),
                        )
                    };
                    let log_tail = read_cheat_log_tail(&log_file, 12);
                    self.cheat_last_launch = Some(CheatLaunchReport {
                        game_path,
                        heading: heading.into(),
                        detail: sentence.clone(),
                        log_tail,
                        is_error: true,
                    });
                    self.log(format!("Cheats: {sentence} (pid {pid})"));
                    self.toast(
                        ToastKind::Error,
                        format!("{heading}: {sentence} — log tail shown in Launch card"),
                        cx,
                    );
                } else {
                    self.cheat_last_launch = None;
                    let message = format!("Game exited: {exe} ({detail})");
                    self.log(format!("Cheats: {message} (pid {pid})"));
                    self.toast(ToastKind::Info, message, cx);
                }
            }
            cx.notify();
        } else if state_changed {
            cx.notify();
        }
    }

    /// Install or uninstall one cheat in the selected game folder.
    fn set_cheat_installed(
        &mut self,
        cheat_id: String,
        install: bool,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(path) = self.cheat_selected.clone() else {
            self.toast(ToastKind::Error, "Add a game folder first", cx);
            return;
        };
        if self.cheat_installing.is_some() {
            self.toast(
                ToastKind::Info,
                "A cheat install/uninstall is still running…",
                cx,
            );
            return;
        }
        let root = PathBuf::from(&path);
        if !root.is_dir() {
            self.toast(
                ToastKind::Error,
                format!("Game folder not found: {path}"),
                cx,
            );
            return;
        }
        let engine = self.cheat_selected_engine;
        let title = mima_core::cheats::available_cheats(&root, engine)
            .into_iter()
            .find(|c| c.id == cheat_id)
            .map(|c| c.title.to_string())
            .unwrap_or_else(|| cheat_id.clone());
        let verb = if install { "Installing" } else { "Uninstalling" };
        let done_verb = if install { "Installed" } else { "Uninstalled" };
        self.cheat_installing = Some((path, cheat_id.clone(), install));
        self.log(format!("{verb} cheat: {title}"));
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let result = cx
                    .background_spawn(async move {
                        if install {
                            mima_core::cheats::install_cheat(&root, engine, &cheat_id)
                        } else {
                            mima_core::cheats::uninstall_cheat(&root, engine, &cheat_id)
                        }
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    state.cheat_installing = None;
                    match result {
                        Ok(()) => {
                            let msg = format!("{done_verb} cheat: {title}");
                            state.log(msg.clone());
                            state.toast(ToastKind::Info, msg, cx);
                        }
                        Err(e) => {
                            state.log(format!("Cheat failed: {e}"));
                            state.toast(ToastKind::Error, format!("Cheat failed: {e}"), cx);
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Hop from the currently selected Cheats game to the Save Editor if a
    /// save file was found in its folder.
    fn open_cheat_game_save_in_editor(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(save_path) = self.cheat_selected_save.clone() else {
            return;
        };
        self.active_nav = NavPage::SaveEditor;
        self.request_load_save(save_path, cx);
        cx.notify();
    }

}
