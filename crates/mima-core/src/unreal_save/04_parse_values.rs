fn parse_array(
    r: &mut Reader,
    h: &TagHeader,
) -> Result<(UnrealKind, Value), String> {
    let inner = h.inner_type.clone().unwrap_or_default();
    let count = r.i32()?;
    if count < 0 {
        return Err("negative Unreal array count".into());
    }
    if inner == "StructProperty" {
        let Some(sub) = parse_tag_header(r)? else {
            return Err("missing Unreal struct-array tag".into());
        };
        if sub.type_name != "StructProperty" || sub.data_end != h.data_end {
            return Err("bad Unreal struct-array metadata".into());
        }
        let struct_name = sub.struct_name.clone().unwrap_or_default();
        let struct_guid = sub.struct_guid.unwrap_or([0u8; 16]);
        let mut elements_meta = Vec::with_capacity(count as usize);
        let mut elements_json = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let pairs = parse_property_list(r, sub.data_end)?;
            let (props, value) = split_props(pairs);
            elements_meta.push(props);
            elements_json.push(value);
        }
        if r.pos != sub.data_end {
            return Err("Unreal struct-array element overrun".into());
        }
        return Ok((
            UnrealKind::Array(UnrealArrayKind::Structs {
                inner_type: inner,
                sub_name: sub.name,
                sub_index: sub.index,
                sub_property_guid: sub.property_guid,
                struct_name,
                struct_guid,
                elements: elements_meta,
            }),
            Value::Array(elements_json),
        ));
    }
    if inner == "ByteProperty" {
        let raw = r.take(count as usize)?;
        let encoded = {
            use base64::Engine as _;
            base64::engine::general_purpose::STANDARD.encode(raw)
        };
        return Ok((
            UnrealKind::Array(UnrealArrayKind::Scalars {
                inner_type: inner,
            }),
            Value::String(encoded),
        ));
    }
    let mut vals = Vec::new();
    for _ in 0..count {
        vals.push(read_scalar(r, &inner)?);
    }
    Ok((
        UnrealKind::Array(UnrealArrayKind::Scalars {
            inner_type: inner,
        }),
        Value::Array(vals),
    ))
}

fn parse_map(
    r: &mut Reader,
    h: &TagHeader,
) -> Result<(UnrealKind, Value), String> {
    let lead_raw = r.take(4)?;
    let mut lead = [0u8; 4];
    lead.copy_from_slice(lead_raw);
    let key_type = h.inner_type.clone().unwrap_or_default();
    let value_type = h.map_value_type.clone().unwrap_or_default();
    let count = r.i32()?;
    if count < 0 {
        return Err("negative Unreal map count".into());
    }
    let mut map = Map::new();
    for _ in 0..count {
        let key_value = read_scalar(r, &key_type)?;
        let key = match key_value {
            Value::String(s) => s,
            Value::Number(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
            _ => return Err("unsupported Unreal map key".into()),
        };
        let value = read_scalar(r, &value_type)?;
        map.insert(key, value);
    }
    Ok((
        UnrealKind::Map {
            key_type,
            value_type,
            lead,
        },
        Value::Object(map),
    ))
}

fn parse_struct(
    r: &mut Reader,
    h: &TagHeader,
) -> Result<(UnrealKind, Value), String> {
    let name = h.struct_name.clone().unwrap_or_default();
    let guid = h.struct_guid.unwrap_or([0u8; 16]);
    let (body, value) = match name.as_str() {
        "DateTime" => {
            let v = r.i64()?;
            (UnrealStructBody::DateTime, Value::Number(v.into()))
        }
        "GameplayTagContainer" => {
            let count = r.i32()?;
            if count < 0 {
                return Err("negative gameplay tag count".into());
            }
            let mut tags = Vec::with_capacity(count as usize);
            for _ in 0..count {
                tags.push(Value::String(r.fstr()?));
            }
            (UnrealStructBody::GameplayTagContainer, Value::Array(tags))
        }
        _ => {
            let pairs = parse_property_list(r, h.data_end)?;
            let (props, value) = split_props(pairs);
            (UnrealStructBody::Properties(props), value)
        }
    };
    Ok((
        UnrealKind::Struct { name, guid, body },
        value,
    ))
}

fn read_scalar(r: &mut Reader, type_name: &str) -> Result<Value, String> {
    match type_name {
        "NameProperty" | "StrProperty" | "EnumProperty" => {
            Ok(Value::String(r.fstr()?))
        }
        "IntProperty" => Ok(Value::Number((r.i32()? as i64).into())),
        "UInt32Property" => Ok(Value::Number((r.u32()? as u64).into())),
        "Int64Property" => Ok(Value::Number(r.i64()?.into())),
        "UInt64Property" => Ok(Value::Number(r.u64()?.into())),
        "FloatProperty" => num_f64(r.f32()? as f64),
        "DoubleProperty" => num_f64(r.f64()?),
        "BoolProperty" => Ok(Value::Bool(r.u8()? != 0)),
        "ByteProperty" => Ok(Value::Number(r.u8()?.into())),
        other => Err(format!("unsupported Unreal scalar type {other}")),
    }
}

fn hex_bytes(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}
