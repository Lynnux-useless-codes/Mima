impl AppState {
    fn render_analytics_projects_card(
        &self,
        _period: AnalyticsPeriod,
        period_projects: &[mima_core::analytics::ProjectAnalytics],
        selected_project: &Option<String>,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let mut projects_card = gpui::div()
            .id("analytics-projects")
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
                            .child(Self::analytics_section_label("PROJECTS"))
                            .child(
                                gpui::div()
                                    .text_xs()
                                    .text_color(rgb(text_faint()))
                                    .child("Click a project row to filter all analytics"),
                            ),
                    )
                    .child(gpui::div().flex_1())
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child(format!(
                                "{} project(s) active in this period",
                                period_projects.len()
                            )),
                    ),
            );
        if period_projects.is_empty() {
            projects_card = projects_card.child(
                gpui::div()
                    .py(px(8.))
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("No project activity in this period."),
            );
        } else {
            projects_card = projects_card.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(10.))
                    .pb(px(8.))
                    .border_b_1()
                    .border_color(rgb(border_soft()))
                    .child(gpui::div().flex_1().text_xs().text_color(rgb(text_faint())).child("PROJECT"))
                    .child(gpui::div().w(px(120.)).text_xs().text_color(rgb(text_faint())).child("LAST ACTIVE"))
                    .child(gpui::div().w(px(80.)).text_xs().text_color(rgb(text_faint())).child("STRINGS"))
                    .child(gpui::div().w(px(76.)).text_xs().text_color(rgb(text_faint())).child("IMAGES"))
                    .child(gpui::div().w(px(190.)).text_xs().text_color(rgb(text_faint())).child("TOKENS")),
            );
            for (pi, project) in period_projects.iter().enumerate() {
                let selected = selected_project.as_deref() == Some(project.project_id.as_str());
                let pid = project.project_id.clone();
                let mut name_col = gpui::div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .flex_1()
                    .min_w_0()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_primary()))
                            .child(if project.project_name.trim().is_empty() {
                                "No project".to_string()
                            } else {
                                project.project_name.clone()
                            }),
                    );
                if !project.project_path.trim().is_empty()
                    && project.project_path != project.project_name
                {
                    name_col = name_col.child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .truncate()
                            .child(project.project_path.clone()),
                    );
                }
                let mut token_cell = gpui::div()
                    .w(px(190.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(accent()))
                            .child(format!("in {}", format_token_count(project.totals.input_tokens()))),
                    )
                    .child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(green()))
                            .child(format!("out {}", format_token_count(project.totals.output_tokens()))),
                    );
                if project.totals.tokens_estimated {
                    token_cell = token_cell.child(
                        gpui::div()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child("est."),
                    );
                }
                projects_card = projects_card.child(
                    gpui::div()
                        .id(("analytics-project-row", pi))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .px(px(10.))
                        .py(px(10.))
                        .rounded_md()
                        .bg(if selected {
                            rgb(surface_alt())
                        } else {
                            rgb(surface())
                        })
                        .border_1()
                        .border_color(if selected {
                            rgb(accent())
                        } else {
                            rgb(surface())
                        })
                        .hover(|s| s.bg(rgb(surface_alt())))
                        .on_click(cx.listener(
                            move |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                                state.analytics_project_filter =
                                    if state.analytics_project_filter.as_deref()
                                        == Some(pid.as_str())
                                    {
                                        None
                                    } else {
                                        Some(pid.clone())
                                    };
                                cx.notify();
                            },
                        ))
                        .child(name_col)
                        .child(
                            gpui::div()
                                .w(px(120.))
                                .text_xs()
                                .text_color(rgb(text_secondary()))
                                .child(format_relative_ts(project.last_ts)),
                        )
                        .child(
                            gpui::div()
                                .w(px(80.))
                                .text_sm()
                                .text_color(rgb(text_primary()))
                                .child(format_count(project.totals.strings)),
                        )
                        .child(
                            gpui::div()
                                .w(px(76.))
                                .text_sm()
                                .text_color(rgb(text_primary()))
                                .child(format_count(project.totals.images)),
                        )
                        .child(token_cell),
                );
            }
        }
        projects_card
    }
}
