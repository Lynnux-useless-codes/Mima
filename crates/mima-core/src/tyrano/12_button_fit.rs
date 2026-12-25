// TyranoScript `glink`/`button` labels have a fixed `width=` and font
// `size=`. Longer English labels wrap onto multiple lines inside the button.
// Shrink the button's font size until the translated label fits on one line;
// `text="&f.var"` labels resolve the widest translated value assigned to that
// variable in the scenario scripts.

fn find_assigned_f_var(line: &str) -> Option<String> {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i + 2 < bytes.len() {
        if &bytes[i..i + 2] != b"f." {
            i += 1;
            continue;
        }
        let start = i;
        i += 2;
        let ident_start = i;
        while i < bytes.len()
            && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_')
        {
            i += 1;
        }
        if i == ident_start {
            continue;
        }
        let ident_end = i;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'=' && bytes.get(i + 1) != Some(&b'=') {
            return Some(line[start..ident_end].to_string());
        }
    }
    None
}

fn eval_expr_value(line: &str) -> Option<String> {
    let mut pos = 0usize;
    while pos < line.len() {
        let ch = line[pos..].chars().next().unwrap();
        if ch == '[' {
            if let Some(end) = crate::kirikiri::tag_end(line, pos) {
                let tag = &line[pos..end];
                let name = tag
                    .strip_prefix('[')
                    .unwrap_or(tag)
                    .split(|c: char| c.is_whitespace() || c == ']')
                    .next()
                    .unwrap_or("");
                if matches!(name, "eval" | "tb_eval") {
                    let attrs = crate::kirikiri::parse_tag_attrs(tag);
                    if let Some(exp) =
                        attrs.iter().find(|a| a.name == "exp" && a.literal)
                    {
                        return Some(exp.value.clone());
                    }
                }
                pos = end;
                continue;
            }
        }
        pos += ch.len_utf8();
    }
    None
}

/// Estimate the display suffix concatenated after the translated literal
/// (e.g. `+ f.count_item_drug_01` or `+ ... + '］'`). Numeric runtime values
/// get a small two-digit allowance.
fn expr_dynamic_suffix(exp: &str) -> String {
    let Some(eq) = exp.find('=') else {
        return String::new();
    };
    let after_eq = &exp[eq + 1..];
    let Some(quote_pos) = after_eq.find(['\'', '"']) else {
        return String::new();
    };
    let quote = after_eq.as_bytes()[quote_pos] as char;
    let mut i = quote_pos + 1;
    let bytes = after_eq.as_bytes();
    let mut escaped = false;
    while i < bytes.len() {
        let ch = after_eq[i..].chars().next().unwrap();
        if escaped {
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == quote {
            break;
        }
        i += ch.len_utf8();
    }
    if i >= after_eq.len() {
        return String::new();
    }
    let rest = &after_eq[i + 1..];
    let mut out = String::new();
    for lit in crate::kirikiri::scan_tjs_literals(rest) {
        out.push_str(&lit.value);
    }
    if rest.contains('+') {
        out.push_str("00");
    }
    out
}

pub(crate) fn collect_button_var_texts(
    root: &Path,
    translations: &[(String, String)],
) -> HashMap<String, Vec<String>> {
    let mut by_line: BTreeMap<(String, usize), Vec<String>> = BTreeMap::new();
    for (key, text) in translations {
        let Some((label, rest)) = key.split_once('#') else {
            continue;
        };
        if rest.starts_with("lang:") {
            continue;
        }
        let Some((line_idx, slot)) = parse_tyrano_slot(rest) else {
            continue;
        };
        if matches!(slot, TyranoSlot::Expr(..) | TyranoSlot::Js(_)) {
            by_line
                .entry((label.to_string(), line_idx))
                .or_default()
                .push(text.clone());
        }
    }
    let mut cache: HashMap<String, Vec<String>> = HashMap::new();
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for ((label, line_idx), texts) in by_line {
        let lines = cache.entry(label.clone()).or_insert_with(|| {
            read_tyrano_label_bytes(root, &label)
                .ok()
                .map(|bytes| {
                    let (text, _, _) = crate::kirikiri::decode_script(&bytes);
                    effective_scenario_lines(&text)
                })
                .unwrap_or_default()
        });
        let Some(line) = lines.get(line_idx) else {
            continue;
        };
        let Some(var) = find_assigned_f_var(line) else {
            continue;
        };
        let suffix = eval_expr_value(line)
            .map(|exp| expr_dynamic_suffix(&exp))
            .unwrap_or_default();
        for text in texts {
            out.entry(var.clone())
                .or_default()
                .push(format!("{text}{suffix}"));
        }
    }
    for values in out.values_mut() {
        values.sort();
        values.dedup();
    }
    out
}

impl TyranoFit {
    /// Shrink a fixed-width `glink`/`button` label so its text stays on one
    /// line. Button CSS uses `box-sizing: border-box` and horizontal padding
    /// in `em`, so padding scales down with the font too.
    pub(crate) fn fit_button_size(&self, tag: &str, text: &str) -> Option<i32> {
        if !self.enabled {
            return None;
        }
        let attrs = crate::kirikiri::parse_tag_attrs(tag);
        let attr = |name: &str| attrs.iter().find(|a| a.name == name);
        let width = attr("width")
            .and_then(|a| a.value.parse::<f32>().ok())
            .filter(|w| *w > 1.0)?;
        let orig_size = attr("size")
            .and_then(|a| a.value.parse::<f32>().ok())
            .filter(|s| *s > 1.0)
            .unwrap_or(self.default_px as f32);
        let orig_px = orig_size.floor() as i32;
        if orig_px <= 10 {
            return None;
        }
        let pad_em = attr("color")
            .map(|a| {
                if a.value.ends_with("_left") {
                    2.0f32
                } else {
                    1.2f32
                }
            })
            .unwrap_or(4.0f32);
        let em_w = self.text_width(text, 1.0);
        if em_w <= 0.0 {
            return None;
        }
        // border: 2px on each side; 2% safety margin for browser rounding.
        let available = width * 0.98 - 4.0;
        let scaled = ((available / (em_w + pad_em)).floor()) as i32;
        if scaled <= 0 || scaled >= orig_px {
            return None;
        }
        Some(scaled.max(10))
    }
}

fn button_label_candidate(fit: &TyranoFit, attrs: &[crate::kirikiri::TagAttr]) -> Option<String> {
    let text_attr = attrs
        .iter()
        .find(|a| a.name == "text" && a.literal)?;
    if let Some(var) = text_attr.value.strip_prefix('&') {
        let values = fit.button_vars.get(var.trim())?;
        return values
            .iter()
            .max_by(|a, b| {
                fit.text_width(a, 1.0)
                    .partial_cmp(&fit.text_width(b, 1.0))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .cloned();
    }
    Some(text_attr.value.clone())
}

fn rewrite_button_tag(line: &str, fit: &TyranoFit) -> Option<String> {
    let mut out = String::with_capacity(line.len() + 16);
    let mut last = 0usize;
    let mut changed = false;
    let mut pos = 0usize;
    while pos < line.len() {
        let ch = line[pos..].chars().next().unwrap();
        if ch == '[' {
            if let Some(end) = crate::kirikiri::tag_end(line, pos) {
                let tag = &line[pos..end];
                let tag_name = tag
                    .strip_prefix('[')
                    .unwrap_or(tag)
                    .split(|c: char| c.is_whitespace() || c == ']')
                    .next()
                    .unwrap_or("");
                if matches!(tag_name, "glink" | "button") {
                    let attrs = crate::kirikiri::parse_tag_attrs(tag);
                    if let Some(candidate) = button_label_candidate(fit, &attrs) {
                        if let Some(new_size) = fit.fit_button_size(tag, &candidate) {
                            let mut new_tag = tag.to_string();
                            if let Some(size_attr) =
                                attrs.iter().find(|a| a.name == "size")
                            {
                                new_tag.replace_range(
                                    size_attr.value_start..size_attr.value_end,
                                    &new_size.to_string(),
                                );
                            } else {
                                let insert = tag.len() - 1;
                                new_tag.replace_range(
                                    insert..insert,
                                    &format!(" size=\"{new_size}\""),
                                );
                            }
                            out.push_str(&line[last..pos]);
                            out.push_str(&new_tag);
                            last = end;
                            changed = true;
                        }
                    }
                }
                pos = end;
                continue;
            }
        }
        pos += ch.len_utf8();
    }
    if !changed {
        return None;
    }
    out.push_str(&line[last..]);
    Some(out)
}

pub(crate) fn rewrite_tyrano_button_sizes(bytes: &[u8], fit: &TyranoFit) -> Result<Vec<u8>> {
    if !fit.enabled {
        return Ok(bytes.to_vec());
    }
    let (text, encoding, bom) = crate::kirikiri::decode_script(bytes);
    if !text.contains("glink") && !text.contains("button") {
        return Ok(bytes.to_vec());
    }
    let mut out = String::with_capacity(text.len() + 64);
    let mut changed = false;
    for piece in text.split_inclusive('\n') {
        let (content, ending) = crate::kirikiri::split_line_piece(piece);
        if let Some(new_content) = rewrite_button_tag(content, fit) {
            out.push_str(&new_content);
            changed = true;
        } else {
            out.push_str(content);
        }
        out.push_str(ending);
    }
    if !changed {
        return Ok(bytes.to_vec());
    }
    Ok(crate::kirikiri::encode_script(&out, encoding, &bom))
}
