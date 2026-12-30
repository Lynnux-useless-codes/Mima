#[derive(Default, Clone, Debug)]
struct TyranoLineUpdate {
    whole: Option<String>,
    attrs: BTreeMap<(String, usize), String>,
    exprs: BTreeMap<(usize, usize), String>,
    js: BTreeMap<usize, String>,
}

#[derive(Clone, Debug)]
enum TyranoSlot {
    Whole,
    Attr(String, usize),
    Expr(usize, usize),
    Js(usize),
}

fn parse_tyrano_slot(rest: &str) -> Option<(usize, TyranoSlot)> {
    let tail = rest.strip_prefix('L')?;
    let mut parts = tail.split(':');
    let line: usize = parts.next()?.parse().ok()?;
    let Some(kind) = parts.next() else {
        return Some((line, TyranoSlot::Whole));
    };
    match kind {
        "text" | "jname" | "val" => {
            let ordinal: usize = parts.next()?.parse().ok()?;
            Some((line, TyranoSlot::Attr(kind.to_string(), ordinal)))
        }
        "expr" => {
            let tag: usize = parts.next()?.parse().ok()?;
            let lit: usize = parts.next()?.parse().ok()?;
            Some((line, TyranoSlot::Expr(tag, lit)))
        }
        "js" => {
            let lit: usize = parts.next()?.parse().ok()?;
            Some((line, TyranoSlot::Js(lit)))
        }
        _ => None,
    }
}

fn apply_tyrano_line_updates(
    bytes: &[u8],
    updates: &BTreeMap<usize, TyranoLineUpdate>,
    fit: &TyranoFit,
) -> Result<Vec<u8>> {
    let (text, encoding, bom) = crate::kirikiri::decode_script(bytes);
    let pieces: Vec<&str> = text.split_inclusive('\n').collect();
    if pieces.is_empty() {
        return Ok(bytes.to_vec());
    }
    let mut out_text = String::with_capacity(text.len() + 1024);
    let mut changed = false;
    let marker_idx = text
        .split('\n')
        .position(|line| is_mima_lang_set_line(line.strip_suffix('\r').unwrap_or(line)));
    for (raw_idx, piece) in pieces.iter().enumerate() {
        let (content, ending) = crate::kirikiri::split_line_piece(piece);
        if Some(raw_idx) == marker_idx {
            out_text.push_str(piece);
            continue;
        }
        let idx = match marker_idx {
            Some(m) if raw_idx > m => raw_idx - 1,
            _ => raw_idx,
        };
        if let Some(update) = updates.get(&idx) {
            let mut new_content = content.to_string();
            if let Some(whole) = &update.whole {
                let start = crate::kirikiri::message_start(content).unwrap_or(0);
                let safe = crate::kirikiri::sanitize_line_translation(whole);
                let raw_content = format!("{}{}", &content[..start], safe);
                let (fixed, _) = crate::kirikiri::repair_kag_tags(content, &raw_content);
                let insert_pos =
                    crate::kirikiri::message_start(&fixed).unwrap_or(start);
                new_content = fit.apply_to_line(fixed, insert_pos);
                escape_tyrano_line_start(&mut new_content);
                changed = true;
            } else {
                for ((attr_name, ordinal), value) in &update.attrs {
                    if let Some(next) = replace_attr_named(
                        &new_content,
                        attr_name,
                        *ordinal,
                        value,
                        fit,
                    ) {
                        new_content = next;
                        changed = true;
                    }
                }
                for ((tag_ordinal, lit_ordinal), value) in &update.exprs {
                    let safe = value.replace('[', "［").replace(']', "］");
                    if let Some(next) = crate::kirikiri::replace_eval_string(
                        &new_content,
                        *tag_ordinal,
                        *lit_ordinal,
                        &safe,
                    ) {
                        new_content = next;
                        changed = true;
                    }
                }
                for (lit_ordinal, value) in &update.js {
                    if let Some(next) = replace_js_literal(&new_content, *lit_ordinal, value) {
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
    Ok(crate::kirikiri::encode_script(&out_text, encoding, &bom))
}

/// TyranoScript trims each scenario line before dispatching on its first
/// character (`*` label, `#` speaker name, `@` tag, `;` comment, `/*`/`*/`
/// block-comment markers). A translation may begin with one of those characters
/// (for example `*Click.*` for a sound effect), which would turn visible text
/// into a label/comment and stall the scene on an empty message window. The
/// parser strips one leading `_` from ordinary text lines, so prefix `_` right
/// before the first non-whitespace character to keep it rendered as text.
fn escape_tyrano_line_start(line: &mut String) {
    let Some((idx, ch)) = line
        .char_indices()
        .find(|(_, ch)| !ch.is_whitespace() && *ch != '\u{feff}')
    else {
        return;
    };
    let trimmed = &line[idx..];
    let dangerous = matches!(ch, '*' | '#' | '@' | ';') || trimmed == "/*" || trimmed == "*/";
    if dangerous {
        line.insert(idx, '_');
    }
}

fn write_tyrano_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_file_name(format!(
        "{}.mima-tmp",
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".into())
    ));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Write TyranoScript translations using the built-in language pack when the
/// engine supports `[lang_set]`, or direct script replacement otherwise.
pub fn apply_tyrano(
    root: &Path,
    translations: &[(String, String)],
    backup_dir: &Path,
) -> Result<crate::apply::ApplyReport> {
    apply_tyrano_with_mode(root, translations, backup_dir, false)
}

/// Apply with an explicit mode override (`force_tyrano_replace = true` uses
/// the legacy direct script replacement even when `[lang_set]` is supported).
pub fn apply_tyrano_with_mode(
    root: &Path,
    translations: &[(String, String)],
    backup_dir: &Path,
    force_tyrano_replace: bool,
) -> Result<crate::apply::ApplyReport> {
    apply_tyrano_with_entries(
        root,
        translations,
        &[],
        &[],
        true,
        force_tyrano_replace,
        backup_dir,
    )
}
