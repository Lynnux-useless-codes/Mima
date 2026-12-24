impl<'a> PickleParser<'a> {
    fn peek(&self) -> Option<u8> {
        self.data.get(self.pos).copied()
    }
    fn byte(&mut self) -> Result<u8> {
        let b = *self
            .data
            .get(self.pos)
            .ok_or_else(|| anyhow!("pickle: unexpected EOF"))?;
        self.pos += 1;
        Ok(b)
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if self.pos + n > self.data.len() {
            bail!("pickle: unexpected EOF");
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn u16_le(&mut self) -> Result<u16> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32_le(&mut self) -> Result<u32> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn u64_le(&mut self) -> Result<u64> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
    fn pop(&mut self) -> Result<PVal> {
        match self.stack.pop() {
            Some(SItem::Val(v)) => Ok(v),
            _ => bail!("pickle: stack underflow"),
        }
    }
    fn pop_mark(&mut self) -> Result<Vec<PVal>> {
        let mut vals = Vec::new();
        loop {
            match self.stack.pop() {
                Some(SItem::Val(v)) => vals.push(v),
                Some(SItem::Mark) => break,
                None => bail!("pickle: missing MARK"),
            }
        }
        vals.reverse();
        Ok(vals)
    }
    fn push(&mut self, v: PVal) {
        self.stack.push(SItem::Val(v));
    }
    fn memo_get(&self, id: usize) -> Result<PVal> {
        self.memo
            .get(id)
            .and_then(|v| v.clone())
            .ok_or_else(|| anyhow!("pickle: bad memo id {id}"))
    }

    fn run(mut self) -> Result<PVal> {
        loop {
            let op = self
                .peek()
                .ok_or_else(|| anyhow!("pickle: missing STOP"))?;
            self.pos += 1;
            match op {
                b'\x80' => {
                    // PROTO
                    let _ = self.byte()?;
                }
                b'\x95' => {
                    // FRAME
                    let _ = self.u64_le()?;
                }
                b'.' => {
                    // STOP
                    return self.pop();
                }
                b'(' => self.stack.push(SItem::Mark),
                b'N' => self.push(PVal::Null),
                b'\x88' => self.push(PVal::Bool(true)),
                b'\x89' => self.push(PVal::Bool(false)),
                b'J' => {
                    let v = self.u32_le()? as i32;
                    self.push(PVal::Int(v as i64));
                }
                b'K' => {
                    let v = self.byte()?;
                    self.push(PVal::Int(v as i64));
                }
                b'M' => {
                    let v = self.u16_le()?;
                    self.push(PVal::Int(v as i64));
                }
                b'\x8a' => {
                    let n = self.byte()? as usize;
                    let b = self.take(n)?;
                    let mut buf = [0u8; 8];
                    for (i, v) in b.iter().enumerate().take(8) {
                        buf[i] = *v;
                    }
                    if b.len() > 0 && (b[b.len() - 1] & 0x80) != 0 {
                        for item in buf.iter_mut().skip(b.len().min(8)) {
                            *item = 0xff;
                        }
                    }
                    self.push(PVal::Int(i64::from_le_bytes(buf)));
                }
                b'\x8c' => {
                    // SHORT_BINUNICODE
                    let n = self.byte()? as usize;
                    let b = self.take(n)?;
                    self.push(PVal::Str(Rc::from(
                        String::from_utf8_lossy(b).into_owned(),
                    )));
                }
                b'X' => {
                    // BINUNICODE
                    let n = self.u32_le()? as usize;
                    let b = self.take(n)?;
                    self.push(PVal::Str(Rc::from(
                        String::from_utf8_lossy(b).into_owned(),
                    )));
                }
                b'\x8d' => {
                    // BINUNICODE8
                    let n = self.u64_le()? as usize;
                    let b = self.take(n)?;
                    self.push(PVal::Str(Rc::from(
                        String::from_utf8_lossy(b).into_owned(),
                    )));
                }
                b'C' => {
                    // SHORT_BINBYTES
                    let n = self.byte()? as usize;
                    let b = self.take(n)?.to_vec();
                    self.push(PVal::Bytes(Rc::new(b)));
                }
                b'B' => {
                    let n = self.u32_le()? as usize;
                    let b = self.take(n)?.to_vec();
                    self.push(PVal::Bytes(Rc::new(b)));
                }
                b'\x8e' => {
                    let n = self.u64_le()? as usize;
                    let b = self.take(n)?.to_vec();
                    self.push(PVal::Bytes(Rc::new(b)));
                }
                b')' => self.push(PVal::Tuple(Rc::new(Vec::new()))),
                b']' => self.push(PVal::List(Rc::new(RefCell::new(Vec::new())))),
                b'}' => self.push(PVal::Dict(Rc::new(RefCell::new(Vec::new())))),
                b'\x8f' => self.push(PVal::Set(Rc::new(RefCell::new(Vec::new())))),
                b'\x85' => {
                    // TUPLE1
                    let a = self.pop()?;
                    self.push(PVal::Tuple(Rc::new(vec![a])));
                }
                b'\x86' => {
                    let a = self.pop()?;
                    let b = self.pop()?;
                    self.push(PVal::Tuple(Rc::new(vec![b, a])));
                }
                b'\x87' => {
                    let a = self.pop()?;
                    let b = self.pop()?;
                    let c = self.pop()?;
                    self.push(PVal::Tuple(Rc::new(vec![c, b, a])));
                }
                b't' => {
                    let vals = self.pop_mark()?;
                    self.push(PVal::Tuple(Rc::new(vals)));
                }
                b'a' => {
                    let v = self.pop()?;
                    let list = self.pop()?;
                    if let PVal::List(l) = &list {
                        l.borrow_mut().push(v);
                    }
                    self.push(list);
                }
                b'e' => {
                    let vals = self.pop_mark()?;
                    let list = self.pop()?;
                    if let PVal::List(l) = &list {
                        l.borrow_mut().extend(vals);
                    }
                    self.push(list);
                }
                b'\x90' => {
                    let vals = self.pop_mark()?;
                    let set = self.pop()?;
                    if let PVal::Set(s) = &set {
                        s.borrow_mut().extend(vals);
                    }
                    self.push(set);
                }
                b's' => {
                    let v = self.pop()?;
                    let k = self.pop()?;
                    let dict = self.pop()?;
                    if let PVal::Dict(d) = &dict {
                        let mut m = d.borrow_mut();
                        if let Some(slot) = m.iter_mut().find(|(dk, _)| pkey_eq(dk, &k)) {
                            slot.1 = v;
                        } else {
                            m.push((k, v));
                        }
                    }
                    self.push(dict);
                }
                b'u' => {
                    let vals = self.pop_mark()?;
                    let dict = self.pop()?;
                    if let PVal::Dict(d) = &dict {
                        let mut m = d.borrow_mut();
                        let mut it = vals.into_iter();
                        while let (Some(k), Some(v)) = (it.next(), it.next()) {
                            if let Some(slot) =
                                m.iter_mut().find(|(dk, _)| pkey_eq(dk, &k))
                            {
                                slot.1 = v;
                            } else {
                                m.push((k, v));
                            }
                        }
                    }
                    self.push(dict);
                }
                b'h' => {
                    let id = self.byte()? as usize;
                    let v = self.memo_get(id)?;
                    self.push(v);
                }
                b'j' => {
                    let id = self.u32_le()? as usize;
                    let v = self.memo_get(id)?;
                    self.push(v);
                }
                b'\x94' => {
                    let v = self
                        .stack
                        .last()
                        .and_then(|s| match s {
                            SItem::Val(v) => Some(v.clone()),
                            _ => None,
                        })
                        .ok_or_else(|| anyhow!("pickle: MEMOIZE without value"))?;
                    self.memo.push(Some(v));
                }
                b'\x93' => {
                    // STACK_GLOBAL
                    let name = self.pop()?;
                    let module = self.pop()?;
                    let module = module.as_str().unwrap_or("").to_string();
                    let name = name.as_str().unwrap_or("").to_string();
                    self.push(PVal::Global(format!("{module}.{name}")));
                }
                b'\x81' => {
                    // NEWOBJ
                    let args = self.pop()?;
                    let class = self.pop()?;
                    let class = match class {
                        PVal::Global(g) => g,
                        _ => "?".into(),
                    };
                    self.push(PVal::Object(Rc::new(RefCell::new(PyObj {
                        class,
                        args: args.as_list().unwrap_or_default(),
                        fields: Vec::new(),
                        state_raw: None,
                    }))));
                }
                b'\x92' => {
                    // NEWOBJ_EX
                    let kwargs = self.pop()?;
                    let _ = kwargs;
                    let args = self.pop()?;
                    let class = self.pop()?;
                    let class = match class {
                        PVal::Global(g) => g,
                        _ => "?".into(),
                    };
                    self.push(PVal::Object(Rc::new(RefCell::new(PyObj {
                        class,
                        args: args.as_list().unwrap_or_default(),
                        fields: Vec::new(),
                        state_raw: None,
                    }))));
                }
                b'R' => {
                    // REDUCE
                    let args = self.pop()?;
                    let callable = self.pop()?;
                    let class = match &callable {
                        PVal::Global(g) => g.clone(),
                        _ => "?".into(),
                    };
                    let args = args.as_list().unwrap_or_default();
                    match class.as_str() {
                        "builtins.set" | "builtins.frozenset" => {
                            let items = args
                                .first()
                                .and_then(|v| v.as_list())
                                .unwrap_or_default();
                            self.push(PVal::Set(Rc::new(RefCell::new(items))));
                        }
                        "builtins.list" => {
                            let items = args
                                .first()
                                .and_then(|v| v.as_list())
                                .unwrap_or_default();
                            self.push(PVal::List(Rc::new(RefCell::new(items))));
                        }
                        "builtins.tuple" => {
                            let items = args
                                .first()
                                .and_then(|v| v.as_list())
                                .unwrap_or_default();
                            self.push(PVal::Tuple(Rc::new(items)));
                        }
                        "builtins.dict" | "collections.defaultdict" => {
                            self.push(PVal::Dict(Rc::new(RefCell::new(Vec::new()))));
                        }
                        _ => {
                            self.push(PVal::Object(Rc::new(RefCell::new(PyObj {
                                class,
                                args,
                                fields: Vec::new(),
                                state_raw: None,
                            }))));
                        }
                    }
                }
                b'b' => {
                    // BUILD
                    let state = self.pop()?;
                    let obj = self.pop()?;
                    if let PVal::Object(o) = &obj {
                        let mut merged: Vec<(String, PVal)> = Vec::new();
                        gather_state_dict(&state, &mut merged);
                        let mut b = o.borrow_mut();
                        b.state_raw = Some(state.clone());
                        for (k, v) in merged {
                            if let Some(slot) =
                                b.fields.iter_mut().find(|(fk, _)| fk == &k)
                            {
                                slot.1 = v;
                            } else {
                                b.fields.push((k, v));
                            }
                        }
                    }
                    self.push(obj);
                }
                b'0' => {
                    // POP
                    let _ = self.pop()?;
                }
                b'1' => {
                    // POP_MARK
                    let _ = self.pop_mark()?;
                }
                b'2' => {
                    // DUP
                    let v = self
                        .stack
                        .last()
                        .and_then(|s| match s {
                            SItem::Val(v) => Some(v.clone()),
                            _ => None,
                        })
                        .ok_or_else(|| anyhow!("pickle: DUP without value"))?;
                    self.push(v);
                }
                other => bail!(
                    "pickle: unsupported opcode 0x{other:02x} at {}",
                    self.pos - 1
                ),
            }
        }
    }
}

