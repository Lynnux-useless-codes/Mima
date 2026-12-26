impl AppState {
    fn create_new_project(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(draft) = self.new_project_dialog.as_ref() else {
            return;
        };
        let name = draft.name.trim().to_string();
        if name.is_empty() {
            self.toast(ToastKind::Error, "Give the project a name", cx);
            return;
        }
        let Some(path) = draft.path.clone() else {
            self.toast(ToastKind::Error, "Choose the game folder", cx);
            return;
        };
        let root = resolve_game_root(&path);
        let engine_id = detect_engine(&root);
        if engine_id == EngineId::Unsupported {
            self.toast(
                ToastKind::Error,
                "No supported game found in that folder (RPG Maker MV/MZ, KiriKiri, Ren'Py, TyranoScript, LiveMaker or Artemis)",
                cx,
            );
            return;
        }

        let path_str = root.to_string_lossy().into_owned();
        let engine = engine_id.label().to_string();
        let encryption = if engine_id == EngineId::Kirikiri {
            mima_core::detect_kirikiri_encryption(&root)
        } else {
            None
        };
        let source = draft.source_lang.clone();
        let target = draft.target_lang.clone();
        let style = if draft.style == "default" {
            None
        } else {
            Some(draft.style.clone())
        };

        match self.projects.iter_mut().find(|p| p.path == path_str) {
            Some(existing) => {
                existing.name = name;
                existing.engine = engine;
                existing.encryption = encryption;
                existing.source_lang = Some(source);
                existing.target_lang = Some(target);
                existing.style = style;
            }
            None => self.projects.push(ProjectEntry {
                id: new_project_id(),
                name,
                path: path_str,
                engine,
                encryption,
                strings: 0,
                translated: 0,
                source_lang: Some(source),
                target_lang: Some(target),
                style,
                translate_plugins: false,
                force_tyrano_replace: false,
            }),
        }
        save_projects(&self.projects);
        self.new_project_dialog = None;
        self.open_path(root, cx);
        cx.notify();
    }

    fn sim_new_project(&mut self, cx: &mut gpui::Context<Self>) {
        self.new_project_dialog = Some(NewProjectDraft {
            name: "Modal Test".into(),
            name_edit: LineEditState::at_end("Modal Test"),
            path: Some(PathBuf::from("/tmp/opencode/fakegame3")),
            source_lang: self.settings.source_lang.clone(),
            target_lang: self.settings.target_lang.clone(),
            style: "default".into(),
            name_focus: cx.focus_handle(),
        });
        cx.notify();
    }

    fn sim_project_settings(&mut self, cx: &mut gpui::Context<Self>) {
        let entry = self
            .current_project_entry()
            .cloned()
            .or_else(|| self.projects.first().cloned());
        let Some(entry) = entry else {
            return;
        };
        self.project_settings = Some(ProjectSettingsDraft {
            id: entry.id,
            name: entry.name.clone(),
            name_edit: LineEditState::at_end(&entry.name),
            source_override: entry.source_lang,
            target_override: entry.target_lang,
            style_override: entry.style,
            translate_plugins: entry.translate_plugins,
            force_tyrano_replace: entry.force_tyrano_replace,
            tab: ProjectSettingsTab::General,
            name_focus: Some(cx.focus_handle()),
        });
        cx.notify();
    }

    fn sim_create_project(&mut self, path: PathBuf, cx: &mut gpui::Context<Self>) {
        self.new_project_dialog = Some(NewProjectDraft {
            name: "Sim Project".into(),
            name_edit: LineEditState::at_end("Sim Project"),
            path: Some(path),
            source_lang: "Japanese".into(),
            target_lang: "English".into(),
            style: "natural".into(),
            name_focus: cx.focus_handle(),
        });
        self.create_new_project(cx);
    }

    /// CLI-arg path: same background load, skipping the dialog.
    fn open_path(&mut self, path: PathBuf, cx: &mut gpui::Context<Self>) {
        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                load_path(this, &mut cx, path).await;
            }
        })
        .detach();
    }

    fn log(&mut self, msg: impl Into<String>) {
        self.log_line = msg.into();
    }

    /// Upsert the currently loaded game into the remembered-projects list
    /// (keeping its id) and persist it to disk.
    fn record_project(&mut self) {
        let Some(path) = self.game_path.clone() else { return };
        let Some(table) = self.table.as_ref() else { return };
        let encryption = table.encryption.clone();
        let translated = table
            .strings
            .iter()
            .filter(|s| !s.translation.as_deref().unwrap_or("").is_empty())
            .count();
        let name = std::path::Path::new(&path)
            .parent()
            .and_then(|pp| pp.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "Project".into());

        match self.projects.iter_mut().find(|e| e.path == path) {
            Some(existing) => {
                if existing.name.trim().is_empty() {
                    existing.name = name;
                }
                existing.engine = self.engine_label.clone();
                existing.encryption = encryption;
                existing.strings = table.strings.len();
                existing.translated = translated;
            }
            None => self.projects.push(ProjectEntry {
                id: new_project_id(),
                name,
                path,
                engine: self.engine_label.clone(),
                encryption,
                strings: table.strings.len(),
                translated,
                source_lang: None,
                target_lang: None,
                style: None,
                translate_plugins: false,
                force_tyrano_replace: false,
            }),
        }
        save_projects(&self.projects);
    }

    /// Nav pill click: switch page (Projects toggles dashboard/editor).
    fn go_to(&mut self, page: NavPage, cx: &mut gpui::Context<Self>) {
        if page == NavPage::Projects
            && self.active_nav == NavPage::Projects
            && self.table.is_some()
        {
            self.show_projects = !self.show_projects;
        } else {
            self.active_nav = page;
            if page == NavPage::Analytics {
                self.analytics_events = mima_core::analytics::load_analytics_events();
            }
            if page == NavPage::Settings && matches!(self.models_status, ModelsStatus::NotLoaded)
            {
                self.fetch_models(cx);
            }
        }
    }

    /// Change the Ollama port, persist it, and re-test the connection.
    fn set_port(&mut self, port: u16, cx: &mut gpui::Context<Self>) {
        if self.settings.ollama_port == port {
            return;
        }
        self.settings.ollama_port = port;
        save_settings(&self.settings);
        self.fetch_models(cx);
    }

    /// Repaint when the user scrolls (scrollbars are drawn by the view, but
    /// scrolling the list does not notify it by itself).
    fn start_scroll_watch(&mut self, cx: &mut gpui::Context<Self>) {
        cx.spawn(|this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let mut last = (0.0f32, 0.0f32, 0.0f32);
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(100))
                        .await;
                    let cur = this
                        .read_with(&cx, |state: &AppState, _| {
                            let a: f32 =
                                (-state.table_scroll.0.borrow().base_handle.offset().y)
                                    .into();
                            let b: f32 =
                                (-state.files_scroll.0.borrow().base_handle.offset().y)
                                    .into();
                            let c: f32 =
                                (-state.image_scroll.0.borrow().base_handle.offset().y)
                                    .into();
                            (a, b, c)
                        })
                        .unwrap_or((0.0, 0.0, 0.0));
                    if (cur.0 - last.0).abs() > 0.5
                        || (cur.1 - last.1).abs() > 0.5
                        || (cur.2 - last.2).abs() > 0.5
                    {
                        last = cur;
                        let _ = this.update(&mut cx, |_state: &mut Self, cx| {
                            cx.notify();
                        });
                    }
                }
            }
        })
        .detach();
    }

    /// Change the single active AI provider. Only the selected backend is
    /// contacted and used by translation/OCR/explanation jobs.
    fn set_provider(&mut self, provider: AiProvider, cx: &mut gpui::Context<Self>) {
        if self.settings.provider == provider {
            return;
        }
        self.settings.provider = provider;
        save_settings(&self.settings);
        self.models.clear();
        self.models_status = ModelsStatus::NotLoaded;
        self.ai_usage = None;
        self.ai_usage_status = ModelsStatus::NotLoaded;
        self.ollama_ok = None;
        self.log(format!("AI provider set to {}", provider.label()));
        self.fetch_models(cx);
        cx.notify();
    }

    /// Save OpenCode server URL/password, then re-test and reload its models.
    fn apply_opencode_settings(&mut self, cx: &mut gpui::Context<Self>) {
        let url = self.opencode_url_input.trim().trim_end_matches('/').to_string();
        if !url.is_empty() && !(url.starts_with("http://") || url.starts_with("https://")) {
            self.toast(
                ToastKind::Error,
                "OpenCode server URL must start with http:// or https://",
                cx,
            );
            return;
        }
        let password = self.opencode_password_input.trim().to_string();
        self.settings.opencode_url = url.clone();
        self.settings.opencode_password = password.clone();
        self.opencode_url_input = url;
        self.opencode_url_edit.reset(&self.opencode_url_input);
        self.opencode_password_input = password;
        self.opencode_password_edit.reset(&self.opencode_password_input);
        save_settings(&self.settings);
        self.ollama_ok = None;
        self.models_status = ModelsStatus::NotLoaded;
        self.models.clear();
        self.ai_usage = None;
        self.ai_usage_status = ModelsStatus::NotLoaded;
        self.log("OpenCode connection settings saved");
        if self.settings.provider == AiProvider::OpenCode {
            self.fetch_models(cx);
        }
        cx.notify();
    }

    /// Clear OpenCode URL/password so the local OpenCode service file is used.
    fn reset_opencode_local_service(&mut self, cx: &mut gpui::Context<Self>) {
        self.opencode_url_input.clear();
        self.opencode_url_edit.reset(&self.opencode_url_input);
        self.opencode_password_input.clear();
        self.opencode_password_edit.reset(&self.opencode_password_input);
        self.apply_opencode_settings(cx);
    }

    /// Save Claude API base URL and API key, then re-test and reload models.
    fn apply_claude_settings(&mut self, cx: &mut gpui::Context<Self>) {
        let raw_url = self.claude_url_input.trim().trim_end_matches('/').to_string();
        let url = if raw_url.is_empty() {
            "https://api.anthropic.com".to_string()
        } else {
            raw_url
        };
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            self.toast(
                ToastKind::Error,
                "Claude API base URL must start with http:// or https://",
                cx,
            );
            return;
        }
        let key = self.claude_api_key_input.trim().to_string();
        self.settings.claude_url = url.clone();
        self.settings.claude_api_key = key.clone();
        self.claude_url_input = url;
        self.claude_url_edit.reset(&self.claude_url_input);
        self.claude_api_key_input = key;
        self.claude_api_key_edit.reset(&self.claude_api_key_input);
        save_settings(&self.settings);
        self.ollama_ok = None;
        self.models_status = ModelsStatus::NotLoaded;
        self.models.clear();
        self.ai_usage = None;
        self.ai_usage_status = ModelsStatus::NotLoaded;
        self.log("Claude connection settings saved");
        if self.settings.provider == AiProvider::Claude {
            self.fetch_models(cx);
        }
        cx.notify();
    }

    /// Reset Claude API base URL to the official Anthropic endpoint.
    fn reset_claude_url(&mut self, cx: &mut gpui::Context<Self>) {
        self.claude_url_input = "https://api.anthropic.com".into();
        self.claude_url_edit.reset(&self.claude_url_input);
        self.apply_claude_settings(cx);
    }

}
