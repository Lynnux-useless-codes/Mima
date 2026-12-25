pub(crate) fn decode_tp_char(ch: u16) -> String {
    let be = ch.to_be_bytes();
    let s = decode_cp932(&be);
    if let Some(rest) = s.strip_prefix('\0') {
        rest.to_string()
    } else {
        s
    }
}

fn encode_tp_char(ch: char) -> Result<u16> {
    let mut buf = [0u8; 4];
    let s = ch.encode_utf8(&mut buf);
    let (bytes, _, had_errors) = encoding_rs::SHIFT_JIS.encode(s);
    if had_errors || bytes.is_empty() || bytes.len() > 2 {
        return Ok(0x3f);
    }
    Ok(if bytes.len() == 1 {
        bytes[0] as u16
    } else {
        u16::from_be_bytes([bytes[0], bytes[1]])
    })
}

#[derive(Clone, Debug)]
pub(crate) struct TpTextBlock {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) text: String,
}

pub(crate) fn tp_text_blocks(tp: &LmTpWord) -> Vec<TpTextBlock> {
    let mut blocks = Vec::new();
    let mut cur = String::new();
    let mut start = 0usize;
    let flush = |blocks: &mut Vec<TpTextBlock>, cur: &mut String, start: usize, end: usize| {
        if !cur.is_empty() {
            let text = cur.trim_end_matches('\n').to_string();
            blocks.push(TpTextBlock { start, end, text });
            cur.clear();
        }
    };
    for (i, g) in tp.body.iter().enumerate() {
        let mut block_break = true;
        match &g.kind {
            LmGlyphKind::Char { ch, .. } => {
                if cur.is_empty() {
                    start = i;
                }
                cur.push_str(&decode_tp_char(*ch));
                block_break = false;
            }
            LmGlyphKind::Return { break_type } if *break_type == 0 && !cur.is_empty() => {
                cur.push('\n');
                block_break = false;
            }
            _ => {}
        }
        if block_break {
            flush(&mut blocks, &mut cur, start, i);
        }
    }
    flush(&mut blocks, &mut cur, start, tp.body.len());
    blocks
}

fn update_counts(tp: &mut LmTpWord) {
    let mut dec_counts = vec![0u32; tp.decorators.len()];
    let mut cond_counts = vec![0u32; tp.conditions.len()];
    let mut link_counts = vec![0u32; tp.links.len()];
    for g in &tp.body {
        if let Some(c) = g.condition {
            if c >= 0 && (c as usize) < cond_counts.len() {
                cond_counts[c as usize] += 1;
            }
        }
        let (decorator, link) = match &g.kind {
            LmGlyphKind::Char {
                decorator, link, ..
            } => (Some(*decorator), *link),
            LmGlyphKind::Var {
                decorator, link, ..
            } => (Some(*decorator), *link),
            LmGlyphKind::Img { link, .. } => (None, *link),
            _ => (None, None),
        };
        if let Some(d) = decorator {
            if d >= 0 && (d as usize) < dec_counts.len() {
                dec_counts[d as usize] += 1;
            }
        }
        if let Some(l) = link {
            if l >= 0 && (l as usize) < link_counts.len() {
                link_counts[l as usize] += 1;
            }
        }
    }
    for (i, d) in tp.decorators.iter_mut().enumerate() {
        d.count = dec_counts[i];
    }
    for (i, c) in tp.conditions.iter_mut().enumerate() {
        c.count = cond_counts[i];
    }
    for (i, l) in tp.links.iter_mut().enumerate() {
        l.count = link_counts[i];
    }
}

