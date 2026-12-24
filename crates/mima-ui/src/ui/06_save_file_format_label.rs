/// Short format label shown under a save file name in the chooser.
fn save_file_format_label(path: &str) -> &'static str {
    let file_name = std::path::Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    if file_name.eq_ignore_ascii_case("persistent") {
        return "Ren'Py persistent";
    }
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if is_openbor_script_extension(&ext) {
        return "OpenBOR script save";
    }
    match ext.as_str() {
        "ksd" | "kdt" => "KiriKiri save",
        "rpgsave" => "RPG Maker MV save",
        "save" => "Ren'Py save",
        "es3" => "Easy Save 3 save",
        "hi" => "OpenBOR high scores",
        "cfg" => "OpenBOR settings",
        "sav" => {
            if save_file_is_nrbf(path) {
                ".NET BinaryFormatter save"
            } else {
                "SAV save"
            }
        }
        "txt" | "" => {
            if file_looks_like_es3_text(std::path::Path::new(path)) {
                "Easy Save 3 save"
            } else {
                "JSON save"
            }
        }
        _ => "JSON save",
    }
}

/// Recursively find supported save files in a folder (newest first,
/// capped).
fn scan_save_folder(root: &std::path::Path) -> Result<Vec<SaveFileEntry>, String> {
    let meta = std::fs::metadata(root).map_err(|e| format!("cannot read folder: {e}"))?;
    if !meta.is_dir() {
        return Err("not a folder".into());
    }
    let mut entries = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let read_dir = match std::fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(e) if depth == 0 => return Err(format!("cannot read folder: {e}")),
            Err(_) => continue,
        };
        for item in read_dir.flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let path = item.path();
            let Ok(file_type) = item.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                if depth < 4 {
                    stack.push((path, depth + 1));
                }
            } else if file_type.is_file() && is_save_file_path(&path) {
                let Ok(meta) = item.metadata() else {
                    continue;
                };
                let rel_path = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .into_owned();
                let path_str = path.to_string_lossy().into_owned();
                let format_label = save_file_format_label(&path_str);
                entries.push(SaveFileEntry {
                    path: path_str,
                    file_name: name,
                    rel_path,
                    size: meta.len(),
                    modified: meta.modified().ok(),
                    format_label,
                });
                if entries.len() >= 500 {
                    break;
                }
            }
        }
        if entries.len() >= 500 {
            break;
        }
    }
    entries.sort_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then_with(|| a.rel_path.to_lowercase().cmp(&b.rel_path.to_lowercase()))
    });
    Ok(entries)
}

/// Cursor, selection, and undo history for one single-line text field.
#[derive(Clone, Debug, Default)]
struct LineEditState {
    /// Caret position in chars.
    cursor: usize,
    /// Selection anchor (char index); selection spans anchor..cursor.
    anchor: Option<usize>,
    /// Mouse drag selection in progress.
    dragging: bool,
    undo: Vec<(String, usize)>,
    redo: Vec<(String, usize)>,
    /// Measured canvas bounds of the text area, for mouse hit-testing.
    bounds: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    /// Current horizontal scroll offset in pixels (long single-line text).
    scroll: std::rc::Rc<std::cell::Cell<f32>>,
}

impl LineEditState {
    fn at_end(text: &str) -> Self {
        Self {
            cursor: text.chars().count(),
            ..Default::default()
        }
    }

    fn reset(&mut self, text: &str) {
        *self = Self::at_end(text);
    }
}

/// Begin a mouse click/drag on a single-line text field.
fn line_edit_begin_click(edit: &mut LineEditState, idx: usize, shift: bool) {
    if shift {
        if edit.anchor.is_none() {
            edit.anchor = Some(edit.cursor);
        }
    } else {
        edit.anchor = Some(idx);
    }
    edit.cursor = idx;
    edit.dragging = true;
}

/// Finish a mouse drag on a single-line text field.
fn line_edit_end_drag(edit: &mut LineEditState) {
    if edit.dragging {
        edit.dragging = false;
        if edit.anchor == Some(edit.cursor) {
            edit.anchor = None;
        }
    }
}

/// Map a mouse position to a char index in a single-line text field.
fn line_edit_index_at_pos(
    w: &mut gpui::Window,
    text: &str,
    edit: &LineEditState,
    position: gpui::Point<gpui::Pixels>,
    font_size: f32,
) -> usize {
    if text.is_empty() {
        return 0;
    }
    let Some(bounds) = edit.bounds.get() else {
        return edit.cursor.min(text.chars().count());
    };
    let local_x = position.x - bounds.origin.x + px(edit.scroll.get());
    let font_family = if needs_cjk_font(text) {
        UI_FONT
    } else {
        ".SystemUIFont"
    };
    let font = gpui::font(font_family);
    let color = gpui::Hsla::from(rgb(text_primary()));
    let runs = [gpui::TextRun {
        len: text.len(),
        font,
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    }];
    let layout = w
        .text_system()
        .layout_line(text, px(font_size), &runs, None);
    let mut byte = layout.closest_index_for_x(local_x);
    byte = byte.min(text.len());
    while byte > 0 && !text.is_char_boundary(byte) {
        byte -= 1;
    }
    text[..byte].chars().count().min(text.chars().count())
}

/// Character rules for a Save Editor text field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LineEditMode {
    /// Search filters and paths: any single-line text.
    Any,
    Int,
    Float,
    Str,
}

impl LineEditMode {
    fn allows(self, c: char, cursor: usize, text: &str) -> bool {
        match self {
            Self::Any | Self::Str => !c.is_control(),
            Self::Int => {
                c.is_ascii_digit()
                    || (c == '-' && cursor == 0 && !text.starts_with('-'))
            }
            Self::Float => {
                let prev = if cursor > 0 {
                    text.chars().nth(cursor - 1)
                } else {
                    None
                };
                c.is_ascii_digit()
                    || c == '.'
                    || c == 'e'
                    || c == 'E'
                    || (c == '+'
                        && matches!(prev, Some('e' | 'E')))
                    || (c == '-'
                        && ((cursor == 0 && !text.starts_with('-'))
                            || matches!(prev, Some('e' | 'E'))))
            }
        }
    }
}

/// Result of handling one key press in a single-line text field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LineEditAction {
    None,
    Edited,
    Submitted,
    Cancelled,
}

/// Ordered selection range (start, end) in char indices, if any.
fn line_selection(text: &str, edit: &LineEditState) -> Option<(usize, usize)> {
    let anchor = edit.anchor?;
    let len = text.chars().count();
    let anchor = anchor.min(len);
    let cursor = edit.cursor.min(len);
    if anchor == cursor {
        None
    } else {
        Some((anchor.min(cursor), anchor.max(cursor)))
    }
}

fn char_to_byte(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

fn record_line_undo(edit: &mut LineEditState, text: &str, cursor: usize) {
    edit.undo.push((text.to_string(), cursor));
    if edit.undo.len() > 200 {
        edit.undo.remove(0);
    }
    edit.redo.clear();
}

/// Insert raw typed/pasted text at the caret (replacing any selection),
/// filtering characters through the field's mode. Returns true if changed.
fn line_edit_insert(
    text: &mut String,
    edit: &mut LineEditState,
    raw: &str,
    mode: LineEditMode,
) -> bool {
    let before_text = text.clone();
    let before_cursor = edit.cursor.min(text.chars().count());
    let had_selection = line_selection(text, edit).is_some();
    let mut chars: Vec<char> = text.chars().collect();
    let mut cursor = before_cursor;
    if let Some((ss, se)) = line_selection(text, edit) {
        chars.drain(ss..se);
        cursor = ss;
    }
    for c in raw.chars() {
        let probe: String = chars.iter().collect();
        if mode.allows(c, cursor, &probe) {
            chars.insert(cursor, c);
            cursor += 1;
        }
    }
    let new_text: String = chars.into_iter().collect();
    if new_text == before_text {
        if had_selection {
            // Selection was replaced by identical text: collapse it.
            edit.cursor = cursor;
            edit.anchor = None;
        } else {
            edit.cursor = before_cursor;
        }
        return false;
    }
    record_line_undo(edit, &before_text, before_cursor);
    *text = new_text;
    edit.cursor = cursor;
    edit.anchor = None;
    true
}

