impl AppState {
    fn translate_image_text_indices(
        &mut self,
        rel_path: String,
        mut indices: Vec<usize>,
        cx: &mut gpui::Context<Self>,
    ) {
        if self.image_text_loading.contains(&rel_path) {
            self.toast(ToastKind::Info, "Wait for text extraction to finish", cx);
            return;
        }
        if self.image_translate_loading.contains(&rel_path) {
            return;
        }
        if self.ai_running || self.external_translation_running() {
            self.toast(
                ToastKind::Info,
                "Another translation job is running",
                cx,
            );
            return;
        }
        let Some(regions) = self.image_text.get(&rel_path).cloned() else {
            return;
        };
        if regions.is_empty() {
            self.toast(ToastKind::Info, "Extract text first", cx);
            return;
        }
        indices.retain(|&i| i < regions.len());
        indices.sort_unstable();
        indices.dedup();
        if indices.is_empty() {
            return;
        }
        let items: Vec<TranslateItem> = indices
            .iter()
            .map(|&i| {
                mima_core::translate::context_only_item(
                    i.to_string(),
                    regions[i].text.clone(),
                    Vec::new(),
                    Vec::new(),
                )
            })
            .collect();
        let expected_sources: HashMap<usize, String> = indices
            .iter()
            .map(|&i| (i, regions[i].text.clone()))
            .collect();
        let texts: Vec<&str> = items.iter().map(|i| i.text.as_str()).collect();
        let glossary_entries: Vec<GlossaryEntry> =
            relevant_entries(&self.glossary, &texts)
                .into_iter()
                .cloned()
                .collect();
        let label = self.settings.provider.label();
        if self.settings.active_model().trim().is_empty() {
            self.toast(
                ToastKind::Error,
                format!("Select a {label} model first"),
                cx,
            );
            return;
        }
        if self.active_model_lacks_vision() {
            self.toast_current_model_no_vision(cx);
            return;
        }
        let ai = self.settings.provider_config();
        let source_lang = self.effective_source_lang();
        let target_lang = self.effective_target_lang();
        let instruction =
            mima_core::translate::style_instruction(&self.effective_style())
                .to_string();
        let think = self.settings.think;
        let batch_size = self.settings.batch_size.max(1);
        // Image text is plain display text, not KAG/TJS/Ren'Py script markup.
        // Use the dedicated image prompt and disable engine-specific tag repair
        // so visible bracketed labels like `[プログラム・スクリプト]` get
        // translated instead of being preserved as script tags.
        let engine = EngineId::Unsupported;
        let prompt = Some(load_image_text_prompt());
        let game_path = self.game_path.clone();
        let (project_id, project_name, project_path) = self.analytics_project_context();

        self.image_translate_loading.insert(rel_path.clone());
        self.log(format!(
            "Translating {} image text item(s) from {rel_path}",
            items.len()
        ));
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let result = cx
                    .background_spawn(async move {
                        ai.require_vision()?;
                        let control = mima_core::TranslateControl::new();
                        let mut translations: Vec<(usize, String)> = Vec::new();
                        let mut failed = 0usize;
                        let mut denied_sources: Vec<String> = Vec::new();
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
                            operation: "image_text",
                        };
                        let mut on_batch = |outcome: mima_core::BatchOutcome| {
                            for item in outcome.results {
                                if let Ok(idx) = item.id.parse::<usize>() {
                                    translations.push((idx, item.text));
                                }
                            }
                            failed += outcome.failed_ids.len();
                            for denied in outcome.denied {
                                denied_sources.push(denied.source);
                            }
                        };
                        match mima_core::translate_batch(
                            &opts,
                            &items,
                            batch_size,
                            &control,
                            &mut on_batch,
                        ) {
                            Ok(()) => Ok((translations, failed, denied_sources)),
                            Err(e) => Err(e),
                        }
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    if state.game_path != game_path {
                        return;
                    }
                    state.image_translate_loading.remove(&rel_path);
                    match result {
                        Ok((translations, failed, denied_sources)) => {
                            let mut applied = 0usize;
                            if let Some(regions) = state.image_text.get_mut(&rel_path) {
                                for (idx, text) in translations {
                                    if let Some(region) = regions.get_mut(idx) {
                                        if expected_sources
                                            .get(&idx)
                                            .map(|s| s.as_str())
                                            == Some(region.text.as_str())
                                        {
                                            region.translation = Some(text);
                                            applied += 1;
                                        }
                                    }
                                }
                            }
                            if applied > 0 {
                                state.save_images_cache();
                            }
                            let mut msg = format!(
                                "Translated {applied} image text item(s) in {rel_path}"
                            );
                            if failed > 0 {
                                msg.push_str(&format!(" ({failed} failed)"));
                            }
                            state.log(msg);
                            if !denied_sources.is_empty() {
                                let count = denied_sources.len();
                                let previews: Vec<String> = denied_sources
                                    .iter()
                                    .take(3)
                                    .map(|s| {
                                        let p: String = s.chars().take(60).collect();
                                        if s.chars().count() > 60 {
                                            format!("{p}…")
                                        } else {
                                            p
                                        }
                                    })
                                    .collect();
                                state.toast(
                                    ToastKind::Error,
                                    format!(
                                        "Provider denied {} image text item{}: \"{}\" — other items still translated",
                                        count,
                                        if count == 1 { "" } else { "s" },
                                        previews.join("\", \"")
                                    ),
                                    cx,
                                );
                            }
                        }
                        Err(e) => {
                            let msg = e.to_string();
                            state.log(format!("Image text translation failed: {msg}"));
                            state.toast(
                                ToastKind::Error,
                                if is_vision_unsupported_message(&msg) {
                                    image_ai_error_toast(&msg)
                                } else {
                                    format!("Image text translation failed: {msg}")
                                },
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
