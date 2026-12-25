impl AppState {
    fn render_images_panel_header(&self, cx: &mut gpui::Context<Self>) -> gpui::Div {
        let selected = self.selected_image.clone();
        let selected_loading = selected
            .as_ref()
            .map(|p| self.image_text_loading.contains(p))
            .unwrap_or(false);
        let selected_has_text = selected
            .as_ref()
            .map(|p| self.image_text.contains_key(p))
            .unwrap_or(false);
        let selected_excludes = selected
            .as_ref()
            .and_then(|p| self.image_exclude.get(p))
            .map(|v| v.len())
            .unwrap_or(0);
        let ai_view_active = self.image_show_ai_view && selected_excludes > 0;
        let history_busy = selected
            .as_ref()
            .map(|rel| {
                self.image_text_loading.contains(rel)
                    || self.image_translate_loading.contains(rel)
                    || self.image_apply_busy.as_deref() == Some(rel.as_str())
            })
            .unwrap_or(true);
        let can_undo = !history_busy
            && selected
                .as_ref()
                .and_then(|rel| self.image_history.get(rel))
                .map(|history| !history.undo.is_empty())
                .unwrap_or(false);
        let can_redo = !history_busy
            && selected
                .as_ref()
                .and_then(|rel| self.image_history.get(rel))
                .map(|history| !history.redo.is_empty())
                .unwrap_or(false);

        let (title, subtitle) = if let Some(rel) = &selected {
            let name = rel.rsplit('/').next().unwrap_or(rel.as_str());
            (display_image_name(name), rel.clone())
        } else {
            (
                "Images".to_string(),
                "Select an image from the tree to preview it".to_string(),
            )
        };
        let mut header = gpui::div()
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .py_3()
            .bg(rgb(surface()))
            .border_b_1()
            .border_color(rgb(border()))
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_primary()))
                            .truncate()
                            .cjk_font_for(&title)
                            .child(title.clone()),
                    )
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .truncate()
                            .cjk_font_for(&subtitle)
                            .child(subtitle.clone()),
                    ),
            );

        let ready_info = self
            .image_preview
            .as_ref()
            .filter(|preview| Some(preview.rel_path.as_str()) == selected.as_deref())
            .and_then(|preview| match &preview.state {
                ImagePreviewStatus::Ready(info) => Some(info),
                _ => None,
            });

        if selected.is_some() {
            let undo_color = if can_undo {
                rgb(text_primary())
            } else {
                rgb(text_faint())
            };
            let redo_color = if can_redo {
                rgb(text_primary())
            } else {
                rgb(text_faint())
            };
            header = header.child(
                gpui::div()
                    .id("image-undo-edit-btn")
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(border()))
                    .bg(rgb(surface_alt()))
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(undo_color)
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            state.undo_image_edit(cx);
                        },
                    ))
                    .child("↶ Undo"),
            );
            header = header.child(
                gpui::div()
                    .id("image-redo-edit-btn")
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(border()))
                    .bg(rgb(surface_alt()))
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(redo_color)
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            state.redo_image_edit(cx);
                        },
                    ))
                    .child("↷ Redo"),
            );
        }

        if selected.is_some() && ready_info.is_some() {
            let btn_color = if selected_loading {
                rgb(text_faint())
            } else {
                rgb(text_primary())
            };
            header = header.child(
                gpui::div()
                    .id("detect-image-text-btn")
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(border()))
                    .bg(rgb(surface_alt()))
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(btn_color)
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            state.extract_selected_image_text(cx);
                        },
                    ))
                    .child(if selected_loading {
                        gpui::div().child("⏳ Detecting…").into_any_element()
                    } else if selected_has_text {
                        gpui::div().child("↻ Re-detect").into_any_element()
                    } else {
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                gpui::img("assets/svgs/search.svg@16")
                                    .w(px(14.))
                                    .h(px(14.))
                                    .flex_shrink_0(),
                            )
                            .child("Extract text")
                            .into_any_element()
                    }),
            );
            let export_dir_label = self
                .game_path
                .as_deref()
                .map(|root| {
                    mima_core::images::export_root_for_game(std::path::Path::new(root))
                        .display()
                        .to_string()
                })
                .unwrap_or_else(|| "extract".into());
            let export_tip = format!(
                "Export this decrypted/decoded image to {export_dir_label}, preserving its img path"
            );
            header = header.child(
                gpui::div()
                    .id("export-image-btn")
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(border()))
                    .bg(rgb(surface_alt()))
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(text_primary()))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            state.export_selected_image(cx);
                        },
                    ))
                    .tooltip(move |_w, cx| {
                        let text = export_tip.clone();
                        cx.new(move |_| CheatTooltip { text }).into()
                    })
                    .child("⬇ Export"),
            );
            let replacing = self
                .selected_image
                .as_ref()
                .map(|rel| self.image_apply_busy.as_deref() == Some(rel.as_str()))
                .unwrap_or(false);
            let replace_tip = "Replace this image asset with a translated/edited image file (backup kept for Undo)";
            header = header.child(
                gpui::div()
                    .id("replace-image-btn")
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(border()))
                    .bg(rgb(surface_alt()))
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(if replacing {
                        rgb(text_faint())
                    } else {
                        rgb(text_primary())
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            state.replace_selected_image(cx);
                        },
                    ))
                    .tooltip(move |_w, cx| {
                        let text = replace_tip.to_string();
                        cx.new(move |_| CheatTooltip { text }).into()
                    })
                    .child(if replacing {
                        "Replacing…"
                    } else {
                        "↻ Replace image…"
                    }),
            );
        }

        if let Some(info) = ready_info {
            if ai_view_active {
                header = header.child(image_info_badge("👁 AI view".to_string()));
            }
            header = header.child(image_info_badge(info.format.clone()));
            if let (Some(w), Some(h)) = (info.width, info.height) {
                header = header.child(image_info_badge(format!("{w} × {h}")));
            }
            header = header.child(image_info_badge(format_file_size(info.size)));
            header = header.child(if info.encrypted {
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(surface_alt()))
                    .text_xs()
                    .text_color(rgb(text_secondary()))
                    .child(
                        gpui::img("assets/svgs/encryption.svg@14")
                            .w(px(12.))
                            .h(px(12.))
                            .flex_shrink_0(),
                    )
                    .child("RPG Maker encrypted")
            } else {
                image_info_badge("Plain image".to_string())
            });
        }
        header
    }
}
