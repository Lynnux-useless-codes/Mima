impl AppState {
    fn render_image_preview_overlay(
        &self,
        regions: &[ImageTextRegion],
        include_masks: &[ImageMaskRegion],
        exclude_masks: &[ImageMaskRegion],
        tool_color: u32,
    ) -> gpui::AnyElement {
                        let boxes_for_paint = regions.to_vec();
                        let include_for_paint = include_masks.to_vec();
                        let exclude_for_paint = exclude_masks.to_vec();
                        let ai_view_for_paint =
                            self.image_show_ai_view && !exclude_masks.is_empty();
                        let selected_for_paint = self.selected_ocr_item;
                        let selected_area_for_paint = self.selected_image_area;
                        let drag_for_paint = self.image_box_drag;
                        let tool_color_paint = tool_color;
                        let frame_bounds_cell = self.image_frame_bounds.clone();
                        gpui::canvas(
                            move |bounds, _w, _cx| {
                                frame_bounds_cell.set(Some(bounds));
                            },
                            move |bounds, _t, w, _cx| {
                                let bw: f32 = bounds.size.width.into();
                                let bh: f32 = bounds.size.height.into();
                                if bw <= 0.0 || bh <= 0.0 {
                                    return;
                                }
                                let accent_border = gpui::Hsla::from(rgb(accent()));
                                let include_border = gpui::Hsla::from(rgb(green()));
                                let exclude_border = gpui::Hsla::from(rgb(red()));
                                for mask in &include_for_paint {
                                    let x0 = mask.x0 / 1000.0 * bw;
                                    let y0 = mask.y0 / 1000.0 * bh;
                                    let x1 = mask.x1 / 1000.0 * bw;
                                    let y1 = mask.y1 / 1000.0 * bh;
                                    let fill: gpui::Background =
                                        gpui::rgba((green() << 8) | 0x2a).into();
                                    w.paint_quad(gpui::PaintQuad {
                                        bounds: gpui::Bounds::new(
                                            bounds.origin + gpui::point(px(x0), px(y0)),
                                            gpui::size(
                                                px((x1 - x0).max(3.0)),
                                                px((y1 - y0).max(3.0)),
                                            ),
                                        ),
                                        corner_radii: gpui::Corners::default(),
                                        background: fill,
                                        border_widths: gpui::Edges::all(px(1.8)),
                                        border_color: include_border,
                                        border_style: gpui::BorderStyle::default(),
                                    });
                                }
                                for mask in &exclude_for_paint {
                                    let x0 = mask.x0 / 1000.0 * bw;
                                    let y0 = mask.y0 / 1000.0 * bh;
                                    let x1 = mask.x1 / 1000.0 * bw;
                                    let y1 = mask.y1 / 1000.0 * bh;
                                    let fill: gpui::Background = gpui::rgba(
                                        (red() << 8)
                                            | if ai_view_for_paint { 0x12 } else { 0x38 },
                                    )
                                    .into();
                                    w.paint_quad(gpui::PaintQuad {
                                        bounds: gpui::Bounds::new(
                                            bounds.origin + gpui::point(px(x0), px(y0)),
                                            gpui::size(
                                                px((x1 - x0).max(3.0)),
                                                px((y1 - y0).max(3.0)),
                                            ),
                                        ),
                                        corner_radii: gpui::Corners::default(),
                                        background: fill,
                                        border_widths: gpui::Edges::all(px(1.8)),
                                        border_color: exclude_border,
                                        border_style: gpui::BorderStyle::default(),
                                    });
                                }
                                for (idx, region) in boxes_for_paint.iter().enumerate() {
                                    let selected = selected_for_paint == Some(idx);
                                    let x0 = region.x0 / 1000.0 * bw;
                                    let y0 = region.y0 / 1000.0 * bh;
                                    let x1 = region.x1 / 1000.0 * bw;
                                    let y1 = region.y1 / 1000.0 * bh;
                                    let fill: gpui::Background = gpui::rgba(
                                        (accent() << 8)
                                            | if selected { 0x44 } else { 0x22 },
                                    )
                                    .into();
                                    w.paint_quad(gpui::PaintQuad {
                                        bounds: gpui::Bounds::new(
                                            bounds.origin + gpui::point(px(x0), px(y0)),
                                            gpui::size(
                                                px((x1 - x0).max(3.0)),
                                                px((y1 - y0).max(3.0)),
                                            ),
                                        ),
                                        corner_radii: gpui::Corners::default(),
                                        background: fill,
                                        border_widths: gpui::Edges::all(px(if selected {
                                            2.5
                                        } else {
                                            1.5
                                        })),
                                        border_color: accent_border,
                                        border_style: gpui::BorderStyle::default(),
                                    });
                                }
                                if let Some((is_check, area_idx)) = selected_area_for_paint {
                                    let mask = if is_check {
                                        include_for_paint.get(area_idx)
                                    } else {
                                        exclude_for_paint.get(area_idx)
                                    };
                                    if let Some(mask) = mask {
                                        let x0 = mask.x0 / 1000.0 * bw;
                                        let y0 = mask.y0 / 1000.0 * bh;
                                        let x1 = mask.x1 / 1000.0 * bw;
                                        let y1 = mask.y1 / 1000.0 * bh;
                                        let color = if is_check { green() } else { red() };
                                        let fill: gpui::Background =
                                            gpui::rgba((color << 8) | 0x55).into();
                                        w.paint_quad(gpui::PaintQuad {
                                            bounds: gpui::Bounds::new(
                                                bounds.origin + gpui::point(px(x0), px(y0)),
                                                gpui::size(
                                                    px((x1 - x0).max(3.0)),
                                                    px((y1 - y0).max(3.0)),
                                                ),
                                            ),
                                            corner_radii: gpui::Corners::default(),
                                            background: fill,
                                            border_widths: gpui::Edges::all(px(3.5)),
                                            border_color: gpui::Hsla::from(rgb(color)),
                                            border_style: gpui::BorderStyle::default(),
                                        });
                                    }
                                }
                                if let Some(drag) = drag_for_paint {
                                    let x0 = drag.start_x.min(drag.cur_x) / 1000.0 * bw;
                                    let y0 = drag.start_y.min(drag.cur_y) / 1000.0 * bh;
                                    let x1 = drag.start_x.max(drag.cur_x) / 1000.0 * bw;
                                    let y1 = drag.start_y.max(drag.cur_y) / 1000.0 * bh;
                                    let fill: gpui::Background =
                                        gpui::rgba((tool_color_paint << 8) | 0x55).into();
                                    w.paint_quad(gpui::PaintQuad {
                                        bounds: gpui::Bounds::new(
                                            bounds.origin + gpui::point(px(x0), px(y0)),
                                            gpui::size(
                                                px((x1 - x0).max(2.0)),
                                                px((y1 - y0).max(2.0)),
                                            ),
                                        ),
                                        corner_radii: gpui::Corners::default(),
                                        background: fill,
                                        border_widths: gpui::Edges::all(px(2.0)),
                                        border_color: gpui::Hsla::from(rgb(tool_color_paint)),
                                        border_style: gpui::BorderStyle::default(),
                                    });
                                }
                            },
                        )
                        .absolute()
                        .left(px(0.))
                        .top(px(0.))
                        .w_full()
                        .h_full()
            .into_any_element()
    }
}
