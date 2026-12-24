impl AppState {
    /// Sidebar tree of the pinned save folder for quick switching.
    fn render_save_tree(&self, cx: &mut gpui::Context<Self>) -> gpui::Div {
        let Some(tree) = self.save_tree.as_ref() else {
            return gpui::div();
        };
        let root_path = std::path::Path::new(&tree.root);
        let root_name = root_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| tree.root.clone());

        let mut body = gpui::div()
            .id("save-tree-list")
            .flex()
            .flex_col()
            .gap(px(1.))
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .px(px(6.))
            .py(px(6.));
        if tree.entries.is_empty() {
            if tree.scanning {
                body = body.child(save_tree_message("Scanning folder…", text_faint()));
            } else if let Some(err) = &tree.error {
                body = body.child(save_tree_message(err, red()));
            } else {
                body = body.child(save_tree_message(
                    "No save files in this folder.",
                    text_faint(),
                ));
            }
        } else {
            let dir = build_save_tree(&tree.entries);
            let current = self.save_path.as_deref();
            let rows = self.save_tree_rows(&dir, "", 0, current, &tree.collapsed, cx);
            for row in rows {
                body = body.child(row);
            }
            if tree.scanning {
                body = body.child(save_tree_message("Scanning folder…", text_faint()));
            }
        }

        let header = gpui::div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .w_full()
            .px_3()
            .py_2()
            .bg(rgb(surface_alt()))
            .border_b_1()
            .border_color(rgb(border_soft()))
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .child(
                        gpui::img("assets/svgs/folder-open.svg@16")
                            .w(px(16.))
                            .h(px(16.))
                            .flex_shrink_0(),
                    )
                    .child(
                        gpui::div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_primary()))
                            .cjk_font_for(&root_name)
                            .child(root_name),
                    )
                    .child(
                        gpui::div()
                            .id("save-tree-refresh")
                            .px_1()
                            .rounded_sm()
                            .text_sm()
                            .text_color(rgb(text_faint()))
                            .hover(|s| {
                                s.bg(rgb(border())).text_color(rgb(text_primary()))
                            })
                            .on_click(cx.listener(
                                |state: &mut Self, _ev, _w, cx| {
                                    state.refresh_save_tree(cx);
                                },
                            ))
                            .child("↻"),
                    ),
            )
            .child(
                gpui::div()
                    .w_full()
                    .truncate()
                    .text_xs()
                    .text_color(rgb(text_faint()))
                    .cjk_font_for(&tree.root)
                    .child(tree.root.clone()),
            );

        let whole_job = self
            .save_explain_job
            .as_ref()
            .filter(|j| matches!(j.mode, SaveExplainMode::WholeSave));
        let footer = if let Some(job) = whole_job {
            let cancelling = job.cancel.load(Ordering::SeqCst);
            gpui::div()
                .flex()
                .items_center()
                .gap_2()
                .w_full()
                .px_2()
                .py_2()
                .border_t_1()
                .border_color(rgb(border_soft()))
                .child(
                    gpui::div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(rgb(text_secondary()))
                        .child(if cancelling {
                            "Cancelling…".to_string()
                        } else {
                            format!("Explaining {}/{} fields…", job.done, job.total)
                        }),
                )
                .child(
                    gpui::div()
                        .id("save-tree-explain-cancel")
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(rgb(surface_alt()))
                        .border_1()
                        .border_color(rgb(border()))
                        .text_xs()
                        .text_color(rgb(text_secondary()))
                        .hover(|s| s.bg(rgb(border())))
                        .on_click(cx.listener(|state: &mut Self, _ev, _w, cx| {
                            state.cancel_save_explain(cx);
                        }))
                        .child(if cancelling { "Cancelling…" } else { "Cancel" }),
                )
        } else {
            let can_explain = self.save_loaded.is_some()
                && self.save_explain_job.is_none()
                && self.pending_save_load.is_none();
            let can_list = self.save_loaded.is_some();
            gpui::div()
                .flex()
                .items_center()
                .gap_2()
                .w_full()
                .px_2()
                .py_2()
                .border_t_1()
                .border_color(rgb(border_soft()))
                .child(
                    gpui::div()
                        .id("save-tree-explain")
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_1()
                        .min_w_0()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(if can_explain {
                            rgb(accent())
                        } else {
                            rgb(surface_alt())
                        })
                        .text_xs()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(if can_explain {
                            rgb(0xFFFFFF)
                        } else {
                            rgb(text_faint())
                        })
                        .hover(move |s| if can_explain { s.opacity(0.9) } else { s })
                        .on_click(cx.listener(
                            move |state: &mut Self, _ev, _w, cx| {
                                if state.save_loaded.is_some()
                                    && state.save_explain_job.is_none()
                                    && state.pending_save_load.is_none()
                                {
                                    state.start_explain_save_fields(cx);
                                }
                            },
                        ))
                        .child("✦ Explain fields"),
                )
                .child(
                    gpui::div()
                        .id("save-tree-field-list")
                        .flex()
                        .items_center()
                        .justify_center()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(rgb(surface_alt()))
                        .border_1()
                        .border_color(rgb(border()))
                        .text_xs()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(if can_list {
                            rgb(text_secondary())
                        } else {
                            rgb(text_faint())
                        })
                        .hover(move |s| {
                            if can_list {
                                s.bg(rgb(border()))
                            } else {
                                s
                            }
                        })
                        .on_click(cx.listener(
                            move |state: &mut Self, _ev, _w, cx| {
                                if state.save_loaded.is_some() {
                                    state.open_save_fields_modal(cx);
                                }
                            },
                        ))
                        .child("Field list"),
                )
        };

        gpui::div()
            .flex()
            .flex_col()
            .w(px(250.))
            .flex_shrink_0()
            .h_full()
            .min_h_0()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .overflow_hidden()
            .child(header)
            .child(body)
            .child(footer)
    }

}
