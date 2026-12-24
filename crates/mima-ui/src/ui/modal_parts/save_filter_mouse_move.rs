/// Handles drag/cursor updates for a save filter field on mouse move.
fn save_filter_handle_mouse_move(
    state: &mut AppState,
    ev: &gpui::MouseMoveEvent,
    w: &mut gpui::Window,
    field: SaveFilterField,
) -> bool {
    if save_filter_blocked(state, field) && field != SaveFilterField::Note {
        return false;
    }
    let pos = ev.position;
    let pressed = ev.pressed_button == Some(gpui::MouseButton::Left);
    let mut moved = false;
    match field {
        SaveFilterField::Name => {
            if state.save_filter_edit.dragging {
                if pressed {
                    let idx = line_edit_index_at_pos(
                        w,
                        &state.save_filter,
                        &state.save_filter_edit,
                        pos,
                        14.0,
                    );
                    state.save_filter_edit.cursor = idx;
                } else {
                    line_edit_end_drag(&mut state.save_filter_edit);
                }
                moved = true;
            }
        }
        SaveFilterField::Value => {
            if state.save_value_filter_edit.dragging {
                if pressed {
                    let idx = line_edit_index_at_pos(
                        w,
                        &state.save_value_filter,
                        &state.save_value_filter_edit,
                        pos,
                        14.0,
                    );
                    state.save_value_filter_edit.cursor = idx;
                } else {
                    line_edit_end_drag(&mut state.save_value_filter_edit);
                }
                moved = true;
            }
        }
        SaveFilterField::Browser => {
            if let Some(browser) = state.save_browser.as_mut() {
                if browser.filter_edit.dragging {
                    if pressed {
                        let idx = line_edit_index_at_pos(
                            w,
                            &browser.filter,
                            &browser.filter_edit,
                            pos,
                            14.0,
                        );
                        browser.filter_edit.cursor = idx;
                    } else {
                        line_edit_end_drag(&mut browser.filter_edit);
                    }
                    moved = true;
                }
            }
        }
        SaveFilterField::Path => {
            if let Some(browser) = state.save_browser.as_mut() {
                if browser.path_edit.dragging {
                    if pressed {
                        let idx = line_edit_index_at_pos(
                            w,
                            &browser.path_input,
                            &browser.path_edit,
                            pos,
                            14.0,
                        );
                        browser.path_edit.cursor = idx;
                    } else {
                        line_edit_end_drag(&mut browser.path_edit);
                    }
                    moved = true;
                }
            }
        }
        SaveFilterField::Note => {
            if let Some(note) = state.save_note_edit.as_mut() {
                if note.edit.dragging {
                    if pressed {
                        let idx = line_edit_index_at_pos(
                            w,
                            &note.text,
                            &note.edit,
                            pos,
                            14.0,
                        );
                        note.edit.cursor = idx;
                    } else {
                        line_edit_end_drag(&mut note.edit);
                    }
                    moved = true;
                }
            }
        }
        SaveFilterField::AddKey => {
            if let Some(modal) = state.save_add_modal.as_mut() {
                if modal.field_key_edit.dragging {
                    if pressed {
                        let idx = line_edit_index_at_pos(
                            w,
                            &modal.field_key,
                            &modal.field_key_edit,
                            pos,
                            14.0,
                        );
                        modal.field_key_edit.cursor = idx;
                    } else {
                        line_edit_end_drag(&mut modal.field_key_edit);
                    }
                    moved = true;
                }
            }
        }
    }
    moved
}
