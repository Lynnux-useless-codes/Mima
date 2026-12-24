impl AppState {
    /// Save Editor page: file actions, filters (key/value/type), and editable
    /// value rows (bool toggles, number/string text fields).
    fn render_save_editor(
        &self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        let has_save = self.save_loaded.is_some();
        let path_label = self
            .save_path
            .clone()
            .unwrap_or_else(|| "No save loaded".into());
        let dirty_count = self.save_rows.iter().filter(|r| r.dirty).count();
        let save_modified = dirty_count > 0 || self.save_tree_dirty;

        let mut page = gpui::div()
            .flex()
            .flex_col()
            .gap_4()
            .w_full()
            .min_w_0()
            .h_full()
            .min_h_0();

        // Header with icon, description, and actions
        page = page.child(
            gpui::div()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .w_full()
                .child(
                    gpui::div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .flex_1()
                        .min_w_0()
                        .child(
                            gpui::img("assets/svgs/floppy-pencil.svg@34")
                                .w(px(34.))
                                .h(px(34.))
                                .flex_shrink_0(),
                        )
                        .child(
                            gpui::div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .min_w_0()
                                .child(
                                    gpui::div()
                                        .text_2xl()
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(rgb(text_primary()))
                                        .child("Save Editor"),
                                )
                                .child(
                                    gpui::div()
                                        .text_sm()
                                        .text_color(rgb(text_secondary()))
                                        .child(
                                            "Edit booleans, numbers and strings in JSON/SAV, KiriKiri (KSD/KDT), RPG Maker MV (RPGSAVE), Ren'Py (SAVE / persistent), or OpenBOR (SAV, S00+, HI, CFG) save data. Saving writes back to the same file, preserves unrelated data and formatting, and keeps a .bak backup.",
                                        ),
                                ),
                        ),
                )
                .child(
                    gpui::div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .flex_shrink_0()
                        .child(
                            gpui::div()
                                .id("save-choose-btn")
                                .flex()
                                .items_center()
                                .px_3()
                                .py_2()
                                .bg(rgb(surface_alt()))
                                .border_1()
                                .border_color(rgb(border()))
                                .rounded_md()
                                .text_sm()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(rgb(text_primary()))
                                .hover(|s| s.bg(rgb(border())))
                                .on_click(cx.listener(|state: &mut Self, _ev, _w, cx| {
                                    state.open_save_browser(cx);
                                }))
                                .child("Choose save…"),
                        )
                        .child(
                            gpui::div()
                                .id("save-write-btn")
                                .flex()
                                .items_center()
                                .px_4()
                                .py_2()
                                .bg(rgb(accent()))
                                .rounded_md()
                                .text_sm()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(rgb(0xFFFFFF))
                                .opacity(if has_save { 1.0 } else { 0.45 })
                                .hover(move |s| if has_save { s.opacity(0.9) } else { s })
                                .on_click(cx.listener(|state: &mut Self, _ev, _w, cx| {
                                    state.save_save_edits(cx);
                                }))
                                .child("Save changes"),
                        ),
                ),
        );

        if !has_save {
            return self.render_save_editor_empty(page, cx);
        }

        // File path bar
        let mut path_bar = gpui::div()
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .px_3()
            .py_2()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_md()
            .child(
                gpui::div()
                    .text_xs()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(text_faint()))
                    .child("FILE"),
            )
            .child(
                gpui::div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(rgb(text_secondary()))
                    .cjk_font_for(&path_label)
                    .child(path_label.clone()),
            );
        if save_modified {
            let label = if dirty_count > 0 {
                format!("{dirty_count} unsaved")
            } else {
                "unsaved changes".to_string()
            };
            path_bar = path_bar.child(
                gpui::div()
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .bg(rgb(accent()))
                    .text_xs()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(0xFFFFFF))
                    .child(label),
            );
        }
        page = page.child(path_bar);

        let total = self.save_rows.len();
        let bools = self
            .save_rows
            .iter()
            .filter(|r| r.entry.kind == mima_core::SaveKind::Bool)
            .count();
        let ints = self
            .save_rows
            .iter()
            .filter(|r| r.entry.kind == mima_core::SaveKind::Int)
            .count();
        let floats = self
            .save_rows
            .iter()
            .filter(|r| r.entry.kind == mima_core::SaveKind::Float)
            .count();
        let strs = total - bools - ints - floats;

        let kind_filter = self.save_kind_filter;
        let name_lc = self.save_filter.to_lowercase();
        let value_lc = self.save_value_filter.to_lowercase();
        let visible_indices: Vec<usize> = self
            .save_rows
            .iter()
            .enumerate()
            .filter(|(_, row)| save_row_matches(row, kind_filter, &name_lc, &value_lc))
            .map(|(idx, _)| idx)
            .collect();
        let visible_count = visible_indices.len();
        let filters_active = !name_lc.is_empty()
            || !value_lc.is_empty()
            || kind_filter != SaveKindFilter::All;
        let nested_active = self.save_nested_view && !filters_active;
        let scope_view = if nested_active {
            self.save_loaded.as_ref().map(|loaded| {
                build_save_scope_view(
                    &loaded.root,
                    &self.save_rows,
                    &self.save_scope,
                    &loaded.format,
                )
            })
        } else {
            None
        };
        let scope_leaf_count = scope_view
            .as_ref()
            .map(|v| v.leaf_count)
            .unwrap_or(visible_count);
        let nested_has_containers = scope_view
            .as_ref()
            .map(|v| {
                v.rows
                    .iter()
                    .any(|r| matches!(r, SaveListRow::Container(_)))
            })
            .unwrap_or(false);

        let name_focused = self.save_filter_focus.is_focused(w);
        let value_focused = self.save_value_filter_focus.is_focused(w);

        page = self.render_save_editor_filters(
            page,
            total,
            bools,
            ints,
            floats,
            strs,
            kind_filter,
            name_focused,
            value_focused,
            visible_count,
            filters_active,
            nested_active,
            scope_leaf_count,
            cx,
        );

        page = self.render_save_editor_scope_breadcrumbs(
            page,
            nested_active,
            nested_has_containers,
            cx,
        );

        let list_rows: Vec<SaveListRow> = if let Some(view) = &scope_view {
            view.rows.clone()
        } else {
            visible_indices
                .into_iter()
                .map(|idx| SaveListRow::Leaf {
                    idx,
                    label: self.save_rows[idx].entry.display.clone(),
                })
                .collect()
        };

        page = self.render_save_editor_list_panel(
            page,
            list_rows,
            total,
            nested_active,
            cx,
        );

        if self.save_tree.is_some() {
            let sidebar = self.render_save_tree(cx);
            gpui::div()
                .flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .justify_center()
                .child(
                    gpui::div()
                        .flex()
                        .gap_4()
                        .w_full()
                        .max_w(px(1260.))
                        .h_full()
                        .min_h_0()
                        .child(sidebar)
                        .child(page),
                )
        } else {
            gpui::div()
                .flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .justify_center()
                .child(
                    gpui::div()
                        .flex()
                        .flex_col()
                        .w_full()
                        .max_w(px(1180.))
                        .h_full()
                        .min_h_0()
                        .child(page),
                )
        }
    }

}

include!("save_editor/empty_state.rs");
include!("save_editor/filters.rs");
include!("save_editor/scope_breadcrumbs.rs");
include!("save_editor/list_panel.rs");
include!("save_editor/rows.rs");
include!("save_editor/value_cell.rs");
