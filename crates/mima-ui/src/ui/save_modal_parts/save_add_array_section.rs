impl AppState {
    fn save_add_array_section(
        &self,
        mut body: gpui::Stateful<gpui::Div>,
        template: Option<&InferredTemplate>,
        selected_kind: SaveAddType,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        if let Some(t) = template {
            body = body.child(
                gpui::div()
                    .text_xs()
                    .text_color(rgb(text_secondary()))
                    .child(format!(
                        "New item inferred from {} existing item{} in this array. You can edit every value after adding, before saving.",
                        t.source_count,
                        if t.source_count == 1 { "" } else { "s" }
                    )),
            );
            if !t.fields.is_empty() {
                let mut list = gpui::div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .bg(rgb(surface_alt()))
                    .border_1()
                    .border_color(rgb(border()))
                    .rounded_md()
                    .overflow_hidden();
                for f in &t.fields {
                    let mut line = format!(
                        "{} · in {}/{} objects",
                        f.summary, f.occurrences, f.total
                    );
                    if f.unique {
                        line.push_str(" · unique — edit after adding");
                    }
                    list = list.child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .w_full()
                            .min_w_0()
                            .h(px(42.))
                            .px_3()
                            .border_b_1()
                            .border_color(rgb(border_soft()))
                            .child(save_row_key_canvas(
                                &f.key,
                                &line,
                                rgb(if f.unique { yellow() } else { text_faint() }),
                            )),
                    );
                }
                body = body.child(list);
            } else {
                body = body.child(
                    gpui::div()
                        .flex()
                        .items_center()
                        .w_full()
                        .h(px(42.))
                        .px_3()
                        .bg(rgb(surface_alt()))
                        .border_1()
                        .border_color(rgb(border()))
                        .rounded_md()
                        .child(save_row_key_canvas(
                            "New value",
                            &t.summary,
                            rgb(text_faint()),
                        )),
                );
            }
        } else {
            body = body
                .child(
                    gpui::div()
                        .text_xs()
                        .text_color(rgb(text_secondary()))
                        .child("This array is empty, so there are no existing items to infer a shape from. Choose the type for the new item:"),
                )
                .child(type_chips_row(selected_kind, cx))
                .child(
                    gpui::div()
                        .flex()
                        .items_center()
                        .w_full()
                        .h(px(42.))
                        .px_3()
                        .bg(rgb(surface_alt()))
                        .border_1()
                        .border_color(rgb(border()))
                        .rounded_md()
                        .child(save_row_key_canvas(
                            "New item",
                            &inferred_summary_for_value(&selected_kind.default_value()),
                            rgb(text_faint()),
                        )),
                );
        }
        body
    }
}
