fn text_document_view(text: &str) -> gpui::Div {
    let mut view = gpui::div().flex().flex_col().w_full();
    let mut lines: Vec<&str> = text.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    if lines.is_empty() {
        lines.push("");
    }
    for line in lines {
        let display = line.replace('\t', "    ");
        if display.is_empty() {
            view = view.child(gpui::div().w_full().h(px(18.)).child(" "));
        } else {
            view = view.child(
                gpui::div()
                    .w_full()
                    .min_h(px(18.))
                    .text_sm()
                    .text_color(rgb(text_primary()))
                    .cjk_font_for(&display)
                    .child(display),
            );
        }
    }
    view
}

impl AppState {
    fn render_text_files_panel(&self, cx: &mut gpui::Context<Self>) -> gpui::Stateful<gpui::Div> {
        let panel = gpui::div()
            .id("text-files-panel")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .overflow_hidden();
        let selected = self.selected_text_file.clone();
        let applied = selected
            .as_deref()
            .map(|rel| self.text_file_is_applied(rel))
            .unwrap_or(false);
        let has_translation = !self.text_file_translation.trim().is_empty();
        let busy = self.text_file_translate_loading || self.text_file_apply_busy;

        let mut header_title = gpui::div().flex().flex_col().flex_1().min_w_0().gap_1();
        header_title = header_title.child(
            gpui::div()
                .text_sm()
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(text_primary()))
                .child("Text files"),
        );
        header_title = header_title.child(
            gpui::div()
                .text_xs()
                .text_color(rgb(text_faint()))
                .truncate()
                .child(
                    selected
                        .clone()
                        .unwrap_or_else(|| "Select a .txt file from the list".to_string()),
                ),
        );
        let mut header = gpui::div()
            .flex()
            .items_center()
            .gap_2()
            .px_4()
            .py_3()
            .bg(rgb(surface()))
            .border_b_1()
            .border_color(rgb(border()))
            .child(header_title);

        if selected.is_some() {
            let translate_label = if self.text_file_translate_loading {
                "⏳ Translating…"
            } else if has_translation {
                "♻ Re-translate"
            } else {
                "⚡ Translate file"
            };
            header = header.child(
                gpui::div()
                    .id("translate-text-file-btn")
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
                    .text_color(if busy {
                        rgb(text_faint())
                    } else {
                        rgb(text_primary())
                    })
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        |state: &mut Self, _ev, _w, cx| {
                            state.translate_selected_text_file(cx);
                        },
                    ))
                    .child(translate_label),
            );
            header = header.child(
                gpui::div()
                    .id("apply-text-file-btn")
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(accent()))
                    .bg(rgb(surface_alt()))
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(if busy || !has_translation {
                        rgb(text_faint())
                    } else {
                        rgb(accent())
                    })
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        |state: &mut Self, _ev, _w, cx| {
                            state.apply_selected_text_file(cx);
                        },
                    ))
                    .child(if self.text_file_apply_busy {
                        "Applying…"
                    } else {
                        "✓ Apply file"
                    }),
            );
            if applied {
                header = header.child(
                    gpui::div()
                        .id("undo-text-file-btn")
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .border_1()
                        .border_color(rgb(red()))
                        .bg(rgb(surface_alt()))
                        .text_sm()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(if self.text_file_apply_busy {
                            rgb(text_faint())
                        } else {
                            rgb(red())
                        })
                        .hover(|s| s.bg(rgb(border())))
                        .on_click(cx.listener(
                            |state: &mut Self, _ev, _w, cx| {
                                state.undo_selected_text_file(cx);
                            },
                        ))
                        .child("↺ Undo"),
                );
            }
        }
        let mut body = gpui::div().flex().flex_1().min_h_0().w_full();
        if selected.is_none() {
            body = body.child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .child(
                        gpui::div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_secondary()))
                            .child("Select a text file"),
                    )
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child("Loose readme/manual .txt files are translated as whole documents"),
                    ),
            );
        } else if self.text_file_source.is_empty() && self.text_file_error.is_none() {
            body = body.child(
                gpui::div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("Loading text file…"),
            );
        } else if let Some(err) = &self.text_file_error {
            body = body.child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .p_4()
                    .child(
                        gpui::div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(red()))
                            .child("Text file failed"),
                    )
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_secondary()))
                            .cjk_font_for(err)
                            .child(err.clone()),
                    ),
            );
        } else {
            let source = self.text_file_source.clone();
            let translation = self.text_file_translation.clone();
            let left = gpui::div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .border_r_1()
                .border_color(rgb(border()))
                .child(
                    gpui::div()
                        .px_4()
                        .py_2()
                        .text_xs()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(text_faint()))
                        .child("SOURCE"),
                )
                .child(
                    gpui::div()
                        .id("text-file-source")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .px_4()
                        .pb_4()
                        .child(text_document_view(&source)),
                );
            let right_content: gpui::AnyElement = if self.text_file_translate_loading {
                gpui::div()
                    .p_4()
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("Translating whole document…")
                    .into_any_element()
            } else if translation.trim().is_empty() {
                gpui::div()
                    .p_4()
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("Click “Translate file” to translate this document as one file.")
                    .into_any_element()
            } else {
                gpui::div()
                    .id("text-file-translation")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_4()
                    .pb_4()
                    .child(text_document_view(&translation))
                    .into_any_element()
            };
            let right = gpui::div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .child(
                    gpui::div()
                        .px_4()
                        .py_2()
                        .text_xs()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(text_faint()))
                        .child("TRANSLATION"),
                )
                .child(right_content);
            body = body.child(left).child(right);
        }
        panel.child(header).child(body)
    }
}
