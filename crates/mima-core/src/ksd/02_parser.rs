impl<'a> Parser<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            chars: src.chars().collect(),
            pos: 0,
            src,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(c) if c.is_whitespace()) {
            self.pos += 1;
        }
    }

    fn starts_with(&self, s: &str) -> bool {
        let mut i = self.pos;
        for c in s.chars() {
            if self.chars.get(i).copied() != Some(c) {
                return false;
            }
            i += 1;
        }
        true
    }

    fn consume_str(&mut self, s: &str) -> bool {
        if self.starts_with(s) {
            self.pos += s.chars().count();
            true
        } else {
            false
        }
    }

    fn err(&self, msg: impl Into<String>) -> String {
        let line = self.src[..self
            .src
            .char_indices()
            .nth(self.pos)
            .map(|(i, _)| i)
            .unwrap_or(self.src.len())]
            .matches('\n')
            .count()
            + 1;
        format!("TJS parse error at line {line}: {}", msg.into())
    }

    fn parse_value(&mut self) -> Result<Value, String> {
        self.skip_ws();
        if self.consume_str("(const)") {
            self.skip_ws();
        }
        match self.peek() {
            Some('%') if self.starts_with("%[") => self.parse_object(),
            Some('[') => self.parse_array(),
            Some('"') => Ok(Value::String(self.parse_string()?)),
            Some('v') if self.starts_with("void") => {
                self.pos += 4;
                Ok(Value::Null)
            }
            Some('t') if self.starts_with("true") => {
                self.pos += 4;
                Ok(Value::Bool(true))
            }
            Some('f') if self.starts_with("false") => {
                self.pos += 5;
                Ok(Value::Bool(false))
            }
            Some('n') if self.starts_with("null") => {
                self.pos += 4;
                Ok(Value::Null)
            }
            Some(c) if c == '-' || c == '+' || c.is_ascii_digit() => self.parse_number(),
            Some(c) => Err(self.err(format!("unexpected character {c:?}"))),
            None => Err(self.err("unexpected end of TJS data")),
        }
    }

    fn parse_object(&mut self) -> Result<Value, String> {
        self.consume_str("%[");
        let mut map = Map::new();
        loop {
            self.skip_ws();
            if self.peek() == Some(']') {
                self.pos += 1;
                break;
            }
            if self.peek() != Some('"') {
                return Err(self.err("expected quoted object key"));
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if !self.consume_str("=>") {
                return Err(self.err("expected => after object key"));
            }
            let value = self.parse_value()?;
            map.insert(key, value);
            self.skip_ws();
            if self.peek() == Some(',') {
                self.pos += 1;
                continue;
            }
            if self.peek() == Some(']') {
                self.pos += 1;
                break;
            }
            return Err(self.err("expected , or ] in object"));
        }
        Ok(Value::Object(map))
    }

    fn parse_array(&mut self) -> Result<Value, String> {
        self.consume_str("[");
        let mut items = Vec::new();
        loop {
            self.skip_ws();
            if self.peek() == Some(']') {
                self.pos += 1;
                break;
            }
            items.push(self.parse_value()?);
            self.skip_ws();
            if self.peek() == Some(',') {
                self.pos += 1;
                continue;
            }
            if self.peek() == Some(']') {
                self.pos += 1;
                break;
            }
            return Err(self.err("expected , or ] in array"));
        }
        Ok(Value::Array(items))
    }

    fn parse_string(&mut self) -> Result<String, String> {
        if self.bump() != Some('"') {
            return Err(self.err("expected string"));
        }
        let mut out = String::new();
        loop {
            let Some(c) = self.bump() else {
                return Err(self.err("unterminated string"));
            };
            match c {
                '"' => break,
                '\\' => {
                    let Some(esc) = self.bump() else {
                        return Err(self.err("unterminated escape"));
                    };
                    match esc {
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        'b' => out.push('\u{0008}'),
                        'f' => out.push('\u{000C}'),
                        'v' => out.push('\u{000B}'),
                        'a' => out.push('\u{0007}'),
                        '0' => out.push('\0'),
                        'x' => {
                            let mut hex = String::new();
                            for _ in 0..2 {
                                if let Some(h) = self.bump() {
                                    hex.push(h);
                                }
                            }
                            let code = u32::from_str_radix(&hex, 16)
                                .map_err(|_| self.err("bad \\x escape"))?;
                            if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            }
                        }
                        'u' => {
                            let mut hex = String::new();
                            for _ in 0..4 {
                                if let Some(h) = self.bump() {
                                    hex.push(h);
                                }
                            }
                            let code = u32::from_str_radix(&hex, 16)
                                .map_err(|_| self.err("bad \\u escape"))?;
                            if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            }
                        }
                        other => out.push(other),
                    }
                }
                other => out.push(other),
            }
        }
        Ok(out)
    }

    fn parse_number(&mut self) -> Result<Value, String> {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c.is_ascii_alphanumeric()
                || matches!(c, '+' | '-' | '.' | '_')
            {
                self.pos += 1;
            } else {
                break;
            }
        }
        let token: String = self.chars[start..self.pos].iter().collect();
        let clean = token.replace('_', "");
        if let Some(hex) = clean
            .strip_prefix("0x")
            .or_else(|| clean.strip_prefix("0X"))
        {
            if let Ok(v) = u64::from_str_radix(hex, 16) {
                return Ok(Value::Number(Number::from(v)));
            }
        }
        if let Ok(i) = clean.parse::<i64>() {
            return Ok(Value::Number(Number::from(i)));
        }
        if let Ok(u) = clean.parse::<u64>() {
            return Ok(Value::Number(Number::from(u)));
        }
        if let Ok(f) = clean.parse::<f64>() {
            if let Some(n) = Number::from_f64(f) {
                return Ok(Value::Number(n));
            }
        }
        Err(self.err(format!("invalid number {token:?}")))
    }
}

/// Parse the TJS2 value syntax used by KiriKiri save data.
pub fn parse_tjs(src: &str) -> Result<Value, String> {
    let mut parser = Parser::new(src);
    let value = parser.parse_value()?;
    parser.skip_ws();
    if parser.pos != parser.chars.len() {
        return Err(parser.err("trailing data after TJS value"));
    }
    Ok(value)
}

fn push_newline(out: &mut String, style: &KiriKiriStyle) {
    out.push_str(if style.crlf { "\r\n" } else { "\n" });
}

fn push_indent(out: &mut String, level: usize, style: &KiriKiriStyle) {
    for _ in 0..level.saturating_mul(style.indent) {
        out.push(' ');
    }
}

fn tjs_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\'' => out.push_str("\\'"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\x{:02x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn write_tjs_value(
    value: &Value,
    line_indent: usize,
    style: &KiriKiriStyle,
    out: &mut String,
) {
    match value {
        Value::Object(map) => {
            out.push_str("(const) %[");
            push_newline(out, style);
            for (i, (key, val)) in map.iter().enumerate() {
                push_indent(out, line_indent + 1, style);
                out.push_str(&tjs_quote(key));
                out.push_str(" => ");
                write_tjs_value(val, line_indent + 1, style, out);
                if i + 1 < map.len() {
                    out.push(',');
                }
                push_newline(out, style);
            }
            push_indent(out, line_indent, style);
            out.push(']');
        }
        Value::Array(items) => {
            out.push_str("(const) [");
            push_newline(out, style);
            for (i, val) in items.iter().enumerate() {
                push_indent(out, line_indent + 1, style);
                write_tjs_value(val, line_indent + 1, style, out);
                if i + 1 < items.len() {
                    out.push(',');
                }
                push_newline(out, style);
            }
            push_indent(out, line_indent, style);
            out.push(']');
        }
        Value::String(s) => out.push_str(&tjs_quote(s)),
        Value::Number(n) => out.push_str(&n.to_string()),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Null => out.push_str("void"),
    }
}

/// Serialize a value tree as KiriKiri TJS2 text in the detected style.
pub fn serialize_tjs(root: &Value, style: &KiriKiriStyle) -> String {
    let mut out = String::new();
    write_tjs_value(root, 0, style, &mut out);
    if style.trailing_newline {
        push_newline(&mut out, style);
    }
    out
}

