// Structural scanners for Artemis script formats:
// - `.ast` Lua tables: dialogue/choices under `text.[n].ja` and
//   `text.[n].select.ja`, speaker names under `text.[n].name.name`;
// - `.tbl` Lua tables: all non-key Japanese value strings;
// - `.lua` system scripts: visible Japanese strings, skipping comparisons
//   and table indices that are internal identifiers.

pub(crate) struct AstDialogue {
    pub(crate) ord: usize,
    pub(crate) speaker: Option<String>,
}

pub(crate) struct AstScan {
    pub(crate) dialogue: Vec<AstDialogue>,
    pub(crate) names: Vec<usize>,
}

enum Node {
    Table(Vec<Field>),
    Str(usize),
    Other,
}

struct Field {
    key: Option<String>,
    value: Node,
}

struct SrcParser<'a> {
    src: &'a str,
    lex: &'a LuaLex,
    pos: usize,
}

impl<'a> SrcParser<'a> {
    fn peek_sym(&self, text: &str) -> bool {
        self.lex
            .tokens
            .get(self.pos)
            .map(|t| t.is_sym(text))
            .unwrap_or(false)
    }

    fn eat_sym(&mut self, text: &str) -> bool {
        if self.peek_sym(text) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn ident_at(&self, pos: usize) -> Option<&'a str> {
        let tok = self.lex.tokens.get(pos)?;
        if !matches!(tok.kind, LuaTokKind::Ident) {
            return None;
        }
        self.src.get(tok.start..tok.end)
    }

    fn parse_value(&mut self) -> Result<Node> {
        let Some(tok) = self.lex.tokens.get(self.pos) else {
            bail!("unexpected end of Lua value");
        };
        match &tok.kind {
            LuaTokKind::Str(ord) => {
                let ord = *ord;
                self.pos += 1;
                Ok(Node::Str(ord))
            }
            LuaTokKind::Sym(s) if s == "{" => self.parse_table(),
            LuaTokKind::Sym(s) if s == "-" => {
                self.pos += 1;
                if self.pos < self.lex.tokens.len()
                    && !self.peek_sym("}")
                    && !self.peek_sym(",")
                {
                    self.pos += 1;
                }
                Ok(Node::Other)
            }
            LuaTokKind::Ident | LuaTokKind::Number => {
                self.pos += 1;
                Ok(Node::Other)
            }
            _ => bail!("unsupported Lua value in Artemis script"),
        }
    }

    fn parse_table(&mut self) -> Result<Node> {
        self.pos += 1; // '{'
        let mut fields = Vec::new();
        while let Some(tok) = self.lex.tokens.get(self.pos) {
            if tok.is_sym("}") {
                self.pos += 1;
                return Ok(Node::Table(fields));
            }
            let key = if tok.is_sym("[") {
                self.pos += 1;
                let mut key = None;
                if let Some(k) = self.lex.tokens.get(self.pos) {
                    if let LuaTokKind::Str(ord) = k.kind {
                        key = Some(self.lex.strings[ord].value.clone());
                        self.pos += 1;
                    }
                }
                while let Some(t) = self.lex.tokens.get(self.pos) {
                    if t.is_sym("]") {
                        break;
                    }
                    self.pos += 1;
                }
                if !self.eat_sym("]") || !self.eat_sym("=") {
                    bail!("malformed Lua table key");
                }
                key
            } else if let Some(name) = self.ident_at(self.pos) {
                if self
                    .lex
                    .tokens
                    .get(self.pos + 1)
                    .map(|t| t.is_sym("="))
                    .unwrap_or(false)
                {
                    let key = name.to_string();
                    self.pos += 2;
                    Some(key)
                } else {
                    None
                }
            } else {
                None
            };
            let value = self.parse_value()?;
            fields.push(Field { key, value });
            if let Some(sep) = self.lex.tokens.get(self.pos) {
                if sep.is_sym(",") || sep.is_sym(";") {
                    self.pos += 1;
                }
            }
        }
        bail!("unterminated Lua table")
    }
}

fn collect_strings(node: &Node, out: &mut Vec<usize>) {
    match node {
        Node::Str(ord) => out.push(*ord),
        Node::Table(fields) => {
            for f in fields {
                collect_strings(&f.value, out);
            }
        }
        Node::Other => {}
    }
}

fn find_field<'a>(node: &'a Node, key: &str) -> Option<&'a Node> {
    let Node::Table(fields) = node else {
        return None;
    };
    fields
        .iter()
        .find(|f| f.key.as_deref() == Some(key))
        .map(|f| &f.value)
}

fn collect_named_ja(node: &Node, out: &mut Vec<usize>) {
    if let Some(ja) = find_field(node, "ja") {
        collect_strings(ja, out);
    }
}

pub(crate) fn scan_ast(src: &str) -> Result<AstScan> {
    let lex = lex_lua(src);
    let mut p = SrcParser {
        src,
        lex: &lex,
        pos: 0,
    };
    if p.ident_at(p.pos) == Some("ast") {
        p.pos += 1;
    }
    let _ = p.eat_sym("=");
    if !p.peek_sym("{") {
        bail!("Artemis AST does not start with a table");
    }
    let root = p.parse_value()?;
    let mut scan = AstScan {
        dialogue: Vec::new(),
        names: Vec::new(),
    };
    let ast = find_field(&root, "ast").unwrap_or(&root);
    let Some(text) = find_field(ast, "text") else {
        return Ok(scan);
    };
    let Node::Table(entries) = text else {
        return Ok(scan);
    };
    for entry in entries {
        let Node::Table(fields) = &entry.value else {
            continue;
        };
        let speaker = fields
            .iter()
            .find(|f| f.key.as_deref() == Some("name"))
            .and_then(|f| find_field(&f.value, "name"))
            .and_then(|node| match node {
                Node::Str(ord) => lex.strings.get(*ord).map(|s| s.value.clone()),
                _ => None,
            })
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        for field in fields {
            match field.key.as_deref() {
                Some("ja") => {
                    let mut ords = Vec::new();
                    collect_strings(&field.value, &mut ords);
                    for ord in ords {
                        scan.dialogue.push(AstDialogue {
                            ord,
                            speaker: speaker.clone(),
                        });
                    }
                }
                Some("select") => {
                    let mut ords = Vec::new();
                    collect_named_ja(&field.value, &mut ords);
                    for ord in ords {
                        scan.dialogue.push(AstDialogue {
                            ord,
                            speaker: speaker.clone(),
                        });
                    }
                }
                Some("name") => {
                    if let Some(Node::Str(ord)) = find_field(&field.value, "name") {
                        scan.names.push(*ord);
                    }
                }
                _ => {}
            }
        }
    }
    scan.dialogue.sort_by_key(|d| d.ord);
    scan.dialogue.dedup_by_key(|d| d.ord);
    scan.names.sort_unstable();
    scan.names.dedup();
    Ok(scan)
}

/// Protect bracketed Artemis placeholders such as `[num]`, `[name]`, `[ch]`.
pub(crate) fn keep_tokens(source: &str) -> Vec<String> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            if let Some(rel) = bytes[i + 1..].iter().position(|&b| b == b']') {
                let end = i + 1 + rel;
                let inner = &source[i + 1..end];
                if !inner.is_empty()
                    && inner
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '%')
                {
                    let token = source[i..=end].to_string();
                    if !out.contains(&token) {
                        out.push(token);
                    }
                    i = end + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

fn has_japanese(text: &str) -> bool {
    crate::kirikiri::has_japanese_letters(text)
}

/// All Japanese value strings in a `.tbl` table, excluding `["key"]` names.
pub(crate) fn tbl_string_ordinals(lex: &LuaLex) -> Vec<usize> {
    let mut out = Vec::new();
    for (i, tok) in lex.tokens.iter().enumerate() {
        let LuaTokKind::Str(ord) = tok.kind else {
            continue;
        };
        if !has_japanese(&lex.strings[ord].value) {
            continue;
        }
        let prev_is_index = i > 0 && lex.tokens[i - 1].is_sym("[");
        if prev_is_index {
            continue;
        }
        out.push(ord);
    }
    out
}

/// Japanese display strings in a `.lua` system script. Strings used as table
/// keys or compared against values are skipped so game logic stays intact.
pub(crate) fn lua_string_ordinals(lex: &LuaLex) -> Vec<usize> {
    let mut out = Vec::new();
    for (i, tok) in lex.tokens.iter().enumerate() {
        let LuaTokKind::Str(ord) = tok.kind else {
            continue;
        };
        if !has_japanese(&lex.strings[ord].value) {
            continue;
        }
        let prev = i.checked_sub(1).and_then(|j| lex.tokens.get(j));
        let next = lex.tokens.get(i + 1);
        let skip = prev.map(|t| t.is_sym("[")).unwrap_or(false)
            || prev.map(|t| t.is_sym("==") || t.is_sym("~=")).unwrap_or(false)
            || next.map(|t| t.is_sym("==") || t.is_sym("~=")).unwrap_or(false);
        if skip {
            continue;
        }
        out.push(ord);
    }
    out
}
