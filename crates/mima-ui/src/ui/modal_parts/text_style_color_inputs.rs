impl AppState {
    fn render_text_style_color_inputs(
        &self,
        cx: &mut gpui::Context<Self>,
        fill: String,
        outline: String,
        focused: bool,
        active_field: usize,
    ) -> (
        gpui::Stateful<gpui::Div>,
        gpui::Stateful<gpui::Div>,
    ) {
        let parse_hex = |spec: &str| -> Option<u32> {
            let raw = spec.trim();
            let raw = raw.strip_prefix('#').unwrap_or(raw);
            if raw.len() == 6 && raw.chars().all(|c| c.is_ascii_hexdigit()) {
                u32::from_str_radix(raw, 16).ok()
            } else {
                None
            }
        };
        let swatch = |raw: &str| -> gpui::Div {
            let t = raw.trim();
            if t.is_empty() {
                return gpui::div()
                    .w(px(28.))
                    .h(px(28.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(border()))
                    .bg(rgb(surface_alt()))
                    .text_xs()
                    .text_color(rgb(text_faint()))
                    .child("A");
            }
            if t.eq_ignore_ascii_case("none") {
                return gpui::div()
                    .w(px(28.))
                    .h(px(28.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(border()))
                    .bg(rgb(surface_alt()))
                    .text_xs()
                    .text_color(rgb(text_secondary()))
                    .child("∅");
            }
            match parse_hex(t) {
                Some(hex) => gpui::div()
                    .w(px(28.))
                    .h(px(28.))
                    .flex_shrink_0()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(border()))
                    .bg(rgb(hex)),
                None => gpui::div()
                    .w(px(28.))
                    .h(px(28.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(red()))
                    .bg(rgb(surface_alt()))
                    .text_xs()
                    .text_color(rgb(red()))
                    .child("!"),
            }
        };

        let fill_input = gpui::div()
            .id("text-style-fill")
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .px_3()
            .py_2()
            .bg(rgb(surface_alt()))
            .border_1()
            .border_color(if focused && active_field == 0 {
                rgb(accent())
            } else {
                rgb(border())
            })
            .rounded_md()
            .text_sm()
            .text_color(rgb(if fill.is_empty() {
                text_faint()
            } else {
                text_primary()
            }))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, _ev, w, cx| {
                    if let Some(draft) = state.text_style_edit.as_mut() {
                        draft.active_field = 0;
                        draft.focus.focus(w);
                    }
                    cx.notify();
                }),
            )
            .child(swatch(&fill))
            .child(if fill.is_empty() {
                "Auto (pixels / AI hint)".to_string()
            } else {
                fill.clone()
            });

        let outline_input = gpui::div()
            .id("text-style-outline")
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .px_3()
            .py_2()
            .bg(rgb(surface_alt()))
            .border_1()
            .border_color(if focused && active_field == 1 {
                rgb(accent())
            } else {
                rgb(border())
            })
            .rounded_md()
            .text_sm()
            .text_color(rgb(if outline.is_empty() {
                text_faint()
            } else {
                text_primary()
            }))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, _ev, w, cx| {
                    if let Some(draft) = state.text_style_edit.as_mut() {
                        draft.active_field = 1;
                        draft.focus.focus(w);
                    }
                    cx.notify();
                }),
            )
            .child(swatch(&outline))
            .child(if outline.is_empty() {
                "Auto (or type \"none\")".to_string()
            } else {
                outline.clone()
            });
        (fill_input, outline_input)
    }
}
