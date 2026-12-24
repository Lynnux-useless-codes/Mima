impl AppState {
    fn render_new_project_name_input(
        &self,
        cx: &mut gpui::Context<Self>,
        name: &str,
        edit: &LineEditState,
        focus: &gpui::FocusHandle,
        focused: bool,
    ) -> gpui::Stateful<gpui::Div> {
        let focus_click = focus.clone();
        let focus_track = focus.clone();
        gpui::div()
            .id("new-project-name")
            .flex()
            .items_center()
            .w_full()
            .px_3()
            .py_2()
            .rounded_md()
            .bg(rgb(surface_alt()))
            .border_1()
            .border_color(if focused {
                rgb(accent())
            } else {
                rgb(border())
            })
            .text_sm()
            .overflow_hidden()
            .track_focus(&focus_track)
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(
                    move |state: &mut Self,
                          ev: &gpui::MouseDownEvent,
                          w: &mut gpui::Window,
                          cx| {
                        focus_click.focus(w);
                        let idx = {
                            let Some(draft) = state.new_project_dialog.as_ref() else {
                                return;
                            };
                            line_edit_index_at_pos(
                                w,
                                &draft.name,
                                &draft.name_edit,
                                ev.position,
                                14.0,
                            )
                        };
                        let Some(draft) = state.new_project_dialog.as_mut() else {
                            return;
                        };
                        line_edit_begin_click(&mut draft.name_edit, idx, ev.modifiers.shift);
                        cx.notify();
                    },
                ),
            )
            .on_mouse_move(
                cx.listener(move |state: &mut Self, ev: &gpui::MouseMoveEvent, w, cx| {
                    let Some(draft) = state.new_project_dialog.as_ref() else {
                        return;
                    };
                    if !draft.name_edit.dragging {
                        return;
                    }
                    if ev.pressed_button == Some(gpui::MouseButton::Left) {
                        let idx = line_edit_index_at_pos(
                            w,
                            &draft.name,
                            &draft.name_edit,
                            ev.position,
                            14.0,
                        );
                        if let Some(draft) = state.new_project_dialog.as_mut() {
                            draft.name_edit.cursor = idx;
                        }
                    } else if let Some(draft) = state.new_project_dialog.as_mut() {
                        line_edit_end_drag(&mut draft.name_edit);
                    }
                    cx.notify();
                }),
            )
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(move |state: &mut Self, _ev, _w, cx| {
                    if let Some(draft) = state.new_project_dialog.as_mut() {
                        if draft.name_edit.dragging {
                            line_edit_end_drag(&mut draft.name_edit);
                            cx.notify();
                        }
                    }
                }),
            )
            .on_key_down(cx.listener(
                move |state: &mut Self, ev: &gpui::KeyDownEvent, _w, cx| {
                    let action = {
                        let Some(draft) = state.new_project_dialog.as_mut() else {
                            return;
                        };
                        line_edit_key(
                            &mut draft.name,
                            &mut draft.name_edit,
                            ev,
                            LineEditMode::Any,
                            cx,
                        )
                    };
                    match action {
                        LineEditAction::Submitted => state.create_new_project(cx),
                        LineEditAction::Cancelled => {
                            state.new_project_dialog = None;
                            cx.notify();
                        }
                        LineEditAction::Edited | LineEditAction::None => cx.notify(),
                    }
                },
            ))
            .child(line_edit_canvas(
                name,
                edit,
                focused,
                "Project name",
                14.0,
                20.0,
                rgb(text_primary()),
            ))
    }
}
