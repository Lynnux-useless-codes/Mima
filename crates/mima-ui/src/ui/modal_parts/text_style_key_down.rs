fn handle_text_style_key_down(
    state: &mut AppState,
    ev: &gpui::KeyDownEvent,
    cx: &mut gpui::Context<AppState>,
) {
    let key = ev.keystroke.key.clone();
    let ch = ev.keystroke.key_char.clone();
    let ctrl = ev.keystroke.modifiers.control
        || ev.keystroke.modifiers.platform;
    if key == "escape" {
        state.text_style_edit = None;
        state.rotation_slider_dragging = false;
        cx.notify();
        return;
    }
    if key == "enter" {
        state.commit_text_style_edit(cx);
        return;
    }
    if key == "tab" {
        if let Some(draft) = state.text_style_edit.as_mut() {
            draft.active_field = if ev.keystroke.modifiers.shift {
                (draft.active_field + 3) % 4
            } else {
                (draft.active_field + 1) % 4
            };
        }
        cx.notify();
        return;
    }
    if ctrl && key == "v" {
        let text = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        if let Some(draft) = state.text_style_edit.as_mut() {
            if draft.active_field == 2 {
                draft.rotation_auto = false;
            }
            let field = draft.active_field;
            let target = match field {
                0 => &mut draft.fill,
                1 => &mut draft.outline,
                2 => &mut draft.rotation,
                _ => &mut draft.font_size,
            };
            for c in text.chars() {
                if field == 2 || field == 3 {
                    if c.is_ascii_digit()
                        || c == '.'
                        || (field == 2 && (c == '-' || c == '+'))
                    {
                        target.push(c);
                    }
                } else if c.is_ascii_alphanumeric() || c == '#' {
                    target.push(c);
                }
            }
        }
        cx.notify();
        return;
    }
    if ctrl && key == "a" {
        if let Some(draft) = state.text_style_edit.as_mut() {
            if draft.active_field == 2 {
                draft.rotation_auto = false;
            }
            match draft.active_field {
                0 => draft.fill.clear(),
                1 => draft.outline.clear(),
                2 => draft.rotation.clear(),
                _ => draft.font_size.clear(),
            }
        }
        cx.notify();
        return;
    }
    if let Some(draft) = state.text_style_edit.as_mut() {
        let field = draft.active_field;
        if key == "backspace" || (!ctrl && !ev.keystroke.modifiers.alt) {
            if field == 2 {
                draft.rotation_auto = false;
            }
        }
        let target = match field {
            0 => &mut draft.fill,
            1 => &mut draft.outline,
            2 => &mut draft.rotation,
            _ => &mut draft.font_size,
        };
        if key == "backspace" {
            target.pop();
        } else if !ctrl && !ev.keystroke.modifiers.alt {
            if let Some(text) = ch {
                for c in text.chars() {
                    if field == 2 || field == 3 {
                        if c.is_ascii_digit()
                            || c == '.'
                            || (field == 2 && (c == '-' || c == '+'))
                        {
                            target.push(c);
                        }
                    } else if c.is_ascii_alphanumeric() || c == '#' {
                        target.push(c);
                    }
                }
            }
        }
    }
    cx.notify();
}
