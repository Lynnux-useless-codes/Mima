fn pkey_eq(a: &PVal, b: &PVal) -> bool {
    match (a, b) {
        (PVal::Str(x), PVal::Str(y)) => x == y,
        (PVal::Int(x), PVal::Int(y)) => x == y,
        (PVal::Null, PVal::Null) => true,
        _ => false,
    }
}

fn gather_state_dict(state: &PVal, out: &mut Vec<(String, PVal)>) {
    match state {
        PVal::Dict(d) => {
            for (k, v) in d.borrow().iter() {
                if let PVal::Str(s) = k {
                    out.push((s.to_string(), v.clone()));
                }
            }
        }
        PVal::Tuple(t) => {
            for item in t.iter() {
                gather_state_dict(item, out);
            }
        }
        _ => {}
    }
}

fn parse_pickle(data: &[u8]) -> Result<PVal> {
    let parser = PickleParser {
        data,
        pos: 0,
        stack: Vec::new(),
        memo: Vec::new(),
    };
    parser.run()
}

// ─── RPYC parsing ────────────────────────────────────────────────────────

fn rpyc_slot(data: &[u8], slot: u32) -> Option<Vec<u8>> {
    const HEADER: &[u8] = b"RENPY RPC2";
    if !data.starts_with(HEADER) {
        if slot != 1 {
            return None;
        }
        return zlib_decompress(data).ok();
    }
    let mut pos = HEADER.len();
    while pos + 12 <= data.len() {
        let id = u32::from_le_bytes(data[pos..pos + 4].try_into().ok()?);
        let start = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().ok()?) as usize;
        let len = u32::from_le_bytes(data[pos + 8..pos + 12].try_into().ok()?) as usize;
        if id == 0 {
            break;
        }
        if id == slot {
            let end = start.checked_add(len)?;
            if end > data.len() {
                return None;
            }
            return zlib_decompress(&data[start..end]).ok();
        }
        pos += 12;
    }
    None
}

// ─── Extraction ──────────────────────────────────────────────────────────

fn hex_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.as_bytes() {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn hex_decode(s: &str) -> Option<String> {
    if s.len() % 2 != 0 {
        return None;
    }
    let mut bytes = Vec::with_capacity(s.len() / 2);
    let raw = s.as_bytes();
    for i in (0..raw.len()).step_by(2) {
        let part = std::str::from_utf8(&raw[i..i + 2]).ok()?;
        bytes.push(u8::from_str_radix(part, 16).ok()?);
    }
    String::from_utf8(bytes).ok()
}

fn fnv1a64(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn say_key(file: &str, identifier: &str, lead: &str, prefix: &str) -> String {
    format!(
        "{file}#say:{identifier}|w={}|p={}",
        hex_encode(lead),
        hex_encode(prefix)
    )
}

fn parse_say_key(rest: &str) -> Option<(String, String, String)> {
    let rest = rest.strip_prefix("say:")?;
    let mut parts = rest.split('|');
    let identifier = parts.next()?.to_string();
    let lead = hex_decode(parts.next()?.strip_prefix("w=")?)?;
    let prefix = hex_decode(parts.next()?.strip_prefix("p=")?)?;
    Some((identifier, lead, prefix))
}

fn string_key(source: &str) -> String {
    format!("renpy/strings.rpy#str:{:016x}", fnv1a64(source))
}

struct ExtractCtx {
    strings: Vec<GameString>,
    seen_keys: HashSet<String>,
    seen_ui: HashSet<String>,
    fallback_file: String,
}

impl ExtractCtx {
    fn script_file(&self, obj: &PyObj) -> String {
        let fname = obj
            .field_str("filename")
            .unwrap_or_else(|| self.fallback_file.clone());
        let mut rel = fname.replace('\\', "/");
        if let Some(pos) = rel.rfind("game/") {
            rel = rel[pos + 5..].to_string();
        }
        if rel.ends_with(".rpyc") {
            rel.truncate(rel.len() - 1);
        } else if !rel.ends_with(".rpy") {
            rel.push_str(".rpy");
        }
        format!("renpy/{rel}")
    }

    fn add_say(
        &mut self,
        obj: &PyObj,
        identifier: &str,
        what: &str,
        lead: &str,
        prefix: &str,
    ) {
        if what.is_empty() || identifier.is_empty() {
            return;
        }
        let file = self.script_file(obj);
        let key = say_key(&file, identifier, lead, prefix);
        if !self.seen_keys.insert(key.clone()) {
            return;
        }
        self.strings.push(GameString {
            key,
            source: what.to_string(),
            translation: None,
            origin: Origin::None,
            keep: keep_tokens(what),
            problems: Vec::new(),
            speaker: None,
        });
    }

    fn add_ui_string(&mut self, old: &str) {
        if old.trim().is_empty() {
            return;
        }
        if !self.seen_ui.insert(old.to_string()) {
            return;
        }
        let key = string_key(old);
        if !self.seen_keys.insert(key.clone()) {
            return;
        }
        self.strings.push(GameString {
            key,
            source: old.to_string(),
            translation: None,
            origin: Origin::None,
            keep: keep_tokens(old),
            problems: Vec::new(),
            speaker: None,
        });
    }
}

fn obj_field(obj: &PyObj, key: &str) -> Option<PVal> {
    obj.field(key)
}

fn obj_str(obj: &PyObj, key: &str) -> Option<String> {
    obj.field_str(key)
}

fn build_say_lead(obj: &PyObj) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(who) = obj_str(obj, "who") {
        if !who.trim().is_empty() {
            parts.push(who);
        }
    }
    if let Some(attrs) = obj_field(obj, "attributes").and_then(|v| v.as_list()) {
        for a in attrs {
            if let Some(s) = a.as_str() {
                parts.push(s.to_string());
            }
        }
    }
    if let Some(temp) = obj_field(obj, "temporary_attributes").and_then(|v| v.as_list()) {
        if !temp.is_empty() {
            parts.push("@".into());
            for a in temp {
                if let Some(s) = a.as_str() {
                    parts.push(s.to_string());
                }
            }
        }
    }
    if matches!(obj_field(obj, "interact").and_then(|v| v.as_bool()), Some(false)) {
        parts.push("nointeract".into());
    }
    if let Some(with_) = obj_str(obj, "with_") {
        if !with_.trim().is_empty() {
            parts.push("with".into());
            parts.push(with_);
        }
    }
    parts.join(" ")
}

fn node_line(obj: &PyObj) -> Option<String> {
    if let Some(line) = obj_str(obj, "line") {
        if !line.trim().is_empty() {
            return Some(line);
        }
    }
    obj_str(obj, "source")
}

fn handle_translate_say(ctx: &mut ExtractCtx, obj: &PyObj) {
    let Some(identifier) = obj_str(obj, "identifier") else {
        return;
    };
    let Some(what) = obj_str(obj, "what") else {
        return;
    };
    let lead = build_say_lead(obj);
    ctx.add_say(obj, &identifier, &what, &lead, "");
}

fn handle_translate_block(ctx: &mut ExtractCtx, obj: &PyObj) {
    let Some(identifier) = obj_str(obj, "identifier") else {
        return;
    };
    let Some(block) = obj_field(obj, "block").and_then(|v| v.as_list()) else {
        return;
    };
    let mut prefix_lines: Vec<String> = Vec::new();
    let mut say: Option<(String, String)> = None;
    for item in block {
        let PVal::Object(node) = item else { continue };
        let node = node.borrow();
        match node.class.as_str() {
            "renpy.ast.Say" => {
                if say.is_none() {
                    let what = node.field_str("what").unwrap_or_default();
                    let lead = build_say_lead(&node);
                    say = Some((what, lead));
                }
            }
            "renpy.ast.UserStatement" => {
                if let Some(line) = node_line(&node) {
                    prefix_lines.push(line);
                }
            }
            _ => {
                if let Some(line) = node_line(&node) {
                    prefix_lines.push(line);
                }
            }
        }
    }
    let Some((what, lead)) = say else {
        return;
    };
    let prefix = prefix_lines.join("\n");
    ctx.add_say(obj, &identifier, &what, &lead, &prefix);
}

fn handle_menu(ctx: &mut ExtractCtx, obj: &PyObj) {
    let Some(items) = obj_field(obj, "items").and_then(|v| v.as_list()) else {
        return;
    };
    for item in items {
        let Some(parts) = item.as_list() else { continue };
        let Some(caption) = parts.first().and_then(|v| v.as_str()) else {
            continue;
        };
        if !caption.trim().is_empty() {
            ctx.add_ui_string(caption);
        }
    }
}

fn scan_sl_value_strings(v: &PVal, out: &mut Vec<String>) {
    match v {
        PVal::Str(s) => {
            let mut found = Vec::new();
            extract_python_code_strings(s, &mut found);
            out.extend(found);
        }
        PVal::Tuple(t) => {
            for item in t.iter() {
                scan_sl_value_strings(item, out);
            }
        }
        PVal::List(l) => {
            for item in l.borrow().iter() {
                scan_sl_value_strings(item, out);
            }
        }
        PVal::Dict(d) => {
            for (_, val) in d.borrow().iter() {
                scan_sl_value_strings(val, out);
            }
        }
        _ => {}
    }
}

