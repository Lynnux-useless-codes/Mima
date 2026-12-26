impl AppState {
    fn render_image_side_areas(
        &self,
        info: &ImagePreviewInfo,
        rel_path: &str,
        include_masks: &[ImageMaskRegion],
        exclude_masks: &[ImageMaskRegion],
        cx: &mut gpui::Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let rel_path = rel_path.to_string();
        let mut elements = Vec::new();
                    if !include_masks.is_empty() || !exclude_masks.is_empty() {
                        elements.push((gpui::div()
                                .px_4()
                                .py_2()
                                .text_xs()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(text_faint()))
                                .child("AREAS")).into_any_element());
                        for (i, mask) in include_masks.iter().enumerate() {
                            let (px0, py0, px1, py1) = match (info.width, info.height) {
                                (Some(w), Some(h)) => mask.pixel_rect(w, h),
                                _ => (
                                    mask.x0.round() as u32,
                                    mask.y0.round() as u32,
                                    mask.x1.round() as u32,
                                    mask.y1.round() as u32,
                                ),
                            };
                            let rel = rel_path.clone();
                            let rel_ctx = rel_path.clone();
                            let label = if mask.name.trim().is_empty() {
                                format!("Check area {}", i + 1)
                            } else {
                                mask.name.clone()
                            };
                            let is_selected = self.selected_image_area == Some((true, i));
                            elements.push((gpui::div()
                                    .id(("inc-area", i))
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .px_4()
                                    .py_2()
                                    .bg(if is_selected {
                                        rgb(surface_alt())
                                    } else {
                                        rgb(surface())
                                    })
                                    .border_b_1()
                                    .border_color(rgb(border_soft()))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(surface_alt())))
                                    .on_mouse_down(
                                        gpui::MouseButton::Right,
                                        cx.listener(
                                            move |state: &mut Self,
                                                  ev: &gpui::MouseDownEvent,
                                                  _w,
                                                  cx| {
                                                state.selected_image_area = Some((true, i));
                                                state.selected_ocr_item = None;
                                                state.image_box_drag = None;
                                                state.menu = Some(ContextMenuState {
                                                    target: MenuTarget::ImageArea {
                                                        rel: rel_ctx.clone(),
                                                        include: true,
                                                        index: i,
                                                    },
                                                    x: ev.position.x.into(),
                                                    y: ev.position.y.into(),
                                                    submenu_open: false,
                                                });
                                                cx.notify();
                                            },
                                        ),
                                    )
                                    .on_click(cx.listener(
                                        move |state: &mut Self,
                                              _ev: &gpui::ClickEvent,
                                              _w,
                                              cx| {
                                            state.selected_image_area = Some((true, i));
                                            state.selected_ocr_item = None;
                                            state.image_box_drag = None;
                                            cx.notify();
                                        },
                                    ))
                                    .child(
                                        gpui::div()
                                            .w_2()
                                            .h_2()
                                            .rounded_full()
                                            .flex_shrink_0()
                                            .bg(rgb(green())),
                                    )
                                    .child(
                                        gpui::div()
                                            .flex()
                                            .flex_col()
                                            .flex_1()
                                            .min_w_0()
                                            .gap_1()
                                            .child(
                                                gpui::div()
                                                    .text_xs()
                                                    .font_weight(gpui::FontWeight::MEDIUM)
                                                    .text_color(rgb(text_primary()))
                                                    .child(label),
                                            )
                                            .child(
                                                gpui::div()
                                                    .text_xs()
                                                    .text_color(rgb(text_faint()))
                                                    .child(format!(
                                                        "{}×{} px · @{},{}",
                                                        px1.saturating_sub(px0),
                                                        py1.saturating_sub(py0),
                                                        px0,
                                                        py0
                                                    )),
                                            ),
                                    )
                                    .child(
                                        gpui::div()
                                            .id(("del-inc-area", i))
                                            .px_1()
                                            .rounded_sm()
                                            .text_xs()
                                            .text_color(rgb(text_faint()))
                                            .hover(|s| {
                                                s.text_color(rgb(red()))
                                                    .bg(rgb(surface_alt()))
                                            })
                                            .on_click(cx.listener(
                                                move |state: &mut Self,
                                                      _ev: &gpui::ClickEvent,
                                                      _w,
                                                      cx| {
                                                    state.remove_image_mask(&rel, true, i, cx);
                                                },
                                            ))
                                            .child("✕"),
                                    )).into_any_element());
                        }
                        for (i, mask) in exclude_masks.iter().enumerate() {
                            let (px0, py0, px1, py1) = match (info.width, info.height) {
                                (Some(w), Some(h)) => mask.pixel_rect(w, h),
                                _ => (
                                    mask.x0.round() as u32,
                                    mask.y0.round() as u32,
                                    mask.x1.round() as u32,
                                    mask.y1.round() as u32,
                                ),
                            };
                            let rel = rel_path.clone();
                            let rel_ctx = rel_path.clone();
                            let label = if mask.name.trim().is_empty() {
                                format!("Hide area {}", i + 1)
                            } else {
                                mask.name.clone()
                            };
                            let is_selected = self.selected_image_area == Some((false, i));
                            elements.push((gpui::div()
                                    .id(("exc-area", i))
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .px_4()
                                    .py_2()
                                    .bg(if is_selected {
                                        rgb(surface_alt())
                                    } else {
                                        rgb(surface())
                                    })
                                    .border_b_1()
                                    .border_color(rgb(border_soft()))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(surface_alt())))
                                    .on_mouse_down(
                                        gpui::MouseButton::Right,
                                        cx.listener(
                                            move |state: &mut Self,
                                                  ev: &gpui::MouseDownEvent,
                                                  _w,
                                                  cx| {
                                                state.selected_image_area = Some((false, i));
                                                state.selected_ocr_item = None;
                                                state.image_box_drag = None;
                                                state.menu = Some(ContextMenuState {
                                                    target: MenuTarget::ImageArea {
                                                        rel: rel_ctx.clone(),
                                                        include: false,
                                                        index: i,
                                                    },
                                                    x: ev.position.x.into(),
                                                    y: ev.position.y.into(),
                                                    submenu_open: false,
                                                });
                                                cx.notify();
                                            },
                                        ),
                                    )
                                    .on_click(cx.listener(
                                        move |state: &mut Self,
                                              _ev: &gpui::ClickEvent,
                                              _w,
                                              cx| {
                                            state.selected_image_area = Some((false, i));
                                            state.selected_ocr_item = None;
                                            state.image_box_drag = None;
                                            cx.notify();
                                        },
                                    ))
                                    .child(
                                        gpui::div()
                                            .w_2()
                                            .h_2()
                                            .rounded_full()
                                            .flex_shrink_0()
                                            .bg(rgb(red())),
                                    )
                                    .child(
                                        gpui::div()
                                            .flex()
                                            .flex_col()
                                            .flex_1()
                                            .min_w_0()
                                            .gap_1()
                                            .child(
                                                gpui::div()
                                                    .text_xs()
                                                    .font_weight(gpui::FontWeight::MEDIUM)
                                                    .text_color(rgb(text_primary()))
                                                    .child(label),
                                            )
                                            .child(
                                                gpui::div()
                                                    .text_xs()
                                                    .text_color(rgb(text_faint()))
                                                    .child(format!(
                                                        "{}×{} px · @{},{}",
                                                        px1.saturating_sub(px0),
                                                        py1.saturating_sub(py0),
                                                        px0,
                                                        py0
                                                    )),
                                            ),
                                    )
                                    .child(
                                        gpui::div()
                                            .id(("del-exc-area", i))
                                            .px_1()
                                            .rounded_sm()
                                            .text_xs()
                                            .text_color(rgb(text_faint()))
                                            .hover(|s| {
                                                s.text_color(rgb(red()))
                                                    .bg(rgb(surface_alt()))
                                            })
                                            .on_click(cx.listener(
                                                move |state: &mut Self,
                                                      _ev: &gpui::ClickEvent,
                                                      _w,
                                                      cx| {
                                                    state.remove_image_mask(&rel, false, i, cx);
                                                },
                                            ))
                                            .child("✕"),
                                    )).into_any_element());
                        }
                    }
        elements
    }
}
