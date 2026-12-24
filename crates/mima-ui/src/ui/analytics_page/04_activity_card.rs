impl AppState {
    fn render_analytics_activity_card(
        &self,
        report: &mima_core::analytics::AnalyticsReport,
        active_buckets: &[&mima_core::analytics::AnalyticsBucket],
        token_filter: TokenFilter,
        max_tokens: u64,
    ) -> gpui::Stateful<gpui::Div> {
        let mut activity_card = gpui::div()
            .id("analytics-activity")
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
                            .child(Self::analytics_section_label("ACTIVITY DETAILS"))
                            .child(
                                gpui::div()
                                    .text_xs()
                                    .text_color(rgb(text_faint()))
                                    .child(format!(
                                        "{} active period(s) of {}",
                                        active_buckets.len(),
                                        report.buckets.len()
                                    )),
                            ),
                    )
                    .child(gpui::div().flex_1())
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child("Empty periods are shown only in the charts"),
                    ),
            );
        if active_buckets.is_empty() {
            activity_card = activity_card.child(
                gpui::div()
                    .py(px(8.))
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("No recorded activity in this period."),
            );
        } else {
            activity_card = activity_card.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(10.))
                    .pb(px(8.))
                    .border_b_1()
                    .border_color(rgb(border_soft()))
                    .child(gpui::div().w(px(150.)).text_xs().text_color(rgb(text_faint())).child("TIME"))
                    .child(gpui::div().w(px(76.)).text_xs().text_color(rgb(text_faint())).child("STRINGS"))
                    .child(gpui::div().w(px(76.)).text_xs().text_color(rgb(text_faint())).child("IMAGES"))
                    .child(gpui::div().flex_1().text_xs().text_color(rgb(text_faint())).child("TOKENS")),
            );
            for bucket in active_buckets {
                let strings = bucket.totals.strings;
                let images = bucket.totals.images;
                let (in_t, out_t) = match token_filter {
                    TokenFilter::Both => (
                        bucket.totals.input_tokens(),
                        bucket.totals.output_tokens(),
                    ),
                    TokenFilter::Input => (bucket.totals.input_tokens(), 0),
                    TokenFilter::Output => (0, bucket.totals.output_tokens()),
                };
                let total_t = in_t.saturating_add(out_t);
                let bar_total = 140.0 * total_t as f32 / max_tokens as f32;
                let bar_in = if total_t > 0 {
                    bar_total * in_t as f32 / total_t as f32
                } else {
                    0.0
                };
                let bar_out = (bar_total - bar_in).max(0.0);
                let mut token_text = gpui::div().flex().items_center().gap(px(10.));
                if matches!(token_filter, TokenFilter::Both | TokenFilter::Input) {
                    token_text = token_text.child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(accent()))
                            .child(format!("in {}", format_token_count(in_t))),
                    );
                }
                if matches!(token_filter, TokenFilter::Both | TokenFilter::Output) {
                    token_text = token_text.child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(green()))
                            .child(format!("out {}", format_token_count(out_t))),
                    );
                }
                let mut token_bar = gpui::div()
                    .flex()
                    .h(px(5.))
                    .w(px(140.))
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
                activity_card = activity_card.child(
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
                                .w(px(150.))
                                .text_sm()
                                .text_color(rgb(text_secondary()))
                                .child(bucket.label.clone()),
                        )
                        .child(
                            gpui::div()
                                .w(px(76.))
                                .text_sm()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(rgb(text_primary()))
                                .child(format_count(strings)),
                        )
                        .child(
                            gpui::div()
                                .w(px(76.))
                                .text_sm()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(rgb(text_primary()))
                                .child(format_count(images)),
                        )
                        .child(
                            gpui::div()
                                .flex()
                                .flex_col()
                                .gap(px(5.))
                                .flex_1()
                                .min_w_0()
                                .child(token_text)
                                .child(token_bar),
                        ),
                );
            }
        }
        activity_card
    }
}
