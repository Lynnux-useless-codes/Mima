impl AppState {
    /// Load a save asynchronously and refresh the Save Editor on completion.
    fn load_save_async(&mut self, path: PathBuf, cx: &mut gpui::Context<Self>) {
        let path_str = path.to_string_lossy().into_owned();
        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let loaded = cx
                    .background_spawn(async move { mima_core::load_save_path(&path) })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    match loaded {
                        Ok(loaded) => {
                            let n = loaded.entries.len();
                            state.set_loaded_save(path_str.clone(), loaded, cx);
                            state.ensure_save_tree_for_path(
                                std::path::Path::new(&path_str),
                                cx,
                            );
                            state.toast(
                                ToastKind::Info,
                                format!("Loaded save: {n} values"),
                                cx,
                            );
                        }
                        Err(e) => {
                            state.toast(
                                ToastKind::Error,
                                format!("Could not open save: {e}"),
                                cx,
                            );
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Open the save chooser modal, initially scanning the current save's folder.
    fn open_save_browser(&mut self, cx: &mut gpui::Context<Self>) {
        if self.save_browser.is_some() {
            cx.notify();
            return;
        }
        self.save_browser_seq += 1;
        let seq = self.save_browser_seq;
        let initial_path_input = self.save_path.clone().unwrap_or_default();
        let initial_path_edit = LineEditState::at_end(&initial_path_input);
        self.save_browser = Some(SaveBrowserState {
            root: None,
            entries: Vec::new(),
            filter: String::new(),
            filter_edit: LineEditState::default(),
            filter_focus: cx.focus_handle(),
            path_input: initial_path_input,
            path_edit: initial_path_edit,
            path_focus: cx.focus_handle(),
            scanning: false,
            error: None,
            scan_seq: seq,
        });
        let initial_root = self
            .save_path
            .as_deref()
            .and_then(|p| std::path::Path::new(p).parent())
            .filter(|p| p.is_dir())
            .map(|p| p.to_path_buf())
            .or_else(|| {
                std::path::Path::new(DEFAULT_SAVE_PATH)
                    .parent()
                    .filter(|p| p.is_dir())
                    .map(|p| p.to_path_buf())
            });
        if let Some(root) = initial_root {
            self.start_save_folder_scan(root, cx);
        } else {
            cx.notify();
        }
    }

    /// Scan a folder in the background and show its saves in the browser.
    fn start_save_folder_scan(&mut self, root: PathBuf, cx: &mut gpui::Context<Self>) {
        self.save_browser_seq += 1;
        let seq = self.save_browser_seq;
        let (filter, filter_edit, filter_focus, path_focus) = self
            .save_browser
            .as_ref()
            .map(|b| {
                (
                    b.filter.clone(),
                    b.filter_edit.clone(),
                    b.filter_focus.clone(),
                    b.path_focus.clone(),
                )
            })
            .unwrap_or_else(|| {
                (
                    String::new(),
                    LineEditState::default(),
                    cx.focus_handle(),
                    cx.focus_handle(),
                )
            });
        let root_str = root.to_string_lossy().into_owned();
        let path_edit = LineEditState::at_end(&root_str);
        self.save_browser = Some(SaveBrowserState {
            root: Some(root_str.clone()),
            entries: Vec::new(),
            filter,
            filter_edit,
            filter_focus,
            path_input: root_str,
            path_edit,
            path_focus,
            scanning: true,
            error: None,
            scan_seq: seq,
        });
        cx.notify();
        let scan_root = root.clone();
        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let result = cx
                    .background_spawn(async move { scan_save_folder(&scan_root) })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    if let Some(browser) = state.save_browser.as_mut() {
                        if browser.scan_seq == seq {
                            browser.scanning = false;
                            match result {
                                Ok(entries) => browser.entries = entries,
                                Err(e) => browser.error = Some(e),
                            }
                            cx.notify();
                        }
                    }
                });
            }
        })
        .detach();
    }

    /// Pick a folder and scan it for supported save files.
    fn choose_save_folder(&mut self, cx: &mut gpui::Context<Self>) {
        let mut dialog = rfd::AsyncFileDialog::new().set_title("Choose save folder");
        let start = self
            .save_browser
            .as_ref()
            .and_then(|b| b.root.clone())
            .or_else(|| {
                self.save_path
                    .as_deref()
                    .and_then(|p| std::path::Path::new(p).parent())
                    .map(|p| p.to_string_lossy().into_owned())
            })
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
                let root = folder.path().to_path_buf();
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    state.start_save_folder_scan(root.clone(), cx);
                    state.start_save_tree_scan(root, cx);
                });
            }
        })
        .detach();
    }

    /// Rescan the folder currently shown in the save chooser.
    fn refresh_save_browser(&mut self, cx: &mut gpui::Context<Self>) {
        if let Some(root) = self
            .save_browser
            .as_ref()
            .and_then(|b| b.root.clone())
        {
            self.start_save_folder_scan(PathBuf::from(root), cx);
        }
    }

    /// Scan a folder in the background for the Save Editor sidebar tree.
    fn start_save_tree_scan(&mut self, root: PathBuf, cx: &mut gpui::Context<Self>) {
        self.save_tree_seq += 1;
        let seq = self.save_tree_seq;
        let root_str = root.to_string_lossy().into_owned();
        if root.is_dir() {
            self.save_history
                .record_folder(&normalize_history_path(&root_str));
            save_save_history(&self.save_history);
        }
        let collapsed = self
            .save_tree
            .as_ref()
            .filter(|t| t.root == root_str)
            .map(|t| t.collapsed.clone())
            .unwrap_or_default();
        self.save_tree = Some(SaveTreeState {
            root: root_str,
            entries: Vec::new(),
            collapsed,
            scanning: true,
            error: None,
            scan_seq: seq,
        });
        cx.notify();
        let scan_root = root;
        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let result = cx
                    .background_spawn(async move { scan_save_folder(&scan_root) })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    if let Some(tree) = state.save_tree.as_mut() {
                        if tree.scan_seq == seq {
                            tree.scanning = false;
                            match result {
                                Ok(entries) => {
                                    tree.entries = entries;
                                    tree.error = None;
                                }
                                Err(e) => tree.error = Some(e),
                            }
                            cx.notify();
                        }
                    }
                });
            }
        })
        .detach();
    }

    /// Pin a folder tree unless it is already loaded/scanning.
    fn ensure_save_tree_root(&mut self, root: PathBuf, cx: &mut gpui::Context<Self>) {
        let root_str = root.to_string_lossy();
        if let Some(tree) = &self.save_tree {
            if tree.root.as_str() == root_str.as_ref()
                && (tree.scanning || tree.error.is_none())
            {
                return;
            }
        }
        self.start_save_tree_scan(root, cx);
    }

    /// Make sure the sidebar tree covers `file_path`, preferring an existing
    /// broader folder root when the file is inside it.
    fn ensure_save_tree_for_path(
        &mut self,
        file_path: &std::path::Path,
        cx: &mut gpui::Context<Self>,
    ) {
        if let Some(tree) = &self.save_tree {
            if file_path.starts_with(std::path::Path::new(&tree.root)) {
                return;
            }
        }
        if let Some(parent) = file_path.parent().filter(|p| p.is_dir()) {
            self.ensure_save_tree_root(parent.to_path_buf(), cx);
        }
    }

    fn ensure_save_tree_for_current(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(path) = self.save_path.clone() else {
            return;
        };
        self.ensure_save_tree_for_path(std::path::Path::new(&path), cx);
    }

    /// Rescan the folder currently pinned in the Save Editor sidebar.
    fn refresh_save_tree(&mut self, cx: &mut gpui::Context<Self>) {
        if let Some(root) = self.save_tree.as_ref().map(|t| t.root.clone()) {
            self.start_save_tree_scan(PathBuf::from(root), cx);
        }
    }

    /// Switch to another save file, guarding unsaved changes in the current
    /// one with a confirmation modal.
    fn request_load_save(&mut self, path: String, cx: &mut gpui::Context<Self>) {
        if self.save_path.as_deref() == Some(path.as_str()) {
            self.save_browser = None;
            cx.notify();
            return;
        }
        if self.save_tree_dirty || self.save_rows.iter().any(|r| r.dirty) {
            self.save_browser = None;
            self.pending_save_load = Some(path);
        } else {
            self.load_save_async(PathBuf::from(path), cx);
        }
        cx.notify();
    }

    /// Submit the typed/pasted path in the save chooser: load it if it is a
    /// file, or scan it if it is a folder.
    fn submit_save_path_input(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(raw) = self
            .save_browser
            .as_ref()
            .map(|b| b.path_input.clone())
        else {
            return;
        };
        match resolve_save_path_input(&raw) {
            Ok(path) if path.is_file() => {
                self.request_load_save(path.to_string_lossy().into_owned(), cx);
            }
            Ok(path) => {
                self.start_save_folder_scan(path.clone(), cx);
                self.ensure_save_tree_root(path, cx);
            }
            Err(e) => {
                if let Some(browser) = self.save_browser.as_mut() {
                    browser.error = Some(e);
                }
                cx.notify();
            }
        }
    }

}
