impl AppState {
    /// Confirm before switching away from a save with unsaved edits.
    fn render_save_switch_modal(
        &mut self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> Option<(gpui::Stateful<gpui::Div>, gpui::Stateful<gpui::Div>)> {
        let target = self.pending_save_load.clone()?;
        let current_name = self
            .save_path
            .as_deref()
            .and_then(|p| std::path::Path::new(p).file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "current save".to_string());
        let target_name = std::path::Path::new(&target)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| target.clone());
        let row_dirty = self.save_rows.iter().filter(|r| r.dirty).count();
        let dirty_count = if row_dirty == 0 && self.save_tree_dirty {
            1
        } else {
            row_dirty
        };
        let win_w: f32 = w.bounds().size.width.into();
        let win_h: f32 = w.bounds().size.height.into();
        let panel_w = 540.0_f32.min(win_w - 48.0);
        let panel_h = 230.0_f32;
        let left = (win_w - panel_w) / 2.0;
        let top = 40.0_f32.max((win_h - panel_h) / 2.0);

        let backdrop = gpui::div()
            .id("save-switch-backdrop")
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
                    state.pending_save_load = None;
                    cx.notify();
                }),
            );

        let panel = gpui::div()
            .id("save-switch-modal")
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
                        gpui::img("assets/svgs/floppy-pencil.svg@28")
                            .w(px(28.))
                            .h(px(28.))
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
                                    .text_lg()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(text_primary()))
                                    .child("Unsaved changes"),
                            )
                            .child(
                                gpui::div()
                                    .w_full()
                                    .truncate()
                                    .text_xs()
                                    .text_color(rgb(text_faint()))
                                    .child(format!("{current_name} → {target_name}")),
                            ),
                    ),
            )
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .px_5()
                    .py_4()
                    .text_sm()
                    .text_color(rgb(text_secondary()))
                    .child(format!(
                        "{current_name} has {dirty_count} unsaved change{}. Save before switching to {target_name}?",
                        if dirty_count == 1 { "" } else { "s" }
                    )),
            )
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .w_full()
                    .px_5()
                    .py_3()
                    .border_t_1()
                    .border_color(rgb(border_soft()))
                    .child(
                        gpui::div()
                            .id("save-switch-cancel")
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_secondary()))
                            .hover(|s| s.bg(rgb(surface_alt())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev, _w, cx| {
                                    state.pending_save_load = None;
                                    cx.notify();
                                },
                            ))
                            .child("Cancel"),
                    )
                    .child(
                        gpui::div()
                            .id("save-switch-discard")
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(red()))
                            .hover(|s| s.bg(rgb(surface_alt())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev, _w, cx| {
                                    if let Some(path) = state.pending_save_load.take() {
                                        state.load_save_async(PathBuf::from(path), cx);
                                    }
                                    cx.notify();
                                },
                            ))
                            .child("Discard & switch"),
                    )
                    .child(
                        gpui::div()
                            .id("save-switch-save")
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(accent()))
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(0xFFFFFF))
                            .hover(|s| s.opacity(0.9))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev, _w, cx| {
                                    if let Some(path) = state.pending_save_load.take() {
                                        state.save_save_edits(cx);
                                        if !state.save_tree_dirty
                                            && !state.save_rows.iter().any(|r| r.dirty)
                                        {
                                            state.load_save_async(PathBuf::from(path), cx);
                                        }
                                    }
                                    cx.notify();
                                },
                            ))
                            .child("Save & switch"),
                    ),
            );
        Some((backdrop, panel))
    }

}
