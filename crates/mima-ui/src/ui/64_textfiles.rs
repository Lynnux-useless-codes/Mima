impl AppState {
    fn text_file_is_applied(&self, rel: &str) -> bool {
        let entry = format!("root:{rel}");
        self.current_project_id()
            .and_then(|id| self.backup_dir(&id))
            .map(|dir| {
                mima_core::applied_files(&dir)
                    .iter()
                    .any(|f| f == &entry)
            })
            .unwrap_or(false)
    }

    fn ensure_text_files_loaded(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(root) = self.game_path.clone() else {
            return;
        };
        if self.text_file_scan_root.as_deref() == Some(root.as_str()) {
            return;
        }
        self.rescan_text_files(cx);
    }

    fn rescan_text_files(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(root) = self.game_path.clone() else {
            return;
        };
        self.text_file_scan_root = Some(root.clone());
        self.text_file_loading = true;
        self.text_file_entries.clear();
        self.selected_text_file = None;
        self.text_file_source.clear();
        self.text_file_translation.clear();
        self.text_file_error = None;
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let root_path = PathBuf::from(&root);
                let result = cx
                    .background_spawn(async move {
                        mima_core::textfiles::scan_text_files(&root_path)
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    if state.game_path.as_deref() != Some(root.as_str()) {
                        return;
                    }
                    state.text_file_loading = false;
                    state.text_file_entries = result;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn select_text_file(&mut self, rel: String, cx: &mut gpui::Context<Self>) {
        let Some(root) = self.game_path.clone() else {
            return;
        };
        self.selected_text_file = Some(rel.clone());
        self.text_file_source.clear();
        self.text_file_translation.clear();
        self.text_file_error = None;
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let root_path = PathBuf::from(&root);
                let rel_for_task = rel.clone();
                let result = cx
                    .background_spawn(async move {
                        mima_core::textfiles::read_text_file(
                            &root_path,
                            &rel_for_task,
                        )
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    if state.selected_text_file.as_deref() != Some(rel.as_str()) {
                        return;
                    }
                    match result {
                        Ok(text) => state.text_file_source = text,
                        Err(e) => state.text_file_error = Some(e.to_string()),
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn translate_selected_text_file(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(rel) = self.selected_text_file.clone() else {
            return;
        };
        if self.text_file_translate_loading || self.text_file_apply_busy {
            return;
        }
        if self.text_file_source.trim().is_empty() {
            self.toast(ToastKind::Info, "Select a text file first", cx);
            return;
        }
        if self.ai_running || self.external_translation_running() {
            self.toast(ToastKind::Info, "Another translation job is running", cx);
            return;
        }
        let label = self.settings.provider.label();
        if self.settings.active_model().trim().is_empty() {
            self.toast(
                ToastKind::Error,
                format!("Select a {label} model first"),
                cx,
            );
            return;
        }
        let ai = self.settings.provider_config();
        let source = self.text_file_source.clone();
        let source_lang = self.effective_source_lang();
        let target_lang = self.effective_target_lang();
        let instruction =
            mima_core::translate::style_instruction(&self.effective_style()).to_string();
        let relevant = mima_core::glossary::relevant_entries(
            &self.glossary,
            &[source.as_str()],
        );
        let glossary: Vec<mima_core::glossary::GlossaryEntry> =
            relevant.into_iter().cloned().collect();
        let glossary_refs: Vec<&mima_core::glossary::GlossaryEntry> =
            glossary.iter().collect();
        let system = mima_core::textfiles::text_file_system_prompt(
            &source_lang,
            &target_lang,
            &instruction,
            &glossary_refs,
        );
        let think = self.settings.think;
        let max_predict = ((source.chars().count() as u32) * 2).clamp(1024, 8192);
        let (project_id, project_name, project_path) = self.analytics_project_context();
        let provider = self.settings.provider.id().to_string();
        let model = self.settings.active_model().to_string();
        let game_path = self.game_path.clone();

        self.text_file_translate_loading = true;
        self.text_file_error = None;
        self.log(format!("Translating text file {rel} as a whole document…"));
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let source_for_reply = source.clone();
                let result = cx
                    .background_spawn(async move {
                        ai.chat_text_reply(
                            &system,
                            &source,
                            0.2,
                            max_predict,
                            think,
                        )
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    if state.game_path != game_path
                        || state.selected_text_file.as_deref() != Some(rel.as_str())
                    {
                        return;
                    }
                    state.text_file_translate_loading = false;
                    match result {
                        Ok(reply) => {
                            let cleaned =
                                mima_core::textfiles::clean_translated_text_document(
                                    &source_for_reply,
                                    &reply.text,
                                );
                            state.text_file_translation = cleaned;
                            mima_core::analytics::record_analytics_event(
                                mima_core::analytics::AnalyticsEvent {
                                    operation: "text_file".into(),
                                    tokens: reply.tokens,
                                    tokens_estimated: reply.estimated,
                                    project_id: project_id.clone(),
                                    project_name: project_name.clone(),
                                    project_path: project_path.clone(),
                                    provider: provider.clone(),
                                    model: model.clone(),
                                    ..Default::default()
                                },
                            );
                            state.log(format!("Translated text file {rel}"));
                            state.toast(
                                ToastKind::Info,
                                format!("Translated {rel} — review it, then Apply file"),
                                cx,
                            );
                        }
                        Err(e) => {
                            let msg = e.to_string();
                            state.text_file_error = Some(msg.clone());
                            state.log(format!("Text file translation failed: {msg}"));
                            state.toast(
                                ToastKind::Error,
                                format!("Text file translation failed: {msg}"),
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

    fn apply_selected_text_file(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(rel) = self.selected_text_file.clone() else {
            return;
        };
        if self.text_file_apply_busy || self.text_file_translate_loading {
            return;
        }
        if self.text_file_translation.trim().is_empty() {
            self.toast(ToastKind::Info, "Translate the file first", cx);
            return;
        }
        let Some(root) = self.game_path.as_ref().map(PathBuf::from) else {
            return;
        };
        let Some(backup_dir) = self
            .current_project_id()
            .and_then(|id| self.backup_dir(&id))
        else {
            self.toast(ToastKind::Error, "Project cache folder is unavailable", cx);
            return;
        };
        let translation = self.text_file_translation.clone();
        self.text_file_apply_busy = true;
        self.log(format!("Writing translated text file {rel}…"));
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let rel_for_task = rel.clone();
                let backup_check = backup_dir.clone();
                let result = cx
                    .background_spawn(async move {
                        mima_core::textfiles::write_text_file_translation(
                            &root,
                            &rel_for_task,
                            &translation,
                            &backup_dir,
                        )
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    state.text_file_apply_busy = false;
                    match result {
                        Ok(outcome) => {
                            state.translations_applied =
                                mima_core::is_applied(&backup_check);
                            state.log(format!(
                                "Applied text file {rel} ({} bytes written)",
                                outcome.bytes
                            ));
                            let mut message =
                                format!("Applied {rel} — Undo restores the original");
                            if !outcome.replaced_chars.is_empty() {
                                let listed: Vec<String> = outcome
                                    .replaced_chars
                                    .iter()
                                    .take(8)
                                    .map(|c| format!("{c} (U+{:04X})", *c as u32))
                                    .collect();
                                let extra = if outcome.replaced_chars.len() > 8 {
                                    "…"
                                } else {
                                    ""
                                };
                                let note = format!(
                                    "Shift_JIS replaced unsupported character(s) with '?': {}{extra}",
                                    listed.join(", ")
                                );
                                state.log(format!("Text file {rel}: {note}"));
                                message = format!("Applied {rel} — {note}");
                            }
                            state.toast(ToastKind::Info, message, cx);
                        }
                        Err(e) => {
                            state.log(format!("Text file apply failed: {e}"));
                            state.toast(
                                ToastKind::Error,
                                format!("Text file apply failed: {e}"),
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

    fn undo_selected_text_file(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(rel) = self.selected_text_file.clone() else {
            return;
        };
        if self.text_file_apply_busy {
            return;
        }
        let Some(root) = self.game_path.as_ref().map(PathBuf::from) else {
            return;
        };
        let Some(backup_dir) = self
            .current_project_id()
            .and_then(|id| self.backup_dir(&id))
        else {
            return;
        };
        let entry = format!("root:{rel}");
        if !mima_core::applied_files(&backup_dir)
            .iter()
            .any(|f| f == &entry)
        {
            self.toast(ToastKind::Info, "This file is not applied", cx);
            return;
        }
        self.text_file_apply_busy = true;
        self.log(format!("Restoring original text file {rel}…"));
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let rel_for_task = rel.clone();
                let entry_for_task = entry.clone();
                let backup_check = backup_dir.clone();
                let result = cx
                    .background_spawn(async move {
                        mima_core::undo_file_rpgm(
                            &root,
                            &backup_dir,
                            &entry_for_task,
                        )
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    state.text_file_apply_busy = false;
                    match result {
                        Ok(report) => {
                            state.translations_applied =
                                mima_core::is_applied(&backup_check);
                            state.log(format!(
                                "Restored text file {} ({} files still applied)",
                                report.file, report.remaining
                            ));
                            state.toast(
                                ToastKind::Info,
                                format!("Restored original {rel}"),
                                cx,
                            );
                            state.select_text_file(rel_for_task, cx);
                        }
                        Err(e) => {
                            state.log(format!("Text file undo failed: {e}"));
                            state.toast(
                                ToastKind::Error,
                                format!("Text file undo failed: {e}"),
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
}
