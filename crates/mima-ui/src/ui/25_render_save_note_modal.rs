impl AppState {
    /// Note editor modal for one field template.
    fn render_save_note_modal(
        &mut self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> Option<(gpui::Stateful<gpui::Div>, gpui::Stateful<gpui::Div>)> {
        let (key, text, edit, focus) = {
            let note = self.save_note_edit.as_ref()?;
            (
                note.key.clone(),
                note.text.clone(),
                note.edit.clone(),
                note.focus.clone(),
            )
        };
        let win_w: f32 = w.bounds().size.width.into();
        let win_h: f32 = w.bounds().size.height.into();
        let panel_w = 580.0_f32.min(win_w - 48.0);
        let panel_h = 270.0_f32;
        let left = (win_w - panel_w) / 2.0;
        let top = 40.0_f32.max((win_h - panel_h) / 2.0);

        let backdrop = gpui::div()
            .id("save-note-backdrop")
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
                    state.save_note_edit = None;
                    cx.notify();
                }),
            );

        let key_label = key.clone();
        let panel = gpui::div()
            .id("save-note-modal")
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
                        gpui::img("assets/svgs/floppy-pencil.svg@26")
                            .w(px(26.))
                            .h(px(26.))
                            .flex_shrink_0(),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .flex_1()
                            .min_w_0()
                            .child(
                                gpui::div()
                                    .text_lg()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(text_primary()))
                                    .child("Field note"),
                            )
                            .child(
                                gpui::div()
                                    .w_full()
                                    .truncate()
                                    .text_xs()
                                    .text_color(rgb(accent()))
                                    .cjk_font_for(&key_label)
                                    .child(key_label),
                            ),
                    ),
            )
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .px_5()
                    .py_4()
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_secondary()))
                            .child("Notes are authoritative. The AI will treat this as fact when explaining this field. Leave empty to remove the note."),
                    )
                    .child(
                        gpui::div().flex().w_full().child(save_filter_input(
                            "save-note-input",
                            &text,
                            &edit,
                            "e.g. gold means gold ore, not currency",
                            &focus,
                            focus.is_focused(w),
                            SaveFilterField::Note,
                            cx,
                        )),
                    ),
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
                            .id("save-note-cancel")
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_secondary()))
                            .hover(|s| s.bg(rgb(surface_alt())))
                            .on_click(cx.listener(|state: &mut Self, _ev, _w, cx| {
                                state.save_note_edit = None;
                                cx.notify();
                            }))
                            .child("Cancel"),
                    )
                    .child(
                        gpui::div()
                            .id("save-note-save")
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(accent()))
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(0xFFFFFF))
                            .hover(|s| s.opacity(0.9))
                            .on_click(cx.listener(|state: &mut Self, _ev, _w, cx| {
                                state.commit_save_note_edit(cx);
                            }))
                            .child("Save note"),
                    ),
            );
        Some((backdrop, panel))
    }

}
