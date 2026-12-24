impl AppState {
    fn apply_edit_panel_key(
        state: &mut AppState,
        ev: &gpui::KeyDownEvent,
        cx: &mut gpui::Context<AppState>,
    ) {
        let key = ev.keystroke.key.clone();
        let ch = ev.keystroke.key_char.clone();
        let ctrl = ev.keystroke.modifiers.control
            || ev.keystroke.modifiers.platform;
        let shift = ev.keystroke.modifiers.shift;
        if key == "escape" {
            state.editing = None;
            cx.notify();
            return;
        }
        if key == "enter" && ctrl {
            state.commit_edit(cx);
            cx.notify();
            return;
        }
        let Some(edit) = state.editing.as_mut() else {
            return;
        };

        // Undo / redo
        let is_undo = ctrl && !shift && key == "z";
        let is_redo = (ctrl && shift && key == "z")
            || (ctrl && key == "y");
        if is_undo || is_redo {
            if is_undo {
                if let Some((b, c)) = edit.undo.pop() {
                    let cur = (
                        edit.buffer.clone(),
                        edit.cursor,
                    );
                    edit.redo.push(cur);
                    edit.buffer = b;
                    edit.cursor =
                        c.min(edit.buffer.chars().count());
                }
            } else if let Some((b, c)) = edit.redo.pop() {
                let cur =
                    (edit.buffer.clone(), edit.cursor);
                edit.undo.push(cur);
                edit.buffer = b;
                edit.cursor =
                    c.min(edit.buffer.chars().count());
            }
            cx.notify();
            return;
        }

        let before = (edit.buffer.clone(), edit.cursor);
        let moving = matches!(
            key.as_str(),
            "left" | "right" | "up" | "down" | "home"
                | "end"
        );

        // Select all
        if ctrl && key == "a" {
            edit.anchor = Some(0);
            edit.cursor =
                edit.buffer.chars().count();
            cx.notify();
            return;
        }
        // Copy / cut
        if ctrl && (key == "c" || key == "x") {
            if let Some((ss, se)) =
                selection_range(edit)
            {
                let txt: String = edit
                    .buffer
                    .chars()
                    .skip(ss)
                    .take(se - ss)
                    .collect();
                if !txt.is_empty() {
                    cx.write_to_clipboard(
                        gpui::ClipboardItem::new_string(
                            txt,
                        ),
                    );
                }
                if key == "x" {
                    let mut v: Vec<char> = edit
                        .buffer
                        .chars()
                        .collect();
                    v.drain(ss..se);
                    edit.buffer =
                        v.into_iter().collect();
                    edit.cursor = ss;
                    edit.anchor = None;
                    edit.undo.push(before.clone());
                    if edit.undo.len() > 200 {
                        edit.undo.remove(0);
                    }
                    edit.redo.clear();
                }
            }
            cx.notify();
            return;
        }
        // Plain left/right collapses the selection.
        if !shift
            && (key == "left" || key == "right")
        {
            if let Some((ss, se)) =
                selection_range(edit)
            {
                edit.cursor = if key == "left" {
                    ss
                } else {
                    se
                };
                edit.anchor = None;
                cx.notify();
                return;
            }
        }
        // Deleting a selection consumes the key.
        if (key == "backspace" || key == "delete")
            && selection_range(edit).is_some()
        {
            if let Some((ss, se)) =
                selection_range(edit)
            {
                let mut v: Vec<char> = edit
                    .buffer
                    .chars()
                    .collect();
                v.drain(ss..se);
                edit.buffer =
                    v.into_iter().collect();
                edit.cursor = ss;
                edit.anchor = None;
                edit.undo.push(before.clone());
                if edit.undo.len() > 200 {
                    edit.undo.remove(0);
                }
                edit.redo.clear();
            }
            cx.notify();
            return;
        }
        // Typing or pasting replaces the selection.
        let text_input = (ctrl && key == "v")
            || (!ctrl && ch.is_some())
            || key == "enter";
        if text_input {
            if let Some((ss, se)) =
                selection_range(edit)
            {
                let mut v: Vec<char> = edit
                    .buffer
                    .chars()
                    .collect();
                v.drain(ss..se);
                edit.buffer =
                    v.into_iter().collect();
                edit.cursor = ss;
                edit.anchor = None;
            }
        }

        let mut chars: Vec<char> =
            edit.buffer.chars().collect();
        let mut cursor =
            edit.cursor.min(chars.len());
        match key.as_str() {
            "backspace" => {
                if ctrl {
                    let start = word_left(&chars, cursor);
                    chars.drain(start..cursor);
                    cursor = start;
                } else if cursor > 0 {
                    chars.remove(cursor - 1);
                    cursor -= 1;
                }
            }
            "delete" => {
                if ctrl {
                    let end = word_right(&chars, cursor);
                    chars.drain(cursor..end);
                } else if cursor < chars.len() {
                    chars.remove(cursor);
                }
            }
            "left" => {
                cursor = if ctrl {
                    word_left(&chars, cursor)
                } else {
                    cursor.saturating_sub(1)
                };
            }
            "right" => {
                cursor = if ctrl {
                    word_right(&chars, cursor)
                } else if cursor < chars.len() {
                    cursor + 1
                } else {
                    cursor
                };
            }
            "up" | "down" => {
                let (line, col, _) =
                    cursor_line_col(&chars, cursor);
                let target = if key == "up" {
                    line.saturating_sub(1)
                } else {
                    line + 1
                };
                let max_line = chars
                    .iter()
                    .filter(|c| **c == '\n')
                    .count();
                if target <= max_line {
                    let (st, en) =
                        line_start_end(&chars, target);
                    cursor = (st + col).min(en);
                }
            }
            "home" => {
                if ctrl {
                    cursor = 0;
                } else {
                    let (_, _, start) =
                        cursor_line_col(&chars, cursor);
                    cursor = start;
                }
            }
            "end" => {
                if ctrl {
                    cursor = chars.len();
                } else {
                    let (line, _, _) =
                        cursor_line_col(&chars, cursor);
                    let (_, en) =
                        line_start_end(&chars, line);
                    cursor = en;
                }
            }
            "enter" => {
                chars.insert(cursor, '\n');
                cursor += 1;
            }
            _ => {
                if ctrl && key == "v" {
                    if let Some(text) = cx
                        .read_from_clipboard()
                        .and_then(|i| i.text())
                    {
                        let text = text
                            .replace("\r\n", "\n")
                            .replace('\r', "\n");
                        for c in text.chars() {
                            if !c.is_control()
                                || c == '\n'
                            {
                                chars.insert(cursor, c);
                                cursor += 1;
                            }
                        }
                    }
                } else if !ctrl
                    && !ev.keystroke.modifiers.alt
                {
                    if let Some(text) = ch {
                        for c in text.chars() {
                            if !c.is_control() {
                                chars.insert(cursor, c);
                                cursor += 1;
                            }
                        }
                    }
                }
            }
        }
        edit.buffer = chars.into_iter().collect();
        edit.cursor = cursor;
        if moving {
            if shift {
                if edit.anchor.is_none() {
                    edit.anchor = Some(before.1);
                }
            } else {
                edit.anchor = None;
            }
        } else {
            edit.anchor = None;
        }
        if edit.buffer != before.0 {
            edit.undo.push(before);
            if edit.undo.len() > 200 {
                edit.undo.remove(0);
            }
            edit.redo.clear();
        }
        cx.notify();
    }
}
