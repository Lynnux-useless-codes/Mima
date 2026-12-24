impl AppState {
    fn append_projects_dashboard(
        &self,
        mut content: gpui::Div,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        // Header
        content = content.child(
            gpui::div()
                .flex()
                .items_center()
                .w_full()
                .mb_4()
                .child(
                    gpui::div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            gpui::div()
                                .text_2xl()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(text_primary()))
                                .child("Projects"),
                        )
                        .child(
                            gpui::div()
                                .text_sm()
                                .text_color(rgb(text_secondary()))
                                .child("Each project translates one game, from Japanese or any of 30+ source languages."),
                        ),
                )
                .child(gpui::div().flex_1())
                .child(
                    gpui::div()
                        .id("new-project-btn")
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_4()
                        .py_2()
                        .bg(rgb(cta()))
                        .rounded_md()
                        .text_sm()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(cta_text()))
                        .opacity(if self.loading { 0.5 } else { 1.0 })
                        .hover(|s| s.bg(rgb(cta_hover())))
                        .on_click(cx.listener(|state: &mut Self, _ev: &gpui::ClickEvent, w, cx| {
                            state.new_project(w, cx);
                            cx.notify();
                        }))
                        .child("+ New Project"),
                ),
        );

        if self.loading {
            // ── Loading card ──
            content = content.child(
                gpui::div()
                    .id("loading-card")
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_4()
                    .w_full()
                    .py_16()
                    .bg(rgb(surface()))
                    .border_1()
                    .border_color(rgb(border()))
                    .rounded_lg()
                    .child(
                        gpui::div()
                            .w_3()
                            .h_3()
                            .rounded_full()
                            .bg(rgb(accent()))
                            .with_animation(
                                "loading-pulse",
                                gpui::Animation::new(std::time::Duration::from_millis(900))
                                    .repeat(),
                                |el, delta| {
                                    let pulse = 1.0 - (2.0 * delta - 1.0).abs();
                                    el.opacity(0.25 + 0.75 * pulse)
                                },
                            ),
                    )
                    .child(
                        gpui::div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_primary()))
                            .child("Loading project…"),
                    )
                    .child(
                        gpui::div()
                            .max_w(px(560.))
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .truncate()
                            .child(self.log_line.clone()),
                    )
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_faint()))
                            .child(
                                "Scanning data files and extracting strings. \
                                 Large games can take a few seconds.",
                            ),
                    ),
            );
        } else if self.projects.is_empty() {
            // Empty state card — sized to content
            content = content.child(
                gpui::div()
                    .id("empty-state")
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_4()
                    .w_full()
                    .py_16()
                    .bg(rgb(surface()))
                    .border_1()
                    .border_color(rgb(border()))
                    .rounded_lg()
                    .child(
                        gpui::div()
                            .text_xl()
                            .text_color(rgb(text_faint()))
                            .child("📁"),
                    )
                    .child(
                        gpui::div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_secondary()))
                            .child("No projects yet"),
                    )
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_faint()))
                            .child("Click + New Project and pick a game folder to create your first project."),
                    ),
            );
        } else {
            content = content.child(self.render_projects_grid(cx));
        }
        content
    }
}
