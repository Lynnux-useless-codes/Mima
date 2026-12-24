impl<'a> PickleParser<'a> {
    fn run(mut self) -> Result<RValue, String> {
        loop {
            let op = self
                .data
                .get(self.pos)
                .copied()
                .ok_or_else(|| "Ren'Py pickle missing STOP".to_string())?;
            self.pos += 1;
            match op {
                0x80 => {
                    let ver = self.byte()?;
                    if ver > 5 {
                        return Err(format!("unsupported Ren'Py pickle protocol {ver}"));
                    }
                }
                0x95 => {
                    let _ = self.u64()?;
                }
                b'.' => return self.pop(),
                b'(' => self.stack.push(StackItem::Mark),
                b'N' => self.push(RValue::None),
                0x88 => self.push(RValue::Bool(true)),
                0x89 => self.push(RValue::Bool(false)),
                b'J' => {
                    let v = self.u32()? as i32;
                    self.push(RValue::Int(BigInt::from(v)));
                }
                b'K' => {
                    let v = self.byte()?;
                    self.push(RValue::Int(BigInt::from(v)));
                }
                b'M' => {
                    let v = self.u16()?;
                    self.push(RValue::Int(BigInt::from(v)));
                }
                0x8a => {
                    let n = self.byte()? as usize;
                    let v = self.read_long(n)?;
                    self.push(v);
                }
                0x8b => {
                    let n = self.u32()? as usize;
                    let v = self.read_long(n)?;
                    self.push(v);
                }
                b'G' => {
                    let b = self.take(8)?;
                    let v = f64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
                    self.push(RValue::Float(v));
                }
                0x8c => {
                    let n = self.byte()? as usize;
                    let v = self.read_unicode(n)?;
                    self.push(v);
                }
                b'X' => {
                    let n = self.u32()? as usize;
                    let v = self.read_unicode(n)?;
                    self.push(v);
                }
                0x8d => {
                    let n = self.u64()? as usize;
                    let v = self.read_unicode(n)?;
                    self.push(v);
                }
                b'C' => {
                    let n = self.byte()? as usize;
                    let v = self.read_bytes(n)?;
                    self.push(v);
                }
                b'B' => {
                    let n = self.u32()? as usize;
                    let v = self.read_bytes(n)?;
                    self.push(v);
                }
                0x8e => {
                    let n = self.u64()? as usize;
                    let v = self.read_bytes(n)?;
                    self.push(v);
                }
                b')' => self.push(RValue::Tuple(Rc::new(Vec::new()))),
                b']' => self.push(RValue::List(Rc::new(RefCell::new(Vec::new())))),
                b'}' => self.push(RValue::Dict(Rc::new(RefCell::new(Vec::new())))),
                0x8f => self.push(RValue::Set(Rc::new(RefCell::new(Vec::new())))),
                0x85 => {
                    let a = self.pop()?;
                    self.push(RValue::Tuple(Rc::new(vec![a])));
                }
                0x86 => {
                    let a = self.pop()?;
                    let b = self.pop()?;
                    self.push(RValue::Tuple(Rc::new(vec![b, a])));
                }
                0x87 => {
                    let a = self.pop()?;
                    let b = self.pop()?;
                    let c = self.pop()?;
                    self.push(RValue::Tuple(Rc::new(vec![c, b, a])));
                }
                b't' => {
                    let vals = self.pop_mark()?;
                    self.push(RValue::Tuple(Rc::new(vals)));
                }
                b'l' => {
                    let vals = self.pop_mark()?;
                    self.push(RValue::List(Rc::new(RefCell::new(vals))));
                }
                b'd' => {
                    let vals = self.pop_mark()?;
                    if vals.len() % 2 != 0 {
                        return Err("Ren'Py pickle DICT with odd items".into());
                    }
                    let mut entries = Vec::new();
                    let mut it = vals.into_iter();
                    while let (Some(k), Some(v)) = (it.next(), it.next()) {
                        dict_set(&mut entries, k, v);
                    }
                    self.push(RValue::Dict(Rc::new(RefCell::new(entries))));
                }
                0x91 => {
                    let vals = self.pop_mark()?;
                    self.push(RValue::Set(Rc::new(RefCell::new(vals))));
                }
                b'a' => {
                    let item = self.pop()?;
                    let target = self.pop()?;
                    let target = Self::append_item(target, item)?;
                    self.push(target);
                }
                b'e' => {
                    let items = self.pop_mark()?;
                    let target = self.pop()?;
                    let target = Self::append_items(target, items)?;
                    self.push(target);
                }
                b's' => {
                    let v = self.pop()?;
                    let k = self.pop()?;
                    let target = self.pop()?;
                    let target = Self::set_item(target, k, v)?;
                    self.push(target);
                }
                b'u' => {
                    let vals = self.pop_mark()?;
                    if vals.len() % 2 != 0 {
                        return Err("Ren'Py pickle SETITEMS with odd items".into());
                    }
                    let target = self.pop()?;
                    let mut it = vals.into_iter();
                    let mut target = target;
                    while let (Some(k), Some(v)) = (it.next(), it.next()) {
                        target = Self::set_item(target, k, v)?;
                    }
                    self.push(target);
                }
                0x90 => {
                    let items = self.pop_mark()?;
                    let target = self.pop()?;
                    let target = Self::add_items(target, items)?;
                    self.push(target);
                }
                0x94 => {
                    let v = match self.stack.last() {
                        Some(StackItem::Val(v)) => v.clone(),
                        _ => return Err("Ren'Py pickle MEMOIZE without value".into()),
                    };
                    self.memo.push(v);
                }
                b'h' => {
                    let id = self.byte()? as usize;
                    let v = self.memo_get(id)?;
                    self.push(v);
                }
                b'j' => {
                    let id = self.u32()? as usize;
                    let v = self.memo_get(id)?;
                    self.push(v);
                }
                b'c' => {
                    let mut module = Vec::new();
                    loop {
                        let b = self.byte()?;
                        if b == b'\n' {
                            break;
                        }
                        module.push(b);
                    }
                    let mut name = Vec::new();
                    loop {
                        let b = self.byte()?;
                        if b == b'\n' {
                            break;
                        }
                        name.push(b);
                    }
                    let full = format!(
                        "{}.{}",
                        String::from_utf8_lossy(&module),
                        String::from_utf8_lossy(&name)
                    );
                    self.push(RValue::Global(Rc::from(full.as_str())));
                }
                0x93 => {
                    let name = self.pop()?;
                    let module = self.pop()?;
                    let (RValue::Str(m), RValue::Str(n)) = (module, name) else {
                        return Err("Ren'Py pickle STACK_GLOBAL with non-string".into());
                    };
                    let full = format!("{m}.{n}");
                    self.push(RValue::Global(Rc::from(full.as_str())));
                }
                0x81 | 0x92 => {
                    let kwargs = if op == 0x92 {
                        Some(self.pop()?)
                    } else {
                        None
                    };
                    let args = self.pop()?;
                    let args = Self::seq_args(args)?;
                    let ctor = self.pop()?;
                    self.push(RValue::Object(Rc::new(RefCell::new(RObject {
                        kind: if op == 0x92 {
                            ObjectKind::NewObjEx
                        } else {
                            ObjectKind::NewObj
                        },
                        ctor,
                        args,
                        kwargs,
                        state: None,
                        list_items: Vec::new(),
                        dict_items: Vec::new(),
                        set_items: Vec::new(),
                    }))));
                }
                b'R' => {
                    let args = self.pop()?;
                    let args = Self::seq_args(args)?;
                    let ctor = self.pop()?;
                    self.push(RValue::Object(Rc::new(RefCell::new(RObject {
                        kind: ObjectKind::Reduce,
                        ctor,
                        args,
                        kwargs: None,
                        state: None,
                        list_items: Vec::new(),
                        dict_items: Vec::new(),
                        set_items: Vec::new(),
                    }))));
                }
                b'b' => {
                    let state = self.pop()?;
                    let obj = self.pop()?;
                    match &obj {
                        RValue::Object(o) => {
                            o.borrow_mut().state = Some(state);
                            self.push(obj);
                        }
                        _ => return Err("Ren'Py pickle BUILD on non-object".into()),
                    }
                }
                b'0' => {
                    let _ = self.pop()?;
                }
                b'1' => {
                    let _ = self.pop_mark()?;
                }
                b'2' => {
                    let v = match self.stack.last() {
                        Some(StackItem::Val(v)) => v.clone(),
                        _ => return Err("Ren'Py pickle DUP without value".into()),
                    };
                    self.push(v);
                }
                other => {
                    return Err(format!(
                        "unsupported Ren'Py pickle opcode 0x{other:02x} at {}",
                        self.pos - 1
                    ));
                }
            }
        }
    }
}
fn parse_pickle(data: &[u8]) -> Result<RValue, String> {
    PickleParser {
        data,
        pos: 0,
        stack: Vec::new(),
        memo: Vec::new(),
    }
    .run()
}

// ── Pickle writer ──────────────────────────────────────────────────────────

const TAG_TUPLE: u8 = 1;
const TAG_LIST: u8 = 2;
const TAG_DICT: u8 = 3;
const TAG_SET: u8 = 4;
const TAG_OBJECT: u8 = 5;

struct PickleWriter {
    out: Vec<u8>,
    next_memo: usize,
    memo_ptrs: HashMap<(u8, usize), usize>,
    memo_strs: HashMap<String, usize>,
    memo_bytes: HashMap<Vec<u8>, usize>,
    memo_globals: HashMap<String, usize>,
}

