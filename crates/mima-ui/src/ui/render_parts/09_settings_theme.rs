impl AppState {
    fn render_settings_theme_card(&self, cx: &mut gpui::Context<Self>) -> gpui::Stateful<gpui::Div> {
        let mut theme_card = gpui::div()
            .id("theme-card")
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
                    .text_sm()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(text_faint()))
                    .child("INTERFACE"),
            );

        let mut theme_row = gpui::div().flex().items_center().gap_1().flex_wrap();
        for (i, (key, label)) in [
            ("light", "Light"),
            ("dark", "Dark"),
            ("dracula", "Dracula"),
            ("custom", "Custom"),
        ]
        .iter()
        .copied()
        .enumerate()
        {
            let selected = self.settings.theme == key;
            theme_row = theme_row.child(
                gpui::div()
                    .id(("theme", i))
                    .px_3()
                    .py_1()
                    .rounded_sm()
                    .text_sm()
                    .bg(if selected { rgb(accent()) } else { rgb(surface_alt()) })
                    .text_color(if selected {
                        rgb(cta_text())
                    } else {
                        rgb(text_secondary())
                    })
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            state.settings.theme = key.to_string();
                            save_settings(&state.settings);
                            apply_theme(key);
                            cx.notify();
                        },
                    ))
                    .child(label.to_string()),
            );
        }
        theme_card = theme_card.child(theme_row);
        theme_card = theme_card.child(
            gpui::div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    gpui::div()
                        .text_sm()
                        .text_color(rgb(text_secondary()))
                        .child("Custom theme file"),
                )
                .child(gpui::div().flex_1())
                .child(
                    gpui::div()
                        .text_sm()
                        .text_color(rgb(text_primary()))
                        .child(
                            custom_theme_path()
                                .map(|p| short_path(&p))
                                .unwrap_or_else(|| "—".into()),
                        ),
                ),
        );
        theme_card = theme_card.child(
            gpui::div()
                .w_full()
                .min_w_0()
                .text_sm()
                .text_color(rgb(text_faint()))
                .child("Pick Custom, then edit custom.theme (hex colors) — reselect Custom to reload."),
        );
        theme_card
    }
}
