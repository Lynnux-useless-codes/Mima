impl AppState {
    /// Retranslate every string in the selected file, including translated ones.
    fn retranslate_file(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(file) = self.selected_file.clone() else { return };
        let Some(indices) = self.groups.get(&file).cloned() else { return };
        self.translate_indices(indices, format!("{file} (full)"), cx);
    }

    /// Translate a specific set of string indices via the active AI provider.
    fn translate_indices(
        &mut self,
        indices: Vec<usize>,
        desc: String,
        cx: &mut gpui::Context<Self>,
    ) {
        self.translate_indices_with(indices, desc, None, cx);
    }

    /// Translate specific indices, optionally with a model other than the
    /// configured default.
    fn translate_indices_with(
        &mut self,
        indices: Vec<usize>,
        desc: String,
        model_override: Option<String>,
        cx: &mut gpui::Context<Self>,
    ) {
        if self.ai_running {
            self.toast(ToastKind::Info, "Translation is already running", cx);
            return;
        }
        let Some(table) = self.table.as_ref() else { return };
        let items: Vec<TranslateItem> = indices
            .iter()
            .filter(|&&i| i < table.strings.len())
            .map(|&i| TranslateItem {
                id: i.to_string(),
                text: table.strings[i].source.clone(),
                keep: table.strings[i].keep.clone(),
                fix: table.strings[i].problems.clone(),
            })
            .collect();

        if items.is_empty() {
            self.log("Nothing to translate");
            self.toast(ToastKind::Info, "Nothing to translate here", cx);
            cx.notify();
            return;
        }

        let ai = self
            .settings
            .provider_config_with_model(model_override.as_deref().unwrap_or(self.settings.active_model()));
        let provider = ai.provider;
        let label = provider.label();
        let endpoint = ai.handler().endpoint;
        if ai.model.trim().is_empty() {
            self.toast(
                ToastKind::Error,
                format!("Select a {label} model first"),
                cx,
            );
            return;
        }

        // Don't start a run against a host we already know is offline: every
        // batch would fail instantly and the window would look frozen.
        if self.ollama_ok == Some(false) {
            let hint = match provider {
                AiProvider::Ollama => "start it with `ollama serve`",
                AiProvider::OpenCode => "start it with `opencode serve`",
                AiProvider::Claude => "check the API key and API base URL in Settings",
            };
            self.toast(
                ToastKind::Error,
                format!("{label} is not reachable at {endpoint} — {hint}"),
                cx,
            );
            return;
        }

        // Verify reachability before queueing any work. The footer cache can be
        // up to 10s stale, and a dead host would fail every batch instantly.
        // Health checks use lightweight endpoints and avoid model-store scans.
        // For OpenCode also check the Go plan meters so we do not start a run
        // against an exhausted allowance.
        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let result = cx
                    .background_spawn(async move {
                        ai.health()?;
                        let usage = if provider == AiProvider::OpenCode {
                            ai.usage().ok()
                        } else {
                            None
                        };
                        Ok::<Option<ProviderUsage>, anyhow::Error>(usage)
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    match result {
                        Ok(usage) => {
                            state.ollama_ok = Some(true);
                            if let Some(usage) = usage {
                                if let Some(msg) = usage.go_limit_message() {
                                    state.ai_usage = Some(usage);
                                    state.ai_usage_status = ModelsStatus::Loaded;
                                    state.log(msg.clone());
                                    state.toast(ToastKind::Error, msg, cx);
                                    cx.notify();
                                    return;
                                }
                                state.ai_usage = Some(usage);
                                state.ai_usage_status = ModelsStatus::Loaded;
                            }
                            // A second click may have started a run while
                            // this check was in flight.
                            if !state.ai_running {
                                state.start_translation(
                                    items,
                                    desc,
                                    model_override,
                                    cx,
                                );
                            }
                        }
                        Err(e) => {
                            state.ollama_ok = Some(false);
                            state.models_status = ModelsStatus::Error(e.to_string());
                            state.log(format!("{label} unreachable: {e}"));
                            let msg = match provider {
                                AiProvider::Ollama => {
                                    "Ollama is not running — start it with `ollama serve`, then try again".to_string()
                                }
                                AiProvider::OpenCode => {
                                    "OpenCode is not running — start it with `opencode serve`, then try again".to_string()
                                }
                                AiProvider::Claude => {
                                    format!("Claude connection failed: {e}")
                                }
                            };
                            state.toast(ToastKind::Error, msg, cx);
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Start a translation run with the active provider. The caller has
    /// already built the item list and confirmed the backend is reachable.
    fn start_translation(
        &mut self,
        items: Vec<TranslateItem>,
        desc: String,
        model_override: Option<String>,
        cx: &mut gpui::Context<Self>,
    ) {
        let texts: Vec<&str> = items.iter().map(|i| i.text.as_str()).collect();
        let glossary_entries: Vec<GlossaryEntry> = relevant_entries(&self.glossary, &texts)
            .into_iter()
            .cloned()
            .collect();

        let lock = match self
            .current_project_id()
            .and_then(|id| self.cache_path(&id))
            .map(|cache| mima_core::TranslationLock::acquire(&cache))
            .transpose()
        {
            Ok(lock) => lock,
            Err(e) => {
                self.toast(
                    ToastKind::Error,
                    format!("Cannot start translation: {e}"),
                    cx,
                );
                return;
            }
        };
        self.translation_lock = lock;

        self.ai_running = true;
        self.ai_paused = false;
        self.ai_started = Some(std::time::Instant::now());
        let control = mima_core::TranslateControl::new();
        self.ai_control = Some(control.clone());
        self.log(format!(
            "AI: translating {} strings from {} ({} glossary terms)",
            items.len(),
            desc,
            glossary_entries.len()
        ));
        cx.notify();

        let model = model_override
            .unwrap_or_else(|| self.settings.active_model().to_string());
        let ai = self.settings.provider_config_with_model(&model);
        let source_lang = self.effective_source_lang();
        let target_lang = self.effective_target_lang();
        let instruction =
            mima_core::translate::style_instruction(&self.effective_style()).to_string();
        let think = self.settings.think;
        let batch_size = self.settings.batch_size.max(1);
        let engine = self.engine_id;
        let prompt = load_prompt_template(engine);
        let (project_id, project_name, project_path) = self.analytics_project_context();

        self.ai_done = 0;
        self.ai_total = items.len();
        self.ai_denied.clear();
        self.ai_last_error = None;
        self.ai_processed = 0;
        self.ai_finish_at = None;
        self.ai_paused_at = None;
        self.ai_paused_total = std::time::Duration::ZERO;

        // Run the active provider on a background thread; deliver each batch
        // as it finishes so progress is visible and persisted immediately.
        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let (tx, rx) = async_channel::unbounded::<mima_core::BatchOutcome>();
                let job = cx.background_spawn(async move {
                    let opts = mima_core::translate::TranslateOptions {
                        ai: &ai,
                        source_lang: &source_lang,
                        target_lang: &target_lang,
                        instruction: &instruction,
                        glossary: &glossary_entries,
                        engine,
                        prompt_override: prompt.as_deref(),
                        think,
                        project_id: &project_id,
                        project_name: &project_name,
                        project_path: &project_path,
                        operation: "translate",
                    };
                    let mut on_batch = move |outcome: mima_core::BatchOutcome| {
                        let _ = tx.try_send(outcome);
                    };
                    translate_batch(&opts, &items, batch_size, &control, &mut on_batch)
                });

                while let Ok(outcome) = rx.recv().await {
                    let _ = this.update(&mut cx, |state: &mut Self, cx| {
                        state.apply_batch(outcome, cx);
                        cx.notify();
                    });
                }

                let err = job.await.err();
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    state.finish_translation(err, cx);
                });
            }
        })
        .detach();
    }

}
