impl AppState {
    fn render_project_settings_name_input(
        &self,
        cx: &mut gpui::Context<Self>,
        name: &str,
        edit: &LineEditState,
        name_focus: Option<gpui::FocusHandle>,
        name_focused: bool,
    ) -> gpui::Stateful<gpui::Div> {
        let focus_click = name_focus.clone();
        let mut name_input = gpui::div()
            .id("project-settings-name")
            .flex()
            .items_center()
            .w_full()
            .px_3()
            .py_2()
            .rounded_md()
            .bg(rgb(surface_alt()))
            .border_1()
            .border_color(if name_focused {
                rgb(accent())
            } else {
                rgb(border())
            })
            .text_sm()
            .overflow_hidden()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(
                    move |state: &mut Self,
                          ev: &gpui::MouseDownEvent,
                          w: &mut gpui::Window,
                          cx| {
                        if let Some(handle) = focus_click.clone() {
                            handle.focus(w);
                        } else if let Some(draft) = state.project_settings.as_mut() {
                            let handle = cx.focus_handle();
                            handle.focus(w);
                            draft.name_focus = Some(handle);
                        }
                        let idx = {
                            let Some(draft) = state.project_settings.as_ref() else {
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
                        let Some(draft) = state.project_settings.as_mut() else {
                            return;
                        };
                        line_edit_begin_click(&mut draft.name_edit, idx, ev.modifiers.shift);
                        cx.notify();
                    },
                ),
            )
            .on_mouse_move(
                cx.listener(move |state: &mut Self, ev: &gpui::MouseMoveEvent, w, cx| {
                    let Some(draft) = state.project_settings.as_ref() else {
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
                        if let Some(draft) = state.project_settings.as_mut() {
                            draft.name_edit.cursor = idx;
                        }
                    } else if let Some(draft) = state.project_settings.as_mut() {
                        line_edit_end_drag(&mut draft.name_edit);
                    }
                    cx.notify();
                }),
            )
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(move |state: &mut Self, _ev, _w, cx| {
                    if let Some(draft) = state.project_settings.as_mut() {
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
                        let Some(draft) = state.project_settings.as_mut() else {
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
                        LineEditAction::Submitted => state.save_project_settings(cx),
                        LineEditAction::Cancelled => {
                            state.project_settings = None;
                            cx.notify();
                        }
                        LineEditAction::Edited | LineEditAction::None => cx.notify(),
                    }
                },
            ))
            .child(line_edit_canvas(
                name,
                edit,
                name_focused,
                "Project name",
                14.0,
                20.0,
                rgb(text_primary()),
            ));
        if let Some(handle) = &name_focus {
            name_input = name_input.track_focus(handle);
        }
        name_input
    }
}
