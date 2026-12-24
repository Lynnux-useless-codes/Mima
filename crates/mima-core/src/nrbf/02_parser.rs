impl<'a> Parser<'a> {
    fn note_id(&mut self, id: i32) {
        if id > self.max_id {
            self.max_id = id;
        }
    }

    fn read_member_value(&mut self, mt: &MemberType) -> Result<NrbfValue, String> {
        if mt.binary_type == 0 {
            let TypeInfo::Primitive(kind) = mt.info else {
                return Err("primitive .NET member has no primitive type info".into());
            };
            return Ok(NrbfValue::Prim(self.r.prim(kind)?));
        }
        match self.read_record()? {
            Record::Value(v) => Ok(v),
            Record::NullRun(1) => Ok(NrbfValue::Null),
            _ => Err("unexpected .NET record while reading object member".into()),
        }
    }

    fn read_array_items(&mut self, total: usize) -> Result<Vec<NrbfValue>, String> {
        let mut items = Vec::with_capacity(total.min(1_000_000));
        let mut remaining = total;
        while remaining > 0 {
            match self.read_record()? {
                Record::Value(v) => {
                    items.push(v);
                    remaining -= 1;
                }
                Record::NullRun(n) => {
                    if n == 0 || n > remaining {
                        return Err("invalid .NET null array run".into());
                    }
                    for _ in 0..n {
                        items.push(NrbfValue::Null);
                    }
                    remaining -= n;
                }
                _ => return Err("unexpected .NET record in array".into()),
            }
        }
        Ok(items)
    }

    fn new_object(
        &mut self,
        id: i32,
        meta: Rc<ClassMeta>,
    ) -> Result<Rc<RefCell<NrbfObject>>, String> {
        self.note_id(id);
        let rc = Rc::new(RefCell::new(NrbfObject {
            id,
            meta: meta.clone(),
            values: Vec::new(),
        }));
        self.nodes.insert(id, NodeRef::Object(rc.clone()));
        let mut values = Vec::with_capacity(meta.member_types.len());
        for mt in &meta.member_types {
            values.push(self.read_member_value(mt)?);
        }
        rc.borrow_mut().values = values;
        Ok(rc)
    }

    fn read_array_record(&mut self) -> Result<NrbfValue, String> {
        // record type byte already consumed
        let id = self.r.i32()?;
        self.note_id(id);
        let atype = self.r.byte()?;
        let rank = self.r.i32()?;
        if !(0..=64).contains(&rank) {
            return Err("invalid .NET array rank".into());
        }
        let rank_usize = rank as usize;
        let mut lengths = Vec::with_capacity(rank_usize);
        for _ in 0..rank_usize {
            let n = self.r.i32()?;
            if n < 0 {
                return Err("negative .NET array length".into());
            }
            lengths.push(n);
        }
        let mut lower_bounds = Vec::new();
        if matches!(atype, 3 | 4 | 5) {
            for _ in 0..rank_usize {
                lower_bounds.push(self.r.i32()?);
            }
        }
        let binary_type = self.r.byte()?;
        let info = self.r.type_info(binary_type)?;
        let mut total = 1usize;
        for &n in &lengths {
            total = total
                .checked_mul(n as usize)
                .ok_or_else(|| "oversized .NET array".to_string())?;
        }
        if total > 10_000_000 {
            return Err("oversized .NET array".into());
        }
        let items = if matches!(binary_type, 0 | 7) {
            let TypeInfo::Primitive(kind) = info.clone() else {
                return Err("primitive .NET array has no element type".into());
            };
            let mut v = Vec::with_capacity(total);
            for _ in 0..total {
                v.push(NrbfValue::Prim(self.r.prim(kind)?));
            }
            v
        } else {
            self.read_array_items(total)?
        };
        let rc = Rc::new(RefCell::new(NrbfArray {
            id,
            form: ArrayForm::General,
            array_type: atype,
            rank,
            lengths,
            lower_bounds,
            binary_type,
            type_info: info,
            items,
        }));
        self.nodes.insert(id, NodeRef::Array(rc.clone()));
        Ok(NrbfValue::Array(rc))
    }

    fn read_record(&mut self) -> Result<Record, String> {
        let rt = self.r.byte()?;
        match rt {
            0 => {
                let root_id = self.r.i32()?;
                let _header_id = self.r.i32()?;
                let major = self.r.i32()?;
                let _minor = self.r.i32()?;
                if major > 1 {
                    return Err(format!("unsupported .NET BinaryFormatter version {major}"));
                }
                self.root_id = Some(root_id);
                self.header_seen = true;
                Ok(Record::Header)
            }
            12 => {
                let id = self.r.i32()?;
                let name = self.r.lps()?;
                self.libraries.push((id, name));
                Ok(Record::Library)
            }
            11 => {
                self.end_seen = true;
                Ok(Record::End)
            }
            13 => Ok(Record::NullRun(self.r.byte()? as usize)),
            14 => {
                let n = self.r.i32()?;
                if n < 0 {
                    return Err("negative .NET null count".into());
                }
                Ok(Record::NullRun(n as usize))
            }
            10 => Ok(Record::Value(NrbfValue::Null)),
            9 => Ok(Record::Value(NrbfValue::Ref(self.r.i32()?))),
            6 => {
                let id = self.r.i32()?;
                self.note_id(id);
                let s = self.r.lps()?;
                self.nodes.insert(id, NodeRef::Str(s.clone()));
                Ok(Record::Value(NrbfValue::Str(s)))
            }
            8 => {
                let kind = self.r.byte()?;
                let p = self.r.prim(kind)?;
                Ok(Record::Value(NrbfValue::Boxed(kind, p)))
            }
            4 | 5 => {
                let id = self.r.i32()?;
                self.note_id(id);
                let name = self.r.lps()?;
                let count = self.r.i32()?;
                if !(0..=100_000).contains(&count) {
                    return Err("invalid .NET member count".into());
                }
                let count = count as usize;
                let mut member_names = Vec::with_capacity(count);
                for _ in 0..count {
                    member_names.push(self.r.lps()?);
                }
                let mut bts = Vec::with_capacity(count);
                for _ in 0..count {
                    bts.push(self.r.byte()?);
                }
                let mut member_types = Vec::with_capacity(count);
                for bt in bts {
                    let info = self.r.type_info(bt)?;
                    member_types.push(MemberType {
                        binary_type: bt,
                        info,
                    });
                }
                let assem_id = if rt == 5 { self.r.i32()? } else { 0 };
                let meta = Rc::new(ClassMeta {
                    name,
                    member_names,
                    member_types,
                    assem_id,
                });
                self.class_anchors.insert(id, meta.clone());
                let rc = self.new_object(id, meta)?;
                Ok(Record::Value(NrbfValue::Object(rc)))
            }
            1 => {
                let id = self.r.i32()?;
                let map_id = self.r.i32()?;
                let meta = self
                    .class_anchors
                    .get(&map_id)
                    .cloned()
                    .ok_or_else(|| format!("unknown .NET class metadata id {map_id}"))?;
                let rc = self.new_object(id, meta)?;
                Ok(Record::Value(NrbfValue::Object(rc)))
            }
            2 | 3 => Err("untyped .NET object maps are not supported".into()),
            7 => Ok(Record::Value(self.read_array_record()?)),
            15 => {
                let id = self.r.i32()?;
                self.note_id(id);
                let len = self.r.i32()?;
                if len < 0 {
                    return Err("negative .NET array length".into());
                }
                let kind = self.r.byte()?;
                let mut items = Vec::with_capacity(len as usize);
                for _ in 0..len {
                    items.push(NrbfValue::Prim(self.r.prim(kind)?));
                }
                let rc = Rc::new(RefCell::new(NrbfArray {
                    id,
                    form: ArrayForm::SinglePrimitive,
                    array_type: 0,
                    rank: 1,
                    lengths: vec![len],
                    lower_bounds: Vec::new(),
                    binary_type: 0,
                    type_info: TypeInfo::Primitive(kind),
                    items,
                }));
                self.nodes.insert(id, NodeRef::Array(rc.clone()));
                Ok(Record::Value(NrbfValue::Array(rc)))
            }
            16 | 17 => {
                let id = self.r.i32()?;
                self.note_id(id);
                let len = self.r.i32()?;
                if len < 0 {
                    return Err("negative .NET array length".into());
                }
                let items = self.read_array_items(len as usize)?;
                let (form, bt) = if rt == 16 {
                    (ArrayForm::SingleObject, 2)
                } else {
                    (ArrayForm::SingleString, 1)
                };
                let rc = Rc::new(RefCell::new(NrbfArray {
                    id,
                    form,
                    array_type: 0,
                    rank: 1,
                    lengths: vec![len],
                    lower_bounds: Vec::new(),
                    binary_type: bt,
                    type_info: TypeInfo::None,
                    items,
                }));
                self.nodes.insert(id, NodeRef::Array(rc.clone()));
                Ok(Record::Value(NrbfValue::Array(rc)))
            }
            other => Err(format!("unsupported .NET save record type {other}")),
        }
    }
}

fn resolve_ref_value(v: NrbfValue, nodes: &HashMap<i32, NodeRef>) -> Result<NrbfValue, String> {
    match v {
        NrbfValue::Ref(id) => match nodes.get(&id) {
            Some(NodeRef::Str(s)) => Ok(NrbfValue::Str(s.clone())),
            Some(NodeRef::Object(rc)) => Ok(NrbfValue::Object(rc.clone())),
            Some(NodeRef::Array(rc)) => Ok(NrbfValue::Array(rc.clone())),
            None => Err(format!("missing .NET object reference {id}")),
        },
        other => Ok(other),
    }
}

fn resolve_all_refs(nodes: &HashMap<i32, NodeRef>) -> Result<(), String> {
    let all: Vec<NodeRef> = nodes.values().cloned().collect();
    for node in all {
        match node {
            NodeRef::Object(rc) => {
                let vals = {
                    let mut b = rc.borrow_mut();
                    std::mem::take(&mut b.values)
                };
                let mut out = Vec::with_capacity(vals.len());
                for v in vals {
                    out.push(resolve_ref_value(v, nodes)?);
                }
                rc.borrow_mut().values = out;
            }
            NodeRef::Array(rc) => {
                let vals = {
                    let mut b = rc.borrow_mut();
                    std::mem::take(&mut b.items)
                };
                let mut out = Vec::with_capacity(vals.len());
                for v in vals {
                    out.push(resolve_ref_value(v, nodes)?);
                }
                rc.borrow_mut().items = out;
            }
            NodeRef::Str(_) => {}
        }
    }
    Ok(())
}

pub fn looks_like_nrbf_save(bytes: &[u8]) -> bool {
    bytes.len() >= 17
        && bytes[0] == 0
        && u32::from_le_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]) != 0
        && bytes[5..9] == [0xff, 0xff, 0xff, 0xff]
        && u32::from_le_bytes([bytes[9], bytes[10], bytes[11], bytes[12]]) == 1
        && u32::from_le_bytes([bytes[13], bytes[14], bytes[15], bytes[16]]) == 0
}

