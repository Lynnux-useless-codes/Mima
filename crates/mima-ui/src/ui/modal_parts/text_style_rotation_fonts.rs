impl AppState {
    fn render_text_style_rotation_controls(
        &self,
        cx: &mut gpui::Context<Self>,
        rotation: &str,
        rotation_value: f32,
        focused: bool,
        active_field: usize,
    ) -> (
        gpui::Stateful<gpui::Div>,
        gpui::Stateful<gpui::Div>,
    ) {
        let track_bounds_cell = self.rotation_track_bounds.clone();
        let rotation_for_paint = rotation_value;
        let slider_canvas = gpui::canvas(
            move |bounds, _w, _cx| {
                track_bounds_cell.set(Some(bounds));
            },
            move |bounds, _t, w, _cx| {
                let bw: f32 = bounds.size.width.into();
                let bh: f32 = bounds.size.height.into();
                if bw <= 1.0 || bh <= 1.0 {
                    return;
                }
                let origin_x: f32 = bounds.origin.x.into();
                let origin_y: f32 = bounds.origin.y.into();
                let cy = bh / 2.0;
                let track_h = 4.0_f32;
                let track_bg: gpui::Background =
                    gpui::rgba((border_soft() << 8) | 0xff).into();
                let accent_bg: gpui::Background =
                    gpui::rgba((accent() << 8) | 0xff).into();
                let faint_bg: gpui::Background =
                    gpui::rgba((text_faint() << 8) | 0xff).into();
                let track_border = gpui::Hsla::from(rgb(border()));
                let thumb_border = gpui::Hsla::from(rgb(cta_text()));
                w.paint_quad(gpui::PaintQuad {
                    bounds: gpui::Bounds::new(
                        gpui::point(px(origin_x), px(origin_y + cy - track_h / 2.0)),
                        gpui::size(px(bw), px(track_h)),
                    ),
                    corner_radii: gpui::Corners::all(px(track_h / 2.0)),
                    background: track_bg,
                    border_widths: gpui::Edges::all(px(1.0)),
                    border_color: track_border,
                    border_style: gpui::BorderStyle::default(),
                });
                let mid_x = bw / 2.0;
                w.paint_quad(gpui::PaintQuad {
                    bounds: gpui::Bounds::new(
                        gpui::point(px(origin_x + mid_x - 1.0), px(origin_y + cy - 6.0)),
                        gpui::size(px(2.0), px(12.0)),
                    ),
                    corner_radii: gpui::Corners::all(px(1.0)),
                    background: faint_bg,
                    border_widths: gpui::Edges::all(px(0.0)),
                    border_color: track_border,
                    border_style: gpui::BorderStyle::default(),
                });
                let frac = ((rotation_for_paint + 180.0) / 360.0).clamp(0.0, 1.0);
                let thumb_x = frac * bw;
                let bar_x0 = mid_x.min(thumb_x);
                let bar_x1 = mid_x.max(thumb_x);
                if bar_x1 - bar_x0 >= 1.0 {
                    w.paint_quad(gpui::PaintQuad {
                        bounds: gpui::Bounds::new(
                            gpui::point(
                                px(origin_x + bar_x0),
                                px(origin_y + cy - 1.5),
                            ),
                            gpui::size(px(bar_x1 - bar_x0), px(3.0)),
                        ),
                        corner_radii: gpui::Corners::all(px(1.5)),
                        background: accent_bg,
                        border_widths: gpui::Edges::all(px(0.0)),
                        border_color: track_border,
                        border_style: gpui::BorderStyle::default(),
                    });
                }
                let thumb_w = 14.0_f32;
                let thumb_h = 22.0_f32;
                let thumb_left = (thumb_x - thumb_w / 2.0)
                    .clamp(0.0, (bw - thumb_w).max(0.0));
                w.paint_quad(gpui::PaintQuad {
                    bounds: gpui::Bounds::new(
                        gpui::point(
                            px(origin_x + thumb_left),
                            px(origin_y + cy - thumb_h / 2.0),
                        ),
                        gpui::size(px(thumb_w), px(thumb_h)),
                    ),
                    corner_radii: gpui::Corners::all(px(7.0)),
                    background: accent_bg,
                    border_widths: gpui::Edges::all(px(1.5)),
                    border_color: thumb_border,
                    border_style: gpui::BorderStyle::default(),
                });
            },
        );

        let rotation_slider = gpui::div()
            .id("rotation-slider")
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(28.))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, ev: &gpui::MouseDownEvent, w, cx| {
                    if let Some(bounds) = state.rotation_track_bounds.get() {
                        let left: f32 = bounds.origin.x.into();
                        let width: f32 = bounds.size.width.into();
                        let x: f32 = ev.position.x.into();
                        let value = rotation_from_slider_x(x, left, width);
                        if let Some(draft) = state.text_style_edit.as_mut() {
                            draft.rotation = format_rotation_degrees(value);
                            draft.rotation_auto = false;
                            draft.focus.focus(w);
                        }
                        state.rotation_slider_dragging = true;
                    }
                    cx.notify();
                }),
            )
            .child(
                slider_canvas
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .w_full()
                    .h_full(),
            );

        let rotation_display = if rotation.is_empty() {
            "0".to_string()
        } else {
            rotation.to_string()
        };
        let rotation_input = gpui::div()
            .id("text-style-rotation")
            .flex()
            .items_center()
            .justify_center()
            .w(px(76.))
            .flex_shrink_0()
            .px_2()
            .py_2()
            .bg(rgb(surface_alt()))
            .border_1()
            .border_color(if focused && active_field == 2 {
                rgb(accent())
            } else {
                rgb(border())
            })
            .rounded_md()
            .text_sm()
            .text_color(rgb(if rotation.is_empty() {
                text_faint()
            } else {
                text_primary()
            }))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, _ev, w, cx| {
                    if let Some(draft) = state.text_style_edit.as_mut() {
                        draft.active_field = 2;
                        draft.focus.focus(w);
                    }
                    cx.notify();
                }),
            )
            .child(rotation_display);
        (rotation_slider, rotation_input)
    }

    fn render_text_style_font_controls(
        cx: &mut gpui::Context<Self>,
        fonts: &[String],
        font: Option<&str>,
        font_size: &str,
        focused: bool,
        active_field: usize,
    ) -> (gpui::Div, gpui::Stateful<gpui::Div>) {
        let mut fonts_row = gpui::div().flex().items_center().gap_1().flex_wrap();
        {
            let auto_active = font.is_none();
            fonts_row = fonts_row.child(
                gpui::div()
                    .id("text-style-font-auto")
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(if auto_active {
                        rgb(accent())
                    } else {
                        rgb(border())
                    })
                    .bg(if auto_active {
                        rgb(accent())
                    } else {
                        rgb(surface_alt())
                    })
                    .text_xs()
                    .text_color(if auto_active {
                        rgb(cta_text())
                    } else {
                        rgb(text_primary())
                    })
                    .on_click(cx.listener(
                        |state: &mut Self, _ev: &gpui::ClickEvent, w, cx| {
                            if let Some(draft) = state.text_style_edit.as_mut() {
                                draft.font = None;
                                draft.focus.focus(w);
                            }
                            cx.notify();
                        },
                    ))
                    .child("Auto (game bold)"),
            );
        }
        for (fi, name) in fonts.iter().cloned().enumerate() {
            let active = font == Some(name.as_str());
            let name_for_click = name.clone();
            fonts_row = fonts_row.child(
                gpui::div()
                    .id(("text-style-font", fi))
                    .px_2()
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
                    .text_color(if active {
                        rgb(cta_text())
                    } else {
                        rgb(text_primary())
                    })
                    .on_click(cx.listener(
                        move |state: &mut Self, _ev: &gpui::ClickEvent, w, cx| {
                            if let Some(draft) = state.text_style_edit.as_mut() {
                                draft.font = Some(name_for_click.clone());
                                draft.focus.focus(w);
                            }
                            cx.notify();
                        },
                    ))
                    .child(name),
            );
        }

        let font_size_display = if font_size.trim().is_empty() {
            "Auto (fit to the box)".to_string()
        } else {
            format!("{font_size} px")
        };
        let font_size_input = gpui::div()
            .id("text-style-font-size")
            .flex()
            .items_center()
            .w_full()
            .px_3()
            .py_2()
            .bg(rgb(surface_alt()))
            .border_1()
            .border_color(if focused && active_field == 3 {
                rgb(accent())
            } else {
                rgb(border())
            })
            .rounded_md()
            .text_sm()
            .text_color(rgb(if font_size.trim().is_empty() {
                text_faint()
            } else {
                text_primary()
            }))
            .cursor_pointer()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|state: &mut Self, _ev, w, cx| {
                    if let Some(draft) = state.text_style_edit.as_mut() {
                        draft.active_field = 3;
                        draft.focus.focus(w);
                    }
                    cx.notify();
                }),
            )
            .child(font_size_display);
        (fonts_row, font_size_input)
    }
}
