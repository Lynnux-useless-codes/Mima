impl AppState {
    fn save_field_ai_card(
        &self,
        loading: bool,
        error: &Option<String>,
        knowledge: &Option<mima_core::SaveFieldKnowledge>,
    ) -> gpui::Div {
        // AI meanings card
        let mut ai_card = gpui::div()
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
                            .child("AI POSSIBLE MEANINGS"),
                    )
                    .child(
                        gpui::div()
                            .px_2()
                            .py(px(1.))
                            .rounded_sm()
                            .bg(rgb(surface_alt()))
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(yellow()))
                            .child("AI guess — verify in game"),
                    ),
            );

        if loading {
            ai_card = ai_card.child(
                gpui::div()
                    .text_sm()
                    .text_color(rgb(text_secondary()))
                    .child("Asking local AI…"),
            );
        } else {
            if let Some(err) = error {
                ai_card = ai_card.child(
                    gpui::div()
                        .text_sm()
                        .text_color(rgb(red()))
                        .child(err.clone()),
                );
            }
            let explained = knowledge
                .as_ref()
                .and_then(|k| k.explained_at)
                .is_some();
            let stale = knowledge.as_ref().map(|k| k.stale).unwrap_or(false);
            if explained && stale {
                ai_card = ai_card.child(
                    gpui::div()
                        .text_xs()
                        .text_color(rgb(yellow()))
                        .child("The note changed after this explanation, so the old AI guess is hidden. Re-explain to refresh it."),
                );
            } else if explained {
                let k = knowledge.as_ref().unwrap();
                if k.meanings.is_empty() {
                    ai_card = ai_card.child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Not enough context for a supported guess."),
                    );
                    if !k.unclear_reason.is_empty() {
                        ai_card = ai_card.child(
                            gpui::div()
                                .text_xs()
                                .text_color(rgb(text_faint()))
                                .cjk_font_for(&k.unclear_reason)
                                .child(k.unclear_reason.clone()),
                        );
                    }
                } else {
                    for meaning in &k.meanings {
                        let (conf_label, conf_color) = match meaning.confidence.as_str() {
                            "likely" => ("likely", green()),
                            "unclear" => ("unclear", text_faint()),
                            _ => ("possible", yellow()),
                        };
                        let mut card = gpui::div()
                            .flex()
                            .flex_col()
                            .gap_1()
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
                                            .flex_1()
                                            .min_w_0()
                                            .text_sm()
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(rgb(text_primary()))
                                            .cjk_font_for(&meaning.label)
                                            .child(meaning.label.clone()),
                                    )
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
                                            .text_color(rgb(conf_color))
                                            .child(conf_label),
                                    ),
                            );
                        if !meaning.reasoning.is_empty() {
                            card = card.child(
                                gpui::div()
                                    .text_xs()
                                    .text_color(rgb(text_secondary()))
                                    .cjk_font_for(&meaning.reasoning)
                                    .child(meaning.reasoning.clone()),
                            );
                        }
                        if !meaning.evidence.is_empty() {
                            card = card.child(
                                gpui::div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(rgb(text_faint()))
                                    .child("Evidence:"),
                            );
                            for ev in &meaning.evidence {
                                let line = format!("• {ev}");
                                card = card.child(
                                    gpui::div()
                                        .text_xs()
                                        .text_color(rgb(text_faint()))
                                        .cjk_font_for(&line)
                                        .child(line),
                                );
                            }
                        }
                        ai_card = ai_card.child(card);
                    }
                    if !k.model.trim().is_empty() {
                        ai_card = ai_card.child(
                            gpui::div()
                                .text_xs()
                                .text_color(rgb(text_faint()))
                                .child(format!(
                                    "Local model: {} · AI guesses can be wrong.",
                                    k.model
                                )),
                        );
                    }
                }
            } else {
                ai_card = ai_card.child(
                    gpui::div()
                        .text_sm()
                        .text_color(rgb(text_secondary()))
                        .child("Not explained yet. Click Explain key to ask the local AI for possible meanings."),
                );
            }
        }
        ai_card
    }
}
