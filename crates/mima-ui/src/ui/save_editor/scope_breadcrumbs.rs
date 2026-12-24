impl AppState {
    /// Breadcrumb bar and scope navigation controls for nested Save Editor view.
    fn render_save_editor_scope_breadcrumbs(
        &self,
        page: gpui::Div,
        nested_active: bool,
        nested_has_containers: bool,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        let mut page = page;
        if nested_active {
            let root_label = self
                .save_path
                .as_deref()
                .and_then(|p| std::path::Path::new(p).file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Save root".to_string());
            let at_root = self.save_scope.is_empty();
            let mut crumbs = gpui::div()
                .flex()
                .items_center()
                .gap_1()
                .w_full()
                .min_w_0()
                .overflow_hidden()
                .px_3()
                .py_2()
                .bg(rgb(surface()))
                .border_1()
                .border_color(rgb(border()))
                .rounded_md()
                .child(
                    gpui::div()
                        .id("save-scope-root")
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(if at_root {
                            rgb(surface_alt())
                        } else {
                            rgb(surface())
                        })
                        .text_sm()
                        .font_weight(if at_root {
                            gpui::FontWeight::MEDIUM
                        } else {
                            gpui::FontWeight::NORMAL
                        })
                        .text_color(if at_root {
                            rgb(text_primary())
                        } else {
                            rgb(text_secondary())
                        })
                        .hover(|s| s.bg(rgb(surface_alt())))
                        .on_click(cx.listener(
                            |state: &mut Self, _ev, _w, cx| {
                                if !state.save_scope.is_empty() {
                                    state.save_scope.clear();
                                    state.save_scroll =
                                        gpui::UniformListScrollHandle::new();
                                    cx.notify();
                                }
                            },
                        ))
                        .child(root_label),
                );
            for (i, seg) in self.save_scope.iter().enumerate() {
                let prefix = self.save_scope[..=i].to_vec();
                let is_current = i + 1 == self.save_scope.len();
                let seg_label = scope_segment_label(seg);
                crumbs = crumbs
                    .child(
                        gpui::div()
                            .text_color(rgb(text_faint()))
                            .child("›"),
                    )
                    .child(
                        gpui::div()
                            .id(("save-scope-crumb", i))
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(if is_current {
                                rgb(surface_alt())
                            } else {
                                rgb(surface())
                            })
                            .text_sm()
                            .font_weight(if is_current {
                                gpui::FontWeight::MEDIUM
                            } else {
                                gpui::FontWeight::NORMAL
                            })
                            .text_color(if is_current {
                                rgb(text_primary())
                            } else {
                                rgb(text_secondary())
                            })
                            .hover(|s| s.bg(rgb(surface_alt())))
                            .on_click(cx.listener(
                                move |state: &mut Self, _ev, _w, cx| {
                                    state.save_scope = prefix.clone();
                                    state.save_scroll =
                                        gpui::UniformListScrollHandle::new();
                                    cx.notify();
                                },
                            ))
                            .child(seg_label),
                    );
            }
            crumbs = crumbs.child(gpui::div().flex_1());
            let scope_add_kind = self
                .save_loaded
                .as_ref()
                .and_then(|loaded| {
                    mima_core::save_value_at(&loaded.root, &self.save_scope)
                })
                .and_then(|v| match v {
                    Value::Array(_) => Some(true),
                    Value::Object(_) => Some(false),
                    _ => None,
                });
            if let Some(is_array_scope) = scope_add_kind {
                crumbs = crumbs.child(
                    gpui::div()
                        .id("save-scope-add")
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(rgb(accent()))
                        .text_xs()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(0xFFFFFF))
                        .hover(|s| s.opacity(0.9))
                        .on_click(cx.listener(
                            move |state: &mut Self, _ev, w, cx| {
                                state.open_save_add_modal(w, cx);
                            },
                        ))
                        .child(if is_array_scope {
                            "+ Add item"
                        } else {
                            "+ Add field"
                        }),
                );
            }
            if !self.save_scope.is_empty() {
                let parent = self.save_scope
                    [..self.save_scope.len().saturating_sub(1)]
                    .to_vec();
                crumbs = crumbs.child(
                    gpui::div()
                        .id("save-scope-up")
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(rgb(surface_alt()))
                        .border_1()
                        .border_color(rgb(border()))
                        .text_xs()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(text_secondary()))
                        .hover(|s| s.bg(rgb(border())))
                        .on_click(cx.listener(
                            move |state: &mut Self, _ev, _w, cx| {
                                state.save_scope = parent.clone();
                                state.save_scroll =
                                    gpui::UniformListScrollHandle::new();
                                cx.notify();
                            },
                        ))
                        .child("↑ Up"),
                );
            } else if nested_has_containers {
                crumbs = crumbs.child(
                    gpui::div()
                        .text_xs()
                        .text_color(rgb(text_faint()))
                        .child("Click an object or array to open it"),
                );
            }
            page = page.child(crumbs);
        }
        page
    }
}
