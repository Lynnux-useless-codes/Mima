impl AppState {
    /// Background poll of the active AI provider (footer dot), every 10s.
    fn start_ollama_watch(&mut self, cx: &mut gpui::Context<Self>) {
        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                loop {
                    let Ok(config) = this.read_with(&cx, |state: &AppState, _| {
                        state.settings.provider_config()
                    }) else {
                        break;
                    };
                    let ping = cx
                        .background_spawn(async move { config.health() })
                        .await;
                    let _ = this.update(&mut cx, |state: &mut Self, cx| {
                        let mut changed = false;
                        match ping {
                            Ok(_) => {
                                if state.ollama_ok != Some(true) {
                                    state.ollama_ok = Some(true);
                                    changed = true;
                                    // Refresh the model list once on reconnect
                                    // (or on first connect). Model listing can
                                    // be slow, so it is not part of the 10s poll.
                                    if matches!(
                                        state.models_status,
                                        ModelsStatus::NotLoaded | ModelsStatus::Error(_)
                                    ) {
                                        state.fetch_models(cx);
                                    }
                                }
                            }
                            Err(e) => {
                                if state.ollama_ok != Some(false) {
                                    state.ollama_ok = Some(false);
                                    if !matches!(state.models_status, ModelsStatus::Loading) {
                                        state.models_status =
                                            ModelsStatus::Error(e.to_string());
                                    }
                                    changed = true;
                                }
                            }
                        }
                        if changed {
                            cx.notify();
                        }
                    });
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(10))
                        .await;
                }
            }
        })
        .detach();
    }

    /// Immediate one-shot provider check (footer badge click).
    fn check_ollama_once(&mut self, cx: &mut gpui::Context<Self>) {
        let config = self.settings.provider_config();
        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let ok = cx
                    .background_spawn(async move { config.health().is_ok() })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    state.ollama_ok = Some(ok);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Run local tool/configuration checks plus a health check for the active
    /// AI provider. Used by Settings → System Check and the Cheats warning.
    fn run_system_checks(&mut self, cx: &mut gpui::Context<Self>) {
        if self.system_checks_loading {
            return;
        }
        self.system_checks_loading = true;
        let provider = self.settings.provider_config();
        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let items = cx
                    .background_spawn(async move {
                        mima_core::system_check::run_all_checks(&provider)
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    state.bwrap_available = items
                        .iter()
                        .find(|i| i.id == "bwrap")
                        .map(|i| i.is_ok())
                        .unwrap_or(false);
                    state.system_checks = items;
                    state.system_checks_loaded = true;
                    state.system_checks_loading = false;
                    state.system_checks_at_ms = mima_core::analytics::now_ms();
                    state.log("System check completed");
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    /// Jump directly to Settings → System Check and refresh it.
    fn open_system_checks(&mut self, cx: &mut gpui::Context<Self>) {
        self.active_nav = NavPage::Settings;
        self.settings_tab = SettingsTab::Checks;
        self.run_system_checks(cx);
        cx.notify();
    }

    /// Fetch model names for the active provider on a background thread.
    fn fetch_models(&mut self, cx: &mut gpui::Context<Self>) {
        self.models_status = ModelsStatus::Loading;
        self.models_scroll = gpui::UniformListScrollHandle::new();
        let config = self.settings.provider_config();
        let provider_kind = config.provider;
        let label = config.provider.label();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let result = cx
                    .background_spawn(async move { config.list_models() })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    match result {
                        Ok(models) => {
                            state.models = models;
                            state.models_status = ModelsStatus::Loaded;
                            state.ollama_ok = Some(true);
                            state.log(format!("{label} connection OK"));
                        }
                        Err(e) => {
                            state.models = Vec::new();
                            state.models_status = ModelsStatus::Error(format!("{e}"));
                            state.ollama_ok = Some(false);
                            state.log(format!("{label} unreachable: {e}"));
                        }
                    }
                    if provider_kind == AiProvider::OpenCode {
                        state.fetch_usage(cx);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Fetch OpenCode usage/limits (Go plan meters and local session token
    /// totals) for the OpenCode provider in Settings.
    fn fetch_usage(&mut self, cx: &mut gpui::Context<Self>) {
        if self.settings.provider != AiProvider::OpenCode {
            self.ai_usage = None;
            self.ai_usage_status = ModelsStatus::NotLoaded;
            return;
        }
        self.ai_usage_status = ModelsStatus::Loading;
        let config = self.settings.provider_config();
        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let result = cx
                    .background_spawn(async move { config.usage() })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    match result {
                        Ok(usage) => {
                            state.ai_usage = Some(usage);
                            state.ai_usage_status = ModelsStatus::Loaded;
                        }
                        Err(e) => {
                            state.ai_usage_status = ModelsStatus::Error(format!("{e}"));
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Import glossary terms from a JSON file (our format, an XLibrary pack,
    /// or a bare array), merging them into the current project's glossary.
    fn import_glossary(&mut self, cx: &mut gpui::Context<Self>) {
        if self.current_project_id().is_none() {
            self.log("Open a project first");
            cx.notify();
            return;
        }

        let dialog = rfd::AsyncFileDialog::new()
            .set_title("Import glossary")
            .add_filter("Glossary", &["json"])
            .pick_file();

        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let Some(file) = dialog.await else { return };
                let path = file.path().to_path_buf();
                let loaded = cx
                    .background_spawn(async move { mima_core::glossary::load_glossary(&path) })
                    .await;

                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    match loaded {
                        Ok(incoming) => {
                            let total = incoming.entries.len();
                            let added = mima_core::glossary::merge(
                                &mut state.glossary,
                                incoming.entries,
                            );
                            if let Some(id) = state.current_project_id() {
                                if let Some(gpath) = state.glossary_path(&id) {
                                    if let Err(e) = save_glossary(&gpath, &state.glossary) {
                                        state.log(format!("Glossary save failed: {e}"));
                                    } else {
                                        state.log(format!(
                                            "Glossary: {added} new terms ({total} in file)"
                                        ));
                                    }
                                }
                            }
                        }
                        Err(e) => state.log(format!("Glossary import failed: {e}")),
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Persist the current table into the project's strings cache.
    fn save_project_cache(&mut self) {
        let translate_plugins = self
            .current_project_entry()
            .map(|p| p.translate_plugins)
            .unwrap_or(false);
        if let Some(id) = self.current_project_id() {
            if let Some(cache) = self.cache_path(&id) {
                if let Some(table) = self.table.as_ref() {
                    if let Err(e) = save_cache(&cache, table, translate_plugins) {
                        eprintln!("[mima] cache save failed: {e}");
                    }
                }
                self.cache_mtime = std::fs::metadata(&cache)
                    .and_then(|m| m.modified())
                    .ok();
            }
        }
        self.save_images_cache();
    }

    /// Reload the current project's strings after the embedded MCP server
    /// translated some of them. Called from the UI tick when the cache mtime
    /// changed and no translation job holds the project lock.
    fn reload_cached_table(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(id) = self.current_project_id() else {
            return;
        };
        let Some(cache) = self.cache_path(&id) else {
            return;
        };
        let Ok(table) = load_cache(&cache) else {
            return;
        };
        let mtime = std::fs::metadata(&cache)
            .and_then(|m| m.modified())
            .ok();

        self.table = Some(table);
        if let Some(table) = &self.table {
            self.groups = group_by_file(&table.strings);
        }
        let mut files: Vec<String> = self.groups.keys().cloned().collect();
        files.sort();
        if self
            .selected_file
            .as_ref()
            .map(|f| !self.groups.contains_key(f))
            .unwrap_or(true)
        {
            self.selected_file = files.first().cloned();
        }
        if let Some(index) = self.selected_string {
            if self
                .table
                .as_ref()
                .map(|t| index >= t.strings.len())
                .unwrap_or(true)
            {
                self.selected_string = None;
            }
        }
        self.selected_range = None;
        self.selection_anchor = None;
        self.cache_mtime = mtime;
        self.run_search();
        self.record_project();
        self.log("Reloaded translations written by the MCP server");
        cx.notify();
    }

    /// The project id of the currently open game, if any.
    fn current_project_id(&self) -> Option<String> {
        let gp = self.game_path.as_ref()?;
        self.projects
            .iter()
            .find(|p| &p.path == gp)
            .map(|p| p.id.clone())
    }

    fn project_path_for_id(&self, id: &str) -> Option<String> {
        self.projects
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.path.clone())
            .or_else(|| self.game_path.clone())
    }

    fn current_project_entry(&self) -> Option<&ProjectEntry> {
        let path = self.game_path.as_ref()?;
        self.projects.iter().find(|p| &p.path == path)
    }

    /// Local analytics attribution for the currently open project.
    fn analytics_project_context(&self) -> (String, String, String) {
        if let Some(entry) = self.current_project_entry() {
            return (entry.id.clone(), entry.name.clone(), entry.path.clone());
        }
        let path = self.game_path.clone().unwrap_or_default();
        let name = self
            .table
            .as_ref()
            .map(|t| t.game_name.clone())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                std::path::Path::new(&path)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default()
            });
        (String::new(), name, path)
    }

}
