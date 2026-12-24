impl AppState {
    fn render_status_bar(&self) -> gpui::Div {
        let mut statusbar = gpui::div()
            .flex()
            .items_center()
            .gap_2()
            .px_6()
            .py_1()
            .w_full()
            .child(
                gpui::div()
                    .w_2()
                    .h_2()
                    .rounded_full()
                    .bg(if self.loading { rgb(yellow()) } else { rgb(green()) }),
            )
            .child(
                gpui::div()
                    .flex_1()
                    .text_sm()
                    .cjk_font_for(&self.log_line)
                    .text_color(rgb(text_secondary()))
                    .child(self.log_line.clone()),
            );
        if self.loading {
            statusbar = statusbar.child(
                gpui::div()
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child("working…"),
            );
        }
        statusbar
    }

    fn render_footer_badges(&self, cx: &mut gpui::Context<Self>) -> gpui::Div {
        let mut footer = gpui::div()
            .flex()
            .items_center()
            .gap_3()
            .px_6()
            .py_2()
            .justify_end();

        footer = footer.child(
            gpui::div()
                .id("ollama-badge")
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_1()
                .bg(rgb(surface()))
                .border_1()
                .border_color(rgb(border()))
                .rounded_full()
                .hover(|s| s.bg(rgb(surface_alt())))
                .on_click(cx.listener(
                    |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                        state.check_ollama_once(cx);
                        cx.notify();
                    },
                ))
                .child(
                    gpui::div()
                        .text_sm()
                        .text_color(rgb(text_secondary()))
                        .child(self.settings.provider.label()),
                )
                .child(gpui::div().w_2().h_2().rounded_full().bg(match self.ollama_ok {
                    Some(true) => rgb(green()),
                    Some(false) => rgb(red()),
                    None => rgb(text_faint()),
                })),
        );

        footer = footer.child(
            gpui::div()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_1()
                .bg(rgb(surface_alt()))
                .border_1()
                .border_color(rgb(border()))
                .rounded_full()
                .child(
                    gpui::div()
                        .text_sm()
                        .text_color(rgb(text_faint()))
                        .child("Powered by Rust & GPUI"),
                ),
        );
        footer
    }
}
