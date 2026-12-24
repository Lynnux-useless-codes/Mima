fn encode_nrbf(graph: &NrbfGraph) -> Result<Vec<u8>, String> {
    let mut w = Writer::new(graph.max_id);
    // SerializedStreamHeader
    w.byte(0);
    let root_id = match &graph.root {
        GraphNode::Object(rc) => rc.borrow().id,
        GraphNode::Array(rc) => rc.borrow().id,
    };
    w.i32(root_id);
    w.i32(-1);
    w.i32(1);
    w.i32(0);
    for (id, name) in &graph.libraries {
        w.byte(12);
        w.i32(*id);
        w.lps(name);
    }
    match &graph.root {
        GraphNode::Object(rc) => {
            let ptr = obj_ptr(rc);
            w.emitted.insert(ptr);
            w.write_object_def(rc)?;
        }
        GraphNode::Array(rc) => {
            let ptr = arr_ptr(rc);
            w.emitted.insert(ptr);
            w.write_array_def(rc)?;
        }
    }
    while let Some(node) = w.queue.pop_front() {
        let ptr = match &node {
            GraphNode::Object(rc) => obj_ptr(rc),
            GraphNode::Array(rc) => arr_ptr(rc),
        };
        if w.emitted.contains(&ptr) {
            continue;
        }
        w.emitted.insert(ptr);
        match node {
            GraphNode::Object(rc) => w.write_object_def(&rc)?,
            GraphNode::Array(rc) => w.write_array_def(&rc)?,
        }
    }
    w.byte(11);
    Ok(w.out)
}

// ── JSON conversion and synchronization ────────────────────────────────────

const TAG_OBJ: u8 = 1;
const TAG_ARRAY: u8 = 2;

fn is_list_meta(meta: &ClassMeta) -> bool {
    meta.name.starts_with("System.Collections.Generic.List`1")
}

fn is_enum_obj(obj: &NrbfObject) -> bool {
    obj.meta.member_names.len() == 1
        && obj.meta.member_names[0] == "value__"
        && obj.values.len() == 1
}

fn member_index(meta: &ClassMeta, name: &str) -> Option<usize> {
    meta.member_names.iter().position(|n| n == name)
}

fn prim_to_i64(p: &PrimValue) -> Option<i64> {
    match p {
        PrimValue::Byte(v) => Some(*v as i64),
        PrimValue::Int16(v) => Some(*v as i64),
        PrimValue::Int32(v) => Some(*v as i64),
        PrimValue::Int64(v) => Some(*v),
        PrimValue::SByte(v) => Some(*v as i64),
        PrimValue::UInt16(v) => Some(*v as i64),
        PrimValue::UInt32(v) => Some(*v as i64),
        PrimValue::UInt64(v) => i64::try_from(*v).ok(),
        _ => None,
    }
}

fn prim_to_json(p: &PrimValue) -> Value {
    match p {
        PrimValue::Boolean(b) => Value::Bool(*b),
        PrimValue::Byte(v) => Value::from(*v),
        PrimValue::Char(c) => Value::String(c.to_string()),
        PrimValue::Decimal(s) | PrimValue::Str(s) => Value::String(s.clone()),
        PrimValue::Double(f) => Number::from_f64(*f)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        PrimValue::Int16(v) => Value::from(*v),
        PrimValue::Int32(v) => Value::from(*v),
        PrimValue::Int64(v) => Value::from(*v),
        PrimValue::SByte(v) => Value::from(*v),
        PrimValue::Single(f) => Number::from_f64(*f as f64)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        PrimValue::TimeSpan(v) | PrimValue::DateTime(v) => Value::from(*v),
        PrimValue::UInt16(v) => Value::from(*v),
        PrimValue::UInt32(v) => Value::from(*v),
        PrimValue::UInt64(v) => Value::from(*v),
        PrimValue::Null => Value::Null,
    }
}

fn value_to_json(v: &NrbfValue, visiting: &mut HashSet<(u8, usize)>) -> Result<Value, String> {
    match v {
        NrbfValue::Null | NrbfValue::Ref(_) => Ok(Value::Null),
        NrbfValue::Prim(p) => Ok(prim_to_json(p)),
        NrbfValue::Boxed(_, p) => Ok(prim_to_json(p)),
        NrbfValue::Str(s) => Ok(Value::String(s.clone())),
        NrbfValue::Object(rc) => object_to_json(rc, visiting),
        NrbfValue::Array(rc) => array_to_json(rc, usize::MAX, visiting),
    }
}

fn array_to_json(
    rc: &Rc<RefCell<NrbfArray>>,
    limit: usize,
    visiting: &mut HashSet<(u8, usize)>,
) -> Result<Value, String> {
    let key = (TAG_ARRAY, arr_ptr(rc));
    if !visiting.insert(key) {
        return Ok(Value::Null);
    }
    let items: Vec<NrbfValue> = {
        let b = rc.borrow();
        b.items.iter().take(limit).cloned().collect()
    };
    let mut out = Vec::with_capacity(items.len());
    for item in &items {
        out.push(value_to_json(item, visiting)?);
    }
    visiting.remove(&key);
    Ok(Value::Array(out))
}

fn object_to_json(
    rc: &Rc<RefCell<NrbfObject>>,
    visiting: &mut HashSet<(u8, usize)>,
) -> Result<Value, String> {
    let key = (TAG_OBJ, obj_ptr(rc));
    if !visiting.insert(key) {
        return Ok(Value::Null);
    }
    let obj = rc.borrow();
    if is_list_meta(&obj.meta) {
        let items_i = member_index(&obj.meta, "_items");
        let size_i = member_index(&obj.meta, "_size");
        if let (Some(ii), Some(si)) = (items_i, size_i) {
            if let (Some(NrbfValue::Array(arr)), Some(NrbfValue::Prim(p))) =
                (obj.values.get(ii), obj.values.get(si))
            {
                if let Some(n) = prim_to_i64(p) {
                    if n < 0 {
                        drop(obj);
                        visiting.remove(&key);
                        return Err("negative .NET List size".into());
                    }
                    let arr_len = arr.borrow().items.len();
                    if n as usize > arr_len {
                        drop(obj);
                        visiting.remove(&key);
                        return Err("invalid .NET List size larger than backing array".into());
                    }
                    let arr = arr.clone();
                    drop(obj);
                    let out = array_to_json(&arr, n as usize, visiting)?;
                    visiting.remove(&key);
                    return Ok(out);
                }
            }
        }
    }
    if is_enum_obj(&obj) {
        let out = match obj.values.first() {
            Some(NrbfValue::Prim(p)) | Some(NrbfValue::Boxed(_, p)) => prim_to_json(p),
            Some(v) => value_to_json(v, visiting)?,
            None => Value::Null,
        };
        drop(obj);
        visiting.remove(&key);
        return Ok(out);
    }
    let mut map = Map::new();
    for (i, name) in obj.meta.member_names.iter().enumerate() {
        if let Some(v) = obj.values.get(i) {
            let jv = value_to_json(v, visiting)?;
            map.insert(name.clone(), jv);
        }
    }
    drop(obj);
    visiting.remove(&key);
    Ok(Value::Object(map))
}

fn graph_to_json(graph: &NrbfGraph) -> Result<Value, String> {
    let mut visiting = HashSet::new();
    match &graph.root {
        GraphNode::Object(rc) => object_to_json(rc, &mut visiting),
        GraphNode::Array(rc) => array_to_json(rc, usize::MAX, &mut visiting),
    }
}

fn value_u64(v: &Value, field: &str) -> Result<u64, String> {
    let Value::Number(n) = v else {
        return Err(format!("{field} must be an integer"));
    };
    n.as_u64()
        .or_else(|| n.as_i64().and_then(|i| if i >= 0 { Some(i as u64) } else { None }))
        .ok_or_else(|| format!("{field} must be a non-negative integer"))
}

fn value_i64(v: &Value, field: &str) -> Result<i64, String> {
    let Value::Number(n) = v else {
        return Err(format!("{field} must be an integer"));
    };
    n.as_i64()
        .or_else(|| n.as_u64().and_then(|u| i64::try_from(u).ok()))
        .ok_or_else(|| format!("{field} is out of range"))
}

fn value_f64(v: &Value, field: &str) -> Result<f64, String> {
    let Value::Number(n) = v else {
        return Err(format!("{field} must be a number"));
    };
    n.as_f64()
        .filter(|f| f.is_finite())
        .ok_or_else(|| format!("{field} must be a finite number"))
}

fn prim_from_json(kind: u8, v: &Value, field: &str) -> Result<PrimValue, String> {
    let out = match kind {
        1 => PrimValue::Boolean(match v {
            Value::Bool(b) => *b,
            _ => return Err(format!("{field} must be a boolean")),
        }),
        2 => PrimValue::Byte(
            u8::try_from(value_u64(v, field)?)
                .map_err(|_| format!("{field} is out of range for Byte"))?,
        ),
        3 => {
            let Value::String(s) = v else {
                return Err(format!("{field} must be a character"));
            };
            let mut chars = s.chars();
            let Some(c) = chars.next() else {
                return Err(format!("{field} must be a single character"));
            };
            if chars.next().is_some() || c as u32 > 0xffff || (0xd800..=0xdfff).contains(&(c as u32)) {
                return Err(format!("{field} must be a single UTF-16 character"));
            }
            PrimValue::Char(c)
        }
        5 => {
            let Value::String(s) = v else {
                return Err(format!("{field} must be a decimal string"));
            };
            PrimValue::Decimal(s.clone())
        }
        6 => PrimValue::Double(value_f64(v, field)?),
        7 => PrimValue::Int16(
            i16::try_from(value_i64(v, field)?)
                .map_err(|_| format!("{field} is out of range for Int16"))?,
        ),
        8 => PrimValue::Int32(
            i32::try_from(value_i64(v, field)?)
                .map_err(|_| format!("{field} is out of range for Int32"))?,
        ),
        9 => PrimValue::Int64(value_i64(v, field)?),
        10 => PrimValue::SByte(
            i8::try_from(value_i64(v, field)?)
                .map_err(|_| format!("{field} is out of range for SByte"))?,
        ),
        11 => PrimValue::Single(value_f64(v, field)? as f32),
        12 => PrimValue::TimeSpan(value_i64(v, field)?),
        13 => PrimValue::DateTime(value_i64(v, field)?),
        14 => PrimValue::UInt16(
            u16::try_from(value_u64(v, field)?)
                .map_err(|_| format!("{field} is out of range for UInt16"))?,
        ),
        15 => PrimValue::UInt32(
            u32::try_from(value_u64(v, field)?)
                .map_err(|_| format!("{field} is out of range for UInt32"))?,
        ),
        16 => PrimValue::UInt64(value_u64(v, field)?),
        17 => PrimValue::Null,
        18 => {
            let Value::String(s) = v else {
                return Err(format!("{field} must be a string"));
            };
            PrimValue::Str(s.clone())
        }
        other => return Err(format!("unsupported .NET primitive type {other}")),
    };
    Ok(out)
}

fn update_primitive(p: &mut PrimValue, new: &Value, field: &str) -> Result<(), String> {
    *p = prim_from_json(p.kind(), new, field)?;
    Ok(())
}

fn make_new_element(arr: &NrbfArray, value: &Value, field: &str) -> Result<NrbfValue, String> {
    if value.is_null() {
        return Ok(NrbfValue::Null);
    }
    match arr.binary_type {
        0 | 7 => {
            let TypeInfo::Primitive(kind) = arr.type_info else {
                return Err(format!("{field}: array has no primitive element type"));
            };
            Ok(NrbfValue::Prim(prim_from_json(kind, value, field)?))
        }
        1 => match value {
            Value::String(s) => Ok(NrbfValue::Str(s.clone())),
            _ => Err(format!("{field}: expected string array item")),
        },
        2 | 3 | 4 | 5 | 6 => {
            Err("Adding object/array items to .NET collections is not supported yet".into())
        }
        other => Err(format!("unsupported .NET array element type {other}")),
    }
}

fn make_member_value(
    mt: &MemberType,
    value: &Value,
    field: &str,
) -> Result<NrbfValue, String> {
    if value.is_null() {
        return Ok(NrbfValue::Null);
    }
    match mt.binary_type {
        0 => {
            let TypeInfo::Primitive(kind) = mt.info else {
                return Err(format!("{field}: primitive .NET field has no type info"));
            };
            Ok(NrbfValue::Prim(prim_from_json(kind, value, field)?))
        }
        1 => match value {
            Value::String(s) => Ok(NrbfValue::Str(s.clone())),
            _ => Err(format!("{field} must be a string")),
        },
        _ => Err(format!(
            "{field}: setting this null .NET field to a non-null value is not supported"
        )),
    }
}

