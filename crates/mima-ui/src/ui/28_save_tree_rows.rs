impl AppState {
    fn save_tree_rows(
        &self,
        dir: &SaveTreeDir,
        rel_prefix: &str,
        depth: usize,
        current: Option<&str>,
        collapsed: &HashSet<String>,
        cx: &mut gpui::Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let mut rows: Vec<gpui::AnyElement> = Vec::new();
        let all_dirty = self.save_tree_dirty
            || self.save_rows.iter().any(|r| r.dirty);
        for (name, child) in &dir.dirs {
            let rel = if rel_prefix.is_empty() {
                name.clone()
            } else {
                format!("{rel_prefix}/{name}")
            };
            let is_collapsed = collapsed.contains(&rel);
            let count = child.file_count();
            let toggle_rel = rel.clone();
            rows.push(
                gpui::div()
                    .id(gpui::SharedString::new(format!("save-tree-dir:{rel}")))
                    .flex()
                    .items_center()
                    .gap_1()
                    .w_full()
                    .min_w_0()
                    .h(px(24.))
                    .px(px(4.))
                    .rounded_sm()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(surface_alt())))
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev, _w, cx| {
                            if let Some(tree) = state.save_tree.as_mut() {
                                if !tree.collapsed.remove(&toggle_rel) {
                                    tree.collapsed.insert(toggle_rel.clone());
                                }
                            }
                            cx.notify();
                        },
                    ))
                    .child(
                        gpui::div()
                            .w(px(depth as f32 * 12.0))
                            .flex_shrink_0(),
                    )
                    .child(
                        gpui::div()
                            .w(px(10.))
                            .flex()
                            .justify_center()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child(if is_collapsed { "▸" } else { "▾" }),
                    )
                    .child(
                        gpui::img(if is_collapsed {
                            "assets/svgs/folder-base.svg@16"
                        } else {
                            "assets/svgs/folder-open.svg@16"
                        })
                        .w(px(16.))
                        .h(px(16.))
                        .flex_shrink_0(),
                    )
                    .child(
                        gpui::div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_secondary()))
                            .cjk_font_for(name)
                            .child(name.clone()),
                    )
                    .child(
                        gpui::div()
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child(count.to_string()),
                    )
                    .into_any_element(),
            );
            if !is_collapsed {
                rows.extend(self.save_tree_rows(
                    child,
                    &rel,
                    depth + 1,
                    current,
                    collapsed,
                    cx,
                ));
            }
        }
        for entry in &dir.files {
            let is_current = current == Some(entry.path.as_str());
            let path = entry.path.clone();
            let mut row = gpui::div()
                .id(gpui::SharedString::new(format!(
                    "save-tree-file:{}",
                    entry.path
                )))
                .flex()
                .items_center()
                .gap_1()
                .w_full()
                .min_w_0()
                .h(px(24.))
                .px(px(4.))
                .rounded_sm()
                .cursor_pointer()
                .bg(if is_current {
                    rgb(surface_alt())
                } else {
                    rgb(surface())
                })
                .hover(|s| s.bg(rgb(surface_alt())))
                .on_click(cx.listener(move |state: &mut Self, _ev, _w, cx| {
                    state.request_load_save(path.clone(), cx);
                }))
                .child(
                    gpui::div()
                        .w(px(depth as f32 * 12.0))
                        .flex_shrink_0(),
                )
                .child(gpui::div().w(px(10.)).flex_shrink_0())
                .child(
                    gpui::img(if is_current {
                        "assets/svgs/floppy-pencil.svg@16"
                    } else {
                        "assets/svgs/floppy-base.svg@16"
                    })
                    .w(px(16.))
                    .h(px(16.))
                    .flex_shrink_0(),
                )
                .child(
                    gpui::div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .font_weight(if is_current {
                            gpui::FontWeight::MEDIUM
                        } else {
                            gpui::FontWeight::NORMAL
                        })
                        .text_color(if is_current {
                            rgb(accent())
                        } else {
                            rgb(text_primary())
                        })
                        .cjk_font_for(&entry.file_name)
                        .child(entry.file_name.clone()),
                );
            if is_current && all_dirty {
                row = row.child(
                    gpui::div()
                        .w(px(6.))
                        .h(px(6.))
                        .flex_shrink_0()
                        .rounded_full()
                        .bg(rgb(accent())),
                );
            }
            rows.push(row.into_any_element());
        }
        rows
    }

    /// Cheats tab: choose a game folder and add it to the remembered history.
    fn choose_cheat_game_folder(&mut self, cx: &mut gpui::Context<Self>) {
        let mut dialog = rfd::AsyncFileDialog::new().set_title("Add a game folder");
        let start = self
            .cheat_selected
            .as_deref()
            .map(PathBuf::from)
            .filter(|p| p.is_dir());
        if let Some(dir) = start {
            dialog = dialog.set_directory(dir);
        }
        let dialog = dialog.pick_folder();
        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let Some(folder) = dialog.await else { return };
                let path = folder.path().to_path_buf();
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    state.add_cheat_game(path, cx);
                });
            }
        })
        .detach();
    }

    /// Add/promote one game folder in the Cheats history and select it.
    fn add_cheat_game(&mut self, path: PathBuf, cx: &mut gpui::Context<Self>) {
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        if !path.is_dir() {
            self.toast(
                ToastKind::Error,
                format!("Game folder not found: {}", path.display()),
                cx,
            );
            return;
        }
        let path_str = path.to_string_lossy().into_owned();
        let engine = detect_engine(&path);
        let name = cheat_game_name(&path);
        self.cheat_games.retain(|g| g.path != path_str);
        self.cheat_games.insert(
            0,
            CheatGameEntry {
                path: path_str.clone(),
                name: name.clone(),
                engine: engine.label().to_string(),
                executable: None,
                locale: None,
                online: false,
                raw: false,
                bw_writable_home: false,
                bw_share_tmp: false,
                bw_x11: true,
                bw_runtime: true,
                bw_unshare_pid: true,
                bw_new_session: true,
                bw_die_with_parent: true,
                bw_unshare_ipc: false,
                bw_unshare_uts: false,
                use_own_prefix: false,
                favorite: false,
            },
        );
        self.cheat_games.truncate(MAX_CHEAT_GAMES);
        save_cheat_games(&self.cheat_games);
        self.select_cheat_game(path_str, false, cx);
        self.log(format!("Cheats: added {name} ({})", engine.label()));
        self.toast(
            ToastKind::Info,
            format!("Added {name} · {}", engine.label()),
            cx,
        );
        cx.notify();
    }

    /// Select a remembered game folder, refreshing its engine and save-file
    /// hop, optionally promoting it to the top of the history.
    fn select_cheat_game(
        &mut self,
        path: String,
        move_to_front: bool,
        cx: &mut gpui::Context<Self>,
    ) {
        let path_buf = PathBuf::from(&path);
        if let Some(pos) = self.cheat_games.iter().position(|g| g.path == path) {
            if move_to_front && pos > 0 {
                let entry = self.cheat_games.remove(pos);
                self.cheat_games.insert(0, entry);
            }
        }
        let changed_selection = self.cheat_selected.as_deref() != Some(path.as_str());
        let mut executables: Vec<String> = Vec::new();
        if path_buf.is_dir() {
            let canonical_root =
                std::fs::canonicalize(&path_buf).unwrap_or_else(|_| path_buf.clone());
            let exes = mima_core::launcher::find_executables(&canonical_root);
            executables = exes
                .iter()
                .filter_map(|p| p.strip_prefix(&canonical_root).ok())
                .map(|rel| rel.to_string_lossy().replace('\\', "/"))
                .collect();
            let engine = detect_engine(&path_buf);
            let name = cheat_game_name(&path_buf);
            if let Some(entry) = self.cheat_games.iter_mut().find(|g| g.path == path) {
                entry.engine = engine.label().to_string();
                if !name.is_empty() {
                    entry.name = name;
                }
                let valid = entry
                    .executable
                    .as_ref()
                    .map(|exe| executables.iter().any(|candidate| candidate == exe))
                    .unwrap_or(false);
                if !valid {
                    entry.executable = executables.first().cloned();
                }
            }
            self.cheat_selected_engine = engine;
            let game_save = mima_core::cheats::find_game_save_file(&path_buf);
            if let Some(save) = game_save {
                self.cheat_selected_save = Some(save.to_string_lossy().into_owned());
                self.cheat_selected_save_from_prefix = false;
            } else {
                let entry = self.cheat_games.iter().find(|g| g.path == path);
                let own_prefix = self.cheat_own_prefix(
                    &path,
                    entry.map(|e| e.name.as_str()).unwrap_or(""),
                );
                let prefix_raw = if entry.map(|e| e.use_own_prefix).unwrap_or(false) {
                    own_prefix
                } else {
                    self.settings.games_prefix.clone()
                };
                let prefix_path =
                    mima_core::launcher::resolve_home_path(prefix_raw.trim()).ok();
                let prefix_save = prefix_path
                    .as_deref()
                    .and_then(|prefix| {
                        mima_core::cheats::find_game_save_file_in_prefix(&path_buf, prefix)
                    });
                self.cheat_selected_save_from_prefix = prefix_save.is_some();
                self.cheat_selected_save =
                    prefix_save.map(|p| p.to_string_lossy().into_owned());
            }
            self.cheat_selected_exists = true;
        } else {
            self.cheat_selected_engine = EngineId::Unsupported;
            self.cheat_selected_save = None;
            self.cheat_selected_save_from_prefix = false;
            self.cheat_selected_exists = false;
        }
        self.cheat_executables = executables;
        if changed_selection {
            self.cheat_launch_options_open = false;
            self.cheat_exe_dropdown_open = false;
            self.cheat_locale_dropdown_open = false;
        }
        self.cheat_selected = Some(path);
        save_cheat_games(&self.cheat_games);
        cx.notify();
    }

    /// Re-detect the selected game's engine and save hop.
    fn refresh_cheat_selection(&mut self, cx: &mut gpui::Context<Self>) {
        if let Some(path) = self.cheat_selected.clone() {
            self.select_cheat_game(path, false, cx);
        }
    }

    fn toggle_cheat_favorite(&mut self, path: String, cx: &mut gpui::Context<Self>) {
        let mut favorite = false;
        if let Some(entry) = self.cheat_games.iter_mut().find(|g| g.path == path) {
            entry.favorite = !entry.favorite;
            favorite = entry.favorite;
        }
        save_cheat_games(&self.cheat_games);
        cx.notify();
        let _ = favorite;
    }

}
