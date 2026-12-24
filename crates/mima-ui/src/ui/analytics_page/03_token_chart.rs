impl AppState {
    fn render_analytics_token_chart(
        &self,
        report: &mima_core::analytics::AnalyticsReport,
        token_filter: TokenFilter,
        max_tokens: u64,
    ) -> gpui::Stateful<gpui::Div> {
        let first_bucket_label = report
            .buckets
            .first()
            .map(|b| b.label.clone())
            .unwrap_or_default();
        let mid_bucket_label = report
            .buckets
            .get(report.buckets.len() / 2)
            .map(|b| b.label.clone())
            .unwrap_or_default();
        let last_bucket_label = report
            .buckets
            .last()
            .map(|b| b.label.clone())
            .unwrap_or_default();
        let mut token_chart = gpui::div()
            .id("analytics-token-chart")
            .flex()
            .flex_col()
            .gap(px(14.))
            .flex_1()
            .min_w(px(380.))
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
                            .child(Self::analytics_section_label("TOKEN USAGE"))
                            .child(
                                gpui::div()
                                    .text_xs()
                                    .text_color(rgb(text_faint()))
                                    .child(format!(
                                        "{} total tokens",
                                        format_count(report.totals.total_tokens())
                                    )),
                            ),
                    )
                    .child(gpui::div().flex_1())
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .child(
                                gpui::div()
                                    .w(px(8.))
                                    .h(px(8.))
                                    .rounded_full()
                                    .bg(rgb(accent())),
                            )
                            .child(
                                gpui::div()
                                    .text_xs()
                                    .text_color(rgb(text_secondary()))
                                    .child("Input"),
                            )
                            .child(gpui::div().w(px(10.)))
                            .child(
                                gpui::div()
                                    .w(px(8.))
                                    .h(px(8.))
                                    .rounded_full()
                                    .bg(rgb(green())),
                            )
                            .child(
                                gpui::div()
                                    .text_xs()
                                    .text_color(rgb(text_secondary()))
                                    .child("Output"),
                            ),
                    ),
            );
        if report.totals.events == 0 {
            token_chart = token_chart.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(190.))
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("No token usage in this period."),
            );
        } else {
            let mut bars = gpui::div()
                .flex()
                .items_end()
                .gap(px(3.))
                .w_full()
                .h(px(158.))
                .border_b_1()
                .border_color(rgb(border_soft()));
            for bucket in &report.buckets {
                let (in_t, out_t) = match token_filter {
                    TokenFilter::Both => (
                        bucket.totals.input_tokens(),
                        bucket.totals.output_tokens(),
                    ),
                    TokenFilter::Input => (bucket.totals.input_tokens(), 0),
                    TokenFilter::Output => (0, bucket.totals.output_tokens()),
                };
                let total_t = in_t.saturating_add(out_t);
                let total_h = if total_t > 0 {
                    (138.0 * total_t as f32 / max_tokens as f32).max(4.0)
                } else {
                    2.0
                };
                let in_h = if total_t > 0 {
                    total_h * in_t as f32 / total_t as f32
                } else {
                    0.0
                };
                let out_h = (total_h - in_h).max(0.0);
                let mut bar = gpui::div()
                    .flex()
                    .flex_col()
                    .justify_end()
                    .w(px(14.))
                    .h(px(total_h))
                    .rounded_sm()
                    .overflow_hidden()
                    .bg(rgb(if total_t > 0 {
                        accent()
                    } else {
                        border_soft()
                    }));
                if total_t > 0 {
                    if out_h > 0.0 {
                        bar = bar.child(
                            gpui::div()
                                .w(px(14.))
                                .h(px(out_h))
                                .bg(rgb(green())),
                        );
                    }
                    if in_h > 0.0 {
                        bar = bar.child(
                            gpui::div()
                                .w(px(14.))
                                .h(px(in_h))
                                .bg(rgb(accent())),
                        );
                    }
                }
                bars = bars.child(
                    gpui::div()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .items_center()
                        .flex_1()
                        .min_w(px(4.))
                        .h_full()
                        .child(bar),
                );
            }
            token_chart = token_chart.child(bars).child(
                gpui::div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .w_full()
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child(first_bucket_label.clone()),
                    )
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child(mid_bucket_label.clone()),
                    )
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child(last_bucket_label.clone()),
                    ),
            );
        }
        token_chart
    }
}
