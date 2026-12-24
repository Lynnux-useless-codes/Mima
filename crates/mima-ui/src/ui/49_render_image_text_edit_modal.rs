impl AppState {
    fn render_image_text_edit_modal(
        &mut self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> Option<(gpui::Stateful<gpui::Div>, gpui::Stateful<gpui::Div>)> {
        let (source, source_edit, translation, translation_edit, active_field, focus, focused) = {
            let draft = self.image_text_edit.as_ref()?;
            (
                draft.source.clone(),
                draft.source_edit.clone(),
                draft.translation.clone(),
                draft.translation_edit.clone(),
                draft.active_field,
                draft.focus.clone(),
                draft.focus.is_focused(&*w),
            )
        };
        let index = self.image_text_edit.as_ref().map(|d| d.index)?;
        let win_w: f32 = w.bounds().size.width.into();
        let win_h: f32 = w.bounds().size.height.into();
        let panel_w = 560.0_f32.min(win_w - 48.0);
        let left = (win_w - panel_w) / 2.0;
        let top = 80.0_f32.max((win_h - 360.0) / 2.0);

        let backdrop = gpui::div()
            .id("image-text-edit-backdrop")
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
                    state.image_text_edit = None;
                    cx.notify();
                }),
            );

        let source_field = image_text_edit_field(
            "image-text-edit-source",
            &source,
            &source_edit,
            focused,
            active_field == 0,
            "Text detected in the image",
            0,
            &focus,
            cx,
        );
        let translation_field = image_text_edit_field(
            "image-text-edit-translation",
            &translation,
            &translation_edit,
            focused,
            active_field == 1,
            "Translation (leave empty to clear)",
            1,
            &focus,
            cx,
        );

        let panel = gpui::div()
            .id("image-text-edit-modal")
            .occlude()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(panel_w))
            .flex()
            .flex_col()
            .gap_3()
            .p_5()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .track_focus(&focus)
            .on_key_down(cx.listener(
                |state: &mut Self, ev: &gpui::KeyDownEvent, _w, cx| {
                    if ev.keystroke.key == "tab" {
                        if let Some(draft) = state.image_text_edit.as_mut() {
                            draft.active_field = 1 - draft.active_field;
                        }
                        cx.notify();
                        return;
                    }
                    let action = {
                        let Some(draft) = state.image_text_edit.as_mut() else {
                            return;
                        };
                        let field = draft.active_field;
                        let (text, edit) = if field == 0 {
                            (&mut draft.source, &mut draft.source_edit)
                        } else {
                            (&mut draft.translation, &mut draft.translation_edit)
                        };
                        line_edit_key(text, edit, ev, LineEditMode::Any, cx)
                    };
                    match action {
                        LineEditAction::Submitted => state.commit_image_text_edit(cx),
                        LineEditAction::Cancelled => {
                            state.image_text_edit = None;
                            cx.notify();
                        }
                        LineEditAction::Edited | LineEditAction::None => cx.notify(),
                    }
                },
            ))
            .on_mouse_down(
                gpui::MouseButton::Left,
                |_ev: &gpui::MouseDownEvent, _w, _cx| {},
            )
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_primary()))
                            .child("Edit image text"),
                    )
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child(format!(
                                "Region {} · Enter saves · Esc cancels · Tab switches field",
                                index + 1
                            )),
                    ),
            )
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Detected text"),
                    )
                    .child(source_field),
            )
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Translation"),
                    )
                    .child(translation_field),
            )
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .child(
                        gpui::div()
                            .id("image-text-edit-cancel")
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(surface_alt()))
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_secondary()))
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev, _w, cx| {
                                    state.image_text_edit = None;
                                    cx.notify();
                                },
                            ))
                            .child("Cancel"),
                    )
                    .child(
                        gpui::div()
                            .id("image-text-edit-save")
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(cta()))
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(cta_text()))
                            .hover(|s| s.bg(rgb(cta_hover())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev, _w, cx| {
                                    state.commit_image_text_edit(cx);
                                },
                            ))
                            .child("Save"),
                    ),
            );
        Some((backdrop, panel))
    }

}
