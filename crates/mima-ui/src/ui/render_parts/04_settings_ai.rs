impl AppState {
    fn render_settings_ai_card(
        &self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let provider = self.settings.provider;

        let mut ai_card = gpui::div()
            .id("ai-card")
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
                    .flex()
                    .items_center()
                    .child(
                        gpui::div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_faint()))
                            .child("AI PROVIDER"),
                    )
                    .child(gpui::div().flex_1())
                    .child(
                        gpui::div()
                            .id("refresh-models-btn")
                            .px_3()
                            .py_1()
                            .text_sm()
                            .text_color(rgb(accent()))
                            .hover(|s| s.bg(rgb(surface_alt())).rounded_md())
                            .on_click(cx.listener(
                                |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                    state.fetch_models(cx);
                                    cx.notify();
                                },
                            ))
                            .child("↻ Refresh"),
                    ),
            );

        // Provider selector — only one active backend at a time.
        let mut provider_row = gpui::div().flex().items_center().gap_1().flex_wrap();
        for (i, (p, label)) in [
            (AiProvider::Ollama, "Ollama"),
            (AiProvider::OpenCode, "OpenCode"),
            (AiProvider::Claude, "Claude"),
        ]
        .into_iter()
        .enumerate()
        {
            let selected = self.settings.provider == p;
            provider_row = provider_row.child(
                gpui::div()
                    .id(("provider", i))
                    .px_3()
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
                            state.set_provider(p, cx);
                        },
                    ))
                    .child(label),
            );
        }
        ai_card = ai_card
            .child(provider_row)
            .child(
                gpui::div()
                    .text_xs()
                    .text_color(rgb(text_faint()))
                    .child("Only the selected provider is used for translation, image OCR and save-field explanations."),
            );

        if provider == AiProvider::Ollama {
            ai_card = self.append_ai_ollama_fields(ai_card, cx);
        } else if provider == AiProvider::OpenCode {
            ai_card = self.append_ai_opencode_fields(ai_card, w, cx);
        } else {
            ai_card = self.append_ai_claude_fields(ai_card, w, cx);
        }
        ai_card = self.append_ai_model_list(ai_card, provider, cx);
        ai_card
    }

    fn append_ai_ollama_fields(
        &self,
        mut ai_card: gpui::Stateful<gpui::Div>,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let status_dot = match &self.models_status {
            ModelsStatus::Loaded => rgb(green()),
            ModelsStatus::Loading => rgb(yellow()),
            ModelsStatus::Error(_) => rgb(red()),
            ModelsStatus::NotLoaded => rgb(text_faint()),
        };
        // host row
        ai_card = ai_card.child(
            gpui::div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    gpui::div()
                        .text_sm()
                        .text_color(rgb(text_secondary()))
                        .child("Ollama host"),
                )
                .child(gpui::div().flex_1())
                .child(
                    gpui::div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(text_primary()))
                        .child(self.settings.ollama_host.clone()),
                )
                .child(
                    gpui::div().w_2().h_2().rounded_full().bg(status_dot),
                ),
        );
        // port row with stepper
        ai_card = ai_card.child(
            gpui::div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    gpui::div()
                        .text_sm()
                        .text_color(rgb(text_secondary()))
                        .child("Port"),
                )
                .child(gpui::div().flex_1())
                .child(
                    gpui::div()
                        .id("port-minus-btn")
                        .w_6()
                        .h_6()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(rgb(surface_alt()))
                        .rounded_md()
                        .text_sm()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(text_primary()))
                        .hover(|s| s.bg(rgb(border())))
                        .on_click(cx.listener(
                            |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                state.set_port(
                                    state.settings.ollama_port.saturating_sub(1),
                                    cx,
                                );
                                cx.notify();
                            },
                        ))
                        .child("−"),
                )
                .child(
                    gpui::div()
                        .w_16()
                        .flex()
                        .justify_center()
                        .text_sm()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(text_primary()))
                        .child(self.settings.ollama_port.to_string()),
                )
                .child(
                    gpui::div()
                        .id("port-plus-btn")
                        .w_6()
                        .h_6()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(rgb(surface_alt()))
                        .rounded_md()
                        .text_sm()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(text_primary()))
                        .hover(|s| s.bg(rgb(border())))
                        .on_click(cx.listener(
                            |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                state.set_port(
                                    state.settings.ollama_port.saturating_add(1),
                                    cx,
                                );
                                cx.notify();
                            },
                        ))
                        .child("+"),
                ),
        );
        ai_card
    }
}
