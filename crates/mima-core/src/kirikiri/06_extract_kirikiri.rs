/// Extract translatable KAG strings from all `.ks` scripts in XP3 archives
/// and loose `.ks` files under `root`.
pub fn extract_kirikiri(root: &Path) -> Result<StringTable> {
    let mut strings = Vec::new();
    let filtered = xp3_filter_enabled(root);

    for archive_path in collect_archives(root) {
        let Ok(mut file) = File::open(&archive_path) else {
            continue;
        };
        let Ok(len) = file.metadata().map(|m| m.len()) else {
            continue;
        };
        let Ok(index) = parse_xp3(&mut file, len) else {
            // Non-KiriKiri or encrypted archive: ignore rather than failing
            // extraction of the whole game.
            continue;
        };
        let archive_name = archive_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let has_scripts = index.entries.iter().any(|e| {
            e.name
                .to_ascii_lowercase()
                .ends_with(".ks")
        });
        if !has_scripts {
            continue;
        }
        for entry in &index.entries {
            if !entry.name.to_ascii_lowercase().ends_with(".ks") {
                continue;
            }
            let Ok(bytes) = read_entry_data(&mut file, entry, filtered) else {
                continue;
            };
            let (text, _, _) = decode_script(&bytes);
            let label = format!("{archive_name}/{}", entry.name);
            extract_ks_text(&label, &text, &mut strings);
        }
    }

    for path in collect_loose_ks(root) {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let (text, _, _) = decode_script(&bytes);
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        extract_ks_text(&rel, &text, &mut strings);
    }

    let encryption = detect_kirikiri_encryption(root);
    Ok(StringTable {
        game_name: root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        engine: "KiriKiri".into(),
        language: "ja".into(),
        encryption,
        strings,
    })
}

// ─── Apply / rewrite ─────────────────────────────────────────────────────

#[derive(Default, Clone, Debug)]
struct LineUpdate {
    whole: Option<String>,
    attrs: BTreeMap<usize, String>,
    exprs: BTreeMap<(usize, usize), String>,
}

#[derive(Clone, Copy, Debug)]
enum Slot {
    Whole,
    TextAttr(usize),
    EvalStr(usize, usize),
}

fn split_label(label: &str) -> Option<(&str, &str)> {
    let lower = label.to_ascii_lowercase();
    let idx = lower.find(".xp3/")?;
    let cut = idx + 4;
    Some((&label[..cut], &label[cut + 1..]))
}

fn parse_slot(rest: &str) -> Option<(usize, Slot)> {
    let tail = rest.strip_prefix('L')?;
    if let Some((line, attr)) = tail.split_once(":text:") {
        let line: usize = line.parse().ok()?;
        let attr: usize = attr.parse().ok()?;
        return Some((line, Slot::TextAttr(attr)));
    }
    if let Some((line, expr)) = tail.split_once(":expr:") {
        let (tag, lit) = expr.split_once(':')?;
        return Some((
            line.parse().ok()?,
            Slot::EvalStr(tag.parse().ok()?, lit.parse().ok()?),
        ));
    }
    let line: usize = tail.parse().ok()?;
    Some((line, Slot::Whole))
}

pub(crate) fn sanitize_line_translation(text: &str) -> String {
    text.replace("\r\n", "[r]")
        .replace('\n', "[r]")
        .replace('\r', "[r]")
}

pub(crate) fn sanitize_attr_translation(text: &str, quote: char) -> String {
    let mut out = text
        .replace("\r\n", " ")
        .replace('\n', " ")
        .replace('\r', " ");
    if quote == '"' {
        out = out.replace('"', "'");
    } else if quote == '\'' {
        out = out.replace('\'', "\"");
    }
    out
}

pub(crate) fn sanitize_expr_translation(text: &str, quote: char) -> String {
    let out = text
        .replace("\r\n", " ")
        .replace('\n', " ")
        .replace('\r', " ");
    if quote == '\'' {
        out.replace('\'', "\u{2019}")
    } else {
        out.replace('"', "\u{201D}")
    }
}

/// Replace the `lit_ordinal`-th quoted string literal inside the
/// `tag_ordinal`-th `[eval ...]` tag on a line.
pub(crate) fn replace_eval_string(
    line: &str,
    tag_ordinal: usize,
    lit_ordinal: usize,
    replacement: &str,
) -> Option<String> {
    let mut ordinal = 0usize;
    let mut pos = 0usize;
    while pos < line.len() {
        let ch = line[pos..].chars().next().unwrap();
        if ch == '[' {
            if let Some(end) = tag_end(line, pos) {
                let tag = &line[pos..end];
                if ordinal == tag_ordinal {
                    let (outer_quote, value_start, value_end) = exp_attr_span(tag)?;
                    let raw_inner = tag.get(value_start..value_end)?;
                    let literals = scan_tjs_literals(raw_inner);
                    let lit = literals.get(lit_ordinal)?;
                    let mut safe = sanitize_expr_translation(replacement, lit.quote);
                    if outer_quote == '"' {
                        safe = safe.replace('"', "\u{201D}");
                    } else if outer_quote == '\'' {
                        safe = safe.replace('\'', "\u{2019}");
                    }
                    let mut new_inner = String::with_capacity(raw_inner.len() + safe.len());
                    new_inner.push_str(&raw_inner[..lit.content_start]);
                    new_inner.push_str(&safe);
                    new_inner.push_str(&raw_inner[lit.content_end..]);
                    let mut new_tag = String::with_capacity(tag.len() + safe.len());
                    new_tag.push_str(&tag[..value_start]);
                    new_tag.push_str(&new_inner);
                    new_tag.push_str(&tag[value_end..]);
                    let mut out = String::with_capacity(line.len() + safe.len());
                    out.push_str(&line[..pos]);
                    out.push_str(&new_tag);
                    out.push_str(&line[end..]);
                    return Some(out);
                }
                ordinal += 1;
                pos = end;
                continue;
            }
        }
        pos += ch.len_utf8();
    }
    None
}

fn replace_attr(line: &str, ordinal: usize, replacement: &str) -> Option<String> {
    let mut count = 0usize;
    let mut pos = 0usize;
    while pos < line.len() {
        let ch = line[pos..].chars().next().unwrap();
        if ch == '[' {
            if let Some(end) = tag_end(line, pos) {
                let tag = &line[pos..end];
                for attr in parse_tag_attrs(tag) {
                    if attr.name == "text" && attr.literal {
                        if count == ordinal {
                            let safe = sanitize_attr_translation(replacement, attr.quote);
                            let mut out = String::with_capacity(line.len() + safe.len());
                            out.push_str(&line[..pos + attr.value_start]);
                            out.push_str(&safe);
                            out.push_str(&line[pos + attr.value_end..]);
                            return Some(out);
                        }
                        count += 1;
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

pub(crate) fn split_line_piece(piece: &str) -> (&str, &str) {
    if let Some(s) = piece.strip_suffix("\r\n") {
        (s, "\r\n")
    } else if let Some(s) = piece.strip_suffix('\n') {
        (s, "\n")
    } else if let Some(s) = piece.strip_suffix('\r') {
        (s, "\r")
    } else {
        (piece, "")
    }
}

fn apply_line_updates(bytes: &[u8], updates: &BTreeMap<usize, LineUpdate>) -> Result<Vec<u8>> {
    let (text, encoding, bom) = decode_script(bytes);
    let pieces: Vec<&str> = text.split_inclusive('\n').collect();
    if pieces.is_empty() {
        return Ok(bytes.to_vec());
    }
    let mut out_text = String::with_capacity(text.len() + 1024);
    let mut changed = false;
    for (idx, piece) in pieces.iter().enumerate() {
        let (content, ending) = split_line_piece(piece);
        if let Some(update) = updates.get(&idx) {
            let mut new_content = content.to_string();
            if let Some(whole) = &update.whole {
                let start = message_start(content).unwrap_or(0);
                let safe = sanitize_line_translation(whole);
                let raw_content = format!("{}{}", &content[..start], safe);
                let (fixed, _) = repair_kag_tags(content, &raw_content);
                new_content = fixed;
                changed = true;
            } else {
                for (ordinal, attr_text) in &update.attrs {
                    if let Some(next) = replace_attr(&new_content, *ordinal, attr_text) {
                        new_content = next;
                        changed = true;
                    }
                }
                for ((tag_ordinal, lit_ordinal), expr_text) in &update.exprs {
                    if let Some(next) = replace_eval_string(
                        &new_content,
                        *tag_ordinal,
                        *lit_ordinal,
                        expr_text,
                    ) {
                        new_content = next;
                        changed = true;
                    }
                }
            }
            out_text.push_str(&new_content);
        } else {
            out_text.push_str(content);
        }
        out_text.push_str(ending);
    }
    if !changed {
        return Ok(bytes.to_vec());
    }
    Ok(encode_script(&out_text, encoding, &bom))
}

/// Split a virtual archive path like `g_image.xp3/03_conf/foo.png` into
/// `("g_image.xp3", "03_conf/foo.png")`.
pub fn split_xp3_path(rel_path: &str) -> Option<(&str, &str)> {
    split_label(rel_path)
}

/// List image entries (`virtual path`, original size) across root-level XP3
/// archives, for the Images browser.
pub fn scan_xp3_image_entries(root: &Path) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    for archive_path in collect_archives(root) {
        let Ok(mut file) = File::open(&archive_path) else {
            continue;
        };
        let Ok(len) = file.metadata().map(|m| m.len()) else {
            continue;
        };
        let Ok(index) = parse_xp3(&mut file, len) else {
            continue;
        };
        let archive_name = archive_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        for entry in &index.entries {
            let lower = entry.name.to_ascii_lowercase();
            let ext = lower.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
            if matches!(
                ext,
                "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "tga" | "dds" | "ico" | "svg" | "tlg"
            ) {
                out.push((
                    format!("{archive_name}/{}", entry.name),
                    entry.original_size,
                ));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Read one file entry from an XP3 archive addressed by its virtual path
/// (`archive.xp3/internal/path`).
pub fn read_archive_entry_bytes(root: &Path, rel_path: &str) -> Result<Vec<u8>> {
    let (archive_rel, internal) = split_label(rel_path)
        .ok_or_else(|| anyhow!("not an archive path: {rel_path}"))?;
    let archive_path = root.join(archive_rel);
    let mut file = File::open(&archive_path)
        .with_context(|| format!("missing archive {}", archive_path.display()))?;
    let len = file.metadata()?.len();
    let index = parse_xp3(&mut file, len)?;
    let entry = index
        .entries
        .iter()
        .find(|e| e.name == internal)
        .ok_or_else(|| anyhow!("archive entry not found: {rel_path}"))?;
    read_entry_data(&mut file, entry, xp3_filter_enabled(root))
}

