impl AppState {
    fn open_glossary_edit_for_speaker(
        &mut self,
        speaker: String,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        if let Some(index) = self
            .glossary
            .entries
            .iter()
            .position(|e| e.source.trim() == speaker.trim())
        {
            self.open_glossary_edit(Some(index), w, cx);
            return;
        }
        self.open_glossary_edit(None, w, cx);
        if let Some(draft) = self.glossary_edit.as_mut() {
            draft.source = speaker.clone();
            draft.source_edit = LineEditState::at_end(&speaker);
            draft.target.clear();
            draft.target_edit = LineEditState::default();
            draft.active_field = 1;
        }
        cx.notify();
    }

    /// Detected speakers from dialogue metadata, with quick links to add/edit
    /// their glossary character notes (gender, relations, notes).
    fn render_glossary_characters_card(&self, cx: &mut gpui::Context<Self>) -> Option<gpui::Div> {
        let table = self.table.as_ref()?;
        let speakers = mima_core::translate::collect_speakers(table);
        if speakers.is_empty() {
            return None;
        }
        let mut chips = gpui::div().flex().flex_wrap().gap_2();
        for (i, speaker) in speakers.iter().enumerate() {
            let entry = self
                .glossary
                .entries
                .iter()
                .find(|e| e.source.trim() == speaker.trim());
            let (label, has_notes) = match entry {
                Some(entry) => {
                    let summary = entry.metadata_summary();
                    if summary.is_empty() {
                        (format!("{} · add note", speaker), false)
                    } else {
                        (format!("{} · {} · edit", speaker, summary), true)
                    }
                }
                None => (format!("{} · add to glossary", speaker), false),
            };
            let speaker_for_click = speaker.clone();
            chips = chips.child(
                gpui::div()
                    .id(("glossary-character", i))
                    .flex()
                    .items_center()
                    .max_w(px(360.))
                    .px_3()
                    .py_1()
                    .rounded_full()
                    .border_1()
                    .border_color(if has_notes {
                        rgb(green())
                    } else {
                        rgb(border())
                    })
                    .bg(if has_notes {
                        rgb(surface())
                    } else {
                        rgb(surface_alt())
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(surface_alt())))
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev: &gpui::ClickEvent, w, cx| {
                            state.open_glossary_edit_for_speaker(
                                speaker_for_click.clone(),
                                w,
                                cx,
                            );
                        },
                    ))
                    .child(
                        gpui::div()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .cjk_font_for(&label)
                            .text_color(rgb(text_primary()))
                            .child(label),
                    ),
            );
        }
        Some(
            gpui::div()
                .flex()
                .flex_col()
                .gap_2()
                .w_full()
                .p_4()
                .bg(rgb(surface()))
                .border_1()
                .border_color(rgb(border()))
                .rounded_lg()
                .child(
                    gpui::div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            gpui::div()
                                .text_sm()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(text_primary()))
                                .child(format!("Dialogue characters · {}", speakers.len())),
                        )
                        .child(
                            gpui::div()
                                .text_xs()
                                .text_color(rgb(text_faint()))
                                .child("Click a speaker to add/edit gender, relations and notes"),
                        ),
                )
                .child(chips),
        )
    }
}
