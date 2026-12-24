impl AppState {
    /// Render the value editor cell for one Save Editor row (bool toggle or
    /// inline text/number input).
    fn render_save_editor_value_cell(
        &self,
        idx: usize,
        kind: mima_core::SaveKind,
        w: &gpui::Window,
        weak: &gpui::WeakEntity<Self>,
    ) -> gpui::AnyElement {
        let row = &self.save_rows[idx];
        let weak = weak.clone();
        let value_cell: gpui::AnyElement = match kind {
            mima_core::SaveKind::Bool => {
                let weak_click = weak.clone();
                gpui::div()
                    .w(px(300.))
                    .flex()
                    .justify_start()
                    .child(
                        gpui::div()
                            .id(("save-bool", idx))
                            .min_w(px(86.))
                            .flex()
                            .justify_center()
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .bg(if row.bool_value {
                                rgb(accent())
                            } else {
                                rgb(surface_alt())
                            })
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(if row.bool_value {
                                rgb(0xFFFFFF)
                            } else {
                                rgb(text_secondary())
                            })
                            .hover(|s| s.opacity(0.85))
                            .on_click(move |_ev: &gpui::ClickEvent,
                                           _w: &mut gpui::Window,
                                           cx: &mut App| {
                                let _ = weak_click.update(
                                    cx,
                                    |state: &mut AppState, cx| {
                                        if let Some(r) =
                                            state.save_rows.get_mut(idx)
                                        {
                                            r.bool_value = !r.bool_value;
                                            r.dirty = true;
                                        }
                                        cx.notify();
                                    },
                                );
                            })
                            .child(if row.bool_value {
                                "true"
                            } else {
                                "false"
                            }),
                    )
                    .into_any_element()
            }
            _ => {
                let focused = row.focus.is_focused(w);
                let placeholder = if kind == mima_core::SaveKind::Str {
                    "(empty)"
                } else {
                    ""
                };
                let weak_md = weak.clone();
                let weak_mm = weak.clone();
                let weak_mu = weak.clone();
                let weak_key = weak.clone();
                let mut input = gpui::div()
                    .id(("save-input", idx))
                    .flex()
                    .items_center()
                    .w_full()
                    .min_w_0()
                    .px_3()
                    .py_1()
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
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        move |ev: &gpui::MouseDownEvent,
                              w: &mut gpui::Window,
                              cx: &mut App| {
                            let _ = weak_md.update(
                                cx,
                                |state: &mut AppState, cx| {
                                    if let Some(r) =
                                        state.save_rows.get_mut(idx)
                                    {
                                        let index = line_edit_index_at_pos(
                                            w,
                                            &r.text,
                                            &r.edit,
                                            ev.position,
                                            14.0,
                                        );
                                        line_edit_begin_click(
                                            &mut r.edit,
                                            index,
                                            ev.modifiers.shift,
                                        );
                                        r.focus.focus(w);
                                    }
                                    cx.notify();
                                },
                            );
                        },
                    )
                    .on_mouse_move(
                        move |ev: &gpui::MouseMoveEvent,
                              w: &mut gpui::Window,
                              cx: &mut App| {
                            let _ = weak_mm.update(
                                cx,
                                |state: &mut AppState, cx| {
                                    if let Some(r) =
                                        state.save_rows.get_mut(idx)
                                    {
                                        if r.edit.dragging {
                                            if ev.pressed_button
                                                == Some(
                                                    gpui::MouseButton::Left,
                                                )
                                            {
                                                let index =
                                                    line_edit_index_at_pos(
                                                        w,
                                                        &r.text,
                                                        &r.edit,
                                                        ev.position,
                                                        14.0,
                                                    );
                                                r.edit.cursor = index;
                                            } else {
                                                line_edit_end_drag(
                                                    &mut r.edit,
                                                );
                                            }
                                            cx.notify();
                                        }
                                    }
                                },
                            );
                        },
                    )
                    .on_mouse_up(
                        gpui::MouseButton::Left,
                        move |_ev: &gpui::MouseUpEvent,
                              _w: &mut gpui::Window,
                              cx: &mut App| {
                            let _ = weak_mu.update(
                                cx,
                                |state: &mut AppState, cx| {
                                    if let Some(r) =
                                        state.save_rows.get_mut(idx)
                                    {
                                        if r.edit.dragging {
                                            line_edit_end_drag(&mut r.edit);
                                            cx.notify();
                                        }
                                    }
                                },
                            );
                        },
                    )
                    .on_key_down(
                        move |ev: &gpui::KeyDownEvent,
                              _w: &mut gpui::Window,
                              cx: &mut App| {
                            let _ = weak_key.update(
                                cx,
                                |state: &mut AppState, cx| {
                                    if state.save_browser.is_some()
                                        || state.pending_save_load.is_some()
                                        || state.save_field_modal.is_some()
                                        || state.save_fields_modal.is_some()
                                        || state.save_note_edit.is_some()
                                        || state.save_add_modal.is_some()
                                        || state.menu.is_some()
                                    {
                                        return;
                                    }
                                    let mut wants_save = false;
                                    let mut cancelled = false;
                                    let mut changed = false;
                                    if let Some(row) =
                                        state.save_rows.get_mut(idx)
                                    {
                                        let mode = match kind {
                                            mima_core::SaveKind::Int => {
                                                LineEditMode::Int
                                            }
                                            mima_core::SaveKind::Float => {
                                                LineEditMode::Float
                                            }
                                            mima_core::SaveKind::Str => {
                                                LineEditMode::Str
                                            }
                                            mima_core::SaveKind::Bool => {
                                                LineEditMode::Any
                                            }
                                        };
                                        match line_edit_key(
                                            &mut row.text,
                                            &mut row.edit,
                                            ev,
                                            mode,
                                            cx,
                                        ) {
                                            LineEditAction::Submitted => {
                                                wants_save = true
                                            }
                                            LineEditAction::Cancelled => {
                                                cancelled = true
                                            }
                                            LineEditAction::Edited => {
                                                changed = true
                                            }
                                            LineEditAction::None => {}
                                        }
                                    }
                                    if cancelled {
                                        let restored = state
                                            .save_loaded
                                            .as_ref()
                                            .map(|loaded| {
                                                let row =
                                                    &state.save_rows[idx];
                                                mima_core::save_entry_text(
                                                    &loaded.root,
                                                    &row.entry,
                                                )
                                            });
                                        if let Some(row) =
                                            state.save_rows.get_mut(idx)
                                        {
                                            if let Some(text) = restored {
                                                row.edit.reset(&text);
                                                row.text = text;
                                            }
                                            row.dirty = false;
                                        }
                                    } else if changed {
                                        let original = state
                                            .save_loaded
                                            .as_ref()
                                            .map(|loaded| {
                                                let row =
                                                    &state.save_rows[idx];
                                                mima_core::save_entry_text(
                                                    &loaded.root,
                                                    &row.entry,
                                                )
                                            });
                                        if let Some(row) =
                                            state.save_rows.get_mut(idx)
                                        {
                                            row.dirty = original
                                                .as_deref()
                                                != Some(row.text.as_str());
                                        }
                                    }
                                    if wants_save {
                                        state.save_save_edits(cx);
                                    }
                                    cx.notify();
                                },
                            );
                        },
                    )
                    .child(line_edit_canvas(
                        &row.text,
                        &row.edit,
                        focused,
                        placeholder,
                        14.0,
                        20.0,
                        rgb(text_primary()),
                    ));
                input = input.track_focus(&row.focus);
                gpui::div()
                    .w(px(300.))
                    .child(input)
                    .into_any_element()
            }
        };
        value_cell
    }
}
