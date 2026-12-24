impl AppState {
    fn render_analytics_header(
        &self,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        gpui::div()
            .flex()
            .items_center()
            .gap(px(16.))
            .w_full()
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                gpui::div()
                                    .text_2xl()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(text_primary()))
                                    .child("Analytics"),
                            )
                            .child(
                                gpui::div()
                                    .px(px(8.))
                                    .py(px(2.))
                                    .rounded_full()
                                    .bg(rgb(surface_alt()))
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(rgb(green()))
                                    .child("LOCAL ONLY"),
                            ),
                    )
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Local-only usage history — stored on this computer and never uploaded."),
                    ),
            )
            .child(gpui::div().flex_1())
            .child(
                gpui::div()
                    .id("analytics-refresh-btn")
                    .px(px(14.))
                    .py(px(7.))
                    .rounded_md()
                    .bg(rgb(surface_alt()))
                    .border_1()
                    .border_color(rgb(border()))
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(text_secondary()))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            state.analytics_events =
                                mima_core::analytics::load_analytics_events();
                            state.log(format!(
                                "Analytics: loaded {} local event(s)",
                                state.analytics_events.len()
                            ));
                            cx.notify();
                        },
                    ))
                    .child("↻ Refresh"),
            )
    }
}

impl AppState {
    fn render_analytics_controls(
        &self,
        period: AnalyticsPeriod,
        selected_project: &Option<String>,
        all_projects: &[mima_core::analytics::ProjectAnalytics],
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let button_style = |selected: bool| -> gpui::Div {
            gpui::div()
                .px(px(12.))
                .py(px(6.))
                .rounded_md()
                .text_sm()
                .font_weight(gpui::FontWeight::MEDIUM)
                .bg(if selected {
                    rgb(accent())
                } else {
                    rgb(surface_alt())
                })
                .text_color(if selected {
                    rgb(cta_text())
                } else {
                    rgb(text_secondary())
                })
                .hover(|s| s.bg(rgb(border())))
        };
        let mut controls = gpui::div()
            .id("analytics-controls")
            .flex()
            .flex_col()
            .gap(px(16.))
            .w_full()
            .p(px(20.))
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg();

        let mut period_row = gpui::div().flex().items_center().gap(px(6.)).flex_wrap();
        for (i, p) in [
            AnalyticsPeriod::Hourly,
            AnalyticsPeriod::Daily,
            AnalyticsPeriod::Weekly,
            AnalyticsPeriod::Monthly,
            AnalyticsPeriod::Yearly,
            AnalyticsPeriod::AllTime,
        ]
        .iter()
        .copied()
        .enumerate()
        {
            let selected = period == p;
            let btn = button_style(selected);
            period_row = period_row.child(
                btn.id(("analytics-period", i))
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            state.analytics_period = p;
                            cx.notify();
                        },
                    ))
                    .child(p.label()),
            );
        }
        let period_group = gpui::div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(Self::analytics_section_label("TIME PERIOD"))
            .child(period_row)
            .child(
                gpui::div()
                    .text_xs()
                    .text_color(rgb(text_faint()))
                    .child(period.hint()),
            );

        let mut token_row = gpui::div().flex().items_center().gap(px(6.)).flex_wrap();
        for (i, (filter, label, color)) in [
            (TokenFilter::Both, "Both", rgb(accent())),
            (TokenFilter::Input, "Input", rgb(accent())),
            (TokenFilter::Output, "Output", rgb(green())),
        ]
        .into_iter()
        .enumerate()
        {
            let selected = self.analytics_token_filter == filter;
            let btn = button_style(selected);
            token_row = token_row.child(
                btn.id(("analytics-token-filter", i))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            state.analytics_token_filter = filter;
                            cx.notify();
                        },
                    ))
                    .child(
                        gpui::div()
                            .w(px(8.))
                            .h(px(8.))
                            .rounded_full()
                            .bg(if selected { rgb(cta_text()) } else { color }),
                    )
                    .child(label),
            );
        }
        let token_group = gpui::div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(Self::analytics_section_label("TOKEN DISPLAY"))
            .child(token_row)
            .child(
                gpui::div()
                    .text_xs()
                    .text_color(rgb(text_faint()))
                    .child("Input tokens are blue; output tokens are green."),
            );

        controls = controls.child(
            gpui::div()
                .flex()
                .items_start()
                .gap(px(36.))
                .flex_wrap()
                .child(period_group)
                .child(token_group)
                .child(gpui::div().flex_1()),
        );

        let mut project_row = gpui::div().flex().items_center().gap(px(6.)).flex_wrap();
        project_row = project_row.child(
            button_style(selected_project.is_none())
                .id("analytics-project-all")
                .on_click(cx.listener(
                    |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                        state.analytics_project_filter = None;
                        cx.notify();
                    },
                ))
                .child("All projects"),
        );
        for (pi, project) in all_projects.iter().enumerate() {
            let selected = selected_project.as_deref() == Some(project.project_id.as_str());
            let pid = project.project_id.clone();
            let label = if project.project_name.trim().is_empty() {
                "No project".to_string()
            } else {
                project.project_name.clone()
            };
            project_row = project_row.child(
                button_style(selected)
                    .id(("analytics-project-filter", pi))
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            state.analytics_project_filter = Some(pid.clone());
                            cx.notify();
                        },
                    ))
                    .child(label),
            );
        }
        controls = controls.child(
            gpui::div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(Self::analytics_section_label("PROJECT FILTER"))
                .child(project_row),
        );
        controls
    }
}
