impl Writer {
    fn new(max_id: i32) -> Self {
        Self {
            out: Vec::new(),
            next_string_id: max_id.saturating_add(1).max(1),
            class_ids: HashMap::new(),
            scheduled: HashSet::new(),
            emitted: HashSet::new(),
            queue: VecDeque::new(),
        }
    }
    fn byte(&mut self, b: u8) {
        self.out.push(b);
    }
    fn i16(&mut self, v: i16) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }
    fn u16(&mut self, v: u16) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }
    fn i32(&mut self, v: i32) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }
    fn i64(&mut self, v: i64) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }
    fn f32(&mut self, v: f32) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }
    fn f64(&mut self, v: f64) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }
    fn lps(&mut self, s: &str) {
        let b = s.as_bytes();
        let mut len = b.len();
        loop {
            let mut byte = (len & 0x7f) as u8;
            len >>= 7;
            if len != 0 {
                byte |= 0x80;
            }
            self.out.push(byte);
            if len == 0 {
                break;
            }
        }
        self.out.extend_from_slice(b);
    }
    fn prim_raw(&mut self, p: &PrimValue) -> Result<(), String> {
        match p {
            PrimValue::Boolean(v) => self.byte(if *v { 1 } else { 0 }),
            PrimValue::Byte(v) => self.byte(*v),
            PrimValue::Char(c) => {
                let mut buf = [0u8; 4];
                let s = c.encode_utf8(&mut buf);
                self.out.extend_from_slice(s.as_bytes());
            }
            PrimValue::Decimal(s) => self.lps(s),
            PrimValue::Double(v) => self.f64(*v),
            PrimValue::Int16(v) => self.i16(*v),
            PrimValue::Int32(v) => self.i32(*v),
            PrimValue::Int64(v) => self.i64(*v),
            PrimValue::SByte(v) => self.byte(*v as u8),
            PrimValue::Single(v) => self.f32(*v),
            PrimValue::TimeSpan(v) | PrimValue::DateTime(v) => self.i64(*v),
            PrimValue::UInt16(v) => self.u16(*v),
            PrimValue::UInt32(v) => self.u32(*v),
            PrimValue::UInt64(v) => self.u64(*v),
            PrimValue::Null => {}
            PrimValue::Str(s) => self.lps(s),
        }
        Ok(())
    }
    fn type_info(&mut self, binary_type: u8, info: &TypeInfo) -> Result<(), String> {
        match binary_type {
            0 | 7 => match info {
                TypeInfo::Primitive(k) => self.byte(*k),
                _ => return Err("missing primitive type info".into()),
            },
            3 => match info {
                TypeInfo::Urt(name) => self.lps(name),
                _ => return Err("missing URT type info".into()),
            },
            4 => match info {
                TypeInfo::User(name, assem) => {
                    self.lps(name);
                    self.i32(*assem);
                }
                _ => return Err("missing user type info".into()),
            },
            1 | 2 | 5 | 6 => {}
            other => return Err(format!("unsupported .NET binary type {other}")),
        }
        Ok(())
    }
    fn write_fresh_string(&mut self, s: &str) {
        let id = self.next_string_id;
        self.next_string_id = self.next_string_id.saturating_add(1);
        self.byte(6);
        self.i32(id);
        self.lps(s);
    }
    fn write_member_ref(&mut self, id: i32) {
        self.byte(9);
        self.i32(id);
    }
    fn schedule(&mut self, node: GraphNode) {
        let ptr = match &node {
            GraphNode::Object(rc) => obj_ptr(rc),
            GraphNode::Array(rc) => arr_ptr(rc),
        };
        if self.emitted.contains(&ptr) || self.scheduled.contains(&ptr) {
            return;
        }
        self.scheduled.insert(ptr);
        self.queue.push_back(node);
    }
    fn write_dynamic_value(&mut self, v: &NrbfValue) -> Result<(), String> {
        match v {
            NrbfValue::Null => self.byte(10),
            NrbfValue::Str(s) => self.write_fresh_string(s),
            NrbfValue::Prim(p) => {
                // Boxed primitive appearing in an Object-typed location.
                self.byte(8);
                self.byte(p.kind());
                self.prim_raw(p)?;
            }
            NrbfValue::Boxed(kind, p) => {
                self.byte(8);
                self.byte(*kind);
                self.prim_raw(p)?;
            }
            NrbfValue::Object(rc) => {
                let (id, ptr) = {
                    let b = rc.borrow();
                    (b.id, obj_ptr(rc))
                };
                if id < 0 {
                    if !self.emitted.contains(&ptr) {
                        self.emitted.insert(ptr);
                        self.write_object_def(rc)?;
                    } else {
                        self.write_member_ref(id);
                    }
                } else {
                    self.write_member_ref(id);
                    self.schedule(GraphNode::Object(rc.clone()));
                }
            }
            NrbfValue::Array(rc) => {
                let (id, ptr) = {
                    let b = rc.borrow();
                    (b.id, arr_ptr(rc))
                };
                if id < 0 {
                    if !self.emitted.contains(&ptr) {
                        self.emitted.insert(ptr);
                        self.write_array_def(rc)?;
                    } else {
                        self.write_member_ref(id);
                    }
                } else {
                    self.write_member_ref(id);
                    self.schedule(GraphNode::Array(rc.clone()));
                }
            }
            NrbfValue::Ref(id) => return Err(format!("unresolved .NET reference {id}")),
        }
        Ok(())
    }
    fn write_member_value(&mut self, mt: &MemberType, v: &NrbfValue) -> Result<(), String> {
        if matches!(v, NrbfValue::Null) {
            if mt.binary_type == 0 {
                return Err("null value for primitive .NET member".into());
            }
            self.byte(10);
            return Ok(());
        }
        if mt.binary_type == 0 {
            if let NrbfValue::Prim(p) = v {
                self.prim_raw(p)?;
                return Ok(());
            }
            return Err("expected .NET primitive member value".into());
        }
        if mt.binary_type == 1 {
            if let NrbfValue::Str(s) = v {
                self.write_fresh_string(s);
                return Ok(());
            }
            // A few fields declared as string may still carry null/reference boxes.
            return self.write_dynamic_value(v);
        }
        self.write_dynamic_value(v)
    }
    fn write_class_header(&mut self, id: i32, meta: &Rc<ClassMeta>) -> Result<(), String> {
        let key = meta_ptr(meta);
        if let Some(&anchor) = self.class_ids.get(&key) {
            self.byte(1);
            self.i32(id);
            self.i32(anchor);
        } else {
            let record_type = if meta.assem_id > 0 { 5 } else { 4 };
            self.byte(record_type);
            self.i32(id);
            self.lps(&meta.name);
            self.i32(meta.member_names.len() as i32);
            for name in &meta.member_names {
                self.lps(name);
            }
            for mt in &meta.member_types {
                self.byte(mt.binary_type);
            }
            for mt in &meta.member_types {
                self.type_info(mt.binary_type, &mt.info)?;
            }
            if record_type == 5 {
                self.i32(meta.assem_id);
            }
            self.class_ids.insert(key, id);
        }
        Ok(())
    }
    fn write_object_def(&mut self, rc: &Rc<RefCell<NrbfObject>>) -> Result<(), String> {
        let (id, meta, values) = {
            let b = rc.borrow();
            (b.id, b.meta.clone(), b.values.clone())
        };
        self.write_class_header(id, &meta)?;
        for (mt, v) in meta.member_types.iter().zip(values.iter()) {
            self.write_member_value(mt, v)?;
        }
        Ok(())
    }
    fn write_array_def(&mut self, rc: &Rc<RefCell<NrbfArray>>) -> Result<(), String> {
        let (id, form, array_type, rank, lengths, lower_bounds, binary_type, info, items) = {
            let b = rc.borrow();
            (
                b.id,
                b.form,
                b.array_type,
                b.rank,
                b.lengths.clone(),
                b.lower_bounds.clone(),
                b.binary_type,
                b.type_info.clone(),
                b.items.clone(),
            )
        };
        match form {
            ArrayForm::SinglePrimitive => {
                self.byte(15);
                self.i32(id);
                self.i32(items.len() as i32);
                let kind = match info {
                    TypeInfo::Primitive(k) => k,
                    _ => return Err("primitive array is missing element type".into()),
                };
                self.byte(kind);
                for item in &items {
                    match item {
                        NrbfValue::Prim(p) => self.prim_raw(p)?,
                        _ => return Err("non-primitive item in primitive .NET array".into()),
                    }
                }
            }
            ArrayForm::SingleObject | ArrayForm::SingleString => {
                self.byte(if form == ArrayForm::SingleObject { 16 } else { 17 });
                self.i32(id);
                self.i32(items.len() as i32);
                for item in &items {
                    match (form, item) {
                        (ArrayForm::SingleString, NrbfValue::Str(s)) => {
                            self.write_fresh_string(s)
                        }
                        (_, NrbfValue::Null) => self.byte(10),
                        _ => self.write_dynamic_value(item)?,
                    }
                }
            }
            ArrayForm::General => {
                self.byte(7);
                self.i32(id);
                self.byte(array_type);
                self.i32(rank);
                let lengths = if rank == 1 {
                    vec![items.len() as i32]
                } else {
                    lengths
                };
                for len in &lengths {
                    self.i32(*len);
                }
                if matches!(array_type, 3 | 4 | 5) {
                    for lb in &lower_bounds {
                        self.i32(*lb);
                    }
                }
                self.byte(binary_type);
                self.type_info(binary_type, &info)?;
                if matches!(binary_type, 0 | 7) {
                    for item in &items {
                        match item {
                            NrbfValue::Prim(p) => self.prim_raw(p)?,
                            _ => return Err("non-primitive item in primitive .NET array".into()),
                        }
                    }
                } else {
                    for item in &items {
                        if matches!(item, NrbfValue::Null) {
                            self.byte(10);
                        } else {
                            self.write_dynamic_value(item)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

