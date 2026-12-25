// TyranoScript message windows auto-wrap by width but do not constrain
// height. English translations of a short Japanese line can wrap to twice as
// many lines and spill out of the frame. Measure each whole-line translation
// with the game's actual font/window geometry and shrink only overflowing
// lines inside the original line, then restore the default font size.

pub(crate) struct TyranoFit {
    enabled: bool,
    /// Usable width for scrolling message lines; 0 when no message-window
    /// geometry was found (ptext fitting still works from each tag's slot).
    message_usable: f32,
    default_px: i32,
    em: Option<HashMap<char, f32>>,
    /// Translated display texts assigned to `f.<var>` variables (for glink
    /// labels that reference `text="&f.var"`).
    button_vars: HashMap<String, Vec<String>>,
}

impl TyranoFit {
    fn disabled() -> Self {
        Self {
            enabled: false,
            message_usable: 0.0,
            default_px: 32,
            em: None,
            button_vars: HashMap::new(),
        }
    }

    pub(crate) fn load(
        root: &Path,
        translations: &[(String, String)],
        enabled: bool,
    ) -> Self {
        if !enabled {
            return Self::disabled();
        }
        let mut chars = HashSet::new();
        for (_, text) in translations {
            chars.extend(text.chars());
        }
        let config =
            read_tyrano_config_text(root, "data/system/Config.tjs").unwrap_or_default();
        let default_px = config_value(&config, "defaultFontSize")
            .and_then(|v| v.parse::<f32>().ok())
            .map(|v| v.round().max(1.0) as i32)
            .unwrap_or(32);
        let mut margin_l = config_f32(&config, "marginL").unwrap_or(0.0);
        let mut margin_r = config_f32(&config, "marginR").unwrap_or(0.0);
        let mut width = 0.0f32;
        for rel in [
            "data/scenario/system/message_window.ks",
            "data/scenario/first.ks",
        ] {
            if let Some(text) = read_tyrano_config_text(root, rel) {
                merge_default_positions(&text, &mut width, &mut margin_l, &mut margin_r);
            }
        }
        let usable = width - margin_l - margin_r;
        let message_usable = if usable > 80.0 { usable } else { 0.0 };
        let font_name = config_value(&config, "userFace");
        let em = load_font_em(root, font_name.as_deref(), &chars);
        let button_vars = collect_button_var_texts(root, translations);
        Self {
            enabled: true,
            message_usable,
            default_px,
            em,
            button_vars,
        }
    }

    fn char_em(&self, ch: char) -> f32 {
        self.em
            .as_ref()
            .and_then(|map| map.get(&ch).copied())
            .unwrap_or_else(|| crate::wrap::fallback_em(ch))
    }

    fn text_width(&self, line: &str, font_px: f32) -> f32 {
        let mut width = 0.0f32;
        let mut pos = 0usize;
        while pos < line.len() {
            let ch = line[pos..].chars().next().unwrap();
            if ch == '[' {
                if let Some(end) = crate::kirikiri::tag_end(line, pos) {
                    pos = end;
                    continue;
                }
            }
            width += self.char_em(ch) * font_px;
            pos += ch.len_utf8();
        }
        width
    }

    /// Shrink a fixed-coordinate `ptext`/`mtext` label so its translation
    /// stays inside its original footprint (or its explicit `width=` box).
    pub(crate) fn fit_ptext_size(
        &self,
        tag: &str,
        source: &str,
        translation: &str,
    ) -> Option<i32> {
        if !self.enabled {
            return None;
        }
        let attrs = crate::kirikiri::parse_tag_attrs(tag);
        let attr = |name: &str| attrs.iter().find(|a| a.name == name);
        let orig_size = attr("size")
            .and_then(|a| a.value.parse::<f32>().ok())
            .filter(|s| *s > 0.0)
            .unwrap_or(self.default_px as f32);
        let explicit_width = attr("width")
            .and_then(|a| a.value.parse::<f32>().ok())
            .filter(|w| *w > 0.0);
        let target = explicit_width.unwrap_or_else(|| self.text_width(source, orig_size));
        if target <= 1.0 || orig_size <= 1.0 {
            return None;
        }
        let trans_width = self.text_width(translation, orig_size);
        if trans_width <= target * 1.02 {
            return None;
        }
        let scaled = (orig_size * target * 0.97 / trans_width).floor() as i32;
        let orig_px = orig_size.floor() as i32;
        let new_px = scaled.clamp(8, orig_px.saturating_sub(1));
        (new_px < orig_px).then_some(new_px)
    }

    /// Wrap an overflowing whole-line translation in inline font-size tags.
    /// Any previous auto-inserted wrapper is removed first so re-applying the
    /// same translation is idempotent.
    pub(crate) fn apply_to_line(
        &self,
        mut line: String,
        mut insert_pos: usize,
    ) -> String {
        if !self.enabled
            || self.message_usable <= 0.0
            || insert_pos > line.len()
            || !line.is_char_boundary(insert_pos)
        {
            return line;
        }
        let restore = format!("[font size={}]", self.default_px);
        if line.ends_with(&restore) && line.len() > restore.len() {
            let before_restore = line.len() - restore.len();
            if let Some(tag_start) = preceding_font_size_tag(&line, insert_pos) {
                if tag_start < before_restore {
                    line.replace_range(before_restore..line.len(), "");
                    line.replace_range(tag_start..insert_pos, "");
                    insert_pos = tag_start;
                }
            }
        }
        let width = self.text_width(&line, self.default_px as f32);
        let limit = self.message_usable * 0.97;
        if width <= limit || width <= 0.0 {
            return line;
        }
        let ratio = limit / width;
        let scaled = ((self.default_px as f32) * ratio).floor() as i32;
        let new_px = scaled.clamp(14, self.default_px.saturating_sub(1));
        if new_px >= self.default_px {
            return line;
        }
        let open = format!("[font size={new_px}]");
        line.insert_str(insert_pos, &open);
        line.push_str(&restore);
        line
    }
}

fn preceding_font_size_tag(line: &str, pos: usize) -> Option<usize> {
    if pos == 0 || pos > line.len() {
        return None;
    }
    let bracket = line[..pos].rfind('[')?;
    if crate::kirikiri::tag_end(line, bracket) != Some(pos) {
        return None;
    }
    let attrs = crate::kirikiri::parse_tag_attrs(&line[bracket..pos]);
    if attrs.len() == 1
        && attrs[0].name == "size"
        && !attrs[0].value.is_empty()
        && attrs[0].value.chars().all(|c| c.is_ascii_digit())
    {
        Some(bracket)
    } else {
        None
    }
}

fn config_value(config: &str, key: &str) -> Option<String> {
    for line in config.lines() {
        let line = line.trim();
        if line.starts_with("//") {
            continue;
        }
        let line = line.trim_start_matches(';');
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        if k.trim() == key {
            return Some(v.trim().trim_matches('"').to_string());
        }
    }
    None
}

fn config_f32(config: &str, key: &str) -> Option<f32> {
    config_value(config, key).and_then(|v| v.parse::<f32>().ok())
}

fn merge_default_positions(
    text: &str,
    width: &mut f32,
    margin_l: &mut f32,
    margin_r: &mut f32,
) {
    let mut pos = 0usize;
    while pos < text.len() {
        let ch = text[pos..].chars().next().unwrap();
        if ch == '[' {
            if let Some(end) = crate::kirikiri::tag_end(text, pos) {
                let tag = &text[pos..end];
                let name = tag
                    .strip_prefix('[')
                    .unwrap_or(tag)
                    .split(|c: char| c.is_whitespace() || c == ']')
                    .next()
                    .unwrap_or("");
                if name == "position" {
                    let attrs = crate::kirikiri::parse_tag_attrs(tag);
                    let attr = |key: &str| {
                        attrs
                            .iter()
                            .find(|a| a.name == key)
                            .map(|a| a.value.as_str())
                    };
                    let layer_ok = attr("layer").map(|v| v.is_empty() || v == "message0").unwrap_or(true);
                    let page_ok = attr("page").map(|v| v.is_empty() || v == "fore").unwrap_or(true);
                    if layer_ok && page_ok {
                        if let Some(v) = attr("width").and_then(|v| v.parse::<f32>().ok()) {
                            if v > 0.0 {
                                *width = v;
                            }
                        }
                        if let Some(v) = attr("marginl").and_then(|v| v.parse::<f32>().ok()) {
                            *margin_l = v;
                        }
                        if let Some(v) = attr("marginr").and_then(|v| v.parse::<f32>().ok()) {
                            *margin_r = v;
                        }
                    }
                }
                pos = end;
                continue;
            }
        }
        pos += ch.len_utf8();
    }
}

fn read_tyrano_config_text(root: &Path, internal: &str) -> Option<String> {
    if let Some(archive) = find_tyrano_asar(root) {
        let rel = archive
            .strip_prefix(root)
            .unwrap_or(&archive)
            .to_string_lossy()
            .replace('\\', "/");
        let virtual_path = format!("{rel}/{internal}");
        if let Ok(bytes) = read_archive_entry_bytes(root, &virtual_path) {
            let (text, _, _) = crate::kirikiri::decode_script(&bytes);
            return Some(text);
        }
    }
    let (base, _) = find_tyrano_loose(root)?;
    let bytes = std::fs::read(base.join(internal)).ok()?;
    let (text, _, _) = crate::kirikiri::decode_script(&bytes);
    Some(text)
}

fn is_font_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".ttf") || lower.ends_with(".otf") || lower.ends_with(".woff")
}

fn font_rank(path: &str, font_name: Option<&str>) -> (u8, u8, String) {
    let file = path.rsplit('/').next().unwrap_or(path);
    let stem = file.rsplit_once('.').map(|(s, _)| s).unwrap_or(file);
    let name_match = font_name
        .map(|n| n.eq_ignore_ascii_case(stem))
        .unwrap_or(false);
    let lower = path.to_ascii_lowercase();
    let ext = if lower.ends_with(".ttf") {
        0
    } else if lower.ends_with(".otf") {
        1
    } else {
        2
    };
    (if name_match { 0 } else { 1 }, ext, path.to_string())
}

fn load_font_em(
    root: &Path,
    font_name: Option<&str>,
    chars: &HashSet<char>,
) -> Option<HashMap<char, f32>> {
    let raw = read_tyrano_font(root, font_name)?;
    let data = crate::wrap::decode_font(raw)?;
    let face = crate::font::FontFace::new(&data, 0, None)?;
    let units = face.units_per_em() as f32;
    if units <= 0.0 {
        return None;
    }
    let mut em = HashMap::new();
    for &ch in chars {
        if let Some(glyph) = face.glyph_index(ch) {
            if let Some(advance) = face.glyph_hor_advance(glyph) {
                em.insert(ch, advance / units);
            }
        }
    }
    Some(em)
}

fn read_tyrano_font(root: &Path, font_name: Option<&str>) -> Option<Vec<u8>> {
    if let Some(archive) = find_tyrano_asar(root) {
        if let Ok(info) = read_asar_info(&archive) {
            let mut files: Vec<AsarFile> = list_asar_files(&info.header)
                .into_iter()
                .filter(|f| !f.unpacked && is_font_path(&f.path))
                .collect();
            files.sort_by_key(|f| font_rank(&f.path, font_name));
            for file in files {
                if let Ok(bytes) = read_asar_entry(&archive, info.data_base, &file) {
                    return Some(bytes);
                }
            }
        }
    }
    let (base, _) = find_tyrano_loose(root)?;
    let mut files = Vec::new();
    collect_loose_fonts(&base, &mut files, 0);
    files.sort_by_key(|path| {
        let rel = path
            .strip_prefix(&base)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        font_rank(&rel, font_name)
    });
    files.first().and_then(|path| std::fs::read(path).ok())
}

fn collect_loose_fonts(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            collect_loose_fonts(&path, out, depth + 1);
        } else if is_font_path(&name) {
            out.push(path);
        }
    }
}
