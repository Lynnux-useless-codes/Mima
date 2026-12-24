impl AppState {
    /// Field info modal: deterministic facts, user note, and clearly-labeled
    /// AI guesses with their evidence.
    fn render_save_field_modal(
        &mut self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> Option<(gpui::Stateful<gpui::Div>, gpui::Stateful<gpui::Div>)> {
        let (key, facts, loading, error) = {
            let modal = self.save_field_modal.as_ref()?;
            (
                modal.key.clone(),
                modal.facts.clone(),
                modal.loading,
                modal.error.clone(),
            )
        };
        let knowledge = self.save_knowledge.get(&key).cloned();
        let win_w: f32 = w.bounds().size.width.into();
        let win_h: f32 = w.bounds().size.height.into();
        let panel_w = 660.0_f32.min(win_w - 48.0);
        let panel_h = 600.0_f32.min(win_h - 80.0);
        let left = (win_w - panel_w) / 2.0;
        let top = 40.0_f32.max((win_h - panel_h) / 2.0);

        let backdrop = gpui::div()
            .id("save-field-backdrop")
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
                    if let Some(job) = state.save_explain_job.as_ref() {
                        if matches!(job.mode, SaveExplainMode::Key(_)) {
                            job.cancel.store(true, Ordering::SeqCst);
                        }
                    }
                    state.save_field_modal = None;
                    cx.notify();
                }),
            );

        let mut panel = gpui::div()
            .id("save-field-modal")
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
            );

        // Header
        let key_header = key.clone();
        panel = panel.child(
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
                    gpui::img("assets/svgs/floppy-pencil.svg@30")
                        .w(px(30.))
                        .h(px(30.))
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
                                .child("Field info"),
                        )
                        .child(
                            gpui::div()
                                .w_full()
                                .truncate()
                                .text_sm()
                                .text_color(rgb(accent()))
                                .cjk_font_for(&key_header)
                                .child(key_header),
                        ),
                )
                .child(
                    gpui::div()
                        .id("save-field-close-x")
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .text_sm()
                        .text_color(rgb(text_secondary()))
                        .hover(|s| s.bg(rgb(surface_alt())))
                        .on_click(cx.listener(|state: &mut Self, _ev, _w, cx| {
                            if let Some(job) = state.save_explain_job.as_ref() {
                                if matches!(job.mode, SaveExplainMode::Key(_)) {
                                    job.cancel.store(true, Ordering::SeqCst);
                                }
                            }
                            state.save_field_modal = None;
                            cx.notify();
                        }))
                        .child("Close"),
                ),
        );

        let mut body = gpui::div()
            .id("save-field-body")
            .flex()
            .flex_col()
            .gap_3()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .px_5()
            .py_4();

        // Deterministic facts card
        let mut facts_card = gpui::div()
            .flex()
            .flex_col()
            .gap_2()
            .w_full()
            .p_3()
            .rounded_md()
            .bg(rgb(surface_alt()))
            .border_1()
            .border_color(rgb(border_soft()))
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .child(
                        gpui::div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_faint()))
                            .child("KNOWN FACTS · FROM THE SAVE FILE"),
                    )
                    .child(gpui::div().flex_1())
                    .child(
                        gpui::div()
                            .px_2()
                            .py(px(1.))
                            .rounded_sm()
                            .bg(rgb(surface()))
                            .border_1()
                            .border_color(rgb(border()))
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_secondary()))
                            .child(format!(
                                "{} · {} value{}",
                                facts
                                    .as_ref()
                                    .map(|f| f.type_label.clone())
                                    .unwrap_or_else(|| "—".into()),
                                facts.as_ref().map(|f| f.count).unwrap_or(0),
                                if facts.as_ref().map(|f| f.count) == Some(1) {
                                    ""
                                } else {
                                    "s"
                                }
                            )),
                    ),
            );
        if let Some(facts) = &facts {
            if facts.sample_path != facts.key {
                let sample_line = format!("Example path: {}", facts.sample_path);
                facts_card = facts_card.child(
                    gpui::div()
                        .text_xs()
                        .text_color(rgb(text_secondary()))
                        .cjk_font_for(&sample_line)
                        .child(sample_line),
                );
            }
            if !facts.examples.is_empty() {
                let examples = format!("Values: {}", facts.examples.join(", "));
                facts_card = facts_card.child(
                    gpui::div()
                        .text_xs()
                        .text_color(rgb(text_secondary()))
                        .cjk_font_for(&examples)
                        .child(examples),
                );
            }
            if !facts.context.is_empty() {
                facts_card = facts_card.child(
                    gpui::div()
                        .text_xs()
                        .text_color(rgb(text_faint()))
                        .cjk_font_for(&facts.context)
                        .child(facts.context.clone()),
                );
            }
        } else {
            facts_card = facts_card.child(
                gpui::div()
                    .text_xs()
                    .text_color(rgb(text_faint()))
                    .child("No live facts available for this field."),
            );
        }
        body = body.child(facts_card);

        // User note card
        let note_text = knowledge
            .as_ref()
            .map(|k| k.note.trim().to_string())
            .unwrap_or_default();
        let note_key = key.clone();
        let mut note_card = gpui::div()
            .flex()
            .flex_col()
            .gap_2()
            .w_full()
            .p_3()
            .rounded_md()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .child(
                        gpui::div()
                            .flex_1()
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_faint()))
                            .child("YOUR NOTE · AUTHORITATIVE"),
                    )
                    .child(
                        gpui::div()
                            .id("save-field-edit-note")
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(accent()))
                            .hover(|s| s.bg(rgb(surface_alt())))
                            .on_click(cx.listener(
                                move |state: &mut Self, _ev, w, cx| {
                                    state.open_save_note_edit(note_key.clone(), w, cx);
                                },
                            ))
                            .child(if note_text.trim().is_empty() {
                                "✎ Add note…"
                            } else {
                                "✎ Edit note…"
                            }),
                    ),
            );
        if note_text.trim().is_empty() {
            note_card = note_card.child(
                gpui::div()
                    .text_xs()
                    .text_color(rgb(text_faint()))
                    .child("No note yet. Add one to tell the AI what this field really means."),
            );
        } else {
            note_card = note_card.child(
                gpui::div()
                    .text_sm()
                    .text_color(rgb(text_primary()))
                    .cjk_font_for(&note_text)
                    .child(note_text),
            );
        }
        body = body.child(note_card);

        // AI meanings card
        let ai_card = self.save_field_ai_card(loading, &error, &knowledge);
        body = body.child(ai_card);
        panel = panel.child(body);

        // Footer actions
        let explained_for_label = knowledge
            .as_ref()
            .and_then(|k| k.explained_at)
            .is_some();
        let job_busy = self.save_explain_job.is_some();
        panel = panel.child(self.save_field_footer(
            loading,
            explained_for_label,
            job_busy,
            &key,
            cx,
        ));

        Some((backdrop, panel))
    }

}

include!("save_modal_parts/save_field_ai_card.rs");
include!("save_modal_parts/save_field_footer.rs");
