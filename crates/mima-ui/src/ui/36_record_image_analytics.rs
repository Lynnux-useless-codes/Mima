impl AppState {
    fn record_image_analytics(&self, images: u64) {
        if images == 0 {
            return;
        }
        let (project_id, project_name, project_path) = self.analytics_project_context();
        mima_core::analytics::record_analytics_event(mima_core::analytics::AnalyticsEvent {
            operation: "image_apply".into(),
            images,
            project_id,
            project_name,
            project_path,
            provider: self.settings.provider.id().to_string(),
            model: self.settings.active_model().to_string(),
            ..Default::default()
        });
    }

    fn active_model_lacks_vision(&self) -> bool {
        if matches!(
            self.settings.provider,
            AiProvider::OpenCode | AiProvider::Claude
        ) {
            let id = self.settings.active_model();
            if let Some(model) = self.models.iter().find(|m| m.id == id) {
                return model.supports_vision == Some(false);
            }
        }
        false
    }

    fn toast_current_model_no_vision(&mut self, cx: &mut gpui::Context<Self>) {
        self.toast(
            ToastKind::Error,
            "Current model doesn't have vision — choose a vision-capable model in Settings to read images.",
            cx,
        );
    }

    fn effective_source_lang(&self) -> String {
        self.current_project_entry()
            .and_then(|p| p.source_lang.clone())
            .unwrap_or_else(|| self.settings.source_lang.clone())
    }

    fn effective_target_lang(&self) -> String {
        self.current_project_entry()
            .and_then(|p| p.target_lang.clone())
            .unwrap_or_else(|| self.settings.target_lang.clone())
    }

    fn effective_style(&self) -> String {
        self.current_project_entry()
            .and_then(|p| p.style.clone())
            .unwrap_or_else(|| self.settings.style.clone())
    }

    /// Cache storage target for this session. Demo sessions always keep
    /// cache/glossary/backups inside the temporary demo game folder.
    fn cache_target(&self) -> CacheLocation {
        if self.demo_mode {
            CacheLocation::Project
        } else {
            self.settings.cache_target()
        }
    }

    fn cache_path(&self, id: &str) -> Option<PathBuf> {
        prepare_cache_path(
            id,
            self.project_path_for_id(id).as_deref(),
            self.cache_target(),
        )
    }

    fn images_cache_path(&self, id: &str) -> Option<PathBuf> {
        self.cache_path(id).map(|path| path.with_file_name("Images.jsonl"))
    }

    /// Persist per-image OCR boxes and check/hide areas to `Images.jsonl`.
    fn save_images_cache(&self) {
        let Some(id) = self.current_project_id() else {
            return;
        };
        let Some(path) = self.images_cache_path(&id) else {
            return;
        };
        let mut keys: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        keys.extend(self.image_text.keys().cloned());
        keys.extend(self.image_include.keys().cloned());
        keys.extend(self.image_exclude.keys().cloned());
        let mut records: Vec<ImageRecord> = keys
            .into_iter()
            .filter_map(|key| {
                let texts = self.image_text.get(&key).cloned().unwrap_or_default();
                let include = self.image_include.get(&key).cloned().unwrap_or_default();
                let exclude = self.image_exclude.get(&key).cloned().unwrap_or_default();
                if texts.is_empty() && include.is_empty() && exclude.is_empty() {
                    None
                } else {
                    Some(ImageRecord {
                        key,
                        include,
                        exclude,
                        texts,
                    })
                }
            })
            .collect();
        if let Err(e) = mima_core::images::save_images_cache(&path, &mut records) {
            eprintln!("[mima] Images.jsonl save failed: {e}");
        }
    }

    fn glossary_path(&self, id: &str) -> Option<PathBuf> {
        prepare_glossary_path(
            id,
            self.project_path_for_id(id).as_deref(),
            self.cache_target(),
        )
    }

    fn backup_dir(&self, id: &str) -> Option<PathBuf> {
        existing_backup_dir(
            id,
            self.project_path_for_id(id).as_deref(),
            self.cache_target(),
        )
    }

    /// Delete the local analytics history file and reload the Analytics page.
    fn clear_analytics_data(&mut self, cx: &mut gpui::Context<Self>) {
        match mima_core::analytics::clear_analytics() {
            Ok(()) => {
                self.analytics_events.clear();
                self.analytics_project_filter = None;
                self.toast(ToastKind::Info, "Local analytics data cleared", cx);
                self.log("Local analytics data cleared");
            }
            Err(e) => {
                self.toast(
                    ToastKind::Error,
                    format!("Could not clear analytics data: {e}"),
                    cx,
                );
            }
        }
        cx.notify();
    }

    /// Switch per-project cache storage and migrate the open project now.
    fn set_cache_location(&mut self, location: CacheLocation, cx: &mut gpui::Context<Self>) {
        if self.demo_mode {
            self.toast(
                ToastKind::Info,
                "Demo mode keeps its cache in the temporary demo folder and removes it on close",
                cx,
            );
            return;
        }
        if self.settings.cache_target() == location {
            return;
        }
        if self.ai_running || self.external_translation_running() {
            self.toast(
                ToastKind::Info,
                "Wait for the translation job to finish before moving the cache",
                cx,
            );
            return;
        }
        self.settings.cache_location = location.as_str().to_string();
        save_settings(&self.settings);

        if let Some(id) = self.current_project_id() {
            if self.table.is_some() {
                self.save_project_cache();
            }
            if let Some(path) = self.glossary_path(&id) {
                let _ = save_glossary(&path, &self.glossary);
            }
            self.cache_mtime = self
                .cache_path(&id)
                .and_then(|path| std::fs::metadata(path).ok())
                .and_then(|meta| meta.modified().ok());
        }

        let label = match location {
            CacheLocation::Config => "app config",
            CacheLocation::Project => "project folder (.mima)",
        };
        self.toast(
            ToastKind::Info,
            format!("Cache location set to {label}"),
            cx,
        );
        cx.notify();
    }

    /// True when a translation is running for this project, either in this
    /// window or in another Mima/MCP process sharing its cache.
    fn project_translation_running(&self, entry: &ProjectEntry) -> bool {
        if (self.ai_running || self.project_running)
            && self.game_path.as_deref() == Some(entry.path.as_str())
        {
            return true;
        }
        if entry.id.is_empty() {
            return false;
        }
        let location = self.cache_target();
        for loc in [location, location.other()] {
            if let Some(cache) = cache_path_for(&entry.id, Some(&entry.path), loc) {
                if mima_core::translation_lock_active(&cache) {
                    return true;
                }
            }
        }
        false
    }

    /// True when another process (the MCP server) is translating this project.
    fn external_translation_running(&self) -> bool {
        if self.translation_lock.is_some() {
            return false;
        }
        let Some(id) = self.current_project_id() else {
            return false;
        };
        let Some(cache) = self.cache_path(&id) else {
            return false;
        };
        mima_core::translation_lock_active(&cache)
    }

    /// True when the strings cache changed on disk since this app loaded or
    /// saved it (for example, an MCP job finished while an edit was open).
    fn cache_changed_on_disk(&self) -> bool {
        if self.translation_lock.is_some() {
            return false;
        }
        let Some(id) = self.current_project_id() else {
            return false;
        };
        let Some(cache) = self.cache_path(&id) else {
            return false;
        };
        if mima_core::translation_lock_active(&cache) {
            return false;
        }
        let mtime = std::fs::metadata(&cache)
            .and_then(|m| m.modified())
            .ok();
        match (mtime, self.cache_mtime) {
            (Some(now), Some(loaded)) => now != loaded,
            _ => false,
        }
    }

    /// Apply the in-progress inline edit (Enter / focus change), marking the
    /// string as human-edited and saving to disk.
    fn commit_edit(&mut self, cx: &mut gpui::Context<Self>) {
        if self.external_translation_running() {
            self.toast(
                ToastKind::Info,
                "An AI translation job is running; wait for it to finish before editing",
                cx,
            );
            return;
        }
        if self.cache_changed_on_disk() {
            self.reload_cached_table(cx);
        }
        let Some(edit) = self.editing.take() else { return };
        let Some(table) = self.table.as_mut() else { return };
        if edit.idx >= table.strings.len() {
            return;
        }
        let text = edit.buffer.trim_end().to_string();
        let s = &mut table.strings[edit.idx];
        if text.is_empty() {
            s.translation = None;
            s.origin = mima_core::model::Origin::None;
        } else {
            s.translation = Some(text);
            s.origin = mima_core::model::Origin::Edited;
        }
        s.problems.clear();
        self.save_project_cache();
        self.sync_glossary_from_table(true);
        self.record_project();
        if !self.search_query.is_empty() {
            self.run_search();
        }
    }

    /// Remove a translation (right-click → Discard).
    fn discard_translation(&mut self, idx: usize, cx: &mut gpui::Context<Self>) {
        if self.external_translation_running() {
            self.toast(
                ToastKind::Info,
                "An AI translation job is running; wait for it to finish before editing",
                cx,
            );
            return;
        }
        if self.cache_changed_on_disk() {
            self.reload_cached_table(cx);
        }
        let Some(table) = self.table.as_mut() else { return };
        if let Some(s) = table.strings.get_mut(idx) {
            s.translation = None;
            s.origin = mima_core::model::Origin::None;
            s.problems.clear();
        }
        self.save_project_cache();
        self.record_project();
        if !self.search_query.is_empty() {
            self.run_search();
        }
    }

    /// Copy the source text into the translation slot (useful for names that
    /// must not change).
    fn set_translation_to_source(&mut self, idx: usize, cx: &mut gpui::Context<Self>) {
        if self.external_translation_running() {
            self.toast(
                ToastKind::Info,
                "An AI translation job is running; wait for it to finish before editing",
                cx,
            );
            return;
        }
        if self.cache_changed_on_disk() {
            self.reload_cached_table(cx);
        }
        let Some(table) = self.table.as_mut() else { return };
        if let Some(s) = table.strings.get_mut(idx) {
            s.translation = Some(s.source.clone());
            s.origin = mima_core::model::Origin::Edited;
        }
        self.save_project_cache();
        self.sync_glossary_from_table(false);
        self.record_project();
    }

}
