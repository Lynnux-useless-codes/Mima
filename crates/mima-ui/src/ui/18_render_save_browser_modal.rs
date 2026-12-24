impl AppState {
    /// Save chooser modal: choose a file directly or scan a folder with
    /// multiple saves and pick from the list.
    fn render_save_browser_modal(
        &mut self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> Option<(gpui::Stateful<gpui::Div>, gpui::Stateful<gpui::Div>)> {
        let browser = self.save_browser.clone()?;
        let current_path = self.save_path.clone();
        let win_w: f32 = w.bounds().size.width.into();
        let win_h: f32 = w.bounds().size.height.into();
        let panel_w = 760.0_f32.min(win_w - 48.0);
        let panel_h = 600.0_f32.min(win_h - 80.0);
        let left = (win_w - panel_w) / 2.0;
        let top = 40.0_f32.max((win_h - panel_h) / 2.0);

        let backdrop = gpui::div()
            .id("save-browser-backdrop")
            .occlude()
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .w_full()
            .h_full()
            .bg(gpui::rgba(0x000000AA))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, _ev, _w, cx| {
                    state.save_browser = None;
                    cx.notify();
                }),
            );

        let filter_lc = browser.filter.to_lowercase();
        let visible: Vec<&SaveFileEntry> = browser
            .entries
            .iter()
            .filter(|entry| {
                filter_lc.is_empty()
                    || entry.rel_path.to_lowercase().contains(&filter_lc)
            })
            .collect();

        let mut panel = gpui::div()
            .id("save-browser-modal")
            .occlude()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(panel_w))
            .h(px(panel_h))
            .flex()
            .flex_col()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .overflow_hidden()
            .on_mouse_down(
                gpui::MouseButton::Left,
                |_ev: &gpui::MouseDownEvent, _w, _cx| {},
            )
            // Header
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .w_full()
                    .px_5()
                    .py_4()
                    .border_b_1()
                    .border_color(rgb(border_soft()))
                    .child(
                        gpui::img("assets/svgs/floppy-pencil.svg@32")
                            .w(px(32.))
                            .h(px(32.))
                            .flex_shrink_0(),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .flex_1()
                            .min_w_0()
                            .child(
                                gpui::div()
                                    .text_xl()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(text_primary()))
                                    .child("Choose save file"),
                            )
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_secondary()))
                                    .child(
                                        "Paste a path, select a save file, or pick a folder to pin its saves in the sidebar.",
                                    ),
                            ),
                    )
                    .child(
                        gpui::div()
                            .id("save-browser-close")
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_secondary()))
                            .hover(|s| s.bg(rgb(surface_alt())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev, _w, cx| {
                                    state.save_browser = None;
                                    cx.notify();
                                },
                            ))
                            .child("Close"),
                    ),
            );

        // Path input: paste a file or folder path directly
        let path_submit = gpui::div()
            .id("save-browser-path-go")
            .flex()
            .items_center()
            .px_3()
            .py_2()
            .rounded_md()
            .bg(rgb(accent()))
            .text_sm()
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(rgb(0xFFFFFF))
            .flex_shrink_0()
            .hover(|s| s.opacity(0.9))
            .cursor_pointer()
            .on_click(cx.listener(|state: &mut Self, _ev, _w, cx| {
                state.submit_save_path_input(cx);
            }))
            .child("Go");
        panel = panel.child(
            gpui::div()
                .flex()
                .items_center()
                .gap_2()
                .w_full()
                .px_5()
                .py_3()
                .border_b_1()
                .border_color(rgb(border_soft()))
                .child(
                    gpui::div()
                        .text_xs()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(text_faint()))
                        .flex_shrink_0()
                        .child("PATH"),
                )
                .child(save_filter_input(
                    "save-browser-path-input",
                    &browser.path_input,
                    &browser.path_edit,
                    "Paste a save file or folder path…",
                    &browser.path_focus,
                    browser.path_focus.is_focused(w),
                    SaveFilterField::Path,
                    cx,
                ))
                .child(path_submit),
        );

        // Actions
        let mut actions = gpui::div()
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .px_5()
            .py_3()
            .child(
                gpui::div()
                    .id("save-browser-pick-file")
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(rgb(accent()))
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(0xFFFFFF))
                    .hover(|s| s.opacity(0.9))
                    .on_click(cx.listener(
                        |state: &mut Self, _ev, _w, cx| {
                            state.open_save_file(cx);
                        },
                    ))
                    .child(
                        gpui::img("assets/svgs/floppy-pencil.svg@20")
                            .w(px(20.))
                            .h(px(20.))
                            .flex_shrink_0(),
                    )
                    .child("Select file…"),
            )
            .child(
                gpui::div()
                    .id("save-browser-pick-folder")
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(rgb(surface_alt()))
                    .border_1()
                    .border_color(rgb(border()))
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(text_primary()))
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        |state: &mut Self, _ev, _w, cx| {
                            state.choose_save_folder(cx);
                        },
                    ))
                    .child(
                        gpui::img("assets/svgs/folder-open.svg@20")
                            .w(px(20.))
                            .h(px(20.))
                            .flex_shrink_0(),
                    )
                    .child("Select folder…"),
            )
            .child(gpui::div().flex_1());

        if browser.scanning {
            actions = actions.child(
                gpui::div()
                    .text_xs()
                    .text_color(rgb(text_faint()))
                    .child("Scanning folder…"),
            );
        } else if browser.root.is_some() {
            actions = actions.child(
                gpui::div()
                    .id("save-browser-refresh")
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .text_xs()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(accent()))
                    .hover(|s| s.bg(rgb(surface_alt())))
                    .on_click(cx.listener(
                        |state: &mut Self, _ev, _w, cx| {
                            state.refresh_save_browser(cx);
                        },
                    ))
                    .child("↻ Refresh"),
            );
        }
        panel = panel.child(actions);

        if let Some(root) = &browser.root {
            let count_label = if filter_lc.is_empty() {
                format!("{} saves", browser.entries.len())
            } else {
                format!("{} of {} saves", visible.len(), browser.entries.len())
            };
            panel = panel.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .px_5()
                    .pb_3()
                    .child(
                        gpui::div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_faint()))
                            .child("FOLDER"),
                    )
                    .child(
                        gpui::div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(rgb(text_secondary()))
                            .cjk_font_for(root)
                            .child(root.clone()),
                    )
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child(count_label),
                    ),
            );
            panel = panel.child(
                gpui::div().w_full().px_5().pb_3().child(save_filter_input(
                    "save-browser-filter",
                    &browser.filter,
                    &browser.filter_edit,
                    "Filter saves by name or path…",
                    &browser.filter_focus,
                    browser.filter_focus.is_focused(w),
                    SaveFilterField::Browser,
                    cx,
                )),
            );
        }

        let list = self.save_browser_list(&browser, &visible, &current_path, cx);
        panel = panel.child(list);

        panel = panel.child(
            gpui::div()
                .flex()
                .items_center()
                .w_full()
                .px_5()
                .py_2()
                .border_t_1()
                .border_color(rgb(border_soft()))
                .child(
                    gpui::div()
                        .text_xs()
                        .text_color(rgb(text_faint()))
                        .child("Tip: choose a folder to pin its saves in the editor sidebar for quick switching."),
                ),
        );

        Some((backdrop, panel))
    }

}

include!("save_modal_parts/save_browser_list.rs");
