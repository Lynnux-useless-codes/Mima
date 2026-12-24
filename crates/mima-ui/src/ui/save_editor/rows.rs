impl AppState {
    /// Render one navigable object/array container row in the nested view.
    fn render_save_editor_container_row(
        &self,
        container: &SaveScopeContainer,
        weak: &gpui::WeakEntity<Self>,
    ) -> gpui::AnyElement {
        let weak = weak.clone();
        let weak_open = weak.clone();
        let path = container.path.clone();
        gpui::div()
            .id(gpui::SharedString::new(format!(
                "save-scope-row:{}",
                save_path_display(&path)
            )))
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .py_1()
            .h(px(52.))
            .w_full()
            .min_w_0()
            .border_b_1()
            .border_color(rgb(border_soft()))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(surface_alt())))
            .on_click(move |_ev: &gpui::ClickEvent,
                           _w: &mut gpui::Window,
                           cx: &mut App| {
                let _ = weak_open.update(
                    cx,
                    |state: &mut AppState, cx| {
                        state.save_scope = path.clone();
                        state.save_scroll =
                            gpui::UniformListScrollHandle::new();
                        cx.notify();
                    },
                );
            })
            .child(
                gpui::img("assets/svgs/folder-open.svg@16")
                    .w(px(16.))
                    .h(px(16.))
                    .flex_shrink_0(),
            )
            .child(save_row_key_canvas(
                &container.title,
                &container.subline,
                rgb(text_faint()),
            ))
            .child(
                gpui::div()
                    .w(px(84.))
                    .flex()
                    .justify_center()
                    .child(
                        gpui::div()
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .bg(rgb(surface_alt()))
                            .text_xs()
                            .font_weight(
                                gpui::FontWeight::MEDIUM,
                            )
                            .text_color(rgb(text_faint()))
                            .child(container.kind_label),
                    ),
            )
            .child(
                gpui::div()
                    .w(px(300.))
                    .text_sm()
                    .text_color(rgb(accent()))
                    .child(container.count_text.clone()),
            )
            .into_any_element()
    }

    /// Render one editable scalar row in the Save Editor list.
    fn render_save_editor_leaf_row(
        &self,
        idx: usize,
        label: &str,
        w: &gpui::Window,
        weak: &gpui::WeakEntity<Self>,
    ) -> gpui::AnyElement {
        let weak = weak.clone();
        let label = label.to_string();
        let row = &self.save_rows[idx];
        let kind = row.entry.kind;
        let row_key = mima_core::save_entry_template(&row.entry);
        let (sub_line, sub_color) =
            match self.save_knowledge.get(&row_key) {
                Some(k) => {
                    let note = k.note.trim();
                    if !note.is_empty() {
                        (format!("✎ {note}"), accent())
                    } else if k.explained_at.is_some() {
                        if k.stale {
                            (
                                "AI guess outdated — re-explain"
                                    .to_string(),
                                yellow(),
                            )
                        } else if let Some(m) = k.meanings.first() {
                            (
                                format!(
                                    "AI guess ({}): {}",
                                    m.confidence, m.label
                                ),
                                text_secondary(),
                            )
                        } else {
                            (
                                "AI: not enough context to guess"
                                    .to_string(),
                                text_faint(),
                            )
                        }
                    } else {
                        (String::new(), text_faint())
                    }
                }
                None => (String::new(), text_faint()),
            };
        let (type_label, type_color) = match kind {
            mima_core::SaveKind::Bool => ("bool", green()),
            mima_core::SaveKind::Int => ("int", accent()),
            mima_core::SaveKind::Float => ("float", yellow()),
            mima_core::SaveKind::Str => ("text", text_secondary()),
        };

        let value_cell: gpui::AnyElement =
            self.render_save_editor_value_cell(idx, kind, w, &weak);

        let weak_menu = weak.clone();
        gpui::div()
            .id(("save-row", idx))
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .py_1()
            .h(px(52.))
            .w_full()
            .min_w_0()
            .border_b_1()
            .border_color(rgb(border_soft()))
            .on_mouse_down(
                gpui::MouseButton::Right,
                move |ev: &gpui::MouseDownEvent,
                      _w: &mut gpui::Window,
                      cx: &mut App| {
                    let x: f32 = ev.position.x.into();
                    let y: f32 = ev.position.y.into();
                    let _ = weak_menu.update(
                        cx,
                        |state: &mut AppState, cx| {
                            if state.save_browser.is_some()
                                || state.pending_save_load.is_some()
                                || state.save_field_modal.is_some()
                                || state.save_fields_modal.is_some()
                                || state.save_note_edit.is_some()
                                || state.save_add_modal.is_some()
                            {
                                return;
                            }
                            state.menu = Some(ContextMenuState {
                                target: MenuTarget::SaveKey(
                                    row_key.clone(),
                                ),
                                x,
                                y,
                                submenu_open: false,
                            });
                            cx.notify();
                        },
                    );
                },
            )
            .child(
                gpui::div()
                    .w(px(6.))
                    .h(px(6.))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(if row.dirty {
                        rgb(accent())
                    } else {
                        rgb(border())
                    }),
            )
            .child(save_row_key_canvas(
                &label,
                &sub_line,
                rgb(sub_color),
            ))
            .child(
                gpui::div()
                    .w(px(84.))
                    .flex()
                    .justify_center()
                    .child(
                        gpui::div()
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .bg(rgb(surface_alt()))
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(type_color))
                            .child(type_label),
                    ),
            )
            .child(value_cell)
                .into_any_element()
    }
}
