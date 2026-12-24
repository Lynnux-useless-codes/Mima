/// A search field in the Save Editor filter bar or save chooser modal.
fn save_filter_input(
    id: &'static str,
    value: &str,
    edit: &LineEditState,
    placeholder: &str,
    focus: &gpui::FocusHandle,
    focused: bool,
    field: SaveFilterField,
    cx: &mut gpui::Context<AppState>,
) -> gpui::Stateful<gpui::Div> {
    let focus_click = focus.clone();
    gpui::div()
        .id(id)
        .flex()
        .items_center()
        .flex_1()
        .min_w_0()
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
        .track_focus(focus)
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(
                move |state: &mut AppState,
                      ev: &gpui::MouseDownEvent,
                      w: &mut gpui::Window,
                      cx| {
                    if save_filter_blocked(state, field) {
                        return;
                    }
                    focus_click.focus(w);
                    let shift = ev.modifiers.shift;
                    let pos = ev.position;
                    match field {
                        SaveFilterField::Name => {
                            let idx = line_edit_index_at_pos(
                                w,
                                &state.save_filter,
                                &state.save_filter_edit,
                                pos,
                                14.0,
                            );
                            line_edit_begin_click(&mut state.save_filter_edit, idx, shift);
                        }
                        SaveFilterField::Value => {
                            let idx = line_edit_index_at_pos(
                                w,
                                &state.save_value_filter,
                                &state.save_value_filter_edit,
                                pos,
                                14.0,
                            );
                            line_edit_begin_click(
                                &mut state.save_value_filter_edit,
                                idx,
                                shift,
                            );
                        }
                        SaveFilterField::Browser => {
                            if let Some(browser) = state.save_browser.as_mut() {
                                let idx = line_edit_index_at_pos(
                                    w,
                                    &browser.filter,
                                    &browser.filter_edit,
                                    pos,
                                    14.0,
                                );
                                line_edit_begin_click(&mut browser.filter_edit, idx, shift);
                            }
                        }
                        SaveFilterField::Path => {
                            if let Some(browser) = state.save_browser.as_mut() {
                                let idx = line_edit_index_at_pos(
                                    w,
                                    &browser.path_input,
                                    &browser.path_edit,
                                    pos,
                                    14.0,
                                );
                                line_edit_begin_click(&mut browser.path_edit, idx, shift);
                            }
                        }
                        SaveFilterField::Note => {
                            if let Some(note) = state.save_note_edit.as_mut() {
                                let idx = line_edit_index_at_pos(
                                    w,
                                    &note.text,
                                    &note.edit,
                                    pos,
                                    14.0,
                                );
                                line_edit_begin_click(&mut note.edit, idx, shift);
                            }
                        }
                        SaveFilterField::AddKey => {
                            if let Some(modal) = state.save_add_modal.as_mut() {
                                let idx = line_edit_index_at_pos(
                                    w,
                                    &modal.field_key,
                                    &modal.field_key_edit,
                                    pos,
                                    14.0,
                                );
                                line_edit_begin_click(
                                    &mut modal.field_key_edit,
                                    idx,
                                    shift,
                                );
                            }
                        }
                    }
                    cx.notify();
                },
            ),
        )
        .on_mouse_move(cx.listener(
            move |state: &mut AppState, ev: &gpui::MouseMoveEvent, w, cx| {
                if save_filter_handle_mouse_move(state, ev, w, field) {
                    cx.notify();
                }
            },
        ))
        .on_mouse_up(
            gpui::MouseButton::Left,
            cx.listener(move |state: &mut AppState, _ev, _w, cx| {
                let edit = match field {
                    SaveFilterField::Name => Some(&mut state.save_filter_edit),
                    SaveFilterField::Value => Some(&mut state.save_value_filter_edit),
                    SaveFilterField::Browser => state
                        .save_browser
                        .as_mut()
                        .map(|b| &mut b.filter_edit),
                    SaveFilterField::Path => {
                        state.save_browser.as_mut().map(|b| &mut b.path_edit)
                    }
                    SaveFilterField::Note => {
                        state.save_note_edit.as_mut().map(|n| &mut n.edit)
                    }
                    SaveFilterField::AddKey => state
                        .save_add_modal
                        .as_mut()
                        .map(|m| &mut m.field_key_edit),
                };
                if let Some(edit) = edit {
                    if edit.dragging {
                        line_edit_end_drag(edit);
                        cx.notify();
                    }
                }
            }),
        )
        .on_key_down(cx.listener(
            move |state: &mut AppState, ev: &gpui::KeyDownEvent, _w, cx| {
                if save_filter_blocked(state, field) {
                    return;
                }
                let action = {
                    let (target, edit) = match field {
                        SaveFilterField::Name => {
                            (&mut state.save_filter, &mut state.save_filter_edit)
                        }
                        SaveFilterField::Value => (
                            &mut state.save_value_filter,
                            &mut state.save_value_filter_edit,
                        ),
                        SaveFilterField::Browser => {
                            let Some(browser) = state.save_browser.as_mut() else {
                                return;
                            };
                            (&mut browser.filter, &mut browser.filter_edit)
                        }
                        SaveFilterField::Path => {
                            let Some(browser) = state.save_browser.as_mut() else {
                                return;
                            };
                            (&mut browser.path_input, &mut browser.path_edit)
                        }
                        SaveFilterField::Note => {
                            let Some(note) = state.save_note_edit.as_mut() else {
                                return;
                            };
                            (&mut note.text, &mut note.edit)
                        }
                        SaveFilterField::AddKey => {
                            let Some(modal) = state.save_add_modal.as_mut() else {
                                return;
                            };
                            (&mut modal.field_key, &mut modal.field_key_edit)
                        }
                    };
                    line_edit_key(target, edit, ev, LineEditMode::Any, cx)
                };
                match action {
                    LineEditAction::Submitted if field == SaveFilterField::Path => {
                        state.submit_save_path_input(cx);
                        return;
                    }
                    LineEditAction::Submitted if field == SaveFilterField::Note => {
                        state.commit_save_note_edit(cx);
                        return;
                    }
                    LineEditAction::Submitted if field == SaveFilterField::AddKey => {
                        state.confirm_add_object_field(cx);
                        return;
                    }
                    LineEditAction::Cancelled if field == SaveFilterField::Note => {
                        state.save_note_edit = None;
                        cx.notify();
                        return;
                    }
                    LineEditAction::Cancelled if field == SaveFilterField::AddKey => {
                        state.save_add_modal = None;
                        cx.notify();
                        return;
                    }
                    LineEditAction::Cancelled => {
                        let (target, edit) = match field {
                            SaveFilterField::Name => {
                                (&mut state.save_filter, &mut state.save_filter_edit)
                            }
                            SaveFilterField::Value => (
                                &mut state.save_value_filter,
                                &mut state.save_value_filter_edit,
                            ),
                            SaveFilterField::Browser => {
                                let Some(browser) = state.save_browser.as_mut() else {
                                    return;
                                };
                                (&mut browser.filter, &mut browser.filter_edit)
                            }
                            SaveFilterField::Path => {
                                let Some(browser) = state.save_browser.as_mut() else {
                                    return;
                                };
                                (&mut browser.path_input, &mut browser.path_edit)
                            }
                            SaveFilterField::Note | SaveFilterField::AddKey => {
                                unreachable!()
                            }
                        };
                        target.clear();
                        edit.reset("");
                        if matches!(field, SaveFilterField::Name | SaveFilterField::Value) {
                            state.save_scroll = gpui::UniformListScrollHandle::new();
                        }
                    }
                    LineEditAction::Edited
                        if matches!(field, SaveFilterField::Name | SaveFilterField::Value) =>
                    {
                        state.save_scroll = gpui::UniformListScrollHandle::new();
                    }
                    _ => {}
                }
                if field == SaveFilterField::AddKey
                    && action == LineEditAction::Edited
                {
                    if let Some(modal) = state.save_add_modal.as_mut() {
                        modal.error = None;
                    }
                }
                cx.notify();
            },
        ))
        .child(line_edit_canvas(
            value,
            edit,
            focused,
            placeholder,
            14.0,
            20.0,
            rgb(text_primary()),
        ))
}


include!("modal_parts/save_filter_mouse_move.rs");
