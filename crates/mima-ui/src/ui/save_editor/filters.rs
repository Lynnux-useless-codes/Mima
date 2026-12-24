impl AppState {
    /// Filter card for the Save Editor: name/value searches, type chips, view
    /// toggles, and match counts.
    fn render_save_editor_filters(
        &self,
        page: gpui::Div,
        total: usize,
        bools: usize,
        ints: usize,
        floats: usize,
        strs: usize,
        kind_filter: SaveKindFilter,
        name_focused: bool,
        value_focused: bool,
        visible_count: usize,
        filters_active: bool,
        nested_active: bool,
        scope_leaf_count: usize,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        let mut page = page;
        let filter_top = gpui::div()
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .child(save_filter_input(
                "save-filter-input",
                &self.save_filter,
                &self.save_filter_edit,
                "Search keys…",
                &self.save_filter_focus,
                name_focused,
                SaveFilterField::Name,
                cx,
            ))
            .child(save_filter_input(
                "save-value-filter-input",
                &self.save_value_filter,
                &self.save_value_filter_edit,
                "Search values…",
                &self.save_value_filter_focus,
                value_focused,
                SaveFilterField::Value,
                cx,
            ));

        let mut filter_bottom = gpui::div()
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .child(
                gpui::div()
                    .text_xs()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(text_faint()))
                    .child("TYPE"),
            );

        let kind_chips = [
            (SaveKindFilter::All, "All", total),
            (SaveKindFilter::Bool, "Bool", bools),
            (SaveKindFilter::Int, "Int", ints),
            (SaveKindFilter::Float, "Float", floats),
            (SaveKindFilter::Str, "Text", strs),
        ];
        for (ki, (filter, label, count)) in kind_chips.into_iter().enumerate() {
            let active = kind_filter == filter;
            filter_bottom = filter_bottom.child(
                gpui::div()
                    .id(("save-kind-filter", ki))
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_3()
                    .py_1()
                    .rounded_full()
                    .bg(if active {
                        rgb(accent())
                    } else {
                        rgb(surface_alt())
                    })
                    .text_xs()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(if active {
                        rgb(0xFFFFFF)
                    } else {
                        rgb(text_secondary())
                    })
                    .hover(move |s| if active { s.opacity(0.9) } else { s.bg(rgb(border())) })
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev, _w, cx| {
                            state.save_kind_filter = filter;
                            state.save_scroll = gpui::UniformListScrollHandle::new();
                            cx.notify();
                        },
                    ))
                    .child(label)
                    .child(gpui::div().opacity(0.75).child(count.to_string())),
            );
        }
        filter_bottom = filter_bottom.child(gpui::div().flex_1());
        if filters_active {
            filter_bottom = filter_bottom.child(
                gpui::div()
                    .id("save-clear-filters")
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .text_xs()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(accent()))
                    .hover(|s| s.bg(rgb(surface_alt())))
                    .on_click(cx.listener(|state: &mut Self, _ev, _w, cx| {
                        state.save_filter.clear();
                        state.save_filter_edit.reset("");
                        state.save_value_filter.clear();
                        state.save_value_filter_edit.reset("");
                        state.save_kind_filter = SaveKindFilter::All;
                        state.save_scroll = gpui::UniformListScrollHandle::new();
                        cx.notify();
                    }))
                    .child("Clear filters"),
            );
        }
        if !filters_active {
            filter_bottom = filter_bottom.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        gpui::div()
                            .id("save-view-nested")
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(if nested_active {
                                rgb(accent())
                            } else {
                                rgb(surface_alt())
                            })
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(if nested_active {
                                rgb(0xFFFFFF)
                            } else {
                                rgb(text_secondary())
                            })
                            .hover(move |s| {
                                if nested_active {
                                    s.opacity(0.9)
                                } else {
                                    s.bg(rgb(border()))
                                }
                            })
                            .on_click(cx.listener(
                                move |state: &mut Self, _ev, _w, cx| {
                                    state.save_nested_view = true;
                                    state.save_scroll =
                                        gpui::UniformListScrollHandle::new();
                                    cx.notify();
                                },
                            ))
                            .child("Nested"),
                    )
                    .child(
                        gpui::div()
                            .id("save-view-flat")
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(if !nested_active {
                                rgb(accent())
                            } else {
                                rgb(surface_alt())
                            })
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(if !nested_active {
                                rgb(0xFFFFFF)
                            } else {
                                rgb(text_secondary())
                            })
                            .hover(move |s| {
                                if !nested_active {
                                    s.opacity(0.9)
                                } else {
                                    s.bg(rgb(border()))
                                }
                            })
                            .on_click(cx.listener(
                                move |state: &mut Self, _ev, _w, cx| {
                                    state.save_nested_view = false;
                                    state.save_scroll =
                                        gpui::UniformListScrollHandle::new();
                                    cx.notify();
                                },
                            ))
                            .child("Flat"),
                    ),
            );
        }
        let showing_text = if nested_active {
            if scope_leaf_count == total {
                format!("{total} fields")
            } else {
                format!("{scope_leaf_count} of {total} fields")
            }
        } else {
            format!("Showing {visible_count} of {total}")
        };
        filter_bottom = filter_bottom.child(
            gpui::div()
                .text_xs()
                .text_color(rgb(text_faint()))
                .child(showing_text),
        );

        page = page.child(
            gpui::div()
                .flex()
                .flex_col()
                .gap_3()
                .w_full()
                .px_4()
                .py_3()
                .bg(rgb(surface()))
                .border_1()
                .border_color(rgb(border()))
                .rounded_lg()
                .child(filter_top)
                .child(filter_bottom),
        );
        page
    }
}
