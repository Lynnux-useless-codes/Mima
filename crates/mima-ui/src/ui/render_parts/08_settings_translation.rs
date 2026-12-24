impl AppState {
    fn render_settings_translation_card(&self, cx: &mut gpui::Context<Self>) -> gpui::Stateful<gpui::Div> {
        let mut tr_card = gpui::div()
            .id("translation-card")
            .flex()
            .flex_col()
            .gap_3()
            .w_full()
            .max_w(px(960.))
            .flex_shrink_0()
            .px_4()
            .py_4()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .child(
                gpui::div()
                    .text_sm()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(text_faint()))
                    .child("LANGUAGES & BATCHING"),
            );

        let mut src_row = gpui::div().flex().items_center().gap_1().flex_wrap();
        for (i, l) in [
            "Japanese",
            "Chinese",
            "Korean",
            "English",
            "Russian",
            "Spanish",
            "Portuguese",
        ]
        .iter()
        .copied()
        .enumerate()
        {
            let selected = self.settings.source_lang == l;
            src_row = src_row.child(
                gpui::div()
                    .id(("src-lang", i))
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
                        move |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            state.settings.source_lang = l.to_string();
                            save_settings(&state.settings);
                            cx.notify();
                        },
                    ))
                    .child(l.to_string()),
            );
        }
        tr_card = tr_card.child(
            gpui::div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    gpui::div()
                        .text_sm()
                        .text_color(rgb(text_secondary()))
                        .child("Source language"),
                )
                .child(src_row),
        );

        let mut dst_row = gpui::div().flex().items_center().gap_1().flex_wrap();
        for (i, l) in [
            "English",
            "Russian",
            "Spanish",
            "Portuguese",
            "French",
            "German",
            "Italian",
        ]
        .iter()
        .copied()
        .enumerate()
        {
            let selected = self.settings.target_lang == l;
            dst_row = dst_row.child(
                gpui::div()
                    .id(("dst-lang", i))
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
                        move |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            state.settings.target_lang = l.to_string();
                            save_settings(&state.settings);
                            cx.notify();
                        },
                    ))
                    .child(l.to_string()),
            );
        }
        tr_card = tr_card.child(
            gpui::div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    gpui::div()
                        .text_sm()
                        .text_color(rgb(text_secondary()))
                        .child("Target language"),
                )
                .child(dst_row),
        );

        let mut style_row = gpui::div().flex().items_center().gap_1().flex_wrap();
        for (i, (key, label)) in [
            ("default", "Default"),
            ("faithful", "Faithful"),
            ("natural", "Natural"),
            ("localized", "Localized"),
        ]
        .iter()
        .copied()
        .enumerate()
        {
            let selected = self.settings.style == key;
            style_row = style_row.child(
                gpui::div()
                    .id(("style", i))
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
                        move |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            state.settings.style = key.to_string();
                            save_settings(&state.settings);
                            cx.notify();
                        },
                    ))
                    .child(label.to_string()),
            );
        }
        tr_card = tr_card.child(
            gpui::div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    gpui::div()
                        .text_sm()
                        .text_color(rgb(text_secondary()))
                        .child("Style"),
                )
                .child(style_row)
                .child(
                    gpui::div()
                        .text_xs()
                        .text_color(rgb(text_faint()))
                        .child("Default uses the base instructions. Projects can override this."),
                ),
        );

        let mut batch_row = gpui::div().flex().items_center().gap_1().flex_wrap();
        for (i, n) in [10usize, 15, 20, 30, 50].iter().enumerate() {
            let n = *n;
            let selected = self.settings.batch_size == n;
            batch_row = batch_row.child(
                gpui::div()
                    .id(("batch-size", i))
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
                        move |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            state.settings.batch_size = n;
                            save_settings(&state.settings);
                            cx.notify();
                        },
                    ))
                    .child(n.to_string()),
            );
        }
        tr_card = tr_card.child(
            gpui::div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    gpui::div()
                        .text_sm()
                        .text_color(rgb(text_secondary()))
                        .child("Batch size (strings per request)"),
                )
                .child(batch_row),
        );

        tr_card = tr_card.child(
            gpui::div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    gpui::div()
                        .flex_1()
                        .text_sm()
                        .text_color(rgb(text_secondary()))
                        .child("Model thinking (slower; usually worse for localization)"),
                )
                .child(
                    gpui::div()
                        .id("think-toggle")
                        .px_3()
                        .py_1()
                        .rounded_full()
                        .text_sm()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .bg(if self.settings.think {
                            rgb(accent())
                        } else {
                            rgb(surface_alt())
                        })
                        .text_color(if self.settings.think {
                            rgb(cta_text())
                        } else {
                            rgb(text_secondary())
                        })
                        .hover(|s| s.bg(rgb(border())))
                        .on_click(cx.listener(
                            |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                state.settings.think = !state.settings.think;
                                save_settings(&state.settings);
                                cx.notify();
                            },
                        ))
                        .child(if self.settings.think { "On" } else { "Off" }),
                ),
        );

        tr_card = tr_card.child(
            gpui::div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    gpui::div()
                        .flex_1()
                        .text_sm()
                        .text_color(rgb(text_secondary()))
                        .child("Auto-wrap translated dialogue to the message window width"),
                )
                .child(
                    gpui::div()
                        .id("wrap-dialogue-toggle")
                        .px_3()
                        .py_1()
                        .rounded_full()
                        .text_sm()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .bg(if self.settings.wrap_dialogue {
                            rgb(accent())
                        } else {
                            rgb(surface_alt())
                        })
                        .text_color(if self.settings.wrap_dialogue {
                            rgb(cta_text())
                        } else {
                            rgb(text_secondary())
                        })
                        .hover(|s| s.bg(rgb(border())))
                        .on_click(cx.listener(
                            |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                state.settings.wrap_dialogue =
                                    !state.settings.wrap_dialogue;
                                save_settings(&state.settings);
                                cx.notify();
                            },
                        ))
                        .child(if self.settings.wrap_dialogue {
                            "On"
                        } else {
                            "Off"
                        }),
                ),
        );
        tr_card
    }
}
