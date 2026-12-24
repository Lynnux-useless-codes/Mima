impl AppState {
    fn render_cheats_launch_report(
        &self,
        selected_path: &str,
        report: &CheatLaunchReport,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        let selected_log_path = selected_path.to_string();
        let report_color = if report.is_error { red() } else { border() };
        let mut report_box = gpui::div()
            .flex()
            .flex_col()
            .gap_2()
            .w_full()
            .p_3()
            .rounded_md()
            .bg(rgb(surface_alt()))
            .border_1()
            .border_color(rgb(report_color))
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .min_w_0()
                    .child(
                        gpui::div()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .flex_1()
                            .min_w_0()
                            .child(
                                gpui::div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(if report.is_error {
                                        red()
                                    } else {
                                        text_primary()
                                    }))
                                    .child(report.heading.clone()),
                            )
                            .child(
                                gpui::div()
                                    .w_full()
                                    .min_w_0()
                                    .text_xs()
                                    .text_color(rgb(text_secondary()))
                                    .cjk_font_for(&report.detail)
                                    .child(report.detail.clone()),
                            ),
                    )
                    .child(
                        gpui::div()
                            .id("cheats-report-open-log")
                            .px_2()
                            .py(px(4.))
                            .rounded_md()
                            .bg(rgb(surface()))
                            .border_1()
                            .border_color(rgb(border()))
                            .text_xs()
                            .text_color(rgb(text_secondary()))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                move |state: &mut Self,
                                      _ev: &gpui::ClickEvent,
                                      _w,
                                      cx| {
                                    state.open_cheat_game_log(
                                        selected_log_path.clone(),
                                        cx,
                                    );
                                },
                            ))
                            .child("Open log"),
                    )
                    .child(
                        gpui::div()
                            .id("cheats-report-dismiss")
                            .px_2()
                            .py(px(4.))
                            .rounded_md()
                            .bg(rgb(surface()))
                            .border_1()
                            .border_color(rgb(border()))
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                |state: &mut Self,
                                 _ev: &gpui::ClickEvent,
                                 _w,
                                 cx| {
                                    state.cheat_last_launch = None;
                                    cx.notify();
                                },
                            ))
                            .child("Dismiss"),
                    ),
            );
        if report.log_tail.is_empty() {
            report_box = report_box.child(
                gpui::div()
                    .text_xs()
                    .text_color(rgb(text_faint()))
                    .child("Log is empty."),
            );
        } else {
            let mut tail = gpui::div()
                .id("cheats-exit-log-tail")
                .flex()
                .flex_col()
                .gap(px(1.))
                .w_full()
                .max_h(px(180.))
                .overflow_y_scroll()
                .p_2()
                .rounded_md()
                .bg(rgb(surface()))
                .border_1()
                .border_color(rgb(border()));
            for line in &report.log_tail {
                tail = tail.child(
                    gpui::div()
                        .w_full()
                        .min_w_0()
                        .text_xs()
                        .text_color(rgb(text_secondary()))
                        .cjk_font_for(line)
                        .child(line.clone()),
                );
            }
            report_box = report_box.child(tail);
        }
        report_box
    }
}
