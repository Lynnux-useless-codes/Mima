impl AppState {
    fn add_object_field_value(
        &mut self,
        key: String,
        value: Value,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(scope) = self.save_add_modal.as_ref().map(|m| m.scope.clone()) else {
            return;
        };
        let mut path = scope;
        path.push(mima_core::SaveKey::Key(key.clone()));
        match self.insert_structural_value(path, value, cx) {
            Ok(()) => {
                self.save_add_modal = None;
                let last_row = self
                    .save_loaded
                    .as_ref()
                    .map(|loaded| {
                        build_save_scope_view(
                            &loaded.root,
                            &self.save_rows,
                            &self.save_scope,
                            &loaded.format,
                        )
                        .rows
                        .len()
                    })
                    .unwrap_or(0);
                if last_row > 0 {
                    self.save_scroll.scroll_to_item(
                        last_row - 1,
                        gpui::ScrollStrategy::Bottom,
                    );
                }
                self.toast(
                    ToastKind::Info,
                    format!("Added field {key} — edit it, then Save changes"),
                    cx,
                );
                cx.notify();
            }
            Err(e) => {
                if let Some(modal) = self.save_add_modal.as_mut() {
                    modal.error = Some(e.clone());
                }
                self.toast(ToastKind::Error, e, cx);
                cx.notify();
            }
        }
    }

    fn confirm_add_object_field(&mut self, cx: &mut gpui::Context<Self>) {
        let Some((key, selected_kind, scope)) = self.save_add_modal.as_ref().map(|m| {
            (
                m.field_key.trim().to_string(),
                m.selected_kind,
                m.scope.clone(),
            )
        }) else {
            return;
        };
        if key.is_empty() {
            if let Some(modal) = self.save_add_modal.as_mut() {
                modal.error = Some("Enter a field name".into());
            }
            cx.notify();
            return;
        }
        let rpg_maker = self
            .save_loaded
            .as_ref()
            .map(|l| matches!(l.format, mima_core::SaveFormat::RpgMakerMv))
            .unwrap_or(false);
        if rpg_maker && key.starts_with('@') {
            if let Some(modal) = self.save_add_modal.as_mut() {
                modal.error = Some(
                    "Field names starting with @ are reserved by RPG Maker save metadata"
                        .into(),
                );
            }
            cx.notify();
            return;
        }
        let exists = matches!(
            self.save_loaded
                .as_ref()
                .and_then(|l| mima_core::save_value_at(&l.root, &scope)),
            Some(Value::Object(map)) if map.contains_key(&key)
        );
        if exists {
            if let Some(modal) = self.save_add_modal.as_mut() {
                modal.error = Some(format!(
                    "A field named {key:?} already exists in this object"
                ));
            }
            cx.notify();
            return;
        }
        self.add_object_field_value(key, selected_kind.default_value(), cx);
    }

    fn cancel_save_explain(&mut self, cx: &mut gpui::Context<Self>) {
        if let Some(job) = self.save_explain_job.as_ref() {
            job.cancel.store(true, Ordering::SeqCst);
            cx.notify();
        }
    }

    fn start_explain_key(&mut self, key: String, cx: &mut gpui::Context<Self>) {
        if self.save_loaded.is_none() || self.save_path.is_none() {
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
        if self.save_explain_job.is_some() {
            self.toast(ToastKind::Info, "An explanation is already running", cx);
            return;
        }
        if self
            .save_field_modal
            .as_ref()
            .map(|m| m.key != key)
            .unwrap_or(true)
        {
            self.open_save_field_modal(key.clone(), cx);
        }
        if let Some(modal) = self.save_field_modal.as_mut() {
            modal.loading = true;
            modal.error = None;
        }
        self.launch_save_explain(SaveExplainMode::Key(key.clone()), vec![key], cx);
    }

    fn start_explain_save_fields(&mut self, cx: &mut gpui::Context<Self>) {
        if self.save_loaded.is_none() || self.save_path.is_none() {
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
        if self.save_explain_job.is_some() {
            self.toast(ToastKind::Info, "An explanation is already running", cx);
            return;
        }
        let mut seen = HashSet::new();
        let mut keys = Vec::new();
        for row in &self.save_rows {
            let key = mima_core::save_entry_template(&row.entry);
            if !seen.insert(key.clone()) {
                continue;
            }
            let needs = self
                .save_knowledge
                .get(&key)
                .map(|k| k.explained_at.is_none() || k.stale)
                .unwrap_or(true);
            if needs {
                keys.push(key);
            }
        }
        if keys.is_empty() {
            self.open_save_fields_modal(cx);
            self.toast(
                ToastKind::Info,
                "All fields are already explained — right-click a key to re-explain it",
                cx,
            );
            return;
        }
        self.launch_save_explain(SaveExplainMode::WholeSave, keys, cx);
    }

    fn launch_save_explain(
        &mut self,
        mode: SaveExplainMode,
        keys: Vec<String>,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(save_path) = self.save_path.clone() else {
            return;
        };
        let label = self.settings.provider.label();
        if self.settings.active_model().trim().is_empty() {
            self.toast(
                ToastKind::Error,
                format!("Select a {label} model first"),
                cx,
            );
            return;
        }
        if self.save_explain_job.is_some() || keys.is_empty() {
            return;
        }
        let ai = self.settings.provider_config();
        let (project_id, project_name, project_path) = self.analytics_project_context();
        let notes: BTreeMap<String, String> = self
            .save_knowledge
            .iter()
            .filter_map(|(key, knowledge)| {
                let note = knowledge.note.trim();
                if note.is_empty() {
                    None
                } else {
                    Some((key.clone(), note.to_string()))
                }
            })
            .collect();
        let folder_files: Vec<PathBuf> = self
            .save_tree
            .as_ref()
            .map(|tree| {
                tree.entries
                    .iter()
                    .filter(|e| e.path != save_path)
                    .take(24)
                    .map(|e| PathBuf::from(&e.path))
                    .collect()
            })
            .unwrap_or_default();
        let total = keys.len();
        self.save_explain_seq += 1;
        let job_id = self.save_explain_seq;
        let cancel = Arc::new(AtomicBool::new(false));
        self.save_explain_job = Some(SaveExplainJobState {
            id: job_id,
            mode,
            save_path: save_path.clone(),
            cancel: cancel.clone(),
            total,
            done: 0,
        });
        cx.notify();
        let spawn_cancel = cancel;
        let spawn_keys = keys;
        let spawn_path = save_path;
        let spawn_folder = folder_files;
        let spawn_notes = notes;
        let spawn_ai = ai;
        let spawn_project_id = project_id;
        let spawn_project_name = project_name;
        let spawn_project_path = project_path;
        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let (tx, rx) = async_channel::unbounded::<mima_core::ExplainBatchOutcome>();
                let job = cx.background_spawn(async move {
                    let opts = mima_core::ExplainOptions {
                        ai: &spawn_ai,
                        project_id: &spawn_project_id,
                        project_name: &spawn_project_name,
                        project_path: &spawn_project_path,
                    };
                    let mut on_batch = move |outcome: mima_core::ExplainBatchOutcome| {
                        let _ = tx.try_send(outcome);
                    };
                    mima_core::explain_fields(
                        &opts,
                        std::path::Path::new(&spawn_path),
                        &spawn_folder,
                        Some(&spawn_keys),
                        &spawn_notes,
                        &spawn_cancel,
                        &mut on_batch,
                    )
                });
                while let Ok(outcome) = rx.recv().await {
                    let _ = this.update(&mut cx, |state: &mut Self, cx| {
                        state.apply_save_explain_batch(job_id, outcome, cx);
                    });
                }
                let result = job.await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    state.finish_save_explain_job(job_id, result, cx);
                });
            }
        })
        .detach();
    }

    fn apply_save_explain_batch(
        &mut self,
        job_id: u64,
        outcome: mima_core::ExplainBatchOutcome,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(job) = self.save_explain_job.as_mut() else {
            return;
        };
        if job.id != job_id {
            return;
        }
        job.done = outcome.done;
        for res in outcome.results {
            let entry = self
                .save_knowledge
                .entry(res.key.clone())
                .or_insert_with(|| mima_core::SaveFieldKnowledge {
                    key: res.key.clone(),
                    ..Default::default()
                });
            entry.meanings = res.meanings;
            entry.unclear_reason = res.unclear_reason;
            entry.explained_at = res.explained_at;
            entry.model = res.model;
            entry.stale = false;
        }
        if let Err(e) = self.persist_save_knowledge() {
            eprintln!("[mima] saves.jsonl save failed: {e}");
        }
        cx.notify();
    }

}
