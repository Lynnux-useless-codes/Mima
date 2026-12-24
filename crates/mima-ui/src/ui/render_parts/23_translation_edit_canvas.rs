impl AppState {
    fn render_edit_canvas(
        &self,
        edit: &EditState,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let buffer = edit.buffer.clone();
        let cursor = edit.cursor.min(buffer.chars().count());
        let lines: Vec<String> =
            buffer.split('\n').map(|s| s.to_string()).collect();
        let line_count = lines.len().max(1);
        let line_h = 22.0f32;
        let content_h = (line_count as f32) * line_h + 8.0;

        // Caret line/column.
        let mut caret_line = 0usize;
        let mut caret_col = 0usize;
        for (i, ch) in buffer.chars().enumerate() {
            if i == cursor {
                break;
            }
            if ch == '\n' {
                caret_line += 1;
                caret_col = 0;
            } else {
                caret_col += 1;
            }
        }
        let font_family = if needs_cjk_font(&buffer) {
            UI_FONT
        } else {
            ".SystemUIFont"
        };

        let paint_lines = lines.clone();
        let paint_sel = selection_range(edit);
        let bounds_for_paint = self.edit_area_bounds.clone();
        let canvas = gpui::canvas(
            move |bounds, _w, _cx| {
                bounds_for_paint.set(Some(bounds));
            },
            move |bounds, _t, w, _cx| {
                let font_size = px(14.);
                let color = gpui::Hsla::from(rgb(text_primary()));
                let caret_bg: gpui::Background = rgb(accent()).into();
                let font = gpui::font(font_family);
                let line_height = gpui::px(line_h);
                let sel_bg: gpui::Background =
                    gpui::rgba((accent() << 8) | 0x55).into();
                let mut line_char_start = 0usize;
                for (i, text) in paint_lines.iter().enumerate() {
                    let origin = bounds.origin
                        + gpui::point(px(0.), px(i as f32 * line_h));
                    let mut caret_x = gpui::px(0.);
                    let mut text_top = gpui::px(2.);
                    if !text.is_empty() {
                        let runs = [gpui::TextRun {
                            len: text.len(),
                            font: font.clone(),
                            color,
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        }];
                        let layout = w.text_system().layout_line(
                            text,
                            font_size,
                            &runs,
                            None,
                        );
                        // Match GPUI's text painting: glyphs are placed
                        // on a baseline centred in the line box.
                        let padding_top =
                            (line_height - layout.ascent - layout.descent) / 2.;
                        text_top = padding_top;

                        // Selection highlight behind the glyphs.
                        if let Some((ss, se)) = paint_sel {
                            let line_chars = text.chars().count();
                            let line_end = line_char_start + line_chars;
                            if se > line_char_start && ss < line_end {
                                let s_col = ss
                                    .saturating_sub(line_char_start)
                                    .min(line_chars);
                                let e_col = se
                                    .saturating_sub(line_char_start)
                                    .min(line_chars);
                                let byte_of = |col: usize| {
                                    text.char_indices()
                                        .nth(col)
                                        .map(|(b, _)| b)
                                        .unwrap_or(text.len())
                                };
                                let sx = layout.x_for_index(byte_of(s_col));
                                let ex = if se > line_end {
                                    layout.width
                                } else {
                                    layout.x_for_index(byte_of(e_col))
                                };
                                if ex > sx {
                                    w.paint_quad(gpui::PaintQuad {
                                        bounds: gpui::Bounds::new(
                                            origin
                                                + gpui::point(sx, text_top),
                                            gpui::size(
                                                ex - sx,
                                                px(line_h - 4.),
                                            ),
                                        ),
                                        corner_radii: gpui::Corners::default(),
                                        background: sel_bg,
                                        border_widths: gpui::Edges::default(),
                                        border_color: gpui::Hsla::transparent_black(),
                                        border_style: gpui::BorderStyle::default(),
                                    });
                                }
                            }
                        }

                        let baseline = origin
                            + gpui::point(px(0.), padding_top + layout.ascent);
                        for run in &layout.runs {
                            for g in &run.glyphs {
                                let _ = w.paint_glyph(
                                    baseline + g.position,
                                    run.font_id,
                                    g.id,
                                    font_size,
                                    color,
                                );
                            }
                        }
                        if i == caret_line {
                            let byte = text
                                .char_indices()
                                .nth(caret_col)
                                .map(|(b, _)| b)
                                .unwrap_or(text.len());
                            caret_x = layout.x_for_index(byte);
                        }
                    }
                    line_char_start += text.chars().count() + 1;
                    if i == caret_line {
                        w.paint_quad(gpui::PaintQuad {
                            bounds: gpui::Bounds::new(
                                origin + gpui::point(caret_x, text_top),
                                gpui::size(
                                    px(1.5),
                                    px(line_h - 4.).max(px(8.)),
                                ),
                            ),
                            corner_radii: gpui::Corners::default(),
                            background: caret_bg,
                            border_widths: gpui::Edges::default(),
                            border_color: gpui::Hsla::transparent_black(),
                            border_style: gpui::BorderStyle::default(),
                        });
                    }
                }
            },
        );

        let click_weak = cx.entity().downgrade();
        let click_lines = lines.clone();
        let click_bounds = self.edit_area_bounds.clone();
        let move_weak = cx.entity().downgrade();
        let move_lines = lines.clone();
        let move_bounds = self.edit_area_bounds.clone();
        let up_weak = cx.entity().downgrade();
        let edit_content = gpui::div()
            .id("edit-content")
            .w_full()
            .h(px(content_h))
            .child(canvas.w_full().h_full())
            .on_mouse_down(
                gpui::MouseButton::Left,
                move |ev: &gpui::MouseDownEvent,
                      w: &mut gpui::Window,
                      cx: &mut App| {
                    let Some(bounds) = click_bounds.get() else { return };
                    let idx = editor_index_for_pos(
                        w,
                        bounds,
                        &click_lines,
                        font_family,
                        ev.position,
                        line_h,
                    );
                    let handle = click_weak
                        .update(cx, |state: &mut AppState, cx| {
                            if let Some(e) = state.editing.as_mut() {
                                e.cursor = idx;
                                e.anchor = Some(idx);
                                e.dragging = true;
                            }
                            cx.notify();
                            state.edit_focus.clone()
                        })
                        .ok()
                        .flatten();
                    if let Some(h) = handle {
                        h.focus(w);
                    }
                },
            )
            .on_mouse_move(
                move |ev: &gpui::MouseMoveEvent,
                      w: &mut gpui::Window,
                      cx: &mut App| {
                    let Some(bounds) = move_bounds.get() else { return };
                    let dragging = move_weak
                        .update(cx, |state: &mut AppState, _cx| {
                            state
                                .editing
                                .as_ref()
                                .map(|e| e.dragging)
                                .unwrap_or(false)
                        })
                        .unwrap_or(false);
                    if !dragging {
                        return;
                    }
                    let idx = editor_index_for_pos(
                        w,
                        bounds,
                        &move_lines,
                        font_family,
                        ev.position,
                        line_h,
                    );
                    let _ = move_weak.update(cx, |state: &mut AppState, cx| {
                        if let Some(e) = state.editing.as_mut() {
                            e.cursor = idx;
                            cx.notify();
                        }
                    });
                },
            )
            .on_mouse_up(
                gpui::MouseButton::Left,
                move |_ev: &gpui::MouseUpEvent,
                      _w: &mut gpui::Window,
                      cx: &mut App| {
                    let _ = up_weak.update(cx, |state: &mut AppState, cx| {
                        if let Some(e) = state.editing.as_mut() {
                            e.dragging = false;
                            if e.anchor == Some(e.cursor) {
                                e.anchor = None;
                            }
                        }
                        cx.notify();
                    });
                },
            );
        edit_content
    }
}
