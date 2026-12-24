impl AppState {
    fn render_project_settings_applied_tab(
        &self,
        mut content: gpui::Stateful<gpui::Div>,
        cx: &mut gpui::Context<Self>,
        applied_files: &[String],
        applied_plugins: usize,
    ) -> gpui::Stateful<gpui::Div> {
        let mut card = gpui::div()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .child(
                gpui::div()
                    .text_sm()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(text_faint()))
                    .child("APPLIED FILES"),
            )
            .child(
                gpui::div()
                    .text_xs()
                    .text_color(rgb(text_faint()))
                    .child(
                        "Restore one file to its original text while keeping the others \
                         applied. Translations stay saved in Mima.",
                    ),
            );

        if applied_files.is_empty() {
            card = card.child(
                gpui::div()
                    .text_sm()
                    .text_color(rgb(text_secondary()))
                    .child("No applied translations. Apply from the editor first."),
            );
        } else {
            if applied_plugins > 0 {
                card = card.child(
                    gpui::div()
                        .text_xs()
                        .text_color(rgb(text_faint()))
                        .child(format!(
                            "{applied_plugins} plugin script(s) backed up."
                        )),
                );
            }
            card = card.child(
                gpui::div()
                    .id("undo-all-applied")
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(surface_alt()))
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(text_primary()))
                    .hover(|s| s.bg(rgb(border())))
                    .on_click(cx.listener(
                        |state: &mut Self, _ev, _w, cx| {
                            state.undo_translations(cx);
                            cx.notify();
                        },
                    ))
                    .child("↺ Undo all"),
            );

            let mut list = gpui::div().flex().flex_col().gap_1();
            for (index, file) in applied_files.iter().enumerate() {
                let display = file
                    .strip_prefix("root:")
                    .unwrap_or(file.as_str())
                    .to_string();
                let is_plugin = display.starts_with("js/plugins");
                let file_for_click = file.clone();
                let mut row = gpui::div()
                    .id(("applied-file", index))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .bg(rgb(surface_alt()))
                    .rounded_md()
                    .child(
                        gpui::div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .text_color(rgb(text_primary()))
                            .child(display),
                    );
                if is_plugin {
                    row = row.child(
                        gpui::div()
                            .px_2()
                            .py(px(1.))
                            .rounded_sm()
                            .bg(rgb(surface()))
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child("plugin"),
                    );
                }
                row = row.child(
                    gpui::div()
                        .id(("undo-applied-file", index))
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .bg(rgb(surface()))
                        .text_sm()
                        .text_color(rgb(text_secondary()))
                        .hover(|s| s.bg(rgb(border())))
                        .on_click(cx.listener(
                            move |state: &mut Self, _ev, _w, cx| {
                                state.undo_applied_file(file_for_click.clone(), cx);
                            },
                        ))
                        .child("↺ Undo"),
                );
                list = list.child(row);
            }
            card = card.child(list);
        }

        content = content.child(card);
        content
    }
}
