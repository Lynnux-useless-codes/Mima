impl AppState {
    fn render_settings_checks_card(&self, cx: &mut gpui::Context<Self>) -> gpui::Stateful<gpui::Div> {
        let ok_count = self
            .system_checks
            .iter()
            .filter(|i| i.status == CheckStatus::Ok)
            .count();
        let warn_count = self
            .system_checks
            .iter()
            .filter(|i| i.status == CheckStatus::Warning)
            .count();
        let error_count = self
            .system_checks
            .iter()
            .filter(|i| i.status == CheckStatus::Error)
            .count();
        let mut checks_card = gpui::div()
            .id("checks-card")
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
                    .gap_2()
                    .child(
                        gpui::div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .flex_1()
                            .min_w_0()
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(text_faint()))
                                    .child("SYSTEM CHECK"),
                            )
                            .child(
                                gpui::div()
                                    .text_xs()
                                    .text_color(rgb(text_secondary()))
                                    .child("Checks local tools, the active AI provider, fonts/images and storage. Missing optional tools only disable the features that need them."),
                            ),
                    )
                    .child(
                        gpui::div()
                            .id("checks-refresh-btn")
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(cta()))
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(cta_text()))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(cta_hover())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev, _w, cx| {
                                    state.run_system_checks(cx);
                                },
                            ))
                            .child(if self.system_checks_loading {
                                "Checking…"
                            } else {
                                "Run checks"
                            }),
                    ),
            );
        if self.system_checks_loading && self.system_checks.is_empty() {
            checks_card = checks_card.child(
                gpui::div()
                    .text_sm()
                    .text_color(rgb(text_secondary()))
                    .child("Checking local tools and provider connection…"),
            );
        } else if self.system_checks_loaded {
            if self.system_checks_at_ms > 0 {
                checks_card = checks_card.child(
                    gpui::div()
                        .text_xs()
                        .text_color(rgb(text_faint()))
                        .child(format!(
                            "Last checked {}",
                            mima_core::format_unix_ms_utc(self.system_checks_at_ms)
                        )),
                );
            }
            checks_card = checks_card.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        gpui::div()
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .bg(rgb(surface_alt()))
                            .text_xs()
                            .text_color(rgb(green()))
                            .child(format!("{ok_count} OK")),
                    )
                    .child(
                        gpui::div()
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .bg(rgb(surface_alt()))
                            .text_xs()
                            .text_color(rgb(if warn_count > 0 {
                                yellow()
                            } else {
                                text_faint()
                            }))
                            .child(format!("{warn_count} warning{}", if warn_count == 1 { "" } else { "s" })),
                    )
                    .child(
                        gpui::div()
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .bg(rgb(surface_alt()))
                            .text_xs()
                            .text_color(rgb(if error_count > 0 {
                                red()
                            } else {
                                text_faint()
                            }))
                            .child(format!("{error_count} error{}", if error_count == 1 { "" } else { "s" })),
                    ),
            );
            let mut last_category = String::new();
            for item in &self.system_checks {
                if item.category != last_category {
                    last_category = item.category.clone();
                    checks_card = checks_card.child(
                        gpui::div()
                            .pt_1()
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_faint()))
                            .child(item.category.to_uppercase()),
                    );
                }
                let (dot, badge, badge_color) = match item.status {
                    CheckStatus::Ok => (green(), "OK", green()),
                    CheckStatus::Warning => (yellow(), "WARN", yellow()),
                    CheckStatus::Error => (red(), "ERROR", red()),
                };
                let mut row = gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .w_full()
                    .min_w_0()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(rgb(surface_alt()))
                    .border_1()
                    .border_color(rgb(border()))
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .w_full()
                            .child(gpui::div().w_2().h_2().rounded_full().bg(rgb(dot)))
                            .child(
                                gpui::div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(rgb(text_primary()))
                                    .child(item.label.clone()),
                            )
                            .child(
                                gpui::div()
                                    .px_2()
                                    .py(px(1.))
                                    .rounded_sm()
                                    .bg(rgb(surface()))
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(badge_color))
                                    .child(badge),
                            ),
                    )
                    .child(
                        gpui::div()
                            .w_full()
                            .min_w_0()
                            .text_xs()
                            .text_color(rgb(text_secondary()))
                            .child(item.detail.clone()),
                    );
                if let Some(hint) = &item.hint {
                    row = row.child(
                        gpui::div()
                            .w_full()
                            .min_w_0()
                            .text_xs()
                            .text_color(rgb(yellow()))
                            .child(format!("Fix: {hint}")),
                    );
                }
                checks_card = checks_card.child(row);
            }
        } else {
            checks_card = checks_card.child(
                gpui::div()
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("Click Run checks to inspect this computer."),
            );
        }
        checks_card
    }
}
