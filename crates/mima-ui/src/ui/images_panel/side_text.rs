impl AppState {
    fn render_image_side_text(
        &self,
        info: &ImagePreviewInfo,
        rel_path: &str,
        regions: &[ImageTextRegion],
        loading_text: bool,
        has_result: bool,
        text_error: Option<String>,
        cx: &mut gpui::Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let rel_path = rel_path.to_string();
        let mut elements = Vec::new();
                    if loading_text {
                        elements.push((image_empty_state(
                            "⏳",
                            "Detecting text…",
                            &format!(
                                "Reading this image with the {} vision model",
                                self.settings.provider.label()
                            ),
                        )).into_any_element());
                    } else if let Some(err) = text_error {
                        elements.push((gpui::div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .gap_2()
                                .p_4()
                                .child(
                                    gpui::div()
                                        .text_sm()
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(rgb(red()))
                                        .child("Couldn't extract text"),
                                )
                                .child(
                                    gpui::div()
                                        .text_xs()
                                        .text_color(rgb(text_secondary()))
                                        .cjk_font_for(&err)
                                        .child(err.clone()),
                                )
                                .child(
                                    gpui::div().flex().child(
                                        gpui::div()
                                            .id("detect-image-text-retry")
                                            .mt_1()
                                            .px_3()
                                            .py_1()
                                            .rounded_md()
                                            .bg(rgb(surface_alt()))
                                            .border_1()
                                            .border_color(rgb(border()))
                                            .text_sm()
                                            .text_color(rgb(text_primary()))
                                            .hover(|s| s.bg(rgb(border())))
                                            .on_click(cx.listener(
                                                |state: &mut Self,
                                                 _ev: &gpui::ClickEvent,
                                                 _w,
                                                 cx| {
                                                    state.extract_selected_image_text(cx);
                                                },
                                            ))
                                            .child("Try again"),
                                    ),
                                )).into_any_element());
                    } else if has_result {
                        if regions.is_empty() {
                            elements.push((image_empty_state(
                                "∅",
                                "No text detected",
                                "Try another image or re-run detection",
                            )).into_any_element());
                        } else {
                            for (i, region) in regions.iter().enumerate() {
                                let (px0, py0, px1, py1) = match (info.width, info.height) {
                                    (Some(w), Some(h)) => region.pixel_rect(w, h),
                                    _ => (
                                        region.x0.round() as u32,
                                        region.y0.round() as u32,
                                        region.x1.round() as u32,
                                        region.y1.round() as u32,
                                    ),
                                };
                                let w_px = px1.saturating_sub(px0);
                                let h_px = py1.saturating_sub(py0);
                                let is_selected = self.selected_ocr_item == Some(i);
                                let rel_menu = rel_path.clone();
                                elements.push((gpui::div()
                                        .id(("ocr-item", i))
                                        .flex()
                                        .items_start()
                                        .gap_2()
                                        .px_4()
                                        .py_3()
                                        .bg(if is_selected {
                                            rgb(surface_alt())
                                        } else {
                                            rgb(surface())
                                        })
                                        .border_b_1()
                                        .border_color(rgb(border_soft()))
                                        .hover(|s| s.bg(rgb(surface_alt())))
                                        .on_mouse_down(
                                            gpui::MouseButton::Right,
                                            cx.listener(
                                                move |state: &mut Self,
                                                      ev: &gpui::MouseDownEvent,
                                                      _w,
                                                      cx| {
                                                    state.selected_ocr_item = Some(i);
                                                state.selected_image_area = None;
                                                    state.menu = Some(ContextMenuState {
                                                        target: MenuTarget::ImageText {
                                                            rel: rel_menu.clone(),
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
                                                state.selected_ocr_item = Some(i);
                                                state.selected_image_area = None;
                                                state.image_box_drag = None;
                                                cx.notify();
                                            },
                                        ))
                                        .child(
                                            gpui::div()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .w(px(20.))
                                                .h(px(20.))
                                                .flex_shrink_0()
                                                .rounded_md()
                                                .bg(rgb(surface_alt()))
                                                .text_xs()
                                                .text_color(rgb(text_secondary()))
                                                .child(format!("{}", i + 1)),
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
                                                        .text_sm()
                                                        .font_weight(gpui::FontWeight::MEDIUM)
                                                        .text_color(rgb(text_primary()))
                                                        .cjk_font_for(&region.text)
                                                        .child(region.text.clone()),
                                                )
                                                .child({
                                                    let tr = region
                                                        .translation
                                                        .as_deref()
                                                        .unwrap_or("")
                                                        .trim();
                                                    let (text, color) = if tr.is_empty() {
                                                        ("→ —".to_string(), text_faint())
                                                    } else {
                                                        (format!("→ {tr}"), green())
                                                    };
                                                    gpui::div()
                                                        .text_sm()
                                                        .text_color(rgb(color))
                                                        .cjk_font_for(&text)
                                                        .child(text)
                                                })
                                                .child(
                                                    gpui::div()
                                                        .text_xs()
                                                        .text_color(rgb(text_faint()))
                                                        .child(format!(
                                                            "{w_px}×{h_px} px · @{px0},{py0}"
                                                        )),
                                                ),
                                        )
                                        .child({
                                            let rel_style = rel_path.clone();
                                            gpui::div()
                                                .id(("ocr-style", i))
                                                .px_2()
                                                .py_1()
                                                .flex_shrink_0()
                                                .rounded_md()
                                                .border_1()
                                                .border_color(rgb(border()))
                                                .bg(rgb(surface_alt()))
                                                .text_xs()
                                                .text_color(rgb(text_secondary()))
                                                .hover(|s| s.bg(rgb(border())))
                                                .on_click(cx.listener(
                                                    move |state: &mut Self,
                                                          _ev: &gpui::ClickEvent,
                                                          w,
                                                          cx| {
                                                        state.selected_ocr_item = Some(i);
                                                state.selected_image_area = None;
                                                        state.image_box_drag = None;
                                                        state.open_text_style_edit(
                                                            rel_style.clone(),
                                                            i,
                                                            w,
                                                            cx,
                                                        );
                                                    },
                                                ))
                                                .child("Style")
                                        })
                                        .child({
                                            let rel_hide = rel_path.clone();
                                            gpui::div()
                                                .id(("ocr-hide", i))
                                                .px_2()
                                                .py_1()
                                                .flex_shrink_0()
                                                .rounded_md()
                                                .border_1()
                                                .border_color(rgb(border()))
                                                .bg(rgb(surface_alt()))
                                                .text_xs()
                                                .text_color(rgb(text_secondary()))
                                                .hover(|s| {
                                                    s.bg(rgb(border()))
                                                        .text_color(rgb(red()))
                                                })
                                                .on_click(cx.listener(
                                                    move |state: &mut Self,
                                                          _ev: &gpui::ClickEvent,
                                                          _w,
                                                          cx| {
                                                        state.hide_image_text(
                                                            &rel_hide,
                                                            i,
                                                            cx,
                                                        );
                                                    },
                                                ))
                                                .child("Hide")
                                        })).into_any_element());
                            }
                        }
                    } else {
                        elements.push((gpui::div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .items_center()
                                .justify_center()
                                .gap_2()
                                .p_4()
                                .child(gpui::div().text_2xl().child("🔤"))
                                .child(
                                    gpui::div()
                                        .text_sm()
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(rgb(text_secondary()))
                                        .child("No text extracted yet"),
                                )
                                .child(
                                    gpui::div()
                                        .text_xs()
                                        .text_center()
                                        .text_color(rgb(text_faint()))
                                        .child(
                                            "Extract text to read labels, names and numbers baked into this image.",
                                        ),
                                )
                                .child(
                                    gpui::div()
                                        .id("detect-image-text-empty")
                                        .mt_1()
                                        .px_3()
                                        .py_1()
                                        .rounded_md()
                                        .bg(rgb(surface_alt()))
                                        .border_1()
                                        .border_color(rgb(border()))
                                        .text_sm()
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(rgb(text_primary()))
                                        .hover(|s| s.bg(rgb(border())))
                                        .on_click(cx.listener(
                                            |state: &mut Self,
                                             _ev: &gpui::ClickEvent,
                                             _w,
                                             cx| {
                                                state.extract_selected_image_text(cx);
                                            },
                                        ))
                                        .child("Extract text"),
                                )).into_any_element());
                    }
        elements
    }
}
