impl AppState {
    /// Discard translations for a range of string indices.
    fn discard_range(&mut self, a: usize, b: usize, cx: &mut gpui::Context<Self>) {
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
        if let Some(table) = self.table.as_mut() {
            for i in a..=b.min(table.strings.len().saturating_sub(1)) {
                if let Some(s) = table.strings.get_mut(i) {
                    s.translation = None;
                    s.origin = mima_core::model::Origin::None;
                    s.problems.clear();
                }
            }
        }
        self.save_project_cache();
        self.record_project();
        if !self.search_query.is_empty() {
            self.run_search();
        }
    }

    /// Remove every translation in one file section.
    fn discard_file_translations(&mut self, file: &str) {
        let Some(indices) = self.groups.get(file).cloned() else { return };
        if let Some(table) = self.table.as_mut() {
            for i in indices {
                if let Some(s) = table.strings.get_mut(i) {
                    s.translation = None;
                    s.origin = mima_core::model::Origin::None;
                    s.problems.clear();
                }
            }
        }
        self.save_project_cache();
        self.record_project();
        if !self.search_query.is_empty() {
            self.run_search();
        }
    }

    /// Remove a project from the dashboard, optionally deleting its cache.
    fn remove_project(&mut self, index: usize, delete_cache: bool) {
        if index >= self.projects.len() {
            return;
        }
        let entry = self.projects.remove(index);
        if delete_cache {
            if let Some(dir) = config_dir()
                .map(|d| d.join("cache").join("projects").join(&entry.id))
            {
                let _ = std::fs::remove_dir_all(dir);
            }
        }
        // Drop the entry from the on-disk index first: save_projects() merges
        // with what is already there, which would otherwise resurrect it (and
        // the 1s projects.json watcher would put it back on the dashboard).
        remove_project_from_disk(&entry.id, &entry.path);
        save_projects(&self.projects);
    }

    /// Keep glossary targets in sync with human-edited translations whose
    /// source matches a glossary term (exact or bracketed like `【田中さん】`).
    fn sync_glossary_from_table(&mut self, log: bool) -> usize {
        let changed = if let Some(table) = self.table.as_ref() {
            mima_core::glossary::sync_from_translations(&mut self.glossary, &table.strings)
        } else {
            0
        };
        if changed > 0 {
            if let Some(id) = self.current_project_id() {
                if let Some(path) = self.glossary_path(&id) {
                    if let Err(e) = save_glossary(&path, &self.glossary) {
                        eprintln!("[mima] glossary save failed: {e}");
                    }
                }
            }
            if log {
                self.log(format!(
                    "Glossary: updated {changed} term(s) from edited translations"
                ));
            }
        }
        changed
    }

    /// Add/update a glossary entry from a string's source + translation.
    fn add_to_glossary(&mut self, idx: usize) {
        let Some(table) = self.table.as_ref() else { return };
        let Some(s) = table.strings.get(idx) else { return };
        let Some(target) = s.translation.clone().filter(|t| !t.is_empty()) else {
            return;
        };
        let source = s.source.clone();

        match self.glossary.entries.iter_mut().find(|e| e.source == source) {
            Some(existing) => existing.target = target.clone(),
            None => self.glossary.entries.push(GlossaryEntry {
                source: source.clone(),
                target: target.clone(),
                ..Default::default()
            }),
        }
        if let Some(id) = self.current_project_id() {
            if let Some(path) = self.glossary_path(&id) {
                if let Err(e) = save_glossary(&path, &self.glossary) {
                    eprintln!("[mima] glossary save failed: {e}");
                }
            }
        }
        self.log(format!(
            "Glossary: {} → {}",
            source.chars().take(24).collect::<String>(),
            target.chars().take(24).collect::<String>()
        ));
    }

    /// Show a transient toast that dismisses itself after a few seconds.
    fn toast(&mut self, kind: ToastKind, message: impl Into<String>, cx: &mut gpui::Context<Self>) {
        self.toast_seq += 1;
        let id = self.toast_seq;
        let message = message.into();
        // Long messages marquee once; keep the toast up long enough to read
        // the scrolled portion instead of timing out mid-scroll.
        let extra_chars = message.chars().count().saturating_sub(90);
        let extra_secs = if extra_chars > 0 {
            ((extra_chars as f32 * 6.8 / 42.0).ceil() as u64 + 2).min(25)
        } else {
            0
        };
        let timeout = std::time::Duration::from_secs(10 + extra_secs);
        self.toast = Some(Toast {
            message,
            kind,
            id,
        });
        cx.notify();
        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                cx.background_executor().timer(timeout).await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    if state.toast.as_ref().map(|t| t.id) == Some(id) {
                        state.toast = None;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    /// A small pill button that copies a value and shows a confirmation toast.
    fn copy_button(
        &self,
        id: &'static str,
        value: String,
        message: &'static str,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        gpui::div()
            .id(id)
            .px_2()
            .py_1()
            .rounded_md()
            .bg(rgb(surface_alt()))
            .text_xs()
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(rgb(text_secondary()))
            .hover(|s| s.bg(rgb(border())))
            .on_click(cx.listener(move |state: &mut Self, _ev, _w, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(value.clone()));
                state.toast(ToastKind::Info, message, cx);
                cx.notify();
            }))
            .child("Copy")
    }

    /// A labelled row with a copy button for a client-specific MCP snippet.
    fn mcp_client_row(
        &self,
        label: &'static str,
        hint: &'static str,
        id: &'static str,
        value: String,
        message: &'static str,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        gpui::div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_primary()))
                            .child(label),
                    )
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child(hint),
                    ),
            )
            .child(gpui::div().flex_1())
            .child(self.copy_button(id, value, message, cx))
    }

    /// Commit the port text field, restart the embedded MCP server, persist.
    fn apply_mcp_port(&mut self, cx: &mut gpui::Context<Self>) {
        let text = self
            .mcp_port_edit
            .clone()
            .unwrap_or_else(|| self.settings.mcp_port.to_string());
        let port = match text.trim().parse::<u16>() {
            Ok(p) if p > 0 => p,
            _ => {
                self.toast(
                    ToastKind::Error,
                    "MCP port must be between 1 and 65535",
                    cx,
                );
                return;
            }
        };

        self.mcp_port_edit = None;

        if port == self.settings.mcp_port {
            self.toast(
                ToastKind::Info,
                format!("MCP server already uses port {port}"),
                cx,
            );
            cx.notify();
            return;
        }

        if let Some(mut server) = self.mcp_server.take() {
            server.stop();
        }
        self.settings.mcp_port = port;
        save_settings(&self.settings);

        let (status, server) = start_mcp_server(port);
        let failed = matches!(&status, McpStatus::Error(_));
        self.mcp_status = status;
        self.mcp_server = server;

        let message = match &self.mcp_status {
            McpStatus::Listening => format!("MCP server listening on {port}"),
            McpStatus::Error(e) => format!("MCP server error: {e}"),
        };
        self.toast(
            if failed {
                ToastKind::Error
            } else {
                ToastKind::Info
            },
            message,
            cx,
        );
        cx.notify();
    }

    /// Translate every file that still has untranslated strings, one file
    /// after another (batches continue back-to-back).
    fn translate_project(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(table) = self.table.as_ref() else { return };
        let mut files: Vec<String> = self
            .groups
            .iter()
            .filter(|(_, v)| {
                v.iter().any(|&i| {
                    table.strings[i]
                        .translation
                        .as_deref()
                        .unwrap_or("")
                        .is_empty()
                })
            })
            .map(|(f, _)| f.clone())
            .collect();
        files.sort();
        if files.is_empty() {
            self.toast(ToastKind::Info, "Everything is already translated", cx);
            cx.notify();
            return;
        }
        self.project_total_files = files.len();
        self.project_queue = files;
        self.project_index = 0;
        self.project_running = true;
        self.translate_next_file(cx);
    }

    fn translate_next_file(&mut self, cx: &mut gpui::Context<Self>) {
        loop {
            if !self.project_running {
                return;
            }
            if self.project_queue.is_empty() {
                self.project_running = false;
                self.toast(
                    ToastKind::Info,
                    format!(
                        "Project translation finished — {} files",
                        self.project_total_files
                    ),
                    cx,
                );
                cx.notify();
                return;
            }
            let file = self.project_queue.remove(0);
            self.project_index += 1;
            self.selected_file = Some(file.clone());

            let todo: Vec<usize> = match (self.table.as_ref(), self.groups.get(&file)) {
                (Some(table), Some(indices)) => indices
                    .iter()
                    .filter(|&&i| {
                        table.strings[i]
                            .translation
                            .as_deref()
                            .unwrap_or("")
                            .is_empty()
                    })
                    .copied()
                    .collect(),
                _ => Vec::new(),
            };
            if todo.is_empty() {
                continue;
            }
            let desc = format!(
                "{} (project {}/{})",
                file, self.project_index, self.project_total_files
            );
            self.translate_indices(todo, desc, cx);
            return;
        }
    }

    fn translate_section(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(table) = self.table.as_ref() else { return };
        let Some(file) = self.selected_file.clone() else { return };
        let Some(indices) = self.groups.get(&file).cloned() else { return };
        let todo: Vec<usize> = indices
            .into_iter()
            .filter(|&i| {
                table.strings[i]
                    .translation
                    .as_deref()
                    .unwrap_or("")
                    .is_empty()
            })
            .collect();
        if todo.is_empty() {
            self.log(format!("No untranslated strings in {file}"));
            self.toast(
                ToastKind::Info,
                format!("{file} is already fully translated"),
                cx,
            );
            cx.notify();
            return;
        }
        self.translate_indices(todo, format!("{file}"), cx);
    }

}
