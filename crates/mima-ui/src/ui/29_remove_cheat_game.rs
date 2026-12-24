impl AppState {
    fn remove_cheat_game(&mut self, path: String, cx: &mut gpui::Context<Self>) {
        if self
            .cheat_game_process
            .as_ref()
            .map(|p| p.game_path == path)
            .unwrap_or(false)
        {
            self.toast(
                ToastKind::Error,
                "Close the running game before removing it from history",
                cx,
            );
            return;
        }
        let Some(pos) = self.cheat_games.iter().position(|g| g.path == path) else {
            return;
        };
        let entry = self.cheat_games.remove(pos);
        let name = if entry.name.trim().is_empty() {
            std::path::Path::new(&entry.path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| entry.path.clone())
        } else {
            entry.name.clone()
        };
        if self.cheat_hovered.as_deref() == Some(path.as_str()) {
            self.cheat_hovered = None;
        }
        if self.cheat_selected.as_deref() == Some(path.as_str()) {
            self.cheat_selected = None;
            self.cheat_selected_engine = EngineId::Unsupported;
            self.cheat_selected_save = None;
            self.cheat_selected_save_from_prefix = false;
            self.cheat_selected_exists = false;
            self.cheat_last_launch = None;
            self.cheat_executables.clear();
            self.cheat_launch_options_open = false;
            self.cheat_exe_dropdown_open = false;
            self.cheat_locale_dropdown_open = false;
            if let Some(next) = self.cheat_games.first().map(|g| g.path.clone()) {
                self.select_cheat_game(next, false, cx);
            }
        }
        save_cheat_games(&self.cheat_games);
        self.log(format!("Cheats: removed {name} from history"));
        self.toast(ToastKind::Info, format!("Removed {name} from history"), cx);
        cx.notify();
    }

    fn choose_relink_cheat_game(
        &mut self,
        old_path: String,
        cx: &mut gpui::Context<Self>,
    ) {
        let mut dialog = rfd::AsyncFileDialog::new().set_title("Relink game folder");
        if let Some(parent) = std::path::Path::new(&old_path)
            .parent()
            .filter(|p| p.is_dir())
        {
            dialog = dialog.set_directory(parent);
        }
        let dialog = dialog.pick_folder();
        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            let old_path = old_path.clone();
            async move {
                let Some(folder) = dialog.await else { return };
                let new_path = folder.path().to_path_buf();
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    state.relink_cheat_game(old_path.clone(), new_path.clone(), cx);
                });
            }
        })
        .detach();
    }

    fn relink_cheat_game(
        &mut self,
        old_path: String,
        new_path: PathBuf,
        cx: &mut gpui::Context<Self>,
    ) {
        if self
            .cheat_game_process
            .as_ref()
            .map(|p| p.game_path == old_path)
            .unwrap_or(false)
        {
            self.toast(
                ToastKind::Error,
                "Close the running game before relinking it",
                cx,
            );
            return;
        }
        let canonical = std::fs::canonicalize(&new_path).unwrap_or(new_path);
        if !canonical.is_dir() {
            self.toast(
                ToastKind::Error,
                format!("Folder not found: {}", canonical.display()),
                cx,
            );
            return;
        }
        let new_str = canonical.to_string_lossy().into_owned();
        if new_str == old_path {
            return;
        }
        // Avoid duplicate history entries for the same folder.
        self.cheat_games.retain(|g| g.path != new_str);
        let exes: Vec<String> = mima_core::launcher::find_executables(&canonical)
            .iter()
            .filter_map(|p| p.strip_prefix(&canonical).ok())
            .map(|rel| rel.to_string_lossy().replace('\\', "/"))
            .collect();
        let engine = detect_engine(&canonical);
        let new_name = cheat_game_name(&canonical);
        let Some(entry) = self.cheat_games.iter_mut().find(|g| g.path == old_path) else {
            self.toast(
                ToastKind::Error,
                "That game is no longer in the history",
                cx,
            );
            return;
        };
        entry.path = new_str.clone();
        entry.name = new_name.clone();
        entry.engine = engine.label().to_string();
        let valid = entry
            .executable
            .as_ref()
            .map(|exe| exes.iter().any(|candidate| candidate == exe))
            .unwrap_or(false);
        if !valid {
            entry.executable = exes.first().cloned();
        }
        save_cheat_games(&self.cheat_games);
        if self.cheat_hovered.as_deref() == Some(old_path.as_str()) {
            self.cheat_hovered = None;
        }
        let was_selected = self.cheat_selected.as_deref() == Some(old_path.as_str());
        if was_selected || self.cheat_selected.as_deref() == Some(new_str.as_str()) {
            self.select_cheat_game(new_str.clone(), false, cx);
        } else {
            cx.notify();
        }
        self.log(format!("Cheats: relinked {new_name} → {new_str}"));
        self.toast(ToastKind::Info, format!("Relinked {new_name}"), cx);
        cx.notify();
    }

    fn quick_launch_cheat_game(&mut self, path: String, cx: &mut gpui::Context<Self>) {
        if let Some(proc) = &self.cheat_game_process {
            if proc.game_path == path {
                return;
            }
            let running = proc.executable.clone();
            self.toast(
                ToastKind::Error,
                format!("A game is already running ({running}). Close it first."),
                cx,
            );
            return;
        }
        self.select_cheat_game(path, true, cx);
        self.launch_cheat_game(cx);
    }

    fn open_cheat_game_folder(&mut self, path: String, cx: &mut gpui::Context<Self>) {
        let folder = std::path::Path::new(&path);
        if !folder.is_dir() {
            self.choose_relink_cheat_game(path, cx);
            return;
        }
        if let Err(e) = open_external_path(folder) {
            self.toast(ToastKind::Error, e, cx);
        }
    }

    fn open_cheat_game_log(&mut self, path: String, cx: &mut gpui::Context<Self>) {
        let log_path = self
            .cheat_game_process
            .as_ref()
            .filter(|p| p.game_path == path)
            .map(|p| p.log_file.clone())
            .unwrap_or_else(default_launch_log_file);
        if !log_path.is_file() {
            self.toast(
                ToastKind::Info,
                format!("No log file yet: {}", log_path.display()),
                cx,
            );
            return;
        }
        if let Err(e) = open_external_path(&log_path) {
            self.toast(ToastKind::Error, e, cx);
        }
    }

    fn apply_games_prefix(&mut self, cx: &mut gpui::Context<Self>) {
        let raw = self.games_prefix_input.trim().to_string();
        if raw.is_empty() {
            self.toast(
                ToastKind::Error,
                "Default prefix path cannot be empty",
                cx,
            );
            return;
        }
        match mima_core::launcher::resolve_home_path(&raw) {
            Ok(_) => {
                self.settings.games_prefix = raw.clone();
                self.games_prefix_input = raw.clone();
                self.games_prefix_edit.reset(&raw);
                save_settings(&self.settings);
                self.log(format!("Default game prefix set to {raw}"));
                if self.cheat_selected.is_some() {
                    self.refresh_cheat_selection(cx);
                }
                self.toast(ToastKind::Info, "Default game prefix saved", cx);
                cx.notify();
            }
            Err(e) => self.toast(ToastKind::Error, format!("Invalid prefix path: {e}"), cx),
        }
    }

    fn reset_games_prefix_default(&mut self, cx: &mut gpui::Context<Self>) {
        self.games_prefix_input = "~/Games/Prefix/Mima/default".into();
        self.games_prefix_edit.reset(&self.games_prefix_input);
        self.apply_games_prefix(cx);
    }

    fn cheat_matching_project_id(&self, path: &str) -> Option<String> {
        let root = std::fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path));
        self.projects
            .iter()
            .filter_map(|project| {
                if project.id.trim().is_empty() {
                    return None;
                }
                let project_path = std::fs::canonicalize(&project.path)
                    .unwrap_or_else(|_| PathBuf::from(&project.path));
                let related = root == project_path
                    || root.starts_with(&project_path)
                    || project_path.starts_with(&root);
                related.then_some((project_path.as_os_str().len(), project.id.clone()))
            })
            .max_by_key(|(len, _)| *len)
            .map(|(_, id)| id)
    }

    fn cheat_own_prefix(&self, path: &str, name: &str) -> String {
        let project_id = self.cheat_matching_project_id(path);
        let id = mima_core::launcher::game_prefix_id(
            std::path::Path::new(path),
            name,
            project_id.as_deref(),
        );
        format!("~/Games/Prefix/Mima/{id}")
    }

    fn update_selected_cheat_game<F: FnOnce(&mut CheatGameEntry)>(
        &mut self,
        cx: &mut gpui::Context<Self>,
        update: F,
    ) {
        let Some(path) = self.cheat_selected.clone() else {
            return;
        };
        if let Some(entry) = self.cheat_games.iter_mut().find(|g| g.path == path) {
            update(entry);
            save_cheat_games(&self.cheat_games);
        }
        cx.notify();
    }

    fn set_cheat_executable(&mut self, executable: String, cx: &mut gpui::Context<Self>) {
        self.cheat_exe_dropdown_open = false;
        self.cheat_locale_dropdown_open = false;
        self.update_selected_cheat_game(cx, |entry| {
            entry.executable = Some(executable);
        });
    }

    fn set_cheat_locale(&mut self, locale: Option<String>, cx: &mut gpui::Context<Self>) {
        self.cheat_locale_dropdown_open = false;
        self.cheat_exe_dropdown_open = false;
        self.update_selected_cheat_game(cx, |entry| {
            entry.locale = locale;
        });
    }

    fn toggle_cheat_bwrap_option(&mut self, key: &'static str, cx: &mut gpui::Context<Self>) {
        if !self.bwrap_available {
            self.toast(
                ToastKind::Info,
                "Disabled: Bubblewrap not found — install bubblewrap to use sandbox options.",
                cx,
            );
            return;
        }
        self.update_selected_cheat_game(cx, |entry| match key {
            "writable_home" => entry.bw_writable_home = !entry.bw_writable_home,
            "share_tmp" => entry.bw_share_tmp = !entry.bw_share_tmp,
            "x11" => entry.bw_x11 = !entry.bw_x11,
            "runtime" => entry.bw_runtime = !entry.bw_runtime,
            "unshare_pid" => entry.bw_unshare_pid = !entry.bw_unshare_pid,
            "new_session" => entry.bw_new_session = !entry.bw_new_session,
            "die_with_parent" => entry.bw_die_with_parent = !entry.bw_die_with_parent,
            "unshare_ipc" => entry.bw_unshare_ipc = !entry.bw_unshare_ipc,
            "unshare_uts" => entry.bw_unshare_uts = !entry.bw_unshare_uts,
            _ => {}
        });
    }

    /// Launch the selected game's chosen executable, or close it when the
    /// launched process is still running.
    fn launch_or_close_cheat_game(&mut self, cx: &mut gpui::Context<Self>) {
        if let Some(proc) = &self.cheat_game_process {
            if self.cheat_selected.as_deref() == Some(proc.game_path.as_str()) {
                self.close_cheat_game(cx);
            } else {
                let running = proc.executable.clone();
                self.toast(
                    ToastKind::Error,
                    format!("A game is already running ({running}). Close it first."),
                    cx,
                );
            }
        } else {
            self.launch_cheat_game(cx);
        }
    }

}
