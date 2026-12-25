impl AppState {
    fn render_text_files_sidebar(&self, cx: &mut gpui::Context<Self>) -> gpui::Div {
        let mut out = gpui::div().flex().flex_col().flex_1().min_h_0().w_full();
        let title = if self.text_file_loading {
            "TEXT FILES · scanning…".to_string()
        } else {
            format!("TEXT FILES · {} files", self.text_file_entries.len())
        };
        out = out.child(
            gpui::div()
                .flex()
                .items_center()
                .gap_2()
                .px_4()
                .py_2()
                .child(
                    gpui::div()
                        .flex_1()
                        .text_sm()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(text_faint()))
                        .child(title),
                )
                .child(
                    gpui::div()
                        .id("text-files-refresh")
                        .px_1()
                        .rounded_sm()
                        .text_sm()
                        .text_color(rgb(text_faint()))
                        .hover(|s| {
                            s.bg(rgb(surface_alt()))
                                .text_color(rgb(text_primary()))
                        })
                        .on_click(cx.listener(
                            |state: &mut Self, _ev, _w, cx| {
                                state.rescan_text_files(cx);
                            },
                        ))
                        .child("↻"),
                ),
        );
        if self.text_file_loading {
            out = out.child(
                gpui::div()
                    .px_4()
                    .py_2()
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("Scanning text files…"),
            );
            return out;
        }
        if self.text_file_entries.is_empty() {
            out = out.child(
                gpui::div()
                    .px_4()
                    .py_2()
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("No .txt files found in the game folder"),
            );
            return out;
        }
        let mut list = gpui::div()
            .id("text-files-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        for (idx, entry) in self.text_file_entries.iter().enumerate() {
            let selected =
                self.selected_text_file.as_deref() == Some(entry.rel_path.as_str());
            let applied = self.text_file_is_applied(&entry.rel_path);
            let rel_click = entry.rel_path.clone();
            let name = entry
                .rel_path
                .rsplit('/')
                .next()
                .unwrap_or(entry.rel_path.as_str())
                .to_string();
            let display = entry.rel_path.clone();
            list = list.child(
                gpui::div()
                    .id(("text-file-row", idx))
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(34.))
                    .w_full()
                    .min_w_0()
                    .px_3()
                    .bg(if selected {
                        rgb(surface_alt())
                    } else {
                        rgb(surface())
                    })
                    .hover(|s| s.bg(rgb(surface_alt())))
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev, _w, cx| {
                            state.select_text_file(rel_click.clone(), cx);
                        },
                    ))
                    .child(
                        gpui::div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .text_color(if selected {
                                rgb(text_primary())
                            } else {
                                rgb(text_secondary())
                            })
                            .cjk_font_for(&display)
                            .child(name),
                    )
                    .child(
                        gpui::div()
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(if applied {
                                rgb(green())
                            } else {
                                rgb(text_faint())
                            })
                            .child(if applied {
                                "applied".to_string()
                            } else {
                                format_file_size(entry.size)
                            }),
                    ),
            );
        }
        out = out.child(list);
        out
    }
}
