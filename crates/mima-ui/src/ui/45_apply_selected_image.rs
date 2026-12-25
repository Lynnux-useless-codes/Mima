impl AppState {
    fn apply_selected_image(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(rel) = self.selected_image.clone() else {
            return;
        };
        if self.image_apply_busy.is_some() {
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
        let texts = self.image_text.get(&rel).cloned().unwrap_or_default();
        let has_changed = texts.iter().any(|r| {
            let tr = r.translation.as_deref().unwrap_or("").trim();
            !tr.is_empty() && tr != r.text.trim()
        });
        if !has_changed {
            self.toast(
                ToastKind::Info,
                "Translate the image text first (nothing new to apply)",
                cx,
            );
            return;
        }
        let record = ImageRecord {
            key: rel.clone(),
            include: self.image_include.get(&rel).cloned().unwrap_or_default(),
            exclude: self.image_exclude.get(&rel).cloned().unwrap_or_default(),
            texts,
        };
        let check_dir = backup_dir.clone();
        self.image_apply_busy = Some(rel.clone());
        self.log(format!("Applying translation to {rel}…"));
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let result = cx
                    .background_spawn(async move {
                        mima_core::apply_images(&root, &[record], &backup_dir)
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    state.image_apply_busy = None;
                    match result {
                        Ok(report) => {
                            state.translations_applied =
                                mima_core::is_applied(&check_dir);
                            state.save_project_cache();
                            state.record_project();
                            state.record_image_analytics(report.files as u64);
                            state.log(format!(
                                "Applied {} image text item(s) to {rel}",
                                report.applied
                            ));
                            state.toast(
                                ToastKind::Info,
                                format!(
                                    "Applied image translation to {rel} — Undo restores the original"
                                ),
                                cx,
                            );
                            state.reload_image_preview(rel.clone(), cx);
                        }
                        Err(e) => {
                            state.log(format!("Image apply failed: {e}"));
                            state.toast(
                                ToastKind::Error,
                                format!("Image apply failed: {e}"),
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

    fn undo_selected_image(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(rel) = self.selected_image.clone() else {
            return;
        };
        if self.image_apply_busy.is_some() {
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
            self.toast(ToastKind::Info, "This image is not applied", cx);
            return;
        }
        let check_dir = backup_dir.clone();
        let rel_log = rel.clone();
        self.image_apply_busy = Some(rel);
        self.log(format!("Restoring original image {rel_log}…"));
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let result = cx
                    .background_spawn(async move {
                        mima_core::undo_file_rpgm(&root, &backup_dir, &entry)
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    state.image_apply_busy = None;
                    match result {
                        Ok(report) => {
                            state.translations_applied =
                                mima_core::is_applied(&check_dir);
                            state.save_project_cache();
                            state.record_project();
                            state.log(format!(
                                "Restored original image {} ({} files still applied)",
                                rel_log, report.remaining
                            ));
                            state.toast(
                                ToastKind::Info,
                                format!("Restored {} to its original image", rel_log),
                                cx,
                            );
                            state.reload_image_preview(rel_log.clone(), cx);
                        }
                        Err(e) => {
                            state.log(format!("Image undo failed: {e}"));
                            state.toast(
                                ToastKind::Error,
                                format!("Image undo failed: {e}"),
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

    fn replace_selected_image(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(rel) = self.selected_image.clone() else {
            return;
        };
        if self.image_apply_busy.is_some() {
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
        let export_root = mima_core::images::export_root_for_game(&root);
        let default_dir = std::path::Path::new(&rel)
            .parent()
            .map(|p| export_root.join(p))
            .filter(|p| p.is_dir())
            .unwrap_or(export_root);
        let dialog = rfd::AsyncFileDialog::new()
            .set_title(format!("Replace image: {rel}"))
            .set_directory(default_dir)
            .add_filter(
                "Images (PNG, JPEG, WebP, BMP, GIF)",
                &["png", "jpg", "jpeg", "webp", "bmp", "gif"],
            )
            .pick_file();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let Some(file) = dialog.await else { return };
                let source_path = file.path().to_path_buf();
                let rel_for_task = rel.clone();
                let root_for_task = root.clone();
                let backup_for_task = backup_dir.clone();
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    state.image_apply_busy = Some(rel_for_task.clone());
                    state.log(format!(
                        "Replacing {rel_for_task} with {}…",
                        source_path.display()
                    ));
                    cx.notify();
                });
                let rel_log = rel.clone();
                let backup_check = backup_dir.clone();
                let result = cx
                    .background_spawn(async move {
                        let bytes = std::fs::read(&source_path)?;
                        mima_core::replace_image_asset(
                            &root_for_task,
                            &rel_for_task,
                            &bytes,
                            &backup_for_task,
                        )
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    state.image_apply_busy = None;
                    match result {
                        Ok(report) => {
                            state.translations_applied =
                                mima_core::is_applied(&backup_check);
                            state.image_text.remove(&rel_log);
                            state.image_text_errors.remove(&rel_log);
                            state.image_text_loading.remove(&rel_log);
                            state.image_history.remove(&rel_log);
                            state.selected_ocr_item = None;
                            state.save_project_cache();
                            state.record_project();
                            state.record_image_analytics(report.files as u64);
                            state.log(format!("Replaced image {rel_log}"));
                            state.toast(
                                ToastKind::Info,
                                format!(
                                    "Replaced {rel_log} — Undo restores the original"
                                ),
                                cx,
                            );
                            state.reload_image_preview(rel_log.clone(), cx);
                        }
                        Err(e) => {
                            state.log(format!("Image replace failed: {e}"));
                            state.toast(
                                ToastKind::Error,
                                format!("Image replace failed: {e}"),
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

    /// Translate the selected image's untranslated text (or all of it when
    /// every region already has a translation) via Ollama.
    fn translate_selected_image_text(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(rel_path) = self.selected_image.clone() else {
            return;
        };
        let Some(regions) = self.image_text.get(&rel_path).cloned() else {
            return;
        };
        if regions.is_empty() {
            self.toast(ToastKind::Info, "Extract text first", cx);
            return;
        }
        let all_translated = regions.iter().all(|r| {
            !r.translation.as_deref().unwrap_or("").trim().is_empty()
        });
        let indices: Vec<usize> = if all_translated {
            (0..regions.len()).collect()
        } else {
            regions
                .iter()
                .enumerate()
                .filter(|(_, r)| {
                    r.translation.as_deref().unwrap_or("").trim().is_empty()
                })
                .map(|(i, _)| i)
                .collect()
        };
        self.translate_image_text_indices(rel_path, indices, cx);
    }

    /// Retranslate one image text region, replacing its cached translation.
    fn retranslate_image_text_item(
        &mut self,
        rel_path: String,
        index: usize,
        cx: &mut gpui::Context<Self>,
    ) {
        self.translate_image_text_indices(rel_path, vec![index], cx);
    }

}
