impl AppState {
    /// Empty Save Editor state shown when no save file is loaded.
    fn render_save_editor_empty(
        &self,
        page: gpui::Div,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        let mut page = page;
        let mut empty = gpui::div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .w_full()
            .flex_1()
            .min_h_0()
            .py_8()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(64.))
                    .h(px(64.))
                    .rounded_full()
                    .bg(rgb(surface_alt()))
                    .child(
                        gpui::img("assets/svgs/floppy-pencil.svg@40")
                            .w(px(40.))
                            .h(px(40.)),
                    ),
            )
            .child(
                gpui::div()
                    .text_lg()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(text_secondary()))
                    .child("No save loaded"),
            )
            .child(
                gpui::div()
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child(
                        "Open a JSON/SAV, KiriKiri KSD/KDT, RPG Maker MV RPGSAVE, Ren'Py SAVE / persistent, or OpenBOR save to edit its values.",
                    ),
            )
            .child(
                gpui::div()
                    .id("save-choose-empty-btn")
                    .flex()
                    .items_center()
                    .px_4()
                    .py_2()
                    .bg(rgb(accent()))
                    .rounded_md()
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(0xFFFFFF))
                    .hover(|s| s.opacity(0.9))
                    .on_click(cx.listener(|state: &mut Self, _ev, _w, cx| {
                        state.open_save_browser(cx);
                    }))
                    .child("Choose save…"),
            );

        let recent_folders: Vec<String> = self
            .save_history
            .recent_folders
            .iter()
            .filter(|p| std::path::Path::new(p).is_dir())
            .cloned()
            .collect();
        let recent_files: Vec<String> = self
            .save_history
            .recent_files
            .iter()
            .filter(|p| std::path::Path::new(p).is_file())
            .cloned()
            .collect();
        let mut history_panel = gpui::div()
            .id("save-empty-history")
            .flex()
            .flex_col()
            .gap_1()
            .w(px(620.))
            .max_w_full()
            .max_h(px(220.))
            .overflow_y_scroll();
        if recent_folders.is_empty() && recent_files.is_empty() {
            history_panel = history_panel.child(
                gpui::div()
                    .w_full()
                    .py_1()
                    .text_center()
                    .text_xs()
                    .text_color(rgb(text_faint()))
                    .child("Recent saves and folders will appear here."),
            );
        } else {
            history_panel = history_panel.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .px_1()
                    .child(
                        gpui::div()
                            .flex_1()
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_faint()))
                            .child("RECENT"),
                    )
                    .child(
                        gpui::div()
                            .id("save-history-clear")
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .text_xs()
                            .text_color(rgb(text_secondary()))
                            .hover(|s| s.bg(rgb(surface_alt())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev, _w, cx| {
                                    state.clear_save_history(cx);
                                },
                            ))
                            .child("Clear"),
                    ),
            );
            if !recent_folders.is_empty() {
                history_panel = history_panel.child(
                    gpui::div()
                        .px_1()
                        .text_xs()
                        .text_color(rgb(text_faint()))
                        .child("Folders"),
                );
                for path in recent_folders {
                    let path_click = path.clone();
                    let name = std::path::Path::new(&path)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| path.clone());
                    history_panel = history_panel.child(
                        gpui::div()
                            .id(gpui::SharedString::new(format!(
                                "save-history-folder:{path}"
                            )))
                            .flex()
                            .items_center()
                            .gap_2()
                            .w_full()
                            .min_w_0()
                            .h(px(42.))
                            .px_3()
                            .rounded_md()
                            .bg(rgb(surface_alt()))
                            .border_1()
                            .border_color(rgb(border_soft()))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                move |state: &mut Self, _ev, _w, cx| {
                                    state.open_recent_save_folder(
                                        path_click.clone(),
                                        cx,
                                    );
                                },
                            ))
                            .child(
                                gpui::img("assets/svgs/folder-open.svg@16")
                                    .w(px(16.))
                                    .h(px(16.))
                                    .flex_shrink_0(),
                            )
                            .child(save_row_key_canvas(
                                &name,
                                &path,
                                rgb(text_faint()),
                            )),
                    );
                }
            }
            if !recent_files.is_empty() {
                history_panel = history_panel.child(
                    gpui::div()
                        .px_1()
                        .text_xs()
                        .text_color(rgb(text_faint()))
                        .child("Saves"),
                );
                for path in recent_files {
                    let path_click = path.clone();
                    let name = std::path::Path::new(&path)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| path.clone());
                    history_panel = history_panel.child(
                        gpui::div()
                            .id(gpui::SharedString::new(format!(
                                "save-history-file:{path}"
                            )))
                            .flex()
                            .items_center()
                            .gap_2()
                            .w_full()
                            .min_w_0()
                            .h(px(42.))
                            .px_3()
                            .rounded_md()
                            .bg(rgb(surface_alt()))
                            .border_1()
                            .border_color(rgb(border_soft()))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                move |state: &mut Self, _ev, _w, cx| {
                                    state.request_load_save(
                                        path_click.clone(),
                                        cx,
                                    );
                                },
                            ))
                            .child(
                                gpui::img("assets/svgs/floppy-base.svg@16")
                                    .w(px(16.))
                                    .h(px(16.))
                                    .flex_shrink_0(),
                            )
                            .child(save_row_key_canvas(
                                &name,
                                &path,
                                rgb(text_faint()),
                            )),
                    );
                }
            }
        }
        empty = empty
            .child(gpui::div().h(px(2.)))
            .child(history_panel);
        page = page.child(empty);
        if self.save_tree.is_some() {
            let sidebar = self.render_save_tree(cx);
            return gpui::div()
                .flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .justify_center()
                .child(
                    gpui::div()
                        .flex()
                        .gap_4()
                        .w_full()
                        .max_w(px(1260.))
                        .h_full()
                        .min_h_0()
                        .child(sidebar)
                        .child(
                            gpui::div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .min_h_0()
                                .child(page),
                        ),
                );
        }
        return gpui::div()
            .flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .justify_center()
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .max_w(px(1180.))
                    .h_full()
                    .min_h_0()
                    .child(page),
            );
    }
}
