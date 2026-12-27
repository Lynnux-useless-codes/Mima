impl AppState {
    fn pronoun_suspect_count(&self) -> usize {
        let Some(table) = self.table.as_ref() else {
            return 0;
        };
        mima_core::translate::pronoun_suspect_indices(table, &self.glossary.entries)
            .into_iter()
            .filter(|&i| {
                table
                    .strings
                    .get(i)
                    .map(|s| s.origin != mima_core::model::Origin::Edited)
                    .unwrap_or(false)
            })
            .count()
    }

    /// Review machine translations that look like pronoun/perspective drift.
    fn review_pronoun_suspects(&mut self, cx: &mut gpui::Context<Self>) {
        if self.ai_running
            || self.pronoun_review_running
            || self.mcp_job.is_some()
            || self.external_translation_running()
        {
            self.toast(
                ToastKind::Info,
                "Wait for the current AI job to finish before reviewing pronouns",
                cx,
            );
            return;
        }
        let Some(table) = self.table.as_ref() else {
            return;
        };
        let indices: Vec<usize> = mima_core::translate::pronoun_suspect_indices(
            table,
            &self.glossary.entries,
        )
        .into_iter()
        .filter(|&i| {
            table
                .strings
                .get(i)
                .map(|s| s.origin != mima_core::model::Origin::Edited)
                .unwrap_or(false)
        })
        .collect();
        if indices.is_empty() {
            self.toast(
                ToastKind::Info,
                "No pronoun/perspective suspects found in machine translations",
                cx,
            );
            return;
        }
        self.start_pronoun_review(indices, cx);
    }

    fn review_pronoun_string(&mut self, idx: usize, cx: &mut gpui::Context<Self>) {
        if self.ai_running
            || self.pronoun_review_running
            || self.mcp_job.is_some()
            || self.external_translation_running()
        {
            self.toast(
                ToastKind::Info,
                "Wait for the current AI job to finish before reviewing pronouns",
                cx,
            );
            return;
        }
        self.start_pronoun_review(vec![idx], cx);
    }

    fn start_pronoun_review(&mut self, indices: Vec<usize>, cx: &mut gpui::Context<Self>) {
        let Some(table) = self.table.as_ref() else {
            return;
        };
        let items = mima_core::translate::pronoun_review_items_for_indices(
            table,
            &indices,
            &self.glossary.entries,
        );
        if items.is_empty() {
            self.toast(
                ToastKind::Info,
                "Select a translated line first",
                cx,
            );
            return;
        }
        let model = self.settings.active_model().to_string();
        if model.trim().is_empty() {
            let label = self.settings.provider.label();
            self.toast(
                ToastKind::Error,
                format!("Select a {label} model first"),
                cx,
            );
            return;
        }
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
                    format!("Cannot start pronoun review: {e}"),
                    cx,
                );
                return;
            }
        };
        self.translation_lock = lock;

        let ai = self.settings.provider_config();
        let source_lang = self.effective_source_lang();
        let target_lang = self.effective_target_lang();
        let instruction =
            mima_core::translate::style_instruction(&self.effective_style()).to_string();
        let glossary = self.glossary.entries.clone();
        let batch_size = self.settings.batch_size.max(1);
        let (project_id, project_name, project_path) = self.analytics_project_context();
        let game_path = self.game_path.clone();
        let review_items = items.clone();
        let count = items.len();
        self.pronoun_review_running = true;
        self.log(format!(
            "Pronoun review: checking {} line{}…",
            count,
            if count == 1 { "" } else { "s" }
        ));
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let result = cx
                    .background_spawn(async move {
                        let control = mima_core::TranslateControl::new();
                        let opts = mima_core::translate::PronounReviewOptions {
                            ai: &ai,
                            source_lang: &source_lang,
                            target_lang: &target_lang,
                            instruction: &instruction,
                            glossary: &glossary,
                            project_id: &project_id,
                            project_name: &project_name,
                            project_path: &project_path,
                        };
                        mima_core::translate::review_pronoun_items(
                            &opts,
                            &items,
                            batch_size,
                            &control,
                        )
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    state.pronoun_review_running = false;
                    state.translation_lock = None;
                    if state.game_path != game_path {
                        cx.notify();
                        return;
                    }
                    match result {
                        Ok(corrections) => {
                            let mut changed = 0usize;
                            let mut checked = 0usize;
                            let glossary = state.glossary.entries.clone();
                            if let Some(table) = state.table.as_mut() {
                                for item in &review_items {
                                    let Some(corrected) = corrections.get(&item.id) else {
                                        continue;
                                    };
                                    checked += 1;
                                    let Some(idx) = item.id.parse::<usize>().ok() else {
                                        continue;
                                    };
                                    let Some(string) = table.strings.get_mut(idx) else {
                                        continue;
                                    };
                                    let new_text = corrected.trim().to_string();
                                    if new_text.is_empty() {
                                        continue;
                                    }
                                    if string.translation.as_deref().map(str::trim)
                                        != Some(new_text.as_str())
                                    {
                                        string.translation = Some(new_text.clone());
                                        string.origin = mima_core::model::Origin::Machine;
                                        changed += 1;
                                    }
                                    let mut problems: Vec<String> = string
                                        .problems
                                        .iter()
                                        .filter(|p| !p.starts_with("possible "))
                                        .cloned()
                                        .collect();
                                    if let Some(reason) =
                                        mima_core::translate::pronoun_suspect(
                                            &string.source,
                                            &new_text,
                                            string.speaker.as_deref(),
                                            &glossary,
                                        )
                                    {
                                        problems.push(reason);
                                    }
                                    string.problems = problems;
                                }
                            }
                            if changed > 0 {
                                state.save_project_cache();
                                if !state.search_query.is_empty() {
                                    state.run_search();
                                }
                                state.record_project();
                                state.log(format!(
                                    "Pronoun review checked {checked} line(s), updated {changed}"
                                ));
                                state.toast(
                                    ToastKind::Info,
                                    format!(
                                        "Pronoun review updated {changed} translation{}",
                                        if changed == 1 { "" } else { "s" }
                                    ),
                                    cx,
                                );
                            } else {
                                state.log(format!(
                                    "Pronoun review checked {checked} line(s), no changes"
                                ));
                                state.toast(
                                    ToastKind::Info,
                                    "Pronoun review made no changes",
                                    cx,
                                );
                            }
                        }
                        Err(e) => {
                            let msg = e.to_string();
                            state.log(format!("Pronoun review failed: {msg}"));
                            state.toast(
                                ToastKind::Error,
                                format!("Pronoun review failed: {msg}"),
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
