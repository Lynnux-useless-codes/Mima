impl AppState {
    /// Apply the current drag rectangle according to the active image tool.
    fn finish_image_box_drag(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(drag) = self.image_box_drag.take() else {
            return;
        };
        let Some(rel) = self.selected_image.clone() else {
            return;
        };
        let x0 = drag.start_x.min(drag.cur_x);
        let y0 = drag.start_y.min(drag.cur_y);
        let x1 = drag.start_x.max(drag.cur_x);
        let y1 = drag.start_y.max(drag.cur_y);
        let valid = x1 - x0 >= 2.0 && y1 - y0 >= 2.0;
        match self.image_tool {
            ImageTool::Box => {
                let Some(idx) = self.selected_ocr_item else {
                    cx.notify();
                    return;
                };
                let mut updated_text = None;
                if valid {
                    let before = self.image_snapshot(&rel);
                    let mut changed = false;
                    if let Some(regions) = self.image_text.get_mut(&rel) {
                        if let Some(region) = regions.get_mut(idx) {
                            if (region.x0 - x0).abs() > 0.001
                                || (region.y0 - y0).abs() > 0.001
                                || (region.x1 - x1).abs() > 0.001
                                || (region.y1 - y1).abs() > 0.001
                            {
                                region.x0 = x0;
                                region.y0 = y0;
                                region.x1 = x1;
                                region.y1 = y1;
                                changed = true;
                            }
                            updated_text = Some(region.text.clone());
                        }
                    }
                    if changed {
                        self.push_image_history(&rel, before);
                    }
                }
                if let Some(text) = updated_text {
                    self.log(format!("Updated text box for {text:?}"));
                    self.save_images_cache();
                }
            }
            ImageTool::Include => {
                if valid {
                    let before = self.image_snapshot(&rel);
                    self.push_image_history(&rel, before);
                    let new_idx = {
                        let masks = self.image_include.entry(rel).or_default();
                        let idx = masks.len();
                        masks.push(ImageMaskRegion { x0, y0, x1, y1, name: String::new() });
                        idx
                    };
                    self.selected_image_area = Some((true, new_idx));
                    self.selected_ocr_item = None;
                    self.log("Added check area — Re-detect to apply it");
                    self.save_images_cache();
                }
            }
            ImageTool::Exclude => {
                if valid {
                    let before = self.image_snapshot(&rel);
                    self.push_image_history(&rel, before);
                    let mask = ImageMaskRegion { x0, y0, x1, y1, name: String::new() };
                    if let Some(regions) = self.image_text.get_mut(&rel) {
                        regions.retain(|r| !region_covered_by_mask(r, &mask));
                    }
                    let new_idx = {
                        let masks = self.image_exclude.entry(rel.clone()).or_default();
                        let idx = masks.len();
                        masks.push(mask);
                        idx
                    };
                    self.selected_image_area = Some((false, new_idx));
                    self.selected_ocr_item = None;
                    if self.image_show_ai_view {
                        self.refresh_ai_preview();
                    }
                    self.log("Added hidden area — Re-detect to refresh extracted text");
                    self.save_images_cache();
                }
            }
        }
        cx.notify();
    }

    /// Remove one detected text item and protect its pixels with a hidden
    /// area so it stays untouched on apply and won't be picked up again by a
    /// future OCR pass. The hidden area can be removed from the Areas list.
    fn hide_image_text(&mut self, rel: &str, index: usize, cx: &mut gpui::Context<Self>) {
        if self.image_text_loading.contains(rel)
            || self.image_translate_loading.contains(rel)
        {
            self.toast(
                ToastKind::Info,
                "Wait for the image task to finish before hiding text",
                cx,
            );
            return;
        }
        let before = self.image_snapshot(rel);
        let removed = self
            .image_text
            .get_mut(rel)
            .and_then(|regions| (index < regions.len()).then(|| regions.remove(index)));
        let Some(region) = removed else {
            return;
        };
        self.push_image_history(rel, before);
        match self.selected_ocr_item {
            Some(selected) if selected == index => self.selected_ocr_item = None,
            Some(selected) if selected > index => {
                self.selected_ocr_item = Some(selected - 1);
            }
            _ => {}
        }
        self.image_box_drag = None;
        let rw = (region.x1 - region.x0).max(1.0);
        let rh = (region.y1 - region.y0).max(1.0);
        let pad_x = (rw * 0.06).clamp(3.0, 12.0);
        let pad_y = (rh * 0.25).clamp(3.0, 10.0);
        let label: String = region.text.chars().take(28).collect();
        let mask = ImageMaskRegion {
            x0: (region.x0 - pad_x).clamp(0.0, 1000.0),
            y0: (region.y0 - pad_y).clamp(0.0, 1000.0),
            x1: (region.x1 + pad_x).clamp(0.0, 1000.0),
            y1: (region.y1 + pad_y).clamp(0.0, 1000.0),
            name: format!("Hidden: {label}"),
        };
        self.image_exclude
            .entry(rel.to_string())
            .or_default()
            .push(mask);
        if self.image_show_ai_view {
            self.refresh_ai_preview();
        }
        self.log(format!("Hidden text {:?} on {rel}", region.text));
        self.save_images_cache();
        cx.notify();
    }

    fn remove_image_mask(
        &mut self,
        rel: &str,
        include: bool,
        idx: usize,
        cx: &mut gpui::Context<Self>,
    ) {
        let before = self.image_snapshot(rel);
        let removed = if include {
            self.image_include
                .get_mut(rel)
                .and_then(|items| (idx < items.len()).then(|| items.remove(idx)))
        } else {
            self.image_exclude
                .get_mut(rel)
                .and_then(|items| (idx < items.len()).then(|| items.remove(idx)))
        };
        if removed.is_some() {
            self.push_image_history(rel, before);
            if let Some((selected_include, selected_index)) = self.selected_image_area {
                if selected_include == include {
                    if selected_index == idx {
                        self.selected_image_area = None;
                    } else if selected_index > idx {
                        self.selected_image_area = Some((selected_include, selected_index - 1));
                    }
                }
            }
            if !include && self.image_show_ai_view {
                self.refresh_ai_preview();
            }
            self.log(if include {
                "Removed check area"
            } else {
                "Removed hidden area"
            });
            self.save_images_cache();
        }
        cx.notify();
    }

    fn image_snapshot(&self, rel: &str) -> ImageEditSnapshot {
        ImageEditSnapshot {
            has_texts: self.image_text.contains_key(rel),
            texts: self.image_text.get(rel).cloned().unwrap_or_default(),
            include: self.image_include.get(rel).cloned().unwrap_or_default(),
            exclude: self.image_exclude.get(rel).cloned().unwrap_or_default(),
            selected_ocr_item: if self.selected_image.as_deref() == Some(rel) {
                self.selected_ocr_item
            } else {
                None
            },
        }
    }

    fn push_image_history(&mut self, rel: &str, before: ImageEditSnapshot) {
        let history = self.image_history.entry(rel.to_string()).or_default();
        history.undo.push(before);
        if history.undo.len() > IMAGE_HISTORY_LIMIT {
            history.undo.remove(0);
        }
        history.redo.clear();
    }

    fn restore_image_snapshot(&mut self, rel: &str, mut snapshot: ImageEditSnapshot) {
        // Translation results are cached AI output and are not undone by the
        // edit history; preserve live translations for matching regions.
        let live_texts = self.image_text.get(rel).cloned().unwrap_or_default();
        for region in &mut snapshot.texts {
            if let Some(current) = live_texts
                .iter()
                .find(|current| image_text_regions_match(current, region))
            {
                if let Some(translation) = current
                    .translation
                    .clone()
                    .filter(|value| !value.trim().is_empty())
                {
                    region.translation = Some(translation);
                }
            }
        }
        if snapshot.has_texts || !snapshot.texts.is_empty() {
            self.image_text.insert(rel.to_string(), snapshot.texts);
        } else {
            self.image_text.remove(rel);
        }
        if snapshot.include.is_empty() {
            self.image_include.remove(rel);
        } else {
            self.image_include.insert(rel.to_string(), snapshot.include);
        }
        if snapshot.exclude.is_empty() {
            self.image_exclude.remove(rel);
        } else {
            self.image_exclude.insert(rel.to_string(), snapshot.exclude);
        }
        if self.selected_image.as_deref() == Some(rel) {
            let region_count = self
                .image_text
                .get(rel)
                .map(|regions| regions.len())
                .unwrap_or(0);
            self.selected_ocr_item = snapshot
                .selected_ocr_item
                .filter(|&index| index < region_count);
            self.selected_image_area = None;
            self.image_box_drag = None;
            if self.image_show_ai_view {
                self.refresh_ai_preview();
            }
        }
        self.save_images_cache();
    }

    fn undo_image_edit(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(rel) = self.selected_image.clone() else {
            return;
        };
        if self.image_text_loading.contains(&rel)
            || self.image_translate_loading.contains(&rel)
            || self.image_apply_busy.as_deref() == Some(rel.as_str())
        {
            self.toast(
                ToastKind::Info,
                "Wait for the image task to finish before undoing",
                cx,
            );
            return;
        }
        let Some(previous) = self
            .image_history
            .get_mut(&rel)
            .and_then(|history| history.undo.pop())
        else {
            return;
        };
        let current = self.image_snapshot(&rel);
        self.image_history
            .entry(rel.clone())
            .or_default()
            .redo
            .push(current);
        self.restore_image_snapshot(&rel, previous);
        self.log("Undid image edit");
        cx.notify();
    }

    fn redo_image_edit(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(rel) = self.selected_image.clone() else {
            return;
        };
        if self.image_text_loading.contains(&rel)
            || self.image_translate_loading.contains(&rel)
            || self.image_apply_busy.as_deref() == Some(rel.as_str())
        {
            self.toast(
                ToastKind::Info,
                "Wait for the image task to finish before redoing",
                cx,
            );
            return;
        }
        let Some(next) = self
            .image_history
            .get_mut(&rel)
            .and_then(|history| history.redo.pop())
        else {
            return;
        };
        let current = self.image_snapshot(&rel);
        self.image_history
            .entry(rel.clone())
            .or_default()
            .undo
            .push(current);
        self.restore_image_snapshot(&rel, next);
        self.log("Redid image edit");
        cx.notify();
    }

    fn refresh_ai_preview(&mut self) {
        if !self.image_show_ai_view {
            self.image_ai_preview_path = None;
            return;
        }
        let Some(rel) = self.selected_image.clone() else {
            self.image_ai_preview_path = None;
            return;
        };
        let Some(root) = self.game_path.clone() else {
            self.image_ai_preview_path = None;
            return;
        };
        let exclude = self
            .image_exclude
            .get(&rel)
            .cloned()
            .unwrap_or_default();
        match mima_core::images::ai_view_preview(
            std::path::Path::new(&root),
            &rel,
            &exclude,
        ) {
            Ok(path) => self.image_ai_preview_path = Some(path),
            Err(e) => {
                eprintln!("[mima] AI view preview failed: {e}");
                self.image_ai_preview_path = None;
            }
        }
    }

}
