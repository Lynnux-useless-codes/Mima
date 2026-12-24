impl AppState {
    fn render_image_preview_stage(
        &self,
        info: &ImagePreviewInfo,
        regions: &[ImageTextRegion],
        include_masks: &[ImageMaskRegion],
        exclude_masks: &[ImageMaskRegion],
        tool_color: u32,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::AnyElement {
                    let img_dims = match (info.width, info.height) {
                        (Some(w), Some(h)) if w > 0 && h > 0 => Some((w as f32, h as f32)),
                        _ => None,
                    };
                    let stage_size = self.image_stage_size.clone();
                    let stage_bounds_cell = self.image_stage_bounds.clone();
                    let measure_canvas = gpui::canvas(
                        move |bounds, window, _cx| {
                            stage_bounds_cell.set(Some(bounds));
                            let w: f32 = bounds.size.width.into();
                            let h: f32 = bounds.size.height.into();
                            if w <= 0.0 || h <= 0.0 {
                                return;
                            }
                            let changed = stage_size
                                .get()
                                .map(|(ow, oh)| {
                                    (ow - w).abs() > 0.5 || (oh - h).abs() > 0.5
                                })
                                .unwrap_or(true);
                            if changed {
                                stage_size.set(Some((w, h)));
                                window.request_animation_frame();
                            }
                        },
                        |_bounds, _t, _w, _cx| {},
                    )
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .w_full()
                    .h_full();

                    let mut stage = gpui::div()
                        .relative()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .items_center()
                        .justify_center()
                        .child(measure_canvas);

                    if let (Some((img_w, img_h)), Some((stage_w, stage_h))) =
                        (img_dims, self.image_stage_size.get())
                    {
                        let base_scale = (stage_w / img_w).min(stage_h / img_h).max(0.01);
                        let zoom = self.image_zoom.clamp(0.25, 8.0);
                        let scale = base_scale * zoom;
                        let disp_w = img_w * scale;
                        let disp_h = img_h * scale;
                        let frame_left = (stage_w - disp_w) / 2.0 + self.image_pan.0;
                        let frame_top = (stage_h - disp_h) / 2.0 + self.image_pan.1;
                    let overlay = self.render_image_preview_overlay(
                        regions,
                        include_masks,
                        exclude_masks,
                        tool_color,
                    );
                        let frame_bounds = self.image_frame_bounds.clone();
                        let frame_weak = cx.entity().downgrade();
                        let frame_weak_middle = frame_weak.clone();
                        let display_path = if self.image_show_ai_view {
                            self.image_ai_preview_path
                                .clone()
                                .unwrap_or_else(|| info.cache_path.clone())
                        } else {
                            info.cache_path.clone()
                        };
                        let checkerboard_canvas = gpui::canvas(
                            |_bounds, _w, _cx| {},
                            move |bounds, _t, w, _cx| {
                                let bw: f32 = bounds.size.width.into();
                                let bh: f32 = bounds.size.height.into();
                                if bw <= 0.0 || bh <= 0.0 {
                                    return;
                                }
                                let cell = 10.0_f32;
                                let cols = (bw / cell).ceil() as usize;
                                let rows = (bh / cell).ceil() as usize;
                                let light: gpui::Background =
                                    gpui::rgba(0xF2F2F2FF).into();
                                let dark: gpui::Background =
                                    gpui::rgba(0xC8C8C8FF).into();
                                let border_hsla = gpui::Hsla::from(rgb(border()));
                                for row in 0..rows {
                                    let y = row as f32 * cell;
                                    let h = (bh - y).min(cell);
                                    for col in 0..cols {
                                        let x = col as f32 * cell;
                                        let wpx = (bw - x).min(cell);
                                        w.paint_quad(gpui::PaintQuad {
                                            bounds: gpui::Bounds::new(
                                                bounds.origin
                                                    + gpui::point(px(x), px(y)),
                                                gpui::size(px(wpx), px(h)),
                                            ),
                                            corner_radii: gpui::Corners::default(),
                                            background: if (row + col) % 2 == 0 {
                                                light.clone()
                                            } else {
                                                dark.clone()
                                            },
                                            border_widths: gpui::Edges::all(px(0.0)),
                                            border_color: border_hsla,
                                            border_style: gpui::BorderStyle::default(),
                                        });
                                    }
                                }
                            },
                        )
                        .absolute()
                        .left(px(0.))
                        .top(px(0.))
                        .w_full()
                        .h_full();
                        let show_checkerboard = self.image_show_checkerboard;
                        let frame = gpui::div()
                            .id("image-frame")
                            .relative()
                            .absolute()
                            .left(px(frame_left))
                            .top(px(frame_top))
                            .w(px(disp_w))
                            .h(px(disp_h))
                            .child(if show_checkerboard {
                                gpui::div()
                                    .absolute()
                                    .left(px(0.))
                                    .top(px(0.))
                                    .w_full()
                                    .h_full()
                                    .child(checkerboard_canvas)
                                    .into_any_element()
                            } else {
                                gpui::div().into_any_element()
                            })
                            .child(
                                gpui::img(display_path)
                                    .relative()
                                    .w(px(disp_w))
                                    .h(px(disp_h))
                                    .object_fit(gpui::ObjectFit::Fill),
                            )
                            .child(overlay)
                            .on_mouse_down(
                                gpui::MouseButton::Left,
                                move |ev: &gpui::MouseDownEvent,
                                      w: &mut gpui::Window,
                                      cx: &mut gpui::App| {
                                    let Some(bounds) = frame_bounds.get() else {
                                        return;
                                    };
                                    let bw: f32 = bounds.size.width.into();
                                    let bh: f32 = bounds.size.height.into();
                                    if bw <= 0.0 || bh <= 0.0 {
                                        return;
                                    }
                                    let origin_x: f32 = bounds.origin.x.into();
                                    let origin_y: f32 = bounds.origin.y.into();
                                    let px_x: f32 = ev.position.x.into();
                                    let px_y: f32 = ev.position.y.into();
                                    let nx = ((px_x - origin_x) / bw * 1000.0)
                                        .clamp(0.0, 1000.0);
                                    let ny = ((px_y - origin_y) / bh * 1000.0)
                                        .clamp(0.0, 1000.0);
                                    let pan = ev.modifiers.alt;
                                    let _ = frame_weak.update(
                                        cx,
                                        |state: &mut AppState,
                                         cx: &mut gpui::Context<AppState>| {
                                            state.image_view_focus.focus(w);
                                            if pan {
                                                state.image_pan_drag = Some(ImagePanDrag {
                                                    start_x: px_x,
                                                    start_y: px_y,
                                                    start_pan_x: state.image_pan.0,
                                                    start_pan_y: state.image_pan.1,
                                                });
                                                state.image_box_drag = None;
                                                cx.notify();
                                                return;
                                            }
                                            if state.image_tool == ImageTool::Box
                                                && state.selected_ocr_item.is_none()
                                            {
                                                return;
                                            }
                                            state.image_box_drag = Some(ImageBoxDrag {
                                                start_x: nx,
                                                start_y: ny,
                                                cur_x: nx,
                                                cur_y: ny,
                                            });
                                            cx.notify();
                                        },
                                    );
                                },
                            )
                            .on_mouse_down(
                                gpui::MouseButton::Middle,
                                move |ev: &gpui::MouseDownEvent,
                                      _w: &mut gpui::Window,
                                      cx: &mut gpui::App| {
                                    let px_x: f32 = ev.position.x.into();
                                    let py_y: f32 = ev.position.y.into();
                                    let _ = frame_weak_middle.update(
                                        cx,
                                        |state: &mut AppState,
                                         cx: &mut gpui::Context<AppState>| {
                                            state.image_pan_drag = Some(ImagePanDrag {
                                                start_x: px_x,
                                                start_y: py_y,
                                                start_pan_x: state.image_pan.0,
                                                start_pan_y: state.image_pan.1,
                                            });
                                            state.image_box_drag = None;
                                            cx.notify();
                                        },
                                    );
                                },
                            );
                        stage = stage.child(frame);
                    } else if img_dims.is_none() {
                        stage = stage.child(
                            gpui::img(info.cache_path.clone())
                                .size_full()
                                .object_fit(gpui::ObjectFit::Contain),
                        );
                    }
                    gpui::div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .p_4()
                        .bg(rgb(surface_alt()))
                        .overflow_hidden()
                        .child(stage)
                        .on_scroll_wheel(cx.listener(
                            |state: &mut Self,
                             ev: &gpui::ScrollWheelEvent,
                             _w,
                             cx| {
                                let delta = match ev.delta {
                                    gpui::ScrollDelta::Lines(p) => p.y,
                                    gpui::ScrollDelta::Pixels(p) => {
                                        f32::from(p.y) / 100.0
                                    }
                                };
                                if delta == 0.0 {
                                    return;
                                }
                                let factor = (delta * 0.18).exp();
                                let mx: f32 = ev.position.x.into();
                                let my: f32 = ev.position.y.into();
                                state.zoom_image_at(mx, my, factor);
                                cx.notify();
                            },
                        ))
                        .into_any_element()
    }
}
