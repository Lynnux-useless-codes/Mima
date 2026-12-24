/// Options for writing translations into the game.
#[derive(Clone, Debug)]
pub struct ApplyOptions {
    /// Wrap translated dialogue to the message window width.
    pub wrap_dialogue: bool,
}

impl Default for ApplyOptions {
    fn default() -> Self {
        Self {
            wrap_dialogue: true,
        }
    }
}

/// Resolved message-window geometry plus font metrics for one game.
pub(crate) struct MessageLayout {
    enabled: bool,
    font_px: f32,
    /// Text width left of the window edge without a face image.
    usable: f32,
    /// Text width left of the window edge when a face image is shown.
    usable_face: f32,
    widths: Option<FontWidths>,
}

struct FontWidths {
    /// Advance width as a fraction of the em square.
    em: HashMap<char, f32>,
}

impl MessageLayout {
    pub(crate) fn load(data_dir: &Path, chars: &HashSet<char>, enabled: bool) -> Self {
        let system = std::fs::read_to_string(data_dir.join("System.json"))
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok());

        let advanced = system
            .as_ref()
            .and_then(|value| value.get("advanced"))
            .and_then(Value::as_object);

        let root = data_dir.parent().unwrap_or(data_dir);

        let (font_px, mut usable, mut usable_face, font_name) = if let Some(advanced) = advanced {
            // RPG Maker MZ: Scene_Boot.adjustBoxSize() uses uiAreaWidth - 8
            // (boxMargin 4 on each side) and Window_Base padding is 12.
            let ui_width = advanced
                .get("uiAreaWidth")
                .and_then(Value::as_f64)
                .unwrap_or(816.0) as f32;
            let box_width = ui_width - 8.0;
            let font_px = advanced
                .get("fontSize")
                .and_then(Value::as_f64)
                .map(|size| size as f32)
                .unwrap_or(26.0);
            // Window_Message.newLineX: margin 4 without a face, face width
            // 144 + 20 spacing with one.
            (
                font_px,
                box_width - 24.0 - 4.0,
                box_width - 24.0 - 164.0,
                advanced
                    .get("mainFontFilename")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            )
        } else {
            // RPG Maker MV: Window_Base padding 18, font 28, face 168.
            let box_width = mv_box_width(data_dir).unwrap_or(816.0);
            (
                28.0,
                box_width - 36.0,
                box_width - 36.0 - 168.0,
                mv_font_name(data_dir),
            )
        };

        // Custom message-window plugins can be much narrower than the stock
        // geometry (e.g. SkitMessageWindow bubbles are sized by their skin
        // image and offset text by textOffsetX/textRightMargin). Use the
        // narrowest usable width so translations still fit those windows.
        if let Some(custom) = custom_message_usable_width(root) {
            usable = usable.min(custom);
            usable_face = usable_face.min(custom);
        }
        let widths = load_font_widths(root, font_name.as_deref(), chars);

        Self {
            enabled,
            font_px,
            usable: usable.max(160.0),
            usable_face: usable_face.max(120.0),
            widths,
        }
    }

    /// Wrap one message body. `\n` starts a new paragraph; each paragraph is
    /// wrapped independently and keeps its leading indentation.
    pub(crate) fn wrap_dialogue(&self, text: &str, has_face: bool) -> String {
        if !self.enabled {
            return text.to_string();
        }
        let max = if has_face {
            self.usable_face
        } else {
            self.usable
        };
        let max = (max - if self.widths.is_some() { 2.0 } else { max * 0.03 }).max(20.0);

        let mut lines: Vec<String> = Vec::new();
        for raw in text.split('\n') {
            let indent_len: usize = raw
                .chars()
                .take_while(|c| *c == ' ' || *c == '\u{3000}')
                .map(char::len_utf8)
                .sum();
            let (indent, content) = raw.split_at(indent_len);
            match self.wrap_line(indent, content, max) {
                wrapped if wrapped.is_empty() => lines.push(String::new()),
                wrapped => lines.extend(wrapped),
            }
        }
        lines.join("\n")
    }

    fn wrap_line(&self, indent: &str, content: &str, max: f32) -> Vec<String> {
        let atoms = self.atomize(content);
        if atoms.is_empty() {
            return if indent.is_empty() {
                Vec::new()
            } else {
                vec![indent.to_string()]
            };
        }

        let indent_w: f32 = indent
            .chars()
            .map(|c| self.char_width(c, self.font_px))
            .sum();
        let mut out: Vec<String> = Vec::new();
        let mut current = indent.to_string();
        let mut current_w = indent_w;
        let mut has_content = false;
        let mut pending_spaces = String::new();
        let mut pending_w = 0.0f32;

        let flush = |current: &mut String,
                         current_w: &mut f32,
                         has_content: &mut bool,
                         out: &mut Vec<String>| {
            out.push(current.trim_end_matches([' ', '\u{3000}']).to_string());
            current.clear();
            current.push_str(indent);
            *current_w = indent_w;
            *has_content = false;
        };

        for atom in atoms {
            match atom.kind {
                AtomKind::Space => {
                    pending_spaces.push_str(&atom.text);
                    pending_w += atom.width;
                }
                AtomKind::Control => {
                    if atom.width > 0.0
                        && has_content
                        && current_w + atom.width > max
                    {
                        flush(&mut current, &mut current_w, &mut has_content, &mut out);
                    }
                    current.push_str(&atom.text);
                    current_w += atom.width;
                    has_content = true;
                }
                AtomKind::Word => {
                    let need = if has_content {
                        pending_w + atom.width
                    } else {
                        atom.width
                    };
                    if has_content && current_w + need > max {
                        flush(&mut current, &mut current_w, &mut has_content, &mut out);
                        pending_spaces.clear();
                        pending_w = 0.0;
                    } else if !pending_spaces.is_empty() {
                        current.push_str(&pending_spaces);
                        current_w += pending_w;
                        pending_spaces.clear();
                        pending_w = 0.0;
                    }

                    if atom.width > (max - current_w).max(0.0) && !atom.chars.is_empty() {
                        // The word itself does not fit; break between chars.
                        for (ch, width) in &atom.chars {
                            if has_content && current_w + width > max {
                                flush(
                                    &mut current,
                                    &mut current_w,
                                    &mut has_content,
                                    &mut out,
                                );
                            }
                            current.push(*ch);
                            current_w += width;
                            has_content = true;
                        }
                    } else {
                        current.push_str(&atom.text);
                        current_w += atom.width;
                        has_content = true;
                    }
                }
            }
        }

        out.push(
            current
                .trim_end_matches([' ', '\u{3000}'])
                .to_string(),
        );
        // Drop a trailing line that only contains indentation.
        while out.len() > 1 && out.last().map(|l| l.trim().is_empty()).unwrap_or(false) {
            out.pop();
        }
        out
    }

    fn atomize(&self, line: &str) -> Vec<Atom> {
        let mut out: Vec<Atom> = Vec::new();
        let mut font_px = self.font_px;
        let bytes = line.as_bytes();
        let mut index = 0usize;
        let mut word = String::new();
        let mut word_chars: Vec<(char, f32)> = Vec::new();
        let mut word_w = 0.0f32;

        let flush_word = |out: &mut Vec<Atom>,
                          word: &mut String,
                          chars: &mut Vec<(char, f32)>,
                          width: &mut f32| {
            if word.is_empty() {
                return;
            }
            out.push(Atom {
                text: std::mem::take(word),
                width: *width,
                kind: AtomKind::Word,
                chars: std::mem::take(chars),
            });
            *width = 0.0;
        };

        while index < bytes.len() {
            if bytes[index] == b'\\' {
                if let Some((token, code, param, end)) = parse_escape(line, index) {
                    flush_word(&mut out, &mut word, &mut word_chars, &mut word_w);
                    let mut width = 0.0;
                    match code.as_str() {
                        "I" => width = 36.0,
                        "FS" => {
                            if let Some(size) = param {
                                font_px = size as f32;
                            }
                        }
                        "{" => font_px = (font_px + 12.0).min(96.0),
                        "}" => font_px = (font_px - 12.0).max(24.0),
                        _ => {}
                    }
                    out.push(Atom {
                        text: token.to_string(),
                        width,
                        kind: AtomKind::Control,
                        chars: Vec::new(),
                    });
                    index = end;
                    continue;
                }
            }

            let ch = line[index..].chars().next().unwrap_or(' ');
            let width = self.char_width(ch, font_px);
            if ch == ' ' || ch == '\u{3000}' {
                flush_word(&mut out, &mut word, &mut word_chars, &mut word_w);
                if let Some(last) = out.last_mut() {
                    if last.kind == AtomKind::Space {
                        last.text.push(ch);
                        last.width += width;
                        index += ch.len_utf8();
                        continue;
                    }
                }
                out.push(Atom {
                    text: ch.to_string(),
                    width,
                    kind: AtomKind::Space,
                    chars: Vec::new(),
                });
            } else if is_wide(ch) {
                flush_word(&mut out, &mut word, &mut word_chars, &mut word_w);
                out.push(Atom {
                    text: ch.to_string(),
                    width,
                    kind: AtomKind::Word,
                    chars: vec![(ch, width)],
                });
            } else {
                word.push(ch);
                word_chars.push((ch, width));
                word_w += width;
            }
            index += ch.len_utf8();
        }
        flush_word(&mut out, &mut word, &mut word_chars, &mut word_w);
        out
    }

    fn char_width(&self, ch: char, font_px: f32) -> f32 {
        let em = self
            .widths
            .as_ref()
            .and_then(|widths| widths.em.get(&ch).copied())
            .unwrap_or_else(|| fallback_em(ch));
        (em * font_px).max(0.0)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AtomKind {
    Word,
    Space,
    Control,
}

struct Atom {
    text: String,
    width: f32,
    kind: AtomKind,
    chars: Vec<(char, f32)>,
}

