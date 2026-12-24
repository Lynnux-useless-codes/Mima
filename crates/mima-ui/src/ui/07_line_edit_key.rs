/// Handle shared text-editing keys for Save Editor fields: selection,
/// clipboard, undo/redo, word movement, and character filtering.
fn line_edit_key(
    text: &mut String,
    edit: &mut LineEditState,
    ev: &gpui::KeyDownEvent,
    mode: LineEditMode,
    cx: &mut gpui::Context<AppState>,
) -> LineEditAction {
    let key = ev.keystroke.key.as_str();
    if key == "escape" {
        return LineEditAction::Cancelled;
    }
    if key == "enter" {
        return LineEditAction::Submitted;
    }
    let ctrl = ev.keystroke.modifiers.control || ev.keystroke.modifiers.platform;
    let shift = ev.keystroke.modifiers.shift;
    let alt = ev.keystroke.modifiers.alt;

    let len = text.chars().count();
    edit.cursor = edit.cursor.min(len);
    edit.anchor = edit.anchor.map(|a| a.min(len));
    let before_text = text.clone();
    let before_cursor = edit.cursor;

    // Undo / redo
    if ctrl && !shift && key == "z" {
        if let Some((prev_text, prev_cursor)) = edit.undo.pop() {
            edit.redo.push((text.clone(), edit.cursor));
            *text = prev_text;
            edit.cursor = prev_cursor.min(text.chars().count());
            edit.anchor = None;
            return if *text != before_text {
                LineEditAction::Edited
            } else {
                LineEditAction::None
            };
        }
        return LineEditAction::None;
    }
    if (ctrl && shift && key == "z") || (ctrl && key == "y") {
        if let Some((next_text, next_cursor)) = edit.redo.pop() {
            edit.undo.push((text.clone(), edit.cursor));
            *text = next_text;
            edit.cursor = next_cursor.min(text.chars().count());
            edit.anchor = None;
            return if *text != before_text {
                LineEditAction::Edited
            } else {
                LineEditAction::None
            };
        }
        return LineEditAction::None;
    }

    // Select all
    if ctrl && key == "a" {
        edit.anchor = Some(0);
        edit.cursor = len;
        return LineEditAction::None;
    }

    // Copy / cut
    if ctrl && (key == "c" || key == "x") {
        if let Some((ss, se)) = line_selection(text, edit) {
            let selected: String = text.chars().skip(ss).take(se - ss).collect();
            if !selected.is_empty() {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(selected));
            }
            if key == "x" {
                let mut chars: Vec<char> = text.chars().collect();
                chars.drain(ss..se);
                *text = chars.into_iter().collect();
                record_line_undo(edit, &before_text, before_cursor);
                edit.cursor = ss;
                edit.anchor = None;
                return LineEditAction::Edited;
            }
        }
        return LineEditAction::None;
    }

    // Paste (replaces selection, filters characters)
    if ctrl && key == "v" {
        if let Some(raw) = cx.read_from_clipboard().and_then(|i| i.text()) {
            return if line_edit_insert(text, edit, &raw, mode) {
                LineEditAction::Edited
            } else {
                LineEditAction::None
            };
        }
        return LineEditAction::None;
    }

    // Caret movement (with optional shift selection)
    if matches!(key, "left" | "right" | "home" | "end" | "up" | "down") {
        let chars: Vec<char> = text.chars().collect();
        let mut cursor = edit.cursor.min(chars.len());
        if !shift && matches!(key, "left" | "right") {
            if let Some((ss, se)) = line_selection(text, edit) {
                edit.cursor = if key == "left" { ss } else { se };
                edit.anchor = None;
                return LineEditAction::None;
            }
        }
        let target = match key {
            "left" => {
                if ctrl {
                    word_left(&chars, cursor)
                } else {
                    cursor.saturating_sub(1)
                }
            }
            "right" => {
                if ctrl {
                    word_right(&chars, cursor)
                } else {
                    (cursor + 1).min(chars.len())
                }
            }
            "home" | "up" => 0,
            "end" | "down" => chars.len(),
            _ => cursor,
        };
        cursor = target;
        edit.cursor = cursor;
        if shift {
            if edit.anchor.is_none() {
                edit.anchor = Some(before_cursor);
            }
        } else {
            edit.anchor = None;
        }
        return LineEditAction::None;
    }

    // Backspace / delete (selection first, then words or single chars)
    if key == "backspace" || key == "delete" {
        let mut chars: Vec<char> = text.chars().collect();
        let mut cursor = edit.cursor.min(chars.len());
        if let Some((ss, se)) = line_selection(text, edit) {
            chars.drain(ss..se);
            cursor = ss;
        } else if key == "backspace" {
            if ctrl {
                let start = word_left(&chars, cursor);
                chars.drain(start..cursor);
                cursor = start;
            } else if cursor > 0 {
                chars.remove(cursor - 1);
                cursor -= 1;
            }
        } else if ctrl {
            let end = word_right(&chars, cursor);
            chars.drain(cursor..end);
        } else if cursor < chars.len() {
            chars.remove(cursor);
        }
        let new_text: String = chars.into_iter().collect();
        if new_text != before_text {
            *text = new_text;
            record_line_undo(edit, &before_text, before_cursor);
            edit.cursor = cursor.min(text.chars().count());
            edit.anchor = None;
            return LineEditAction::Edited;
        }
        return LineEditAction::None;
    }

    // Typed characters
    if !ctrl && !alt {
        if let Some(ch) = ev.keystroke.key_char.clone() {
            return if line_edit_insert(text, edit, &ch, mode) {
                LineEditAction::Edited
            } else {
                LineEditAction::None
            };
        }
    }
    LineEditAction::None
}

/// Paint a single-line editable field's text, selection highlight, and caret.
fn line_edit_canvas(
    text: &str,
    edit: &LineEditState,
    focused: bool,
    placeholder: &str,
    font_size: f32,
    height: f32,
    text_color: gpui::Rgba,
) -> gpui::AnyElement {
    let text = text.to_string();
    let placeholder = placeholder.to_string();
    let cursor = edit.cursor.min(text.chars().count());
    let selection = line_selection(&text, edit);
    let font_family = if needs_cjk_font(&text) || needs_cjk_font(&placeholder) {
        UI_FONT
    } else {
        ".SystemUIFont"
    };
    let font = gpui::font(font_family);
    let placeholder_color = rgb(text_faint());
    let accent_color = rgb(accent());
    let selection_color = gpui::rgba((accent() << 8) | 0x55);
    let bounds_slot = edit.bounds.clone();
    let scroll_slot = edit.scroll.clone();
    gpui::canvas(
        move |bounds, _w, _cx| {
            bounds_slot.set(Some(bounds));
        },
        move |bounds, _t, w, _cx| {
            let mask = gpui::ContentMask { bounds };
            w.with_content_mask(Some(mask), |w| {
                let width = f32::from(bounds.size.width);
                let height = f32::from(bounds.size.height);
                let font_size_px = px(font_size);
                let line_height = px(height);
                let is_placeholder = text.is_empty();
                let display = if is_placeholder {
                    placeholder.as_str()
                } else {
                    text.as_str()
                };
                let color = if is_placeholder {
                    gpui::Hsla::from(placeholder_color)
                } else {
                    gpui::Hsla::from(text_color)
                };
                let layout = if display.is_empty() {
                    None
                } else {
                    let runs = [gpui::TextRun {
                        len: display.len(),
                        font: font.clone(),
                        color,
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    }];
                    Some(
                        w.text_system()
                            .layout_line(display, font_size_px, &runs, None),
                    )
                };
                let text_top = match &layout {
                    Some(layout) => (line_height - layout.ascent - layout.descent) / 2.,
                    None => px((height - 16.0) / 2.),
                };
                let caret_x = if is_placeholder {
                    px(0.)
                } else {
                    match &layout {
                        Some(layout) => layout.x_for_index(char_to_byte(&text, cursor)),
                        None => px(0.),
                    }
                };
                let total_w = layout
                    .as_ref()
                    .map(|l| f32::from(l.width))
                    .unwrap_or(0.0);
                let mut scroll = 0.0f32;
                if focused && !is_placeholder {
                    let caret = f32::from(caret_x);
                    if caret + 2.0 > width {
                        scroll = caret + 2.0 - width;
                    }
                    scroll = scroll.clamp(0.0, (total_w + 4.0 - width).max(0.0));
                }
                scroll_slot.set(scroll);
                let sel_bg: gpui::Background = selection_color.into();
                let caret_bg: gpui::Background = accent_color.into();

                if let (Some((ss, se)), Some(layout)) = (selection, layout.as_ref()) {
                    if !is_placeholder {
                        let sx =
                            f32::from(layout.x_for_index(char_to_byte(&text, ss))) - scroll;
                        let ex =
                            f32::from(layout.x_for_index(char_to_byte(&text, se))) - scroll;
                        let left = sx.max(0.0);
                        let right = ex.min(width);
                        if right > left {
                            w.paint_quad(gpui::PaintQuad {
                                bounds: gpui::Bounds::new(
                                    bounds.origin + gpui::point(px(left), text_top),
                                    gpui::size(px(right - left), px(height - 4.)),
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

                if let Some(layout) = layout.as_ref() {
                    let baseline = bounds.origin
                        + gpui::point(px(-scroll), text_top + layout.ascent);
                    for run in &layout.runs {
                        for g in &run.glyphs {
                            let _ = w.paint_glyph(
                                baseline + g.position,
                                run.font_id,
                                g.id,
                                font_size_px,
                                color,
                            );
                        }
                    }
                }

                if focused {
                    let caret_h = match &layout {
                        Some(layout) => (layout.ascent + layout.descent).max(px(14.)),
                        None => px(16.),
                    };
                    let caret_left = (f32::from(caret_x) - scroll)
                        .clamp(0.0, (width - 2.0).max(0.0));
                    w.paint_quad(gpui::PaintQuad {
                        bounds: gpui::Bounds::new(
                            bounds.origin + gpui::point(px(caret_left), text_top),
                            gpui::size(px(1.5), caret_h),
                        ),
                        corner_radii: gpui::Corners::default(),
                        background: caret_bg,
                        border_widths: gpui::Edges::default(),
                        border_color: gpui::Hsla::transparent_black(),
                        border_style: gpui::BorderStyle::default(),
                    });
                }
            });
        },
    )
    .w_full()
    .h(px(height))
    .into_any_element()
}

