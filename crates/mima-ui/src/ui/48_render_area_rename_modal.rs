impl AppState {
    fn render_area_rename_modal(
        &mut self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> Option<(gpui::Stateful<gpui::Div>, gpui::Stateful<gpui::Div>)> {
        let (value, focus, focused) = {
            let draft = self.area_rename.as_ref()?;
            (
                draft.value.clone(),
                draft.focus.clone(),
                draft.focus.is_focused(&*w),
            )
        };
        let win_w: f32 = w.bounds().size.width.into();
        let win_h: f32 = w.bounds().size.height.into();
        let panel_w = 440.0_f32.min(win_w - 48.0);
        let left = (win_w - panel_w) / 2.0;
        let top = 120.0_f32.max((win_h - 220.0) / 2.0);
        let backdrop = gpui::div()
            .id("area-rename-backdrop")
            .occlude()
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .w_full()
            .h_full()
            .bg(gpui::rgba(0x000000AA))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, _ev, _w, cx| {
                    state.area_rename = None;
                    cx.notify();
                }),
            );
        let input = gpui::div()
            .id("area-rename-input")
            .flex()
            .items_center()
            .w_full()
            .px_3()
            .py_2()
            .bg(rgb(surface_alt()))
            .border_1()
            .border_color(if focused {
                rgb(accent())
            } else {
                rgb(border())
            })
            .rounded_md()
            .text_sm()
            .text_color(rgb(text_primary()))
            .on_key_down(cx.listener(
                |state: &mut Self, ev: &gpui::KeyDownEvent, _w, cx| {
                    let key = ev.keystroke.key.clone();
                    let ch = ev.keystroke.key_char.clone();
                    let ctrl = ev.keystroke.modifiers.control
                        || ev.keystroke.modifiers.platform;
                    if key == "escape" {
                        state.area_rename = None;
                        cx.notify();
                        return;
                    }
                    if key == "enter" {
                        state.commit_area_rename(cx);
                        return;
                    }
                    if ctrl && key == "v" {
                        let text = cx
                            .read_from_clipboard()
                            .and_then(|i| i.text())
                            .unwrap_or_default();
                        if let Some(draft) = state.area_rename.as_mut() {
                            for c in text.chars() {
                                if !c.is_control() {
                                    draft.value.push(c);
                                }
                            }
                        }
                        cx.notify();
                        return;
                    }
                    if let Some(draft) = state.area_rename.as_mut() {
                        if key == "backspace" {
                            draft.value.pop();
                        } else if !ctrl && !ev.keystroke.modifiers.alt {
                            if let Some(text) = ch {
                                for c in text.chars() {
                                    if !c.is_control() {
                                        draft.value.push(c);
                                    }
                                }
                            }
                        }
                    }
                    cx.notify();
                },
            ))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, _ev, w, cx| {
                    if let Some(draft) = state.area_rename.as_mut() {
                        draft.focus.focus(w);
                    }
                    cx.notify();
                }),
            )
            .track_focus(&focus)
            .child(if value.is_empty() {
                "Area name".to_string()
            } else {
                value.clone()
            });
        let panel = gpui::div()
            .id("area-rename-modal")
            .occlude()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(panel_w))
            .flex()
            .flex_col()
            .gap_3()
            .p_5()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .on_mouse_down(
                gpui::MouseButton::Left,
                |_ev: &gpui::MouseDownEvent, _w, _cx| {},
            )
            .child(
                gpui::div()
                    .text_lg()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(text_primary()))
                    .child("Rename area"),
            )
            .child(input)
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .child(
                        gpui::div()
                            .id("area-rename-cancel")
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(surface_alt()))
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_secondary()))
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev, _w, cx| {
                                    state.area_rename = None;
                                    cx.notify();
                                },
                            ))
                            .child("Cancel"),
                    )
                    .child(
                        gpui::div()
                            .id("area-rename-save")
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(cta()))
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(cta_text()))
                            .hover(|s| s.bg(rgb(cta_hover())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev, _w, cx| {
                                    state.commit_area_rename(cx);
                                },
                            ))
                            .child("Save"),
                    ),
            );
        Some((backdrop, panel))
    }

}
