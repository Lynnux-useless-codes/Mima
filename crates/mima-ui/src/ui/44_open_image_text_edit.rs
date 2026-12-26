impl AppState {
    fn open_image_text_edit(
        &mut self,
        rel: String,
        index: usize,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(region) = self
            .image_text
            .get(&rel)
            .and_then(|regions| regions.get(index))
            .cloned()
        else {
            return;
        };
        let source = region.text.replace('\n', " ");
        let translation = region
            .translation
            .clone()
            .unwrap_or_default()
            .replace('\n', " ");
        let focus = cx.focus_handle();
        focus.focus(w);
        self.selected_ocr_item = Some(index);
        self.selected_image_area = None;
        self.image_text_edit = Some(ImageTextEditState {
            rel_path: rel,
            index,
            source_edit: LineEditState::at_end(&source),
            translation_edit: LineEditState::at_end(&translation),
            source,
            translation,
            active_field: 1,
            focus,
        });
        cx.notify();
    }

    fn commit_image_text_edit(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(draft) = self.image_text_edit.take() else {
            return;
        };
        let source = draft.source.trim().to_string();
        if source.is_empty() {
            self.image_text_edit = Some(draft);
            self.toast(ToastKind::Error, "Detected text cannot be empty", cx);
            cx.notify();
            return;
        }
        let translation = draft.translation.trim();
        let translation = if translation.is_empty() {
            None
        } else {
            Some(translation.to_string())
        };
        let before = self.image_snapshot(&draft.rel_path);
        let mut updated = false;
        if let Some(regions) = self.image_text.get_mut(&draft.rel_path) {
            if let Some(region) = regions.get_mut(draft.index) {
                if region.text != source || region.translation != translation {
                    region.text = source.clone();
                    region.translation = translation;
                    updated = true;
                }
            }
        }
        if updated {
            self.push_image_history(&draft.rel_path, before);
            self.selected_ocr_item = Some(draft.index);
            self.selected_image_area = None;
            self.log(format!("Edited image text manually: {source}"));
            self.save_images_cache();
        }
        cx.notify();
    }

    fn open_text_style_edit(
        &mut self,
        rel: String,
        index: usize,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(region) = self
            .image_text
            .get(&rel)
            .and_then(|regions| regions.get(index))
            .cloned()
        else {
            return;
        };
        let fonts = self
            .game_path
            .as_ref()
            .map(|root| {
                mima_core::image_apply::list_game_fonts(std::path::Path::new(root))
            })
            .unwrap_or_default();
        let focus = cx.focus_handle();
        focus.focus(w);
        let rotation = mima_core::image_apply::effective_rotation(&region);
        self.rotation_slider_dragging = false;
        self.text_style_edit = Some(TextStyleEditState {
            rel_path: rel,
            index,
            fonts,
            font: region.font.clone(),
            fill: region.fill_color.clone().unwrap_or_default(),
            outline: region.outline_color.clone().unwrap_or_default(),
            rotation: format_rotation_degrees(rotation),
            rotation_auto: region.rotation.is_none(),
            wrap: region.wrap,
            font_size: region.font_size.map(format_font_size_px).unwrap_or_default(),
            alignment: region.alignment,
            active_field: 0,
            focus,
        });
        cx.notify();
    }

    fn commit_text_style_edit(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(draft) = self.text_style_edit.take() else {
            return;
        };
        self.rotation_slider_dragging = false;
        let normalize_color = |raw: &str, allow_none: bool| -> Result<Option<String>, String> {
            let t = raw.trim();
            if t.is_empty() {
                return Ok(None);
            }
            if allow_none && t.eq_ignore_ascii_case("none") {
                return Ok(Some("none".to_string()));
            }
            let hex = t.strip_prefix('#').unwrap_or(t);
            if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
                Ok(Some(format!("#{}", hex.to_ascii_lowercase())))
            } else {
                Err(format!(
                    "Use a #rrggbb color, blank for auto{}: {t}",
                    if allow_none { ", or 'none'" } else { "" }
                ))
            }
        };
        let fill = match normalize_color(&draft.fill, false) {
            Ok(v) => v,
            Err(msg) => {
                let mut restored = draft;
                restored.active_field = 0;
                self.text_style_edit = Some(restored);
                self.toast(ToastKind::Error, msg, cx);
                cx.notify();
                return;
            }
        };
        let outline = match normalize_color(&draft.outline, true) {
            Ok(v) => v,
            Err(msg) => {
                let mut restored = draft;
                restored.active_field = 1;
                self.text_style_edit = Some(restored);
                self.toast(ToastKind::Error, msg, cx);
                cx.notify();
                return;
            }
        };
        let rotation = {
            let raw = draft.rotation.trim();
            if raw.is_empty() {
                0.0_f32
            } else {
                match raw.parse::<f32>() {
                    Ok(v) if v.is_finite() && (-180.0..=180.0).contains(&v) => v,
                    _ => {
                        let mut restored = draft;
                        restored.active_field = 2;
                        self.text_style_edit = Some(restored);
                        self.toast(
                            ToastKind::Error,
                            "Rotation must be a number between -180 and 180",
                            cx,
                        );
                        cx.notify();
                        return;
                    }
                }
            }
        };
        let font_size = match draft.font_size.trim() {
            "" => None,
            raw => match raw.parse::<f32>() {
                Ok(v) if v.is_finite() && (4.0..=200.0).contains(&v) => Some(v),
                _ => {
                    let mut restored = draft;
                    restored.active_field = 3;
                    self.text_style_edit = Some(restored);
                    self.toast(
                        ToastKind::Error,
                        "Text size must be a number between 4 and 200 px",
                        cx,
                    );
                    cx.notify();
                    return;
                }
            },
        };
        let before = self.image_snapshot(&draft.rel_path);
        let mut updated = false;
        if let Some(regions) = self.image_text.get_mut(&draft.rel_path) {
            if let Some(region) = regions.get_mut(draft.index) {
                region.font = draft.font.clone();
                region.fill_color = fill;
                region.outline_color = outline;
                region.rotation = if draft.rotation_auto {
                    None
                } else {
                    Some(rotation)
                };
                region.wrap = draft.wrap;
                region.font_size = font_size;
                region.alignment = draft.alignment;
                updated = true;
            }
        }
        if updated {
            let changed =
                self.image_text
                    .get(&draft.rel_path)
                    .and_then(|regions| regions.get(draft.index))
                    != before.texts.get(draft.index);
            if changed {
                self.push_image_history(&draft.rel_path, before);
            }
            self.log("Updated text style");
            self.save_images_cache();
        }
        cx.notify();
    }

    fn image_is_applied(&self, rel: &str) -> bool {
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

    /// Export the selected image as a normal decrypted/decoded image under
    /// `<game root>/extract`, preserving its relative `img/...` path.
    fn export_selected_image(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(rel) = self.selected_image.clone() else {
            return;
        };
        let Some(root) = self.game_path.clone() else {
            return;
        };
        let root_path = PathBuf::from(&root);
        let export_root = mima_core::images::export_root_for_game(&root_path);
        let export_root_for_task = export_root.clone();
        let rel_for_task = rel.clone();
        let log_rel = rel.clone();
        self.log(format!(
            "Exporting {rel} → {}…",
            export_root.display()
        ));
        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let result = cx
                    .background_spawn(async move {
                        mima_core::images::export_image(
                            &root_path,
                            &rel_for_task,
                            &export_root_for_task,
                        )
                        .map(|dest| {
                            let rel_out = dest
                                .strip_prefix(&export_root_for_task)
                                .map(|p| p.to_path_buf())
                                .unwrap_or_else(|_| dest.clone());
                            (dest, rel_out)
                        })
                    })
                    .await;
                let log_rel_done = log_rel.clone();
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    match result {
                        Ok((dest, rel_out)) => {
                            state.log(format!(
                                "Exported image {log_rel_done} → {}",
                                dest.display()
                            ));
                            state.toast(
                                ToastKind::Info,
                                format!(
                                    "Exported decrypted image → extract/{}",
                                    rel_out.display()
                                ),
                                cx,
                            );
                        }
                        Err(e) => {
                            state.log(format!("Image export failed: {e}"));
                            state.toast(
                                ToastKind::Error,
                                format!("Image export failed: {e}"),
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
