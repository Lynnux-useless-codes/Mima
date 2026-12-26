impl AppState {
    fn zoom_image_at(&mut self, pointer_x: f32, pointer_y: f32, factor: f32) {
        let Some((img_w, img_h)) = self
            .image_preview
            .as_ref()
            .and_then(|preview| match &preview.state {
                ImagePreviewStatus::Ready(info) => match (info.width, info.height) {
                    (Some(w), Some(h)) if w > 0 && h > 0 => Some((w as f32, h as f32)),
                    _ => None,
                },
                _ => None,
            })
        else {
            return;
        };
        let Some((stage_w, stage_h)) = self.image_stage_size.get() else {
            return;
        };
        let base = (stage_w / img_w).min(stage_h / img_h).max(0.01);
        let old_zoom = self.image_zoom;
        let new_zoom = (old_zoom * factor).clamp(0.25, 8.0);
        if (new_zoom - old_zoom).abs() < 0.0001 {
            return;
        }
        let (ox, oy) = if let Some(bounds) = self.image_stage_bounds.get() {
            let scx: f32 = bounds.origin.x.into();
            let scy: f32 = bounds.origin.y.into();
            let fcx = scx + f32::from(bounds.size.width) / 2.0 + self.image_pan.0;
            let fcy = scy + f32::from(bounds.size.height) / 2.0 + self.image_pan.1;
            (pointer_x - fcx, pointer_y - fcy)
        } else {
            let _ = base;
            (0.0, 0.0)
        };
        let ratio = new_zoom / old_zoom;
        self.image_pan.0 += ox * (1.0 - ratio);
        self.image_pan.1 += oy * (1.0 - ratio);
        self.image_zoom = new_zoom;
        self.clamp_image_pan();
    }

    fn select_image(&mut self, rel_path: String, cx: &mut gpui::Context<Self>) {
        if self.selected_image.as_deref() == Some(rel_path.as_str())
            && matches!(
                self.image_preview.as_ref().map(|preview| &preview.state),
                Some(ImagePreviewStatus::Ready(_)) | Some(ImagePreviewStatus::Loading)
            )
        {
            return;
        }
        self.selected_image = Some(rel_path.clone());
        self.selected_ocr_item = None;
        self.selected_image_area = None;
        self.image_text_edit = None;
        self.image_box_drag = None;
        self.image_pan_drag = None;
        self.image_zoom = 1.0;
        self.image_pan = (0.0, 0.0);
        self.reload_image_preview(rel_path, cx);
    }

    /// Arrow-key navigation in the image viewer: move to the previous/next
    /// image file. Expands collapsed folders as needed so the selected image
    /// stays visible in the sidebar tree.
    fn step_selected_image(&mut self, delta: isize, cx: &mut gpui::Context<Self>) {
        let files: Vec<String> = if !self.image_all_files.is_empty() {
            self.image_all_files.clone()
        } else {
            self.image_rows
                .iter()
                .filter(|row| !row.is_dir)
                .map(|row| row.path.clone())
                .collect()
        };
        if files.is_empty() {
            return;
        }
        let current = self
            .selected_image
            .as_deref()
            .and_then(|selected| files.iter().position(|p| p == selected));
        let target = match current {
            Some(pos) => {
                let next = pos as isize + delta;
                if next < 0 || next >= files.len() as isize {
                    return;
                }
                next as usize
            }
            None => {
                if delta >= 0 {
                    0
                } else {
                    files.len() - 1
                }
            }
        };
        let path = files[target].clone();
        // Reveal the target's ancestor folders in the sidebar tree.
        let parts: Vec<&str> = path.split('/').collect();
        let mut prefix = String::new();
        for part in parts.iter().take(parts.len().saturating_sub(1)) {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            self.image_expanded.insert(prefix.clone());
        }
        self.recompute_image_rows();
        if let Some(row) = self
            .image_rows
            .iter()
            .position(|row| !row.is_dir && row.path == path)
        {
            self.image_scroll
                .scroll_to_item(row, gpui::ScrollStrategy::Center);
        }
        self.select_image(path, cx);
    }

    /// Reload the decrypted preview for `rel_path` from disk. Used when
    /// selecting an image and after Apply/Undo changes the live asset.
    fn reload_image_preview(&mut self, rel_path: String, cx: &mut gpui::Context<Self>) {
        let Some(root) = self.game_path.clone() else {
            return;
        };
        self.image_ai_preview_path = None;
        self.image_preview = Some(ImagePreviewState {
            rel_path: rel_path.clone(),
            state: ImagePreviewStatus::Loading,
        });
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let load_root = root.clone();
                let load_rel = rel_path.clone();
                let result = cx
                    .background_spawn(async move {
                        mima_core::images::load_image_preview(
                            std::path::Path::new(&load_root),
                            &load_rel,
                        )
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    if state.game_path.as_deref() != Some(root.as_str())
                        || state.selected_image.as_deref() != Some(rel_path.as_str())
                    {
                        return;
                    }
                    let status = match result {
                        Ok(info) => ImagePreviewStatus::Ready(info),
                        Err(e) => ImagePreviewStatus::Error(e.to_string()),
                    };
                    state.image_preview = Some(ImagePreviewState {
                        rel_path: rel_path.clone(),
                        state: status,
                    });
                    if state.image_show_ai_view {
                        state.refresh_ai_preview();
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Ask the configured vision model to extract text from the selected
    /// image. Results are cached in memory per image for this project.
    fn extract_selected_image_text(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(rel_path) = self.selected_image.clone() else {
            return;
        };
        let Some(root) = self.game_path.clone() else {
            return;
        };
        if self.image_text_loading.contains(&rel_path) {
            return;
        }
        if self.image_translate_loading.contains(&rel_path) {
            self.toast(
                ToastKind::Info,
                "Wait for image text translation to finish",
                cx,
            );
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
        if self.active_model_lacks_vision() {
            self.toast_current_model_no_vision(cx);
            return;
        }
        let ai = self.settings.provider_config();
        let (project_id, project_name, project_path) = self.analytics_project_context();
        let include = self.image_include.get(&rel_path).cloned().unwrap_or_default();
        let exclude = self.image_exclude.get(&rel_path).cloned().unwrap_or_default();
        let gen = self.image_scan_gen;
        self.image_text_loading.insert(rel_path.clone());
        self.image_text_errors.remove(&rel_path);
        self.selected_ocr_item = None;
        self.image_box_drag = None;
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let scan_root = root.clone();
                let scan_rel = rel_path.clone();
                let result = cx
                    .background_spawn(async move {
                        mima_core::ocr::extract_image_text_with_regions(
                            std::path::Path::new(&scan_root),
                            &scan_rel,
                            &mima_core::ocr::OcrOptions {
                                ai: &ai,
                                project_id: &project_id,
                                project_name: &project_name,
                                project_path: &project_path,
                            },
                            &include,
                            &exclude,
                        )
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    if state.game_path.as_deref() != Some(root.as_str())
                        || state.image_scan_gen != gen
                    {
                        return;
                    }
                    state.image_text_loading.remove(&rel_path);
                    match result {
                        Ok(mut regions) => {
                            let old = state
                                .image_text
                                .get(&rel_path)
                                .cloned()
                                .unwrap_or_default();
                            for region in regions.iter_mut() {
                                if region.translation.is_some() {
                                    continue;
                                }
                                let ncx = (region.x0 + region.x1) / 2.0;
                                let ncy = (region.y0 + region.y1) / 2.0;
                                let best = old
                                    .iter()
                                    .filter(|o| o.text == region.text)
                                    .min_by(|a, b| {
                                        let da = (((a.x0 + a.x1) / 2.0 - ncx).powi(2)
                                            + ((a.y0 + a.y1) / 2.0 - ncy).powi(2))
                                        .sqrt();
                                        let db = (((b.x0 + b.x1) / 2.0 - ncx).powi(2)
                                            + ((b.y0 + b.y1) / 2.0 - ncy).powi(2))
                                        .sqrt();
                                        da.partial_cmp(&db)
                                            .unwrap_or(std::cmp::Ordering::Equal)
                                    });
                                if let Some(old_region) = best {
                                    if !old_region
                                        .translation
                                        .as_deref()
                                        .unwrap_or("")
                                        .trim()
                                        .is_empty()
                                    {
                                        region.translation =
                                            old_region.translation.clone();
                                    }
                                    // Keep manual style overrides and any
                                    // previous AI color hints across re-detect.
                                    region.font = old_region.font.clone();
                                    region.fill_color = old_region.fill_color.clone();
                                    region.outline_color =
                                        old_region.outline_color.clone();
                                    if old_region.rotation.is_some() {
                                        region.rotation = old_region.rotation;
                                    }
                                    if old_region.alignment.is_some() {
                                        region.alignment = old_region.alignment;
                                    }
                                    if region.ai_fill_color.is_none() {
                                        region.ai_fill_color =
                                            old_region.ai_fill_color.clone();
                                    }
                                    if region.ai_outline_color.is_none() {
                                        region.ai_outline_color =
                                            old_region.ai_outline_color.clone();
                                    }
                                    if region.ai_rotation.is_none() {
                                        region.ai_rotation = old_region.ai_rotation;
                                    }
                                }
                            }
                            state.log(format!(
                                "Extracted {} text item(s) from {rel_path}",
                                regions.len()
                            ));
                            let before = state.image_snapshot(&rel_path);
                            let changed = state.image_text.get(&rel_path) != Some(&regions);
                            state.image_text.insert(rel_path.clone(), regions);
                            if changed {
                                state.push_image_history(&rel_path, before);
                            }
                            state.save_images_cache();
                        }
                        Err(e) => {
                            let msg = e.to_string();
                            eprintln!("[mima] image OCR failed for {rel_path}: {msg}");
                            state.log(format!("Image text extraction failed: {msg}"));
                            state.image_text_errors.insert(rel_path.clone(), msg.clone());
                            state.toast(ToastKind::Error, image_ai_error_toast(&msg), cx);
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

}
