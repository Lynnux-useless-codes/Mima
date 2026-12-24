impl AppState {
    fn save_field_footer(
        &self,
        loading: bool,
        explained_for_label: bool,
        job_busy: bool,
        key: &str,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        let footer_key = key.to_string();
        let footer_note_key = key.to_string();
        gpui::div()
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .px_5()
            .py_3()
            .border_t_1()
            .border_color(rgb(border_soft()))
            .child(gpui::div().flex_1())
            .child(
                gpui::div()
                    .id("save-field-edit-note-footer")
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(text_secondary()))
                    .hover(|s| s.bg(rgb(surface_alt())))
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev, w, cx| {
                            state
                                .open_save_note_edit(footer_note_key.clone(), w, cx);
                        },
                    ))
                    .child("Edit note"),
            )
            .child(
                gpui::div()
                    .id("save-field-explain-btn")
                    .px_4()
                    .py_2()
                    .rounded_md()
                    .bg(if loading || job_busy {
                        rgb(surface_alt())
                    } else {
                        rgb(accent())
                    })
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(if loading || job_busy {
                        rgb(text_faint())
                    } else {
                        rgb(0xFFFFFF)
                    })
                    .hover(move |s| {
                        if loading || job_busy {
                            s
                        } else {
                            s.opacity(0.9)
                        }
                    })
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev, _w, cx| {
                            if state.save_explain_job.is_none() {
                                state.start_explain_key(footer_key.clone(), cx);
                            }
                        },
                    ))
                    .child(if loading {
                        "Explaining…"
                    } else if explained_for_label {
                        "Re-explain key"
                    } else {
                        "Explain key"
                    }),
            )
    }
}
