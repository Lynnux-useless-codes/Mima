fn visit_ast(v: &PVal, ctx: &mut ExtractCtx, visited: &mut HashSet<usize>) {
    match v {
        PVal::Tuple(t) => {
            let ptr = Rc::as_ptr(t) as usize;
            if ptr != 0 && !visited.insert(ptr ^ 0x11) {
                return;
            }
            for x in t.iter() {
                visit_ast(x, ctx, visited);
            }
        }
        PVal::List(l) => {
            let ptr = Rc::as_ptr(l) as usize;
            if !visited.insert(ptr ^ 0x22) {
                return;
            }
            let vals = l.borrow().clone();
            for x in &vals {
                visit_ast(x, ctx, visited);
            }
        }
        PVal::Dict(d) => {
            let ptr = Rc::as_ptr(d) as usize;
            if !visited.insert(ptr ^ 0x33) {
                return;
            }
            let pairs = d.borrow().clone();
            for (_, val) in pairs {
                visit_ast(&val, ctx, visited);
            }
        }
        PVal::Object(o) => {
            let ptr = Rc::as_ptr(o) as usize;
            if !visited.insert(ptr ^ 0x44) {
                return;
            }
            let class = o.borrow().class.clone();
            match class.as_str() {
                "renpy.ast.TranslateSay" => handle_translate_say(ctx, &o.borrow()),
                "renpy.ast.Translate" => handle_translate_block(ctx, &o.borrow()),
                "renpy.ast.Menu" => handle_menu(ctx, &o.borrow()),
                class if class.starts_with("renpy.sl2.") => {
                    let mut found = Vec::new();
                    {
                        let b = o.borrow();
                        for a in &b.args {
                            scan_sl_value_strings(a, &mut found);
                        }
                        for (_, f) in &b.fields {
                            scan_sl_value_strings(f, &mut found);
                        }
                    }
                    for s in found {
                        ctx.add_ui_string(&s);
                    }
                }
                "renpy.ast.PyCode" => {
                    let source = {
                        let b = o.borrow();
                        if let Some(PVal::Tuple(t)) = &b.state_raw {
                            t.iter().find_map(|item| match item {
                                PVal::Str(s) => Some(s.to_string()),
                                _ => None,
                            })
                        } else {
                            None
                        }
                    };
                    if let Some(source) = source {
                        let mut found = Vec::new();
                        extract_python_code_strings(&source, &mut found);
                        for s in found {
                            ctx.add_ui_string(&s);
                        }
                    }
                }
                "renpy.astsupport.PyExpr" => {
                    let code = o
                        .borrow()
                        .args
                        .first()
                        .and_then(|v| v.as_str())
                        .map(str::to_string);
                    if let Some(code) = code {
                        let mut found = Vec::new();
                        extract_translatable_calls(&code, &mut found);
                        extract_character_names(&code, &mut found);
                        extract_python_code_strings(&code, &mut found);
                        for s in found {
                            ctx.add_ui_string(&s);
                        }
                    }
                }
                _ => {}
            }
            let (args, fields, state_raw) = {
                let b = o.borrow();
                (b.args.clone(), b.fields.clone(), b.state_raw.clone())
            };
            for a in &args {
                visit_ast(a, ctx, visited);
            }
            for (_, f) in &fields {
                visit_ast(f, ctx, visited);
            }
            if let Some(state) = &state_raw {
                visit_ast(state, ctx, visited);
            }
        }
        _ => {}
    }
}

fn contains_japanese(text: &str) -> bool {
    text.chars().any(|c| {
        let o = c as u32;
        (0x3000..=0x30FF).contains(&o)
            || (0x3400..=0x9FFF).contains(&o)
            || (0xF900..=0xFAFF).contains(&o)
            || (0xFF00..=0xFFEF).contains(&o)
    })
}

// Pull Japanese string literals out of arbitrary Ren'Py Python code/data
// assignments (for example `TOUCH_TUT2 = [("...", "...", 400, 140)]`).
// Numbers and identifiers are untouched, and translating a literal through
// Ren'Py's string table doesn't mutate the underlying Python values.
fn extract_python_code_strings(code: &str, out: &mut Vec<String>) {
    let b = code.as_bytes();
    let mut i = 0usize;
    while i < b.len() {
        if b[i] == b'#' {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        let starts_string = matches!(b[i], b'"' | b'\'')
            || (matches!(b[i], b'r' | b'R' | b'u' | b'U')
                && i + 1 < b.len()
                && matches!(b[i + 1], b'"' | b'\''));
        if !starts_string {
            i += 1;
            continue;
        }
        let triple = matches!(b[i], b'"' | b'\'')
            && i + 2 < b.len()
            && b[i + 1] == b[i]
            && b[i + 2] == b[i];
        let line_start = code[..i].rfind('\n').map(|p| p + 1).unwrap_or(0);
        let before = code[line_start..i].trim();
        if let Some((lit, consumed)) = parse_python_string(&b[i..]) {
            let is_docstring = triple
                && (before.is_empty()
                    || before.ends_with(':')
                    || before.ends_with("else")
                    || before.ends_with("try"));
            if !is_docstring && !lit.trim().is_empty() && contains_japanese(&lit) {
                out.push(lit);
            }
            i += consumed;
        } else {
            i += 1;
        }
    }
}

// Scan Python expression source for `_("...")`, `__("...")`, `___("...")`,
// `_p("...")` translatable string literals.
fn extract_translatable_calls(code: &str, out: &mut Vec<String>) {
    let bytes = code.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'_' {
            i += 1;
            continue;
        }
        let prev_ok = i == 0
            || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
        if !prev_ok {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < bytes.len() && bytes[j] == b'_' {
            j += 1;
        }
        let underscores = j - i;
        let is_p = j < bytes.len() && bytes[j] == b'p';
        if is_p {
            j += 1;
        }
        if !(underscores >= 1 && underscores <= 3) && !is_p {
            i = j.max(i + 1);
            continue;
        }
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if j >= bytes.len() || bytes[j] != b'(' {
            i = j.max(i + 1);
            continue;
        }
        j += 1;
        let mut value = String::new();
        let mut parsed_any = false;
        loop {
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j >= bytes.len() {
                break;
            }
            if bytes[j] == b')' {
                break;
            }
            if let Some((lit, next)) = parse_python_string(&bytes[j..]) {
                value.push_str(&lit);
                parsed_any = true;
                j += next;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b')' {
                    break;
                }
                // Adjacent string literals concatenate.
                if j < bytes.len()
                    && matches!(bytes[j], b'"' | b'\'' | b'r' | b'R' | b'u' | b'U')
                {
                    continue;
                }
                break;
            }
            break;
        }
        if parsed_any {
            if is_p {
                // _p strips line breaks and joins paragraphs; keep as-is
                // except avoid adding empty placeholder strings.
            }
            if !value.trim().is_empty() {
                out.push(value);
            }
        }
        i = j.max(i + 1);
    }
}

// Extract literal name arguments from Ren'Py character definitions such as
// `Character("奏太", color=...)` and `ADVCharacter(name="...", ...)`. Ren'Py
// translates character names through the string translation table.
fn extract_character_names(code: &str, out: &mut Vec<String>) {
    let bytes = code.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if !(bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
            i += 1;
        }
        let ident = &code[start..i];
        if !ident.to_ascii_lowercase().ends_with("character") {
            continue;
        }
        let mut j = i;
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if j >= bytes.len() || bytes[j] != b'(' {
            continue;
        }
        j += 1;
        loop {
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j >= bytes.len() {
                break;
            }
            // Skip a `name ... =` keyword prefix if present.
            if bytes[j..].starts_with(b"name") {
                let mut k = j + 4;
                while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                    k += 1;
                }
                if k < bytes.len() && bytes[k] == b'=' {
                    j = k + 1;
                    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                }
            }
            if let Some((lit, consumed)) = parse_python_string(&bytes[j..]) {
                if !lit.trim().is_empty() {
                    out.push(lit);
                }
                let _ = consumed;
            }
            break;
        }
    }
}

// Parse one Python string literal at the start of `b`; returns (value, bytes consumed).
