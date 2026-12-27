impl AppState {
    /// Apply one finished batch to state and persist it immediately.
    fn apply_batch(&mut self, outcome: mima_core::BatchOutcome, cx: &mut gpui::Context<Self>) {
        let mima_core::BatchOutcome {
            results,
            failed_ids,
            denied,
            error,
            sent,
        } = outcome;
        if let Some(err) = error {
            self.ai_last_error = Some(err);
        }
        let got = results.len();
        let mut denied_previews = Vec::new();
        if let Some(table) = self.table.as_mut() {
            for r in results {
                if let Ok(idx) = r.id.parse::<usize>() {
                    if let Some(s) = table.strings.get_mut(idx) {
                        s.translation = Some(r.text);
                        s.origin = mima_core::model::Origin::Machine;
                        s.problems = r.problems;
                    }
                }
            }
            for id in &failed_ids {
                if let Ok(idx) = id.parse::<usize>() {
                    if let Some(s) = table.strings.get_mut(idx) {
                        if s.translation.as_deref().unwrap_or("").is_empty() {
                            s.problems = vec!["no answer".into()];
                        }
                    }
                }
            }
            for d in &denied {
                if let Ok(idx) = d.id.parse::<usize>() {
                    if let Some(s) = table.strings.get_mut(idx) {
                        s.problems = vec![format!("provider denied: {}", d.reason)];
                    }
                }
                let preview: String = d.source.chars().take(70).collect();
                let preview = if d.source.chars().count() > 70 {
                    format!("{preview}…")
                } else {
                    preview
                };
                denied_previews.push(preview);
            }
        }
        self.ai_done += got;
        self.ai_processed += sent;
        self.ai_denied.extend(denied_previews.iter().cloned());
        if !denied_previews.is_empty() {
            let count = denied_previews.len();
            self.toast(
                ToastKind::Error,
                format!(
                    "Provider denied {} string{}: \"{}\" — other strings still translated",
                    count,
                    if count == 1 { "" } else { "s" },
                    denied_previews.join("\", \"")
                ),
                cx,
            );
        }
        self.recompute_eta();
        // Persist after every batch: a crash or close loses at most one batch.
        self.save_project_cache();
    }

    /// Active (non-paused) time spent on the current run.
    fn ai_active_elapsed(&self) -> std::time::Duration {
        let Some(started) = self.ai_started else {
            return std::time::Duration::ZERO;
        };
        let mut elapsed = started.elapsed().saturating_sub(self.ai_paused_total);
        if let Some(paused_at) = self.ai_paused_at {
            elapsed = elapsed.saturating_sub(paused_at.elapsed());
        }
        elapsed
    }

    /// Recompute the finish deadline from the current average pace. This is
    /// only done when a batch finishes (or on resume), so the ETA ticks down
    /// smoothly instead of creeping up while the next batch is in flight.
    fn recompute_eta(&mut self) {
        let remaining = self.ai_total.saturating_sub(self.ai_processed);
        if remaining == 0 {
            self.ai_finish_at = Some(std::time::Instant::now());
            return;
        }
        if self.ai_processed == 0 {
            self.ai_finish_at = None;
            return;
        }
        let per = self.ai_active_elapsed().as_secs_f64() / self.ai_processed as f64;
        let eta = std::time::Duration::from_secs_f64(per * remaining as f64);
        self.ai_finish_at = Some(std::time::Instant::now() + eta);
    }

    /// One-line progress: counts, elapsed time and ETA.
    fn ai_status_text(&self) -> String {
        let done = self.ai_done;
        let total = self.ai_total;
        let elapsed = self.ai_active_elapsed().as_secs();
        let elapsed_s = fmt_secs(elapsed);
        let file_pos = if self.project_running && self.project_total_files > 0 {
            format!(" · file {}/{}", self.project_index, self.project_total_files)
        } else {
            String::new()
        };
        if self.ai_paused {
            return format!("Paused — {done}/{total} · {elapsed_s} elapsed{file_pos}");
        }
        let Some(finish_at) = self.ai_finish_at else {
            return format!(
                "Translating… 0/{total} · {elapsed_s} · estimating…{file_pos}"
            );
        };
        let eta = finish_at
            .saturating_duration_since(std::time::Instant::now())
            .as_secs();
        format!(
            "Translating… {done}/{total} · {elapsed_s} elapsed · ~{} left{file_pos}",
            fmt_secs(eta)
        )
    }

    /// Recompute search hits for the current query (source + translation,
    /// case-insensitive).
    fn run_search(&mut self) {
        let query = self.search_query.trim().to_lowercase();
        let mut hits: Vec<(String, Vec<usize>)> = Vec::new();
        if !query.is_empty() {
            if let Some(table) = self.table.as_ref() {
                for (file, indices) in self.groups.iter() {
                    let mut v = Vec::new();
                    for &i in indices {
                        let s = &table.strings[i];
                        let hay_src = s.source.to_lowercase();
                        let hay_tr = s
                            .translation
                            .as_deref()
                            .unwrap_or("")
                            .to_lowercase();
                        let hay_key = s.key.to_lowercase();
                        if hay_src.contains(&query)
                            || hay_tr.contains(&query)
                            || hay_key.contains(&query)
                        {
                            v.push(i);
                        }
                    }
                    if !v.is_empty() {
                        hits.push((file.clone(), v));
                    }
                }
            }
            hits.sort_by(|a, b| a.0.cmp(&b.0));
        }

        if !hits.is_empty() {
            let keep = self
                .selected_file
                .as_ref()
                .map(|f| hits.iter().any(|(name, _)| name == f))
                .unwrap_or(false);
            if !keep {
                self.selected_file = Some(hits[0].0.clone());
            }
        }
        self.search_hits = hits;
    }

    fn clear_search(&mut self) {
        self.search_query.clear();
        self.search_hits.clear();
        self.search_sel_all = false;
    }

    /// Switch the project editor sidebar between Strings and Images.
    fn set_project_tab(&mut self, tab: ProjectTab, cx: &mut gpui::Context<Self>) {
        if self.project_tab == tab {
            return;
        }
        if self.editing.is_some() {
            self.commit_edit(cx);
        }
        self.project_tab = tab;
        if tab == ProjectTab::Images {
            self.ensure_images_loaded(cx);
        } else if tab == ProjectTab::TextFiles {
            self.ensure_text_files_loaded(cx);
        }
        cx.notify();
    }

    fn ensure_images_loaded(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(root) = self.game_path.clone() else {
            return;
        };
        if self.image_scan_root.as_deref() == Some(root.as_str()) {
            return;
        }
        self.rescan_images(cx);
    }

    /// Scan the game's `img/` tree in the background and build the visible
    /// file tree rows. Safe to call repeatedly (e.g. the refresh button).
    fn rescan_images(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(root) = self.game_path.clone() else {
            return;
        };
        self.image_scan_gen = self.image_scan_gen.wrapping_add(1);
        let gen = self.image_scan_gen;
        self.image_scan_root = Some(root.clone());
        self.image_loading = true;
        self.image_count = 0;
        self.image_tree = ImageDirNode::default();
        self.image_rows.clear();
        self.image_all_files.clear();
        self.image_expanded.clear();
        self.selected_image = None;
        self.image_preview = None;
        self.image_scroll = gpui::UniformListScrollHandle::new();
        self.image_text_loading.clear();
        self.image_text_errors.clear();
        self.image_translate_loading.clear();
        self.image_ai_preview_path = None;
        self.image_apply_busy = None;
        self.pronoun_review_running = false;
        self.area_rename = None;
        self.glossary_edit = None;
        self.image_text_edit = None;
        self.text_style_edit = None;
        self.rotation_slider_dragging = false;
        self.selected_ocr_item = None;
        self.selected_image_area = None;
        self.image_box_drag = None;
        self.image_pan_drag = None;
        self.image_zoom = 1.0;
        self.image_pan = (0.0, 0.0);
        self.image_tool = ImageTool::Box;
        cx.notify();

        cx.spawn(move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let scan_root = root.clone();
                let assets = cx
                    .background_spawn(async move {
                        mima_core::images::scan_image_assets(std::path::Path::new(&scan_root))
                    })
                    .await;
                let _ = this.update(&mut cx, |state: &mut Self, cx| {
                    if state.image_scan_gen != gen
                        || state.game_path.as_deref() != Some(root.as_str())
                        || state.image_scan_root.as_deref() != Some(root.as_str())
                    {
                        return;
                    }
                    state.image_loading = false;
                    state.image_count = assets.len();
                    state.image_all_files = assets.iter().map(|a| a.rel_path.clone()).collect();
                    state.image_tree = build_image_tree(&assets);
                    state.image_expanded.clear();
                    if state.image_tree.dirs.contains_key("img") {
                        state.image_expanded.insert("img".to_string());
                    }
                    if state.image_tree.dirs.contains_key("game") {
                        state.image_expanded.insert("game".to_string());
                    }
                    if state
                        .image_tree
                        .dirs
                        .get("www")
                        .and_then(|www| www.dirs.get("img"))
                        .is_some()
                    {
                        state.image_expanded.insert("www".to_string());
                        state.image_expanded.insert("www/img".to_string());
                    }
                    state.recompute_image_rows();
                    state.log(format!("Loaded {} image assets", assets.len()));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn recompute_image_rows(&mut self) {
        let mut rows = Vec::new();
        flatten_image_tree(
            &self.image_tree,
            0,
            &self.image_expanded,
            &mut rows,
        );
        self.image_rows = rows;
    }

    fn toggle_image_dir(&mut self, path: String, cx: &mut gpui::Context<Self>) {
        if !self.image_expanded.remove(&path) {
            self.image_expanded.insert(path);
        }
        self.recompute_image_rows();
        cx.notify();
    }

    fn reset_image_view(&mut self) {
        self.image_zoom = 1.0;
        self.image_pan = (0.0, 0.0);
        self.image_pan_drag = None;
    }

    fn clamp_image_pan(&mut self) {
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
        if stage_w <= 0.0 || stage_h <= 0.0 {
            return;
        }
        let base = (stage_w / img_w).min(stage_h / img_h).max(0.01);
        let scale = base * self.image_zoom;
        let disp_w = img_w * scale;
        let disp_h = img_h * scale;
        let max_x = ((disp_w - stage_w) / 2.0).max(0.0);
        let max_y = ((disp_h - stage_h) / 2.0).max(0.0);
        self.image_pan.0 = self.image_pan.0.clamp(-max_x, max_x);
        self.image_pan.1 = self.image_pan.1.clamp(-max_y, max_y);
    }

}
