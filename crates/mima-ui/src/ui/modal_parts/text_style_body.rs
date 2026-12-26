impl AppState {
    fn render_text_style_body(
        cx: &mut gpui::Context<Self>,
        fonts_row: gpui::Div,
        fill_input: gpui::Stateful<gpui::Div>,
        outline_input: gpui::Stateful<gpui::Div>,
        rotation_slider: gpui::Stateful<gpui::Div>,
        rotation_input: gpui::Stateful<gpui::Div>,
        font_size_input: gpui::Stateful<gpui::Div>,
        wrap_enabled: bool,
        alignment: Option<ImageTextAlign>,
        ai_fill: Option<String>,
        ai_outline: Option<String>,
        ai_rotation: Option<f32>,
    ) -> gpui::Stateful<gpui::Div> {
        let mut body = gpui::div()
            .id("text-style-body")
            .flex()
            .flex_col()
            .gap_3()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        body = body
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Font"),
                    )
                    .child(fonts_row),
            )
            .child({
                let active_align = alignment.unwrap_or(ImageTextAlign::Center);
                let mut row = gpui::div().flex().items_center().gap_1();
                for (idx, (label, value)) in [
                    ("Left", ImageTextAlign::Left),
                    ("Center", ImageTextAlign::Center),
                    ("Right", ImageTextAlign::Right),
                ]
                .into_iter()
                .enumerate()
                {
                    let active = active_align == value;
                    row = row.child(
                        gpui::div()
                            .id(("text-style-align", idx))
                            .flex()
                            .flex_1()
                            .items_center()
                            .justify_center()
                            .py_1()
                            .rounded_md()
                            .border_1()
                            .border_color(if active {
                                rgb(accent())
                            } else {
                                rgb(border())
                            })
                            .bg(if active {
                                rgb(accent())
                            } else {
                                rgb(surface_alt())
                            })
                            .text_xs()
                            .font_weight(if active {
                                gpui::FontWeight::MEDIUM
                            } else {
                                gpui::FontWeight::NORMAL
                            })
                            .text_color(if active {
                                rgb(cta_text())
                            } else {
                                rgb(text_primary())
                            })
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                move |state: &mut Self, _ev: &gpui::ClickEvent, w, cx| {
                                    if let Some(draft) = state.text_style_edit.as_mut() {
                                        draft.alignment = Some(value);
                                        draft.focus.focus(w);
                                    }
                                    cx.notify();
                                },
                            ))
                            .child(label),
                    );
                }
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_sm()
                            .text_color(rgb(text_secondary()))
                            .child("Alignment"),
                    )
                    .child(row)
            })
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        gpui::div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_secondary()))
                                    .child("Fill color (inner)"),
                            )
                            .child(fill_input),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_secondary()))
                                    .child("Outline color (outer)"),
                            )
                            .child(outline_input),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                gpui::div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        gpui::div()
                                            .text_sm()
                                            .text_color(rgb(text_secondary()))
                                            .child("Rotation"),
                                    )
                                    .child(
                                        gpui::div()
                                            .text_xs()
                                            .text_color(rgb(text_faint()))
                                            .child("-180° to 180° · 0° horizontal"),
                                    ),
                            )
                            .child(
                                gpui::div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(rotation_slider)
                                    .child(rotation_input)
                                    .child(
                                        gpui::div()
                                            .text_sm()
                                            .text_color(rgb(text_faint()))
                                            .child("°"),
                                    ),
                            ),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                gpui::div()
                                    .text_sm()
                                    .text_color(rgb(text_secondary()))
                                    .child("Text size (px)"),
                            )
                            .child(font_size_input)
                            .child(
                                gpui::div()
                                    .text_xs()
                                    .text_color(rgb(text_faint()))
                                    .child("Leave blank for auto-fit; 4–200 px. Long lines still shrink to fit the box."),
                            ),
                    )
                    .child(
                        gpui::div()
                            .id("text-style-wrap")
                            .flex()
                            .items_center()
                            .gap_2()
                            .w_full()
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(surface_alt()))
                            .border_1()
                            .border_color(rgb(border()))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                |state: &mut Self, _ev: &gpui::ClickEvent, w, cx| {
                                    if let Some(draft) = state.text_style_edit.as_mut() {
                                        draft.wrap = !draft.wrap;
                                        draft.focus.focus(w);
                                    }
                                    cx.notify();
                                },
                            ))
                            .child(
                                gpui::div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .w(px(18.))
                                    .h(px(18.))
                                    .flex_shrink_0()
                                    .rounded_sm()
                                    .border_1()
                                    .border_color(if wrap_enabled {
                                        rgb(accent())
                                    } else {
                                        rgb(border())
                                    })
                                    .bg(if wrap_enabled {
                                        rgb(accent())
                                    } else {
                                        rgb(surface())
                                    })
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(cta_text()))
                                    .child(if wrap_enabled { "✓" } else { "" }),
                            )
                            .child(
                                gpui::div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(1.))
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        gpui::div()
                                            .text_sm()
                                            .text_color(rgb(text_primary()))
                                            .child("Word wrap"),
                                    )
                                    .child(
                                        gpui::div()
                                            .text_xs()
                                            .text_color(rgb(text_faint()))
                                            .child("Wrap long translations across multiple lines to fit the text box instead of shrinking to one line."),
                                    ),
                            ),
                    ),
            );
        if ai_fill.is_some() || ai_outline.is_some() || ai_rotation.is_some() {
            let ai_fill_for_click = ai_fill.clone();
            let ai_outline_for_click = ai_outline.clone();
            let ai_rotation_for_click = ai_rotation;
            let hint = format!(
                "AI hint: fill {} · outline {} · rotation {}",
                ai_fill.as_deref().unwrap_or("—"),
                ai_outline.as_deref().unwrap_or("—"),
                ai_rotation
                    .map(|v| format!("{}°", format_rotation_degrees(v)))
                    .unwrap_or_else(|| "—".to_string())
            );
            body = body.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        gpui::div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .child(hint),
                    )
                    .child(
                        gpui::div()
                            .id("text-style-use-ai")
                            .px_2()
                            .py_1()
                            .flex_shrink_0()
                            .rounded_md()
                            .border_1()
                            .border_color(rgb(border()))
                            .bg(rgb(surface_alt()))
                            .text_xs()
                            .text_color(rgb(text_primary()))
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                move |state: &mut Self, _ev: &gpui::ClickEvent, w, cx| {
                                    if let Some(draft) = state.text_style_edit.as_mut() {
                                        if let Some(f) = &ai_fill_for_click {
                                            draft.fill = f.clone();
                                        }
                                        if let Some(o) = &ai_outline_for_click {
                                            draft.outline = o.clone();
                                        }
                                        if let Some(r) = ai_rotation_for_click {
                                            draft.rotation = format_rotation_degrees(r);
                                            draft.rotation_auto = false;
                                        }
                                        draft.focus.focus(w);
                                    }
                                    cx.notify();
                                },
                            ))
                            .child("Use AI hint"),
                    ),
            );
        }
        body = body.child(
            gpui::div()
                .text_xs()
                .text_color(rgb(text_faint()))
                .child(
                    "Auto uses colors from the image pixels then the AI hint. \
                     Rotation: negative = counter-clockwise, positive = clockwise; \
                     Auto uses the AI rotation hint, else 0°. Text size blank = auto-fit; \
                     a px value caps the text size. Use #rrggbb, \"none\" for no outline, \
                     or leave colors blank for auto.",
                ),
        );
        body
    }
}
