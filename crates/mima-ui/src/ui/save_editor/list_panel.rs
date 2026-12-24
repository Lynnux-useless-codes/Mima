impl AppState {
    /// Save Editor list panel: sticky column header, empty/loading message, and
    /// the virtualized field list.
    fn render_save_editor_list_panel(
        &self,
        page: gpui::Div,
        list_rows: Vec<SaveListRow>,
        total: usize,
        nested_active: bool,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        let mut page = page;
        let header = gpui::div()
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .py_2()
            .w_full()
            .bg(rgb(surface_alt()))
            .border_b_1()
            .border_color(rgb(border_soft()))
            .child(
                gpui::div()
                    .flex_1()
                    .text_xs()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(text_faint()))
                    .child("KEY"),
            )
            .child(
                gpui::div()
                    .w(px(84.))
                    .flex()
                    .justify_center()
                    .text_xs()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(text_faint()))
                    .child("TYPE"),
            )
            .child(
                gpui::div()
                    .w(px(300.))
                    .text_xs()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(text_faint()))
                    .child("VALUE"),
            );

        let mut list_panel = gpui::div()
            .id("save-editor-list-panel")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .overflow_hidden()
            .child(header);
        if list_rows.is_empty() {
            list_panel = list_panel.child(
                gpui::div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .items_center()
                    .justify_center()
                    .py_10()
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .child(if total == 0 {
                        "No editable values in this save."
                    } else if nested_active {
                        "No editable values at this level."
                    } else {
                        "No keys match the current filters."
                    }),
            );
        } else {
            let rows = std::sync::Arc::new(list_rows);
            let weak = cx.entity().downgrade();
            let list = gpui::uniform_list(
                "save-editor-list",
                rows.len(),
                move |range, w, cx: &mut App| {
                    let rows = rows.clone();
                    let Some(entity) = weak.upgrade() else {
                        return Vec::new();
                    };
                    let state = entity.read(cx);
                    range
                        .map(|vi| match &rows[vi] {
                            SaveListRow::Container(container) => {
                                state.render_save_editor_container_row(container, &weak)
                            }
                            SaveListRow::Leaf { idx, label } => {
                                state.render_save_editor_leaf_row(*idx, label, w, &weak)
                            }
                        })
                        .collect()
                },
            )
            .w_full()
            .h_full()
            .track_scroll(self.save_scroll.clone());
            list_panel = list_panel.child(
                gpui::div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(list),
            );
        }
        page = page.child(list_panel);
        page
    }
}
