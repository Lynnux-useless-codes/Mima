/// Inline modal state for adding/editing a glossary entry and its character
/// metadata (gender, relations, note).
struct GlossaryEditState {
    index: Option<usize>,
    source: String,
    target: String,
    gender: String,
    relations: String,
    note: String,
    source_edit: LineEditState,
    target_edit: LineEditState,
    gender_edit: LineEditState,
    relations_edit: LineEditState,
    note_edit: LineEditState,
    active_field: usize,
    focus: gpui::FocusHandle,
}

impl GlossaryEditState {
    fn field(&self, idx: usize) -> (&str, &LineEditState) {
        match idx {
            0 => (&self.source, &self.source_edit),
            1 => (&self.target, &self.target_edit),
            2 => (&self.gender, &self.gender_edit),
            3 => (&self.relations, &self.relations_edit),
            _ => (&self.note, &self.note_edit),
        }
    }

    fn field_mut(&mut self, idx: usize) -> (&mut String, &mut LineEditState) {
        match idx {
            0 => (&mut self.source, &mut self.source_edit),
            1 => (&mut self.target, &mut self.target_edit),
            2 => (&mut self.gender, &mut self.gender_edit),
            3 => (&mut self.relations, &mut self.relations_edit),
            _ => (&mut self.note, &mut self.note_edit),
        }
    }
}

impl AppState {
    fn open_glossary_edit(
        &mut self,
        index: Option<usize>,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let entry = index
            .and_then(|i| self.glossary.entries.get(i).cloned())
            .unwrap_or_default();
        let source = entry.source;
        let target = entry.target;
        let gender = entry.gender.unwrap_or_default();
        let relations = entry.relations.join(", ");
        let note = entry.note.unwrap_or_default();
        let focus = cx.focus_handle();
        focus.focus(w);
        self.glossary_edit = Some(GlossaryEditState {
            index,
            source_edit: LineEditState::at_end(&source),
            target_edit: LineEditState::at_end(&target),
            gender_edit: LineEditState::at_end(&gender),
            relations_edit: LineEditState::at_end(&relations),
            note_edit: LineEditState::at_end(&note),
            source,
            target,
            gender,
            relations,
            note,
            active_field: 0,
            focus,
        });
        cx.notify();
    }

    fn commit_glossary_edit(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(draft) = self.glossary_edit.take() else {
            return;
        };
        let source = draft.source.trim().to_string();
        let target = draft.target.trim().to_string();
        if source.is_empty() || target.is_empty() {
            self.glossary_edit = Some(draft);
            self.toast(
                ToastKind::Error,
                "Glossary source and target cannot be empty",
                cx,
            );
            cx.notify();
            return;
        }
        let nonempty = |value: String| {
            let trimmed = value.trim().to_string();
            (!trimmed.is_empty()).then_some(trimmed)
        };
        let entry = mima_core::glossary::GlossaryEntry {
            source,
            target,
            gender: nonempty(draft.gender),
            relations: draft
                .relations
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            note: nonempty(draft.note),
        };
        let log_line = format!(
            "Glossary: {} → {}",
            entry.source.chars().take(24).collect::<String>(),
            entry.target.chars().take(24).collect::<String>()
        );
        match draft.index {
            Some(i) if i < self.glossary.entries.len() => {
                self.glossary.entries[i] = entry;
            }
            Some(_) => self.glossary.entries.push(entry),
            None => {
                if let Some(existing) = self
                    .glossary
                    .entries
                    .iter_mut()
                    .find(|e| e.source == entry.source)
                {
                    *existing = entry;
                } else {
                    self.glossary.entries.push(entry);
                }
            }
        }
        if let Some(id) = self.current_project_id() {
            if let Some(path) = self.glossary_path(&id) {
                if let Err(e) = save_glossary(&path, &self.glossary) {
                    eprintln!("[mima] glossary save failed: {e}");
                    self.toast(
                        ToastKind::Error,
                        format!("Could not save glossary: {e}"),
                        cx,
                    );
                }
            }
        }
        self.log(log_line);
        cx.notify();
    }

    fn render_glossary_edit_modal(
        &mut self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> Option<(gpui::Stateful<gpui::Div>, gpui::Stateful<gpui::Div>)> {
        let (fields, active_field, focus, focused, is_new) = {
            let draft = self.glossary_edit.as_ref()?;
            (
                (0..5)
                    .map(|i| {
                        let (text, edit) = draft.field(i);
                        (text.to_string(), edit.clone())
                    })
                    .collect::<Vec<_>>(),
                draft.active_field,
                draft.focus.clone(),
                draft.focus.is_focused(&*w),
                draft.index.is_none(),
            )
        };
        let win_w: f32 = w.bounds().size.width.into();
        let win_h: f32 = w.bounds().size.height.into();
        let panel_w = 620.0_f32.min((win_w - 48.0).max(340.0));
        let left = (win_w - panel_w) / 2.0;
        let panel_h = 650.0_f32.min((win_h - 48.0).max(360.0));
        let top = ((win_h - panel_h) / 2.0).max(24.0);
        let backdrop = gpui::div()
            .id("glossary-edit-backdrop")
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
                    state.glossary_edit = None;
                    cx.notify();
                }),
            );
        let labels = [
            ("Source (Japanese / original)", "e.g. 絢音"),
            ("Target (translation)", "e.g. Ayane"),
            ("Gender / pronouns", "e.g. female · she/her"),
            ("Relations", "comma-separated, e.g. mother, main character"),
            ("Note", "optional context for the model"),
        ];
        let mut body = gpui::div()
            .id("glossary-edit-body")
            .flex()
            .flex_col()
            .gap_3()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        for (i, ((text, edit), (label, placeholder))) in
            fields.iter().zip(labels.iter()).enumerate()
        {
            let focus_for_click = focus.clone();
            let field = gpui::div()
                .id(("glossary-edit-field", i))
                .flex()
                .items_center()
                .w_full()
                .min_w_0()
                .px_3()
                .py_2()
                .rounded_md()
                .bg(rgb(surface_alt()))
                .border_1()
                .border_color(if focused && active_field == i {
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
                            focus_for_click.focus(w);
                            let Some(draft) = state.glossary_edit.as_mut() else {
                                return;
                            };
                            draft.active_field = i;
                            let (value, edit) = draft.field_mut(i);
                            let idx = line_edit_index_at_pos(w, value, edit, ev.position, 14.0);
                            line_edit_begin_click(edit, idx, ev.modifiers.shift);
                            cx.notify();
                        },
                    ),
                )
                .child(line_edit_canvas(
                    text,
                    edit,
                    focused && active_field == i,
                    placeholder,
                    14.0,
                    20.0,
                    rgb(text_primary()),
                ));
            body = body.child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child(label.to_string()),
                    )
                    .child(field),
            );
        }
        let panel = gpui::div()
            .id("glossary-edit-modal")
            .occlude()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(panel_w))
            .max_h(px(panel_h))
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
                    let key = ev.keystroke.key.as_str();
                    if key == "tab" {
                        if let Some(draft) = state.glossary_edit.as_mut() {
                            draft.active_field = if ev.keystroke.modifiers.shift {
                                (draft.active_field + 4) % 5
                            } else {
                                (draft.active_field + 1) % 5
                            };
                        }
                        cx.notify();
                        return;
                    }
                    let action = {
                        let Some(draft) = state.glossary_edit.as_mut() else {
                            return;
                        };
                        let field = draft.active_field;
                        let (text, edit) = draft.field_mut(field);
                        line_edit_key(text, edit, ev, LineEditMode::Any, cx)
                    };
                    match action {
                        LineEditAction::Submitted => state.commit_glossary_edit(cx),
                        LineEditAction::Cancelled => {
                            state.glossary_edit = None;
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
                            .child(if is_new { "Add glossary term" } else { "Edit glossary term" }),
                    )
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child("Enter saves · Esc cancels · Tab switches field. Gender, relations and notes are sent to the model with matching glossary terms."),
                    ),
            )
            .child(body)
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .flex_shrink_0()
                    .gap_2()
                    .child(
                        gpui::div()
                            .id("glossary-edit-cancel")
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
                                    state.glossary_edit = None;
                                    cx.notify();
                                },
                            ))
                            .child("Cancel"),
                    )
                    .child(
                        gpui::div()
                            .id("glossary-edit-save")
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
                                    state.commit_glossary_edit(cx);
                                },
                            ))
                            .child("Save"),
                    ),
            );
        Some((backdrop, panel))
    }
}
