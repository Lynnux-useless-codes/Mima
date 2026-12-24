impl AppState {
    /// Add-array-item / add-object-field dialog with inference from siblings.
    fn render_save_add_modal(
        &mut self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> Option<(gpui::Stateful<gpui::Div>, gpui::Stateful<gpui::Div>)> {
        let (
            scope,
            is_array,
            template,
            suggestions,
            field_key,
            field_key_edit,
            field_key_focus,
            selected_kind,
            error,
        ) = {
            let modal = self.save_add_modal.as_ref()?;
            (
                modal.scope.clone(),
                modal.is_array,
                modal.template.clone(),
                modal.suggestions.clone(),
                modal.field_key.clone(),
                modal.field_key_edit.clone(),
                modal.field_key_focus.clone(),
                modal.selected_kind,
                modal.error.clone(),
            )
        };
        let win_w: f32 = w.bounds().size.width.into();
        let win_h: f32 = w.bounds().size.height.into();
        let panel_w = 640.0_f32.min(win_w - 48.0);
        let panel_h = 600.0_f32.min(win_h - 80.0);
        let left = (win_w - panel_w) / 2.0;
        let top = 40.0_f32.max((win_h - panel_h) / 2.0);
        let scope_label = if scope.is_empty() {
            "root".to_string()
        } else {
            save_path_display(&scope)
        };

        let backdrop = gpui::div()
            .id("save-add-backdrop")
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
                    state.save_add_modal = None;
                    cx.notify();
                }),
            );

        let mut panel = gpui::div()
            .id("save-add-modal")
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
                            .gap(px(2.))
                            .flex_1()
                            .min_w_0()
                            .child(
                                gpui::div()
                                    .text_lg()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(text_primary()))
                                    .child(if is_array {
                                        "Add array item"
                                    } else {
                                        "Add field"
                                    }),
                            )
                            .child(
                                gpui::div()
                                    .w_full()
                                    .truncate()
                                    .text_xs()
                                    .text_color(rgb(accent()))
                                    .cjk_font_for(&scope_label)
                                    .child(scope_label),
                            ),
                    )
                    .child(
                        gpui::div()
                            .id("save-add-close-x")
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .hover(|s| s.bg(rgb(surface_alt())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev, _w, cx| {
                                    state.save_add_modal = None;
                                    cx.notify();
                                },
                            ))
                            .child("Close"),
                    ),
            );

        let mut body = gpui::div()
            .id("save-add-body")
            .flex()
            .flex_col()
            .gap_3()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .px_5()
            .py_4();

        if is_array {
            body = self.save_add_array_section(body, template.as_ref(), selected_kind, cx);
        } else {
            if !suggestions.is_empty() {
                body = body.child(
                    gpui::div()
                        .text_xs()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(text_faint()))
                        .child("FIELDS FOUND IN OTHER OBJECTS IN THIS NEST"),
                );
                let mut list = gpui::div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .bg(rgb(surface_alt()))
                    .border_1()
                    .border_color(rgb(border()))
                    .rounded_md()
                    .overflow_hidden();
                for s in &suggestions {
                    let mut line = format!(
                        "{} · in {}/{} objects",
                        s.summary, s.occurrences, s.total
                    );
                    if s.unique {
                        line.push_str(" · unique — edit after adding");
                    }
                    let field_key = s.key.clone();
                    let field_value = s.value.clone();
                    list = list.child(
                        gpui::div()
                            .id(gpui::SharedString::new(format!(
                                "save-add-suggestion:{}",
                                s.key
                            )))
                            .flex()
                            .items_center()
                            .gap_2()
                            .w_full()
                            .min_w_0()
                            .h(px(42.))
                            .px_3()
                            .border_b_1()
                            .border_color(rgb(border_soft()))
                            .cursor_pointer()
                            .hover(|st| st.bg(rgb(surface())))
                            .on_click(cx.listener(
                                move |state: &mut Self, _ev, _w, cx| {
                                    state.add_object_field_value(
                                        field_key.clone(),
                                        field_value.clone(),
                                        cx,
                                    );
                                },
                            ))
                            .child(save_row_key_canvas(
                                &s.key,
                                &line,
                                rgb(if s.unique { yellow() } else { text_faint() }),
                            ))
                            .child(
                                gpui::div()
                                    .flex_shrink_0()
                                    .px_2()
                                    .py_1()
                                    .rounded_sm()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(rgb(accent()))
                                    .child("+ Add"),
                            ),
                    );
                }
                body = body.child(list).child(
                    gpui::div()
                        .text_xs()
                        .text_color(rgb(text_faint()))
                        .child("Click a suggested field to add it with the inferred default."),
                );
            }
            body = body
                .child(
                    gpui::div()
                        .text_xs()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(text_faint()))
                        .child("ADD CUSTOM FIELD"),
                )
                .child(
                    gpui::div()
                        .flex()
                        .w_full()
                        .child(save_filter_input(
                            "save-add-field-key",
                            &field_key,
                            &field_key_edit,
                            "Field name, e.g. rankSlot",
                            &field_key_focus,
                            field_key_focus.is_focused(w),
                            SaveFilterField::AddKey,
                            cx,
                        )),
                )
                .child(type_chips_row(selected_kind, cx))
                .child(
                    gpui::div()
                        .text_xs()
                        .text_color(rgb(text_faint()))
                        .child(format!(
                            "Default: {}",
                            inferred_summary_for_value(&selected_kind.default_value())
                        )),
                );
        }
        if let Some(err) = &error {
            body = body.child(
                gpui::div()
                    .text_xs()
                    .text_color(rgb(red()))
                    .child(err.clone()),
            );
        }
        panel = panel.child(body);

        let can_primary = is_array || !field_key.trim().is_empty();
        panel = panel.child(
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
                        .id("save-add-cancel")
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .text_sm()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(text_secondary()))
                        .hover(|s| s.bg(rgb(surface_alt())))
                        .on_click(cx.listener(
                            |state: &mut Self, _ev, _w, cx| {
                                state.save_add_modal = None;
                                cx.notify();
                            },
                        ))
                        .child("Cancel"),
                )
                .child(
                    gpui::div()
                        .id("save-add-confirm")
                        .px_4()
                        .py_2()
                        .rounded_md()
                        .bg(if can_primary {
                            rgb(accent())
                        } else {
                            rgb(surface_alt())
                        })
                        .text_sm()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(if can_primary {
                            rgb(0xFFFFFF)
                        } else {
                            rgb(text_faint())
                        })
                        .hover(move |s| if can_primary { s.opacity(0.9) } else { s })
                        .on_click(cx.listener(
                            move |state: &mut Self, _ev, _w, cx| {
                                if state.save_add_modal.is_none() {
                                    return;
                                }
                                if is_array {
                                    state.confirm_add_array_item(cx);
                                } else {
                                    state.confirm_add_object_field(cx);
                                }
                            },
                        ))
                        .child(if is_array {
                            "Add item"
                        } else {
                            "Add field"
                        }),
                ),
        );
        Some((backdrop, panel))
    }

}

include!("save_modal_parts/save_add_array_section.rs");
