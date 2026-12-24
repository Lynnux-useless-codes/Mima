/// Paint one line of text clipped/ellipsized to `max_width` pixels.
fn paint_fitted_line(
    w: &mut gpui::Window,
    text: &str,
    origin: gpui::Point<gpui::Pixels>,
    line_height: f32,
    font_size: f32,
    font: gpui::Font,
    color: gpui::Rgba,
    max_width: f32,
) {
    if text.is_empty() || max_width <= 0.0 {
        return;
    }
    let font_size_px = px(font_size);
    let color_hsla = gpui::Hsla::from(color);
    let layout_str = |w: &mut gpui::Window, s: &str| {
        let runs = [gpui::TextRun {
            len: s.len(),
            font: font.clone(),
            color: color_hsla,
            background_color: None,
            underline: None,
            strikethrough: None,
        }];
        w.text_system()
            .layout_line(s, font_size_px, &runs, None)
    };
    let mut display = text.to_string();
    let mut layout = layout_str(w, &display);
    if f32::from(layout.width) > max_width {
        let chars: Vec<char> = text.chars().collect();
        let mut lo = 0usize;
        let mut hi = chars.len();
        while lo < hi {
            let mid = (lo + hi + 1) / 2;
            let mut candidate: String = chars[..mid].iter().collect();
            candidate.push('…');
            let measured = layout_str(w, &candidate);
            if f32::from(measured.width) <= max_width {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        display = chars[..lo].iter().collect();
        display.push('…');
        layout = layout_str(w, &display);
    }
    let top_pad = (px(line_height) - layout.ascent - layout.descent) / 2.;
    let baseline = origin + gpui::point(px(0.), top_pad + layout.ascent);
    for run in &layout.runs {
        for g in &run.glyphs {
            let _ = w.paint_glyph(
                baseline + g.position,
                run.font_id,
                g.id,
                font_size_px,
                color_hsla,
            );
        }
    }
}

/// Key column cell: key path on the first line, note/AI summary beneath it.
/// Painted on a canvas so long paths/notes are reliably ellipsized to the
/// column width (nested flex-column truncation can collapse to `...`).
fn save_row_key_canvas(
    key_text: &str,
    sub_line: &str,
    sub_color: gpui::Rgba,
) -> gpui::AnyElement {
    let key_text = key_text.to_string();
    let sub_line = sub_line.to_string();
    let key_font = gpui::font(if needs_cjk_font(&key_text) {
        UI_FONT
    } else {
        ".SystemUIFont"
    });
    let sub_font = gpui::font(if needs_cjk_font(&sub_line) {
        UI_FONT
    } else {
        ".SystemUIFont"
    });
    let key_color = rgb(text_primary());
    gpui::canvas(
        |_bounds, _w, _cx| {},
        move |bounds, _t, w, _cx| {
            let mask = gpui::ContentMask { bounds };
            w.with_content_mask(Some(mask), |w| {
                let width = f32::from(bounds.size.width);
                if width <= 0.0 {
                    return;
                }
                let height = f32::from(bounds.size.height);
                let top = ((height - 38.0) / 2.0).max(0.0);
                paint_fitted_line(
                    w,
                    &key_text,
                    bounds.origin + gpui::point(px(0.), px(top)),
                    22.0,
                    14.0,
                    key_font.clone(),
                    key_color,
                    width,
                );
                paint_fitted_line(
                    w,
                    &sub_line,
                    bounds.origin + gpui::point(px(0.), px(top + 22.0)),
                    16.0,
                    12.0,
                    sub_font.clone(),
                    sub_color,
                    width,
                );
            });
        },
    )
    .flex_1()
    .min_w_0()
    .h(px(38.))
    .into_any_element()
}

fn type_chips_row(
    selected: SaveAddType,
    cx: &mut gpui::Context<AppState>,
) -> gpui::Div {
    let mut row = gpui::div()
        .flex()
        .items_center()
        .gap_1()
        .w_full()
        .child(
            gpui::div()
                .text_xs()
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(rgb(text_faint()))
                .child("TYPE"),
        );
    for (i, ty) in SaveAddType::ALL.into_iter().enumerate() {
        let active = ty == selected;
        row = row.child(
            gpui::div()
                .id(("save-add-type", i))
                .px_2()
                .py_1()
                .rounded_md()
                .bg(if active {
                    rgb(accent())
                } else {
                    rgb(surface_alt())
                })
                .text_xs()
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(if active {
                    rgb(0xFFFFFF)
                } else {
                    rgb(text_secondary())
                })
                .hover(move |s| if active { s.opacity(0.9) } else { s.bg(rgb(border())) })
                .on_click(cx.listener(move |state: &mut AppState, _ev, _w, cx| {
                    if let Some(modal) = state.save_add_modal.as_mut() {
                        modal.selected_kind = ty;
                        modal.error = None;
                    }
                    cx.notify();
                }))
                .child(ty._short_label()),
        );
    }
    row
}

fn save_filter_blocked(state: &AppState, field: SaveFilterField) -> bool {
    match field {
        SaveFilterField::Name | SaveFilterField::Value => {
            state.save_browser.is_some()
                || state.pending_save_load.is_some()
                || state.save_field_modal.is_some()
                || state.save_fields_modal.is_some()
                || state.save_note_edit.is_some()
                || state.save_add_modal.is_some()
                || state.menu.is_some()
        }
        SaveFilterField::Browser | SaveFilterField::Path => {
            state.pending_save_load.is_some()
                || state.save_field_modal.is_some()
                || state.save_fields_modal.is_some()
                || state.save_note_edit.is_some()
                || state.save_add_modal.is_some()
        }
        SaveFilterField::Note | SaveFilterField::AddKey => false,
    }
}

