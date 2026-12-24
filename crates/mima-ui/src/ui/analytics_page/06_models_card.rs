impl AppState {
    fn render_analytics_models_card(
        &self,
        report: &mima_core::analytics::AnalyticsReport,
        max_model_tokens: u64,
    ) -> gpui::Stateful<gpui::Div> {
        let mut models_card = gpui::div()
            .id("analytics-models")
            .flex()
            .flex_col()
            .gap(px(12.))
            .w_full()
            .p(px(20.))
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        gpui::div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(Self::analytics_section_label("MODELS & PROVIDERS"))
                            .child(
                                gpui::div()
                                    .text_xs()
                                    .text_color(rgb(text_faint()))
                                    .child("Token usage by provider and model"),
                            ),
                    )
                    .child(gpui::div().flex_1())
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child(format!("{} model(s)", report.models.len())),
                    ),
            );
        if report.models.is_empty() {
            models_card = models_card.child(
                gpui::div()
                    .py(px(8.))
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("No model usage recorded in this period."),
            );
        } else {
            models_card = models_card.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(10.))
                    .pb(px(8.))
                    .border_b_1()
                    .border_color(rgb(border_soft()))
                    .child(gpui::div().w(px(92.)).text_xs().text_color(rgb(text_faint())).child("PROVIDER"))
                    .child(gpui::div().flex_1().text_xs().text_color(rgb(text_faint())).child("MODEL"))
                    .child(gpui::div().w(px(72.)).text_xs().text_color(rgb(text_faint())).child("STRINGS"))
                    .child(gpui::div().w(px(64.)).text_xs().text_color(rgb(text_faint())).child("IMAGES"))
                    .child(gpui::div().w(px(210.)).text_xs().text_color(rgb(text_faint())).child("TOKENS"))
                    .child(gpui::div().w(px(64.)).text_xs().text_color(rgb(text_faint())).child("EVENTS"))
                    .child(gpui::div().w(px(104.)).text_xs().text_color(rgb(text_faint())).child("LAST ACTIVE")),
            );
            for model in &report.models {
                let total_tokens = model.totals.total_tokens();
                let in_t = model.totals.input_tokens();
                let out_t = model.totals.output_tokens();
                let bar_total = 150.0 * total_tokens as f32 / max_model_tokens as f32;
                let bar_in = if total_tokens > 0 {
                    bar_total * in_t as f32 / total_tokens as f32
                } else {
                    0.0
                };
                let bar_out = (bar_total - bar_in).max(0.0);
                let mut token_cell = gpui::div()
                    .w(px(210.))
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                gpui::div()
                                    .text_xs()
                                    .text_color(rgb(accent()))
                                    .child(format!("in {}", format_token_count(in_t))),
                            )
                            .child(
                                gpui::div()
                                    .text_xs()
                                    .text_color(rgb(green()))
                                    .child(format!("out {}", format_token_count(out_t))),
                            ),
                    );
                let mut token_bar = gpui::div()
                    .flex()
                    .h(px(5.))
                    .w(px(150.))
                    .rounded_full()
                    .overflow_hidden()
                    .bg(rgb(surface_alt()));
                if bar_in > 0.0 {
                    token_bar = token_bar.child(
                        gpui::div()
                            .h(px(5.))
                            .w(px(bar_in))
                            .bg(rgb(accent())),
                    );
                }
                if bar_out > 0.0 {
                    token_bar = token_bar.child(
                        gpui::div()
                            .h(px(5.))
                            .w(px(bar_out))
                            .bg(rgb(green())),
                    );
                }
                token_cell = token_cell.child(token_bar);
                models_card = models_card.child(
                    gpui::div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .px(px(10.))
                        .py(px(10.))
                        .rounded_md()
                        .border_b_1()
                        .border_color(rgb(border_soft()))
                        .hover(|s| s.bg(rgb(surface_alt())))
                        .child(
                            gpui::div()
                                .w(px(92.))
                                .px(px(6.))
                                .py(px(3.))
                                .rounded_sm()
                                .bg(rgb(surface_alt()))
                                .text_xs()
                                .text_color(rgb(text_secondary()))
                                .child(analytics_provider_label(&model.provider)),
                        )
                        .child(
                            gpui::div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .text_color(rgb(text_primary()))
                                .child(model.model.clone()),
                        )
                        .child(
                            gpui::div()
                                .w(px(72.))
                                .text_sm()
                                .text_color(rgb(text_primary()))
                                .child(format_count(model.totals.strings)),
                        )
                        .child(
                            gpui::div()
                                .w(px(64.))
                                .text_sm()
                                .text_color(rgb(text_primary()))
                                .child(format_count(model.totals.images)),
                        )
                        .child(token_cell)
                        .child(
                            gpui::div()
                                .w(px(64.))
                                .text_sm()
                                .text_color(rgb(text_secondary()))
                                .child(format_count(model.totals.events)),
                        )
                        .child(
                            gpui::div()
                                .w(px(104.))
                                .text_xs()
                                .text_color(rgb(text_secondary()))
                                .child(format_relative_ts(model.last_ts)),
                        ),
                );
            }
        }
        if !report.operations.is_empty() {
            let mut ops = gpui::div()
                .flex()
                .items_center()
                .gap(px(8.))
                .flex_wrap()
                .pt(px(6.))
                .child(
                    gpui::div()
                        .text_xs()
                        .text_color(rgb(text_faint()))
                        .child("BY ACTIVITY"),
                );
            for op in &report.operations {
                ops = ops.child(
                    gpui::div()
                        .px(px(8.))
                        .py(px(4.))
                        .rounded_sm()
                        .bg(rgb(surface_alt()))
                        .text_xs()
                        .text_color(rgb(text_secondary()))
                        .child(format!(
                            "{} · {} events · {} strings",
                            analytics_operation_label(&op.operation),
                            format_count(op.totals.events),
                            format_count(op.totals.strings),
                        )),
                );
            }
            models_card = models_card.child(ops);
        }
        if report.totals.tokens_estimated {
            models_card = models_card.child(
                gpui::div()
                    .text_xs()
                    .text_color(rgb(text_faint()))
                    .child("Some token counts come from OpenCode stateless requests and are estimates. Ollama and OCR session token counts are exact."),
            );
        }
        models_card
    }
}
