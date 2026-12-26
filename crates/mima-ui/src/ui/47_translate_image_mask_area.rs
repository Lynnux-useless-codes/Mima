impl AppState {
    /// OCR + translate only one green check area. A small crop is much faster
    /// than sending the whole image to the vision model.
    fn translate_image_mask_area(
        &mut self,
        rel_path: String,
        mask_index: usize,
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
        let Some(root) = self.game_path.clone() else {
            return;
        };
        let Some(mask) = self
            .image_include
            .get(&rel_path)
            .and_then(|masks| masks.get(mask_index))
            .cloned()
        else {
            return;
        };
        let exclude = self
            .image_exclude
            .get(&rel_path)
            .cloned()
            .unwrap_or_default();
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
        let (project_id, project_name, project_path) = self.analytics_project_context();
        let game_path = self.game_path.clone();
        self.image_translate_loading.insert(rel_path.clone());
        self.log(format!(
            "Reading checked area {} of {rel_path}…",
            mask_index + 1
        ));
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let root_for_task = root.clone();
                let rel_for_task = rel_path.clone();
                let result = cx
                    .background_spawn(async move {
                        mima_core::ocr::extract_image_text_in_mask(
                            std::path::Path::new(&root_for_task),
                            &rel_for_task,
                            &mima_core::ocr::OcrOptions {
                                ai: &ai,
                                project_id: &project_id,
                                project_name: &project_name,
                                project_path: &project_path,
                            },
                            &mask,
                            &exclude,
                        )
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    if state.game_path != game_path {
                        return;
                    }
                    state.image_translate_loading.remove(&rel_path);
                    match result {
                        Ok(regions) if regions.is_empty() => {
                            state.log(format!(
                                "No text found in checked area in {rel_path}"
                            ));
                            state.toast(
                                ToastKind::Info,
                                "No text found in that checked area",
                                cx,
                            );
                        }
                        Ok(regions) => {
                            let before = state.image_snapshot(&rel_path);
                            let mut indices = Vec::new();
                            {
                                let existing = state
                                    .image_text
                                    .entry(rel_path.clone())
                                    .or_default();
                                for region in regions {
                                    if let Some(idx) = existing
                                        .iter()
                                        .position(|r| image_text_regions_match(r, &region))
                                    {
                                        let target = &mut existing[idx];
                                        target.text = region.text.clone();
                                        target.x0 = region.x0;
                                        target.y0 = region.y0;
                                        target.x1 = region.x1;
                                        target.y1 = region.y1;
                                        if target.ai_fill_color.is_none() {
                                            target.ai_fill_color =
                                                region.ai_fill_color.clone();
                                        }
                                        if target.ai_outline_color.is_none() {
                                            target.ai_outline_color =
                                                region.ai_outline_color.clone();
                                        }
                                        if target.ai_rotation.is_none() {
                                            target.ai_rotation = region.ai_rotation;
                                        }
                                        indices.push(idx);
                                    } else {
                                        indices.push(existing.len());
                                        existing.push(region);
                                    }
                                }
                            }
                            let after_texts = state
                                .image_text
                                .get(&rel_path)
                                .cloned()
                                .unwrap_or_default();
                            let changed = if before.has_texts {
                                before.texts != after_texts
                            } else {
                                !after_texts.is_empty()
                            };
                            if changed {
                                state.push_image_history(&rel_path, before);
                            }
                            if let Some(&first) = indices.first() {
                                state.selected_ocr_item = Some(first);
                                state.selected_image_area = None;
                            }
                            state.save_images_cache();
                            state.translate_image_text_indices(
                                rel_path.clone(),
                                indices,
                                cx,
                            );
                        }
                        Err(e) => {
                            let msg = e.to_string();
                            state.log(format!(
                                "Checked-area text extraction failed: {msg}"
                            ));
                            state.toast(
                                ToastKind::Error,
                                if is_vision_unsupported_message(&msg) {
                                    image_ai_error_toast(&msg)
                                } else {
                                    format!("Checked-area extraction failed: {msg}")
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

    fn open_area_rename(
        &mut self,
        rel: String,
        include: bool,
        index: usize,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let current = if include {
            self.image_include
                .get(&rel)
                .and_then(|v| v.get(index))
                .map(|m| m.name.clone())
        } else {
            self.image_exclude
                .get(&rel)
                .and_then(|v| v.get(index))
                .map(|m| m.name.clone())
        }
        .unwrap_or_default();
        let value = if current.trim().is_empty() {
            format!(
                "{} area {}",
                if include { "Check" } else { "Hide" },
                index + 1
            )
        } else {
            current
        };
        let focus = cx.focus_handle();
        focus.focus(w);
        self.area_rename = Some(AreaRenameState {
            rel_path: rel,
            include,
            index,
            value,
            focus,
        });
        cx.notify();
    }

    fn commit_area_rename(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(draft) = self.area_rename.take() else {
            return;
        };
        let name = draft.value.trim().to_string();
        let before = self.image_snapshot(&draft.rel_path);
        let renamed = {
            let target = if draft.include {
                self.image_include.get_mut(&draft.rel_path)
            } else {
                self.image_exclude.get_mut(&draft.rel_path)
            };
            if let Some(mask) = target.and_then(|v| v.get_mut(draft.index)) {
                if mask.name != name {
                    mask.name = name;
                    true
                } else {
                    false
                }
            } else {
                false
            }
        };
        if renamed {
            self.push_image_history(&draft.rel_path, before);
            self.log("Renamed area");
            self.save_images_cache();
        }
        cx.notify();
    }

    /// Open the per-project settings dialog for the current game.
    fn open_project_settings(
        &mut self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(entry) = self.current_project_entry().cloned() else {
            self.toast(ToastKind::Error, "This project is not in the project list yet", cx);
            return;
        };
        let name_focus = cx.focus_handle();
        name_focus.focus(w);
        let name_edit = LineEditState::at_end(&entry.name);
        self.project_settings = Some(ProjectSettingsDraft {
            id: entry.id,
            name: entry.name,
            name_edit,
            source_override: entry.source_lang,
            target_override: entry.target_lang,
            style_override: entry.style,
            translate_plugins: entry.translate_plugins,
            force_tyrano_replace: entry.force_tyrano_replace,
            tab: ProjectSettingsTab::General,
            name_focus: Some(name_focus),
        });
        cx.notify();
    }

    fn save_project_settings(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(draft) = self.project_settings.take() else {
            return;
        };
        let name = draft.name.trim().to_string();
        if name.is_empty() {
            self.project_settings = Some(draft);
            self.toast(ToastKind::Error, "Project name cannot be empty", cx);
            return;
        }
        let mut reload_path: Option<PathBuf> = None;
        let changed_plugins = self
            .projects
            .iter()
            .find(|p| p.id == draft.id)
            .map(|p| p.translate_plugins != draft.translate_plugins)
            .unwrap_or(false);
        if changed_plugins && self.ai_running {
            self.project_settings = Some(draft);
            self.toast(
                ToastKind::Info,
                "Wait for the translation run to finish before changing plugin extraction",
                cx,
            );
            return;
        }
        if let Some(entry) = self.projects.iter_mut().find(|p| p.id == draft.id) {
            entry.name = name;
            entry.source_lang = draft.source_override;
            entry.target_lang = draft.target_override;
            entry.style = draft.style_override;
            entry.force_tyrano_replace = draft.force_tyrano_replace;
            if entry.translate_plugins != draft.translate_plugins {
                entry.translate_plugins = draft.translate_plugins;
                reload_path = Some(PathBuf::from(entry.path.clone()));
            }
        }
        save_projects(&self.projects);
        if let Some(path) = reload_path {
            // Plugin literals are part of the string table, so changing the
            // option requires a fresh extraction.
            let enabled = draft.translate_plugins;
            self.toast(
                ToastKind::Info,
                if enabled {
                    "Plugin translation enabled — re-extracting strings"
                } else {
                    "Plugin translation disabled — re-extracting strings"
                },
                cx,
            );
            self.open_path(path, cx);
        } else {
            self.toast(ToastKind::Info, "Project settings saved", cx);
        }
        cx.notify();
    }

}
