impl AppState {
    fn save_browser_list(
        &self,
        browser: &SaveBrowserState,
        visible: &[&SaveFileEntry],
        current_path: &Option<String>,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        // File list
        let mut list = gpui::div()
            .id("save-browser-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .border_t_1()
            .border_color(rgb(border_soft()));

        if browser.scanning {
            list = list.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .py_12()
                    .text_sm()
                    .text_color(rgb(text_secondary()))
                    .child("Scanning folder for save files…"),
            );
        } else if let Some(err) = &browser.error {
            list = list.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .py_12()
                    .px_5()
                    .text_sm()
                    .text_color(rgb(red()))
                    .child(err.clone()),
            );
        } else if visible.is_empty() {
            let msg = if browser.root.is_some() {
                if browser.entries.is_empty() {
                    "No save files found in this folder."
                } else {
                    "No saves match the current filter."
                }
            } else {
                "Select a save file directly, or choose a folder containing saves."
            };
            list = list.child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .py_12()
                    .px_5()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child(msg),
                    )
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child("Folders are searched recursively for .json, .sav (JSON or Unity .NET), .es3 / ES3 .txt saves, .ksd, .kdt, .rpgsave, .save, OpenBOR .s00+/.hi/.cfg files, plus Ren'Py persistent data."),
                    ),
            );
        } else {
            for (vi, entry) in visible.iter().enumerate() {
                let is_current = current_path.as_deref() == Some(entry.path.as_str());
                let path = entry.path.clone();
                let subtitle = if entry.rel_path == entry.file_name {
                    entry.format_label.to_string()
                } else {
                    entry.rel_path.clone()
                };
                let mut name_row = gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .child(
                        gpui::div()
                            .truncate()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_primary()))
                            .cjk_font_for(&entry.file_name)
                            .child(entry.file_name.clone()),
                    );
                if is_current {
                    name_row = name_row.child(
                        gpui::div()
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .bg(rgb(accent()))
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(0xFFFFFF))
                            .child("Loaded"),
                    );
                }
                list = list.child(
                    gpui::div()
                        .id(("save-file-item", vi))
                        .flex()
                        .items_center()
                        .gap_3()
                        .w_full()
                        .px_5()
                        .py_2()
                        .border_b_1()
                        .border_color(rgb(border_soft()))
                        .bg(if is_current {
                            rgb(surface_alt())
                        } else {
                            rgb(surface())
                        })
                        .hover(|s| s.bg(rgb(surface_alt())))
                        .cursor_pointer()
                        .on_click(cx.listener(
                            move |state: &mut Self, _ev, _w, cx| {
                                if let Some(root) = state
                                    .save_browser
                                    .as_ref()
                                    .and_then(|b| b.root.clone())
                                {
                                    state.ensure_save_tree_root(PathBuf::from(root), cx);
                                }
                                state.request_load_save(path.clone(), cx);
                            },
                        ))
                        .child(
                            gpui::img(if is_current {
                                "assets/svgs/floppy-pencil.svg@22"
                            } else {
                                "assets/svgs/floppy-base.svg@22"
                            })
                            .w(px(22.))
                            .h(px(22.))
                            .flex_shrink_0(),
                        )
                        .child(
                            gpui::div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .flex_1()
                                .min_w_0()
                                .child(name_row)
                                .child(
                                    gpui::div()
                                        .truncate()
                                        .text_xs()
                                        .text_color(rgb(text_faint()))
                                        .cjk_font_for(&subtitle)
                                        .child(subtitle),
                                ),
                        )
                        .child(
                            gpui::div()
                                .flex()
                                .flex_col()
                                .items_end()
                                .gap_1()
                                .flex_shrink_0()
                                .child(
                                    gpui::div()
                                        .text_xs()
                                        .text_color(rgb(text_secondary()))
                                        .child(format_file_size(entry.size)),
                                )
                                .child(
                                    gpui::div()
                                        .text_xs()
                                        .text_color(rgb(text_faint()))
                                        .child(format_modified_ago(entry.modified)),
                                ),
                        ),
                );
            }
        }
        list
    }
}
