impl AppState {
    /// Local-only Analytics page: summary cards, charts, active periods,
    /// projects and model/provider breakdowns.
    fn render_analytics_page(
        &self,
        _w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let now = mima_core::analytics::now_ms();
        let period = self.analytics_period;
        let selected_project = self.analytics_project_filter.clone();
        let report = mima_core::analytics::build_report(
            &self.analytics_events,
            period,
            selected_project.as_deref(),
            now,
        );
        let all_projects = mima_core::analytics::project_analytics(
            &self.analytics_events,
            AnalyticsPeriod::AllTime,
            now,
        );
        let period_projects =
            mima_core::analytics::project_analytics(&self.analytics_events, period, now);
        let token_filter = self.analytics_token_filter;
        let analytics_on = self.settings.analytics_enabled;
        let max_strings = report
            .buckets
            .iter()
            .map(|b| b.totals.strings)
            .max()
            .unwrap_or(0)
            .max(1);
        let max_images = report
            .buckets
            .iter()
            .map(|b| b.totals.images)
            .max()
            .unwrap_or(0)
            .max(1);
        let max_tokens = report
            .buckets
            .iter()
            .map(|b| match token_filter {
                TokenFilter::Both => b.totals.total_tokens(),
                TokenFilter::Input => b.totals.input_tokens(),
                TokenFilter::Output => b.totals.output_tokens(),
            })
            .max()
            .unwrap_or(0)
            .max(1);
        let max_model_tokens = report
            .models
            .iter()
            .map(|m| m.totals.total_tokens())
            .max()
            .unwrap_or(0)
            .max(1);
        let active_buckets: Vec<&mima_core::analytics::AnalyticsBucket> = report
            .buckets
            .iter()
            .filter(|b| b.totals.events > 0)
            .collect();

        let mut page = gpui::div()
            .id("analytics-page")
            .flex()
            .flex_col()
            .gap(px(20.))
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pr(px(6.));

        // Header
        page = page.child(self.render_analytics_header(cx));

        if !analytics_on {
            page = page.child(
                gpui::div()
                    .w_full()
                    .px(px(16.))
                    .py(px(12.))
                    .rounded_lg()
                    .bg(rgb(surface_alt()))
                    .border_1()
                    .border_color(rgb(border()))
                    .text_sm()
                    .text_color(rgb(text_secondary()))
                    .child("Analytics collection is disabled in Settings → Storage. Existing local history is shown below."),
            );
        }

        // Controls
        page = page.child(self.render_analytics_controls(
            period,
            &selected_project,
            &all_projects,
            cx,
        ));

        // Summary cards
        page = page.child(self.render_analytics_summary_cards(
            &report,
            &period_projects,
            &selected_project,
        ));

        // Charts row
        let charts_row = gpui::div()
            .flex()
            .flex_wrap()
            .gap(px(16.))
            .w_full()
            .child(self.render_analytics_activity_chart(
                &report,
                period,
                max_strings,
                max_images,
            ))
            .child(self.render_analytics_token_chart(
                &report,
                token_filter,
                max_tokens,
            ));
        page = page.child(charts_row);

        // Active period details table
        page = page.child(self.render_analytics_activity_card(
            &report,
            &active_buckets,
            token_filter,
            max_tokens,
        ));

        // Projects table
        page = page.child(self.render_analytics_projects_card(
            period,
            &period_projects,
            &selected_project,
            cx,
        ));

        // Models & providers table
        page = page.child(self.render_analytics_models_card(&report, max_model_tokens));

        page
    }

    fn analytics_section_label(text: &'static str) -> gpui::Div {
        gpui::div()
            .text_xs()
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(rgb(text_faint()))
            .child(text)
    }
}

include!("analytics_page/01_header_controls.rs");
include!("analytics_page/02_summary_activity_chart.rs");
include!("analytics_page/03_token_chart.rs");
include!("analytics_page/04_activity_card.rs");
include!("analytics_page/05_projects_card.rs");
include!("analytics_page/06_models_card.rs");
