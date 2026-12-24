impl AppState {
    fn render_analytics_summary_cards(
        &self,
        report: &mima_core::analytics::AnalyticsReport,
        period_projects: &[mima_core::analytics::ProjectAnalytics],
        selected_project: &Option<String>,
    ) -> gpui::Div {
        let mut cards = gpui::div()
            .flex()
            .flex_wrap()
            .gap(px(16.))
            .w_full();
        cards = cards.child(analytics_stat_card(
            "STRINGS TRANSLATED",
            format_count(report.totals.strings),
            format!("{} AI event(s)", format_count(report.totals.events)),
            rgb(accent()),
        ));
        cards = cards.child(analytics_stat_card(
            "IMAGES TRANSLATED",
            format_count(report.totals.images),
            "Image files applied".into(),
            rgb(green()),
        ));
        let token_subtitle = format!(
            "Input {} · Output {}{}",
            format_count(report.totals.input_tokens()),
            format_count(report.totals.output_tokens()),
            if report.totals.tokens_estimated {
                " · includes estimates"
            } else {
                ""
            }
        );
        cards = cards.child(analytics_stat_card(
            "TOKENS USED",
            format_count(report.totals.total_tokens()),
            token_subtitle,
            rgb(yellow()),
        ));
        cards = cards.child(analytics_stat_card(
            "PROJECTS ACTIVE",
            format_count(if selected_project.is_some() {
                usize::from(report.totals.events > 0) as u64
            } else {
                period_projects.len() as u64
            }),
            if selected_project.is_some() {
                "Project filter applied".into()
            } else {
                "In the selected period".into()
            },
            rgb(accent()),
        ));
        cards
    }
}

impl AppState {
    fn render_analytics_activity_chart(
        &self,
        report: &mima_core::analytics::AnalyticsReport,
        period: AnalyticsPeriod,
        max_strings: u64,
        max_images: u64,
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

        let mut activity_chart = gpui::div()
            .id("analytics-activity-chart")
            .flex()
            .flex_col()
            .gap(px(14.))
            .flex_1()
            .min_w(px(460.))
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
                            .child(Self::analytics_section_label("TRANSLATION ACTIVITY"))
                            .child(
                                gpui::div()
                                    .text_xs()
                                    .text_color(rgb(text_faint()))
                                    .child(format!("{} · {}", period.label(), period.hint())),
                            ),
                    )
                    .child(gpui::div().flex_1())
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .child(gpui::div().w(px(8.)).h(px(8.)).rounded_full().bg(rgb(accent())))
                            .child(
                                gpui::div()
                                    .text_xs()
                                    .text_color(rgb(text_secondary()))
                                    .child("Strings"),
                            )
                            .child(gpui::div().w(px(10.)))
                            .child(gpui::div().w(px(8.)).h(px(8.)).rounded_full().bg(rgb(green())))
                            .child(
                                gpui::div()
                                    .text_xs()
                                    .text_color(rgb(text_secondary()))
                                    .child("Images"),
                            ),
                    ),
            );
        if report.totals.events == 0 {
            activity_chart = activity_chart.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(190.))
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("No recorded activity in this period."),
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
                let strings = bucket.totals.strings;
                let images = bucket.totals.images;
                let sh = if strings > 0 {
                    (138.0 * strings as f32 / max_strings as f32).max(4.0)
                } else {
                    0.0
                };
                let ih = if images > 0 {
                    (138.0 * images as f32 / max_images as f32).max(4.0)
                } else {
                    0.0
                };
                let mut col = gpui::div()
                    .flex()
                    .flex_col()
                    .justify_end()
                    .items_center()
                    .flex_1()
                    .min_w(px(4.))
                    .h_full();
                if sh > 0.0 || ih > 0.0 {
                    let mut pair = gpui::div()
                        .flex()
                        .items_end()
                        .justify_center()
                        .gap(px(2.))
                        .w_full();
                    if sh > 0.0 {
                        pair = pair.child(
                            gpui::div()
                                .w(px(6.))
                                .h(px(sh))
                                .rounded_sm()
                                .bg(rgb(accent())),
                        );
                    }
                    if ih > 0.0 {
                        pair = pair.child(
                            gpui::div()
                                .w(px(6.))
                                .h(px(ih))
                                .rounded_sm()
                                .bg(rgb(green())),
                        );
                    }
                    col = col.child(pair);
                }
                bars = bars.child(col);
            }
            activity_chart = activity_chart.child(bars).child(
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
        activity_chart
    }
}
