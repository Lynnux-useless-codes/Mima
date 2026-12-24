impl AppState {
    fn new_project_lang_row(
        &self,
        current: &str,
        target: bool,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        let id_base: &'static str = if target {
            "new-project-target"
        } else {
            "new-project-source"
        };
        let mut row = gpui::div().flex().items_center().gap_1().flex_wrap();
        for (index, lang) in [
            "Japanese",
            "Chinese",
            "Korean",
            "English",
            "Russian",
            "Spanish",
            "Portuguese",
            "French",
            "German",
            "Italian",
        ]
        .iter()
        .enumerate()
        {
            let selected = current == *lang;
            row = row.child(
                gpui::div()
                    .id((id_base, index))
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .text_sm()
                    .bg(if selected { rgb(accent()) } else { rgb(surface_alt()) })
                    .text_color(if selected {
                        rgb(cta_text())
                    } else {
                        rgb(text_secondary())
                    })
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev, _w, cx| {
                            if let Some(draft) = state.new_project_dialog.as_mut() {
                                if target {
                                    draft.target_lang = (*lang).to_string();
                                } else {
                                    draft.source_lang = (*lang).to_string();
                                }
                            }
                            cx.notify();
                        },
                    ))
                    .child(*lang),
            );
        }
        row
    }

    fn new_project_style_row(
        &self,
        current: &str,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        let mut style_row = gpui::div().flex().items_center().gap_1().flex_wrap();
        for (index, (key, label)) in [
            ("default", "Default"),
            ("faithful", "Faithful"),
            ("natural", "Natural"),
            ("localized", "Localized"),
        ]
        .iter()
        .copied()
        .enumerate()
        {
            let selected = current == key;
            style_row = style_row.child(
                gpui::div()
                    .id(("new-project-style", index))
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .text_sm()
                    .bg(if selected { rgb(accent()) } else { rgb(surface_alt()) })
                    .text_color(if selected {
                        rgb(cta_text())
                    } else {
                        rgb(text_secondary())
                    })
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev, _w, cx| {
                            if let Some(draft) = state.new_project_dialog.as_mut() {
                                draft.style = key.to_string();
                            }
                            cx.notify();
                        },
                    ))
                    .child(label),
            );
        }
        style_row
    }
}
