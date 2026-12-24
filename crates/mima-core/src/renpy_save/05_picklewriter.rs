impl PickleWriter {
    fn new() -> Self {
        Self {
            out: Vec::new(),
            next_memo: 0,
            memo_ptrs: HashMap::new(),
            memo_strs: HashMap::new(),
            memo_bytes: HashMap::new(),
            memo_globals: HashMap::new(),
        }
    }
    fn write_binget(&mut self, id: usize) {
        if id <= 0xFF {
            self.out.push(b'h');
            self.out.push(id as u8);
        } else {
            self.out.push(b'j');
            self.out.extend_from_slice(&(id as u32).to_le_bytes());
        }
    }
    fn assign_memo(&mut self) -> usize {
        let id = self.next_memo;
        self.next_memo += 1;
        self.out.push(0x94);
        id
    }
    fn unicode_raw(&mut self, s: &str) {
        let b = s.as_bytes();
        if b.len() <= 0xFF {
            self.out.push(0x8c);
            self.out.push(b.len() as u8);
        } else if b.len() <= u32::MAX as usize {
            self.out.push(b'X');
            self.out.extend_from_slice(&(b.len() as u32).to_le_bytes());
        } else {
            self.out.push(0x8d);
            self.out.extend_from_slice(&(b.len() as u64).to_le_bytes());
        }
        self.out.extend_from_slice(b);
    }
    fn bytes_raw(&mut self, b: &[u8]) {
        if b.len() <= 0xFF {
            self.out.push(b'C');
            self.out.push(b.len() as u8);
        } else if b.len() <= u32::MAX as usize {
            self.out.push(b'B');
            self.out.extend_from_slice(&(b.len() as u32).to_le_bytes());
        } else {
            self.out.push(0x8e);
            self.out.extend_from_slice(&(b.len() as u64).to_le_bytes());
        }
        self.out.extend_from_slice(b);
    }
    fn write_long(&mut self, n: &BigInt) {
        let b = n.to_signed_bytes_le();
        let b = if b.is_empty() { vec![0] } else { b };
        if b.len() <= 0xFF {
            self.out.push(0x8a);
            self.out.push(b.len() as u8);
        } else {
            self.out.push(0x8b);
            self.out.extend_from_slice(&(b.len() as u32).to_le_bytes());
        }
        self.out.extend_from_slice(&b);
    }
    fn write_int(&mut self, n: &BigInt) {
        if let Some(i) = n.to_i64() {
            if (0..=255).contains(&i) {
                self.out.push(b'K');
                self.out.push(i as u8);
                return;
            }
            if (0..=65535).contains(&i) {
                self.out.push(b'M');
                self.out.extend_from_slice(&(i as u16).to_le_bytes());
                return;
            }
            if i >= i32::MIN as i64 && i <= i32::MAX as i64 {
                self.out.push(b'J');
                self.out.extend_from_slice(&(i as i32).to_le_bytes());
                return;
            }
        }
        self.write_long(n);
    }
    fn tuple_raw(&mut self, items: &[RValue]) -> Result<(), String> {
        match items.len() {
            0 => self.out.push(b')'),
            1 => {
                self.write_value(&items[0])?;
                self.out.push(0x85);
            }
            2 => {
                self.write_value(&items[0])?;
                self.write_value(&items[1])?;
                self.out.push(0x86);
            }
            3 => {
                self.write_value(&items[0])?;
                self.write_value(&items[1])?;
                self.write_value(&items[2])?;
                self.out.push(0x87);
            }
            _ => {
                self.out.push(b'(');
                for item in items {
                    self.write_value(item)?;
                }
                self.out.push(b't');
            }
        }
        Ok(())
    }
    fn write_global(&mut self, g: &str) -> Result<(), String> {
        if let Some(&id) = self.memo_globals.get(g) {
            self.write_binget(id);
            return Ok(());
        }
        let (module, name) = g
            .rsplit_once('.')
            .ok_or_else(|| format!("invalid pickle global {g:?}"))?;
        self.unicode_raw(module);
        self.unicode_raw(name);
        self.out.push(0x93);
        let id = self.assign_memo();
        self.memo_globals.insert(g.to_string(), id);
        Ok(())
    }
    fn write_value(&mut self, v: &RValue) -> Result<(), String> {
        match v {
            RValue::None => self.out.push(b'N'),
            RValue::Bool(true) => self.out.push(0x88),
            RValue::Bool(false) => self.out.push(0x89),
            RValue::Int(n) => self.write_int(n),
            RValue::Float(f) => {
                self.out.push(b'G');
                self.out.extend_from_slice(&f.to_be_bytes());
            }
            RValue::Str(s) => {
                if let Some(&id) = self.memo_strs.get(s.as_ref()) {
                    self.write_binget(id);
                } else {
                    self.unicode_raw(s);
                    let id = self.assign_memo();
                    self.memo_strs.insert(s.to_string(), id);
                }
            }
            RValue::Bytes(b) => {
                if let Some(&id) = self.memo_bytes.get(b.as_ref()) {
                    self.write_binget(id);
                } else {
                    self.bytes_raw(b);
                    let id = self.assign_memo();
                    self.memo_bytes.insert(b.as_ref().clone(), id);
                }
            }
            RValue::Global(g) => self.write_global(g)?,
            RValue::Tuple(t) => {
                let ptr = Rc::as_ptr(t) as usize;
                if let Some(&id) = self.memo_ptrs.get(&(TAG_TUPLE, ptr)) {
                    self.write_binget(id);
                    return Ok(());
                }
                self.tuple_raw(t)?;
                let id = self.assign_memo();
                self.memo_ptrs.insert((TAG_TUPLE, ptr), id);
            }
            RValue::List(l) => {
                let ptr = Rc::as_ptr(l) as usize;
                if let Some(&id) = self.memo_ptrs.get(&(TAG_LIST, ptr)) {
                    self.write_binget(id);
                    return Ok(());
                }
                self.out.push(b']');
                let id = self.assign_memo();
                self.memo_ptrs.insert((TAG_LIST, ptr), id);
                let items = l.borrow();
                if !items.is_empty() {
                    self.out.push(b'(');
                    for item in items.iter() {
                        self.write_value(item)?;
                    }
                    self.out.push(b'e');
                }
            }
            RValue::Dict(d) => {
                let ptr = Rc::as_ptr(d) as usize;
                if let Some(&id) = self.memo_ptrs.get(&(TAG_DICT, ptr)) {
                    self.write_binget(id);
                    return Ok(());
                }
                self.out.push(b'}');
                let id = self.assign_memo();
                self.memo_ptrs.insert((TAG_DICT, ptr), id);
                let entries = d.borrow();
                if !entries.is_empty() {
                    self.out.push(b'(');
                    for (k, val) in entries.iter() {
                        self.write_value(k)?;
                        self.write_value(val)?;
                    }
                    self.out.push(b'u');
                }
            }
            RValue::Set(s) => {
                let ptr = Rc::as_ptr(s) as usize;
                if let Some(&id) = self.memo_ptrs.get(&(TAG_SET, ptr)) {
                    self.write_binget(id);
                    return Ok(());
                }
                self.out.push(0x8f);
                let id = self.assign_memo();
                self.memo_ptrs.insert((TAG_SET, ptr), id);
                let items = s.borrow();
                if !items.is_empty() {
                    self.out.push(b'(');
                    for item in items.iter() {
                        self.write_value(item)?;
                    }
                    self.out.push(0x90);
                }
            }
            RValue::Object(o) => self.write_object(o)?,
        }
        Ok(())
    }
    fn write_object(&mut self, o: &Rc<RefCell<RObject>>) -> Result<(), String> {
        let ptr = Rc::as_ptr(o) as usize;
        if let Some(&id) = self.memo_ptrs.get(&(TAG_OBJECT, ptr)) {
            self.write_binget(id);
            return Ok(());
        }
        let obj = o.borrow();
        self.write_value(&obj.ctor)?;
        self.tuple_raw(&obj.args)?;
        if let Some(kwargs) = &obj.kwargs {
            self.write_value(kwargs)?;
        }
        match obj.kind {
            ObjectKind::NewObj => self.out.push(0x81),
            ObjectKind::NewObjEx => self.out.push(0x92),
            ObjectKind::Reduce => self.out.push(b'R'),
        }
        let id = self.assign_memo();
        self.memo_ptrs.insert((TAG_OBJECT, ptr), id);
        if !obj.list_items.is_empty() {
            self.out.push(b'(');
            for item in &obj.list_items {
                self.write_value(item)?;
            }
            self.out.push(b'e');
        }
        if !obj.dict_items.is_empty() {
            self.out.push(b'(');
            for (k, v) in &obj.dict_items {
                self.write_value(k)?;
                self.write_value(v)?;
            }
            self.out.push(b'u');
        }
        if !obj.set_items.is_empty() {
            self.out.push(b'(');
            for item in &obj.set_items {
                self.write_value(item)?;
            }
            self.out.push(0x90);
        }
        if let Some(state) = &obj.state {
            self.write_value(state)?;
            self.out.push(b'b');
        }
        Ok(())
    }
}

fn encode_pickle(top: &RValue) -> Result<Vec<u8>, String> {
    let mut writer = PickleWriter::new();
    writer.write_value(top)?;
    writer.out.push(b'.');
    let body = writer.out;
    let mut out = Vec::with_capacity(body.len() + 11);
    out.push(0x80);
    out.push(5);
    out.push(0x95);
    out.extend_from_slice(&(body.len() as u64).to_le_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}

// ── JSON conversion and edit synchronization ───────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum ContainerKind {
    List,
    Dict,
}

fn object_container_kind(obj: &RObject) -> Option<ContainerKind> {
    if !obj.dict_items.is_empty() && !obj.list_items.is_empty() {
        return None;
    }
    if !obj.dict_items.is_empty() {
        return Some(ContainerKind::Dict);
    }
    if !obj.list_items.is_empty() {
        return Some(ContainerKind::List);
    }
    if let RValue::Global(cls) = &obj.ctor {
        let c: &str = cls;
        if c.ends_with("RevertableDict")
            || c.ends_with("RevertableDefaultDict")
            || c.ends_with("OrderedDict")
        {
            return Some(ContainerKind::Dict);
        }
        if c.ends_with("RevertableList") {
            return Some(ContainerKind::List);
        }
    }
    None
}

