impl AppState {
    /// Write the current translations into the game's data files. The
    /// original files are backed up first so Undo can restore them exactly.
    fn apply_translations(&mut self, cx: &mut gpui::Context<Self>) {
        if self.ai_running {
            self.toast(
                ToastKind::Info,
                "Wait for the translation run to finish before applying",
                cx,
            );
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
        let engine = self.engine_id;
        let mut translations: Vec<(String, String)> = Vec::new();
        if let Some(table) = self.table.as_mut() {
            for s in &mut table.strings {
                let raw = s.translation.clone().unwrap_or_default();
                if raw.trim().is_empty() {
                    continue;
                }
                let text = if engine == EngineId::Kirikiri || engine == EngineId::Artemis {
                    mima_core::guard::enforce(&s.source, &s.keep, &raw).text
                } else if engine == EngineId::TyranoScript {
                    let guarded =
                        mima_core::guard::enforce(&s.source, &s.keep, &raw).text;
                    mima_core::tyrano::preserve_layout_spacing(&s.source, &guarded)
                } else {
                    raw.clone()
                };
                if text != raw {
                    s.translation = Some(text.clone());
                }
                translations.push((s.key.clone(), text));
            }
        }

        let mut keys: std::collections::BTreeSet<String> =
            std::collections::BTreeSet::new();
        for (key, regions) in &self.image_text {
            let has_changed = regions.iter().any(|r| {
                let tr = r.translation.as_deref().unwrap_or("").trim();
                !tr.is_empty() && tr != r.text.trim()
            });
            if has_changed {
                keys.insert(key.clone());
            }
        }
        let image_records: Vec<ImageRecord> = keys
            .into_iter()
            .map(|key| ImageRecord {
                texts: self.image_text.get(&key).cloned().unwrap_or_default(),
                include: self.image_include.get(&key).cloned().unwrap_or_default(),
                exclude: self.image_exclude.get(&key).cloned().unwrap_or_default(),
                key,
            })
            .collect();
        let image_text_count: usize = image_records
            .iter()
            .flat_map(|record| record.texts.iter())
            .filter(|r| {
                let tr = r.translation.as_deref().unwrap_or("").trim();
                !tr.is_empty() && tr != r.text.trim()
            })
            .count();

        if translations.is_empty() && image_text_count == 0 {
            self.toast(ToastKind::Info, "No translations to apply yet", cx);
            return;
        }

        let total = translations.len() + image_text_count;
        let wrap_dialogue = self.settings.wrap_dialogue;
        let force_tyrano_replace = self
            .current_project_entry()
            .map(|p| p.force_tyrano_replace)
            .unwrap_or(false);
        let check_dir = backup_dir.clone();
        self.log("Applying translations to the game…");
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let options = mima_core::ApplyOptions { wrap_dialogue };
                let result = cx
                    .background_spawn(async move {
                        if engine == EngineId::TyranoScript {
                            return mima_core::apply_tyrano_and_images(
                                &root,
                                &translations,
                                &image_records,
                                &backup_dir,
                                options.wrap_dialogue,
                                force_tyrano_replace,
                            );
                        }
                        let strings = if translations.is_empty() {
                            Ok(mima_core::ApplyReport {
                                applied: 0,
                                files: 0,
                            })
                        } else if engine == EngineId::Kirikiri {
                            mima_core::apply_kirikiri(
                                &root,
                                &translations,
                                &backup_dir,
                            )
                        } else if engine == EngineId::RenPy {
                            mima_core::apply_renpy(
                                &root,
                                &translations,
                                &backup_dir,
                            )
                        } else if engine == EngineId::LiveMaker {
                            mima_core::apply_livemaker(
                                &root,
                                &translations,
                                &backup_dir,
                            )
                        } else if engine == EngineId::Artemis {
                            mima_core::apply_artemis(
                                &root,
                                &translations,
                                &backup_dir,
                            )
                        } else {
                            mima_core::apply_rpgm_opts(
                                &root,
                                &translations,
                                &backup_dir,
                                &options,
                            )
                        };
                        let images = if image_records.is_empty() {
                            Ok(mima_core::ImageApplyReport {
                                applied: 0,
                                files: 0,
                            })
                        } else {
                            mima_core::apply_images(
                                &root,
                                &image_records,
                                &backup_dir,
                            )
                        };
                        match (strings, images) {
                            (Ok(strings), Ok(images)) => Ok((strings, images)),
                            (Err(e), _) | (_, Err(e)) => Err(e),
                        }
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    match result {
                        Ok((strings, images)) => {
                            state.translations_applied =
                                mima_core::is_applied(&check_dir);
                            // Refresh the cache's mtime: the data files just
                            // changed, and a stale cache would be re-extracted
                            // from the translated game, losing the originals.
                            state.save_project_cache();
                            state.record_project();
                            state.record_image_analytics(images.files as u64);
                            let applied = strings.applied + images.applied;
                            let files = strings.files + images.files;
                            let mut parts = Vec::new();
                            if strings.applied > 0 {
                                parts.push(format!(
                                    "{} text strings",
                                    strings.applied
                                ));
                            }
                            if images.applied > 0 {
                                parts.push(format!(
                                    "{} image text items",
                                    images.applied
                                ));
                            }
                            let detail = if parts.is_empty() {
                                "0 translations".to_string()
                            } else {
                                parts.join(" + ")
                            };
                            state.log(format!(
                                "Applied {detail} to {files} files (originals backed up)"
                            ));
                            state.toast(
                                ToastKind::Info,
                                format!(
                                    "Applied {applied}/{total} translations to {files} files — Undo restores the originals"
                                ),
                                cx,
                            );
                            if let Some(rel) = state.selected_image.clone() {
                                state.reload_image_preview(rel, cx);
                            }
                        }
                        Err(e) => {
                            state.log(format!("Apply failed: {e}"));
                            state.toast(ToastKind::Error, format!("Apply failed: {e}"), cx);
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Restore the original game files kept by the last Apply.
    fn undo_translations(&mut self, cx: &mut gpui::Context<Self>) {
        if self.ai_running {
            self.toast(
                ToastKind::Info,
                "Wait for the translation run to finish before undoing",
                cx,
            );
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
        if !mima_core::is_applied(&backup_dir) {
            self.toast(ToastKind::Info, "No applied translations to undo", cx);
            return;
        }

        self.log("Restoring original game files…");
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let result = cx
                    .background_spawn(async move {
                        mima_core::undo_rpgm(&root, &backup_dir)
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    match result {
                        Ok(report) => {
                            state.translations_applied = false;
                            // Keep the cache newer than the restored files so
                            // the next launch reuses it instead of extracting.
                            state.save_project_cache();
                            state.record_project();
                            state.log(format!(
                                "Restored {} original game files",
                                report.files
                            ));
                            state.toast(
                                ToastKind::Info,
                                format!(
                                    "Restored {} original game files — translations are still saved in Mima",
                                    report.files
                                ),
                                cx,
                            );
                            if let Some(rel) = state.selected_image.clone() {
                                state.reload_image_preview(rel, cx);
                            }
                        }
                        Err(e) => {
                            state.log(format!("Undo failed: {e}"));
                            state.toast(ToastKind::Error, format!("Undo failed: {e}"), cx);
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Cancel the MCP-started job currently shown in the header.
    fn cancel_mcp_translation(&mut self, cx: &mut gpui::Context<Self>) {
        match mima_mcp::jobs::cancel(None) {
            Ok(value) => {
                let status = value
                    .get("status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("cancelling");
                if let Some(job) = self.mcp_job.as_mut() {
                    job.status = status.to_string();
                }
                self.log("MCP translation: cancelling after the current batch…");
                self.toast(
                    ToastKind::Info,
                    "Cancelling MCP translation after the current batch",
                    cx,
                );
            }
            Err(e) => {
                self.toast(
                    ToastKind::Error,
                    format!("Cannot cancel MCP translation: {e}"),
                    cx,
                );
            }
        }
        cx.notify();
    }

}
