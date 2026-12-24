impl AppState {
    fn render_translation_edit_panel(
        &self,
        cx: &mut gpui::Context<Self>,
    ) -> Option<gpui::Stateful<gpui::Div>> {
        let edit = self.editing.as_ref()?;
        let edit_content = self.render_edit_canvas(edit, cx);

        let source_preview: String = self
            .table
            .as_ref()
            .and_then(|t| t.strings.get(edit.idx))
            .map(|s| {
                s.source
                    .replace('\n', " ⏎ ")
                    .chars()
                    .take(90)
                    .collect()
            })
            .unwrap_or_default();

        let key_weak = cx.entity().downgrade();
        let mut panel = gpui::div()
            .id("edit-panel")
            .flex()
            .flex_col()
            .gap_2()
            .w_full()
            .px_4()
            .py_3()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(accent()))
            .rounded_lg()
            .on_key_down(
                move |ev: &gpui::KeyDownEvent,
                      _w: &mut gpui::Window,
                      cx: &mut App| {
                    let _ = key_weak.update(
                        cx,
                        |state: &mut AppState,
                         cx: &mut gpui::Context<AppState>| {
                            AppState::apply_edit_panel_key(state, ev, cx);
                        },
                    );
                },
            )
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        gpui::div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(accent()))
                            .child("Editing translation"),
                    )
                    .child(
                        gpui::div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .font_family(UI_FONT)
                            .text_color(rgb(text_faint()))
                            .child(source_preview),
                    )
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_faint()))
                            .child("Ctrl+Enter save · Esc cancel"),
                    ),
            )
            .child(
                gpui::div()
                    .id("edit-area")
                    .w_full()
                    .min_h(px(72.))
                    .max_h(px(150.))
                    .px_3()
                    .py_2()
                    .bg(rgb(surface_alt()))
                    .rounded_md()
                    .overflow_y_scroll()
                    .child(edit_content),
            )
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .child(
                        gpui::div()
                            .id("edit-cancel")
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .hover(|s| s.bg(rgb(surface_alt())))
                            .on_click(cx.listener(
                                |state: &mut Self,
                                 _ev: &gpui::ClickEvent,
                                 _w,
                                 cx| {
                                    state.editing = None;
                                    cx.notify();
                                },
                            ))
                            .child("Cancel"),
                    )
                    .child(
                        gpui::div()
                            .id("edit-save")
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .bg(rgb(cta()))
                            .text_color(rgb(cta_text()))
                            .hover(|s| s.bg(rgb(cta_hover())))
                            .on_click(cx.listener(
                                |state: &mut Self,
                                 _ev: &gpui::ClickEvent,
                                 _w,
                                 cx| {
                                    state.commit_edit(cx);
                                    cx.notify();
                                },
                            ))
                            .child("Save"),
                    ),
            );

        if let Some(h) = &self.edit_focus {
            let h = h.clone();
            panel = panel
                .track_focus(&h)
                .on_mouse_down(gpui::MouseButton::Left, move |_ev, w, _cx| {
                    h.focus(w);
                });
        }
        Some(panel)
    }
}
