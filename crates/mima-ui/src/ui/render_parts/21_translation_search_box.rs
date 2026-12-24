impl AppState {
    fn render_translation_search_box(
        &self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let search_active = !self.search_query.trim().is_empty();
        let search_focused = self
            .search_focus
            .as_ref()
            .map(|h| h.is_focused(&*w))
            .unwrap_or(false);

        let mut search_box = gpui::div()
            .id("search-box")
            .flex()
            .items_center()
            .gap_1()
            .mx_3()
            .mt_3()
            .mb_1()
            .px_2()
            .py_1()
            .bg(rgb(surface_alt()))
            .overflow_hidden()
            .border_1()
            .border_color(if search_focused {
                rgb(accent())
            } else {
                rgb(border())
            })
            .rounded_md()
            .on_key_down(cx.listener(
                |state: &mut Self, ev: &gpui::KeyDownEvent, _w, cx| {
                    let key = ev.keystroke.key.clone();
                    let ch = ev.keystroke.key_char.clone();
                    let ctrl = ev.keystroke.modifiers.control
                        || ev.keystroke.modifiers.platform;
                    if ctrl && key == "a" {
                        state.search_sel_all = !state.search_query.is_empty();
                    } else if ctrl && key == "c" {
                        if !state.search_query.is_empty() {
                            cx.write_to_clipboard(
                                gpui::ClipboardItem::new_string(
                                    state.search_query.clone(),
                                ),
                            );
                        }
                    } else if ctrl && key == "x" {
                        if !state.search_query.is_empty() {
                            cx.write_to_clipboard(
                                gpui::ClipboardItem::new_string(
                                    state.search_query.clone(),
                                ),
                            );
                            state.search_query.clear();
                            state.search_sel_all = false;
                            state.run_search();
                        }
                    } else if ctrl && key == "v" {
                        if let Some(text) =
                            cx.read_from_clipboard().and_then(|i| i.text())
                        {
                            if state.search_sel_all {
                                state.search_query.clear();
                                state.search_sel_all = false;
                            }
                            for c in text.chars() {
                                if !c.is_control() {
                                    state.search_query.push(c);
                                }
                            }
                            state.run_search();
                        }
                    } else {
                        match key.as_str() {
                            "escape" => state.clear_search(),
                            "backspace" => {
                                if state.search_sel_all {
                                    state.search_query.clear();
                                    state.search_sel_all = false;
                                } else {
                                    state.search_query.pop();
                                }
                                state.run_search();
                            }
                            _ if !ctrl && !ev.keystroke.modifiers.alt => {
                                if let Some(t) = ch {
                                    if state.search_sel_all {
                                        state.search_query.clear();
                                        state.search_sel_all = false;
                                    }
                                    for c in t.chars() {
                                        if !c.is_control() {
                                            state.search_query.push(c);
                                        }
                                    }
                                    state.run_search();
                                }
                            }
                            _ => {}
                        }
                    }
                    cx.notify();
                },
            ))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(
                    |state: &mut Self,
                     _ev: &gpui::MouseDownEvent,
                     w: &mut gpui::Window,
                     cx| {
                        let h = state
                            .search_focus
                            .get_or_insert_with(|| cx.focus_handle())
                            .clone();
                        h.focus(w);
                        cx.notify();
                    },
                ),
            )
            .child(
                gpui::img("assets/svgs/search.svg@18")
                    .w(px(16.))
                    .h(px(16.))
                    .flex_shrink_0(),
            )
            .child({
                let mut text_row = gpui::div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_sm();
                if search_active {
                    if self.search_sel_all {
                        text_row = text_row.child(
                            gpui::div()
                                .px_1()
                                .rounded_sm()
                                .bg(gpui::rgba((accent() << 8) | 0x55))
                                .text_color(rgb(text_primary()))
                                .truncate()
                                .child(self.search_query.clone()),
                        );
                    } else {
                        text_row = text_row.child(
                            gpui::div()
                                .min_w_0()
                                .truncate()
                                .text_color(rgb(text_primary()))
                                .child(self.search_query.clone()),
                        );
                        if search_focused {
                            text_row = text_row.child(
                                gpui::div()
                                    .w(px(1.5))
                                    .h_4()
                                    .bg(rgb(accent())),
                            );
                        }
                    }
                } else {
                    if search_focused {
                        text_row = text_row.child(
                            gpui::div()
                                .w(px(1.5))
                                .h_4()
                                .bg(rgb(accent())),
                        );
                    }
                    text_row = text_row.child(
                        gpui::div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(text_faint()))
                            .child("Search text…"),
                    );
                }
                text_row
            });
        if search_active {
            search_box = search_box.child(
                gpui::div()
                    .id("search-clear")
                    .px_1()
                    .text_sm()
                    .text_color(rgb(text_faint()))
                    .hover(|s| s.text_color(rgb(text_primary())))
                    .on_click(cx.listener(
                        |state: &mut Self, _ev: &gpui::ClickEvent, _w, cx| {
                            state.clear_search();
                            cx.notify();
                        },
                    ))
                    .child("✕"),
            );
        }
        if let Some(h) = &self.search_focus {
            search_box = search_box.track_focus(h);
        }
        search_box
    }
}
