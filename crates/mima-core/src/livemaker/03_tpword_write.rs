fn put_pstring(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(bytes);
}

pub(crate) fn serialize_tpword(tp: &LmTpWord) -> Vec<u8> {
    let version = tp.version;
    let mut out = Vec::with_capacity(256 + tp.body.len() * 12);
    out.extend_from_slice(b"TpWord");
    out.extend_from_slice(format!("{version:03}").as_bytes());
    out.extend_from_slice(&(tp.decorators.len() as u32).to_le_bytes());
    for d in &tp.decorators {
        out.extend_from_slice(&d.count.to_le_bytes());
        out.extend_from_slice(&d.unk2.to_le_bytes());
        out.extend_from_slice(&d.unk3.to_le_bytes());
        out.extend_from_slice(&d.unk4.to_le_bytes());
        out.push(d.unk5);
        out.push(d.unk6);
        if version < 100 {
            out.push(d.unk7 as u8);
        } else {
            out.extend_from_slice(&d.unk7.to_le_bytes());
        }
        put_pstring(&mut out, &d.unk8);
        put_pstring(&mut out, &d.ruby);
        if version >= 100 {
            out.extend_from_slice(&d.unk10.to_le_bytes());
            out.extend_from_slice(&d.unk11.to_le_bytes());
        }
    }
    if version >= 104 {
        out.extend_from_slice(&(tp.conditions.len() as u32).to_le_bytes());
        for c in &tp.conditions {
            out.extend_from_slice(&c.count.to_le_bytes());
            put_pstring(&mut out, &c.target);
        }
    }
    if version >= 105 {
        out.extend_from_slice(&(tp.links.len() as u32).to_le_bytes());
        for l in &tp.links {
            out.extend_from_slice(&l.count.to_le_bytes());
            put_pstring(&mut out, &l.event);
            put_pstring(&mut out, &l.unk3);
        }
    }
    out.extend_from_slice(&(tp.body.len() as u32).to_le_bytes());
    for g in &tp.body {
        let gtype = match &g.kind {
            LmGlyphKind::Char { .. } => 1,
            LmGlyphKind::Div { .. } => 2,
            LmGlyphKind::Return { .. } => 3,
            LmGlyphKind::Indent => 4,
            LmGlyphKind::Undent => 5,
            LmGlyphKind::Event { .. } => 6,
            LmGlyphKind::Var { hist, .. } => {
                if *hist {
                    10
                } else {
                    7
                }
            }
            LmGlyphKind::Img { .. } => 9,
        };
        out.push(gtype);
        if version >= 104 {
            out.extend_from_slice(&g.condition.unwrap_or(-1).to_le_bytes());
        }
        match &g.kind {
            LmGlyphKind::Char {
                link_name,
                text_speed,
                ch,
                decorator,
                link,
            } => {
                if version < 105 {
                    put_pstring(&mut out, link_name.as_deref().unwrap_or(&[]));
                } else {
                    out.extend_from_slice(&link.unwrap_or(-1).to_le_bytes());
                }
                out.extend_from_slice(&text_speed.to_le_bytes());
                out.extend_from_slice(&ch.to_le_bytes());
                out.extend_from_slice(&decorator.to_le_bytes());
            }
            LmGlyphKind::Div {
                align,
                padleft,
                padright,
                noheight,
            } => {
                out.push(*align);
                if version >= 105 {
                    out.extend_from_slice(&padleft.unwrap_or(0).to_le_bytes());
                    out.extend_from_slice(&padright.unwrap_or(0).to_le_bytes());
                    out.push(noheight.unwrap_or(0));
                }
            }
            LmGlyphKind::Return { break_type } => out.push(*break_type),
            LmGlyphKind::Indent | LmGlyphKind::Undent => {}
            LmGlyphKind::Event { event } => put_pstring(&mut out, event),
            LmGlyphKind::Var {
                decorator,
                unk3,
                link_name,
                link,
                var_name,
                ..
            } => {
                out.extend_from_slice(&decorator.to_le_bytes());
                if version > 100 {
                    out.extend_from_slice(&unk3.to_le_bytes());
                }
                if version > 100 && version < 105 {
                    put_pstring(&mut out, link_name.as_deref().unwrap_or(&[]));
                }
                if version >= 105 {
                    out.extend_from_slice(&link.unwrap_or(-1).to_le_bytes());
                }
                put_pstring(&mut out, var_name);
            }
            LmGlyphKind::Img {
                link_name,
                text_speed,
                src,
                align,
                hoversrc,
                margins,
                downsrc,
                link,
            } => {
                if version < 105 {
                    put_pstring(&mut out, link_name.as_deref().unwrap_or(&[]));
                } else {
                    out.extend_from_slice(&link.unwrap_or(-1).to_le_bytes());
                }
                out.extend_from_slice(&text_speed.to_le_bytes());
                put_pstring(&mut out, src);
                out.push(*align);
                if version >= 103 {
                    put_pstring(&mut out, hoversrc.as_deref().unwrap_or(&[]));
                }
                if version >= 105 {
                    let m = margins.unwrap_or([0; 4]);
                    for v in m {
                        out.extend_from_slice(&v.to_le_bytes());
                    }
                    put_pstring(&mut out, downsrc.as_deref().unwrap_or(&[]));
                }
            }
        }
    }
    out
}

pub(crate) fn replace_tp_text(
    tp: &mut LmTpWord,
    updates: &BTreeMap<usize, String>,
) -> Result<()> {
    let blocks = tp_text_blocks(tp);
    let mut new_body = Vec::with_capacity(tp.body.len() + 64);
    let mut cursor = 0usize;
    for (idx, block) in blocks.iter().enumerate() {
        if block.start < cursor || block.end > tp.body.len() {
            bail!("overlapping TpWord text blocks");
        }
        new_body.extend_from_slice(&tp.body[cursor..block.start]);
        if let Some(text) = updates.get(&idx) {
            let style = &tp.body[block.start];
            let condition = style.condition;
            let (link_name, text_speed, decorator, link) = match &style.kind {
                LmGlyphKind::Char {
                    link_name,
                    text_speed,
                    decorator,
                    link,
                    ..
                } => (
                    link_name.clone(),
                    *text_speed,
                    *decorator,
                    *link,
                ),
                _ => (None, 0, 0, None),
            };
            let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
            for ch in normalized.chars() {
                if ch == '\n' {
                    new_body.push(LmGlyph {
                        condition,
                        kind: LmGlyphKind::Return { break_type: 0 },
                    });
                } else {
                    new_body.push(LmGlyph {
                        condition,
                        kind: LmGlyphKind::Char {
                            link_name: link_name.clone(),
                            text_speed,
                            ch: encode_tp_char(ch)?,
                            decorator,
                            link,
                        },
                    });
                }
            }
        } else {
            new_body.extend_from_slice(&tp.body[block.start..block.end]);
        }
        cursor = block.end;
    }
    new_body.extend_from_slice(&tp.body[cursor..]);
    tp.body = new_body;
    update_counts(tp);
    Ok(())
}
