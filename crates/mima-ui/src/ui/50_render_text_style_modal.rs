impl AppState {
    fn render_text_style_modal(
        &mut self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> Option<(gpui::Stateful<gpui::Div>, gpui::Stateful<gpui::Div>)> {
        let (
            fonts,
            font,
            fill,
            outline,
            rotation,
            rotation_auto,
            wrap_enabled,
            font_size,
            alignment,
            active_field,
            focus,
            focused,
        ) = {
            let draft = self.text_style_edit.as_ref()?;
            (
                draft.fonts.clone(),
                draft.font.clone(),
                draft.fill.clone(),
                draft.outline.clone(),
                draft.rotation.clone(),
                draft.rotation_auto,
                draft.wrap,
                draft.font_size.clone(),
                draft.alignment,
                draft.active_field,
                draft.focus.clone(),
                draft.focus.is_focused(&*w),
            )
        };
        let (rel_now, index_now) = match self.text_style_edit.as_ref() {
            Some(d) => (d.rel_path.clone(), d.index),
            None => return None,
        };
        let (source_text, ai_fill, ai_outline, ai_rotation) = self
            .image_text
            .get(&rel_now)
            .and_then(|regions| regions.get(index_now))
            .map(|r| {
                (
                    r.text.clone(),
                    r.ai_fill_color.clone(),
                    r.ai_outline_color.clone(),
                    r.ai_rotation,
                )
            })
            .unwrap_or_else(|| (String::new(), None, None, None));

        let rotation_value = rotation
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(-180.0, 180.0))
            .unwrap_or_else(|| {
                if rotation_auto {
                    ai_rotation.unwrap_or(0.0).clamp(-180.0, 180.0)
                } else {
                    0.0
                }
            });

        let win_w: f32 = w.bounds().size.width.into();
        let win_h: f32 = w.bounds().size.height.into();
        let panel_w = 600.0_f32.min((win_w - 48.0).max(320.0));
        let left = (win_w - panel_w) / 2.0;
        let top = 24.0_f32
            .max((win_h - 760.0) / 2.0)
            .min((win_h - 360.0).max(24.0));
        let panel_max_h = (win_h - top - 24.0).max(320.0);

        let backdrop = gpui::div()
            .id("text-style-backdrop")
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
                    state.text_style_edit = None;
                    state.rotation_slider_dragging = false;
                    cx.notify();
                }),
            );

        let (fill_input, outline_input) =
            self.render_text_style_color_inputs(cx, fill, outline, focused, active_field);

        let (rotation_slider, rotation_input) = self.render_text_style_rotation_controls(
            cx,
            &rotation,
            rotation_value,
            focused,
            active_field,
        );

        let (fonts_row, font_size_input) = Self::render_text_style_font_controls(
            cx,
            &fonts,
            font.as_deref(),
            &font_size,
            focused,
            active_field,
        );

        let mut panel = gpui::div()
            .id("text-style-modal")
            .occlude()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(panel_w))
            .max_h(px(panel_max_h))
            .overflow_hidden()
            .flex()
            .flex_col()
            .gap_3()
            .p_5()
            .bg(rgb(surface()))
            .border_1()
            .border_color(rgb(border()))
            .rounded_lg()
            .track_focus(&focus)
            .on_key_down(cx.listener(
                |state: &mut Self, ev: &gpui::KeyDownEvent, _w, cx| {
                    handle_text_style_key_down(state, ev, cx);
                },
            ))
            .on_mouse_down(
                gpui::MouseButton::Left,
                |_ev: &gpui::MouseDownEvent, _w, _cx| {},
            )
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .flex_shrink_0()
                    .gap_1()
                    .child(
                        gpui::div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_primary()))
                            .child("Text style"),
                    )
                    .child(
                        gpui::div()
                            .w_full()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(rgb(text_faint()))
                            .cjk_font_for(&source_text)
                            .child(format!("Region {} · {}", index_now + 1, source_text)),
                    ),
            );
        let body = Self::render_text_style_body(
            cx,
            fonts_row,
            fill_input,
            outline_input,
            rotation_slider,
            rotation_input,
            font_size_input,
            wrap_enabled,
            alignment,
            ai_fill,
            ai_outline,
            ai_rotation,
        );
        let ai_rotation_for_reset = ai_rotation;
        panel = panel.child(body).child(
                gpui::div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_shrink_0()
                    .gap_2()
                    .child(
                        gpui::div()
                            .id("text-style-reset")
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(surface_alt()))
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(text_secondary()))
                            .hover(|s| s.bg(rgb(border())))
                            .on_click(cx.listener(
                                move |state: &mut Self, _ev, w, cx| {
                                    if let Some(draft) = state.text_style_edit.as_mut() {
                                        draft.font = None;
                                        draft.fill.clear();
                                        draft.outline.clear();
                                        draft.rotation_auto = true;
                                        draft.rotation = format_rotation_degrees(
                                            ai_rotation_for_reset.unwrap_or(0.0),
                                        );
                                        draft.wrap = false;
                                        draft.font_size.clear();
                                        draft.alignment = None;
                                        draft.focus.focus(w);
                                    }
                                    cx.notify();
                                },
                            ))
                            .child("Reset to auto"),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                gpui::div()
                                    .id("text-style-cancel")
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
                                            state.text_style_edit = None;
                                            state.rotation_slider_dragging = false;
                                            cx.notify();
                                        },
                                    ))
                                    .child("Cancel"),
                            )
                            .child(
                                gpui::div()
                                    .id("text-style-save")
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
                                            state.commit_text_style_edit(cx);
                                        },
                                    ))
                                    .child("Save"),
                            ),
                    ),
            );
        Some((backdrop, panel))
    }

}

include!("modal_parts/text_style_color_inputs.rs");
include!("modal_parts/text_style_rotation_fonts.rs");
include!("modal_parts/text_style_key_down.rs");
include!("modal_parts/text_style_body.rs");
