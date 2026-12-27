fn parse_tag_header(r: &mut Reader) -> Result<Option<TagHeader>, String> {
    let name = r.fstr()?;
    if name == "None" {
        return Ok(None);
    }
    let type_name = r.fstr()?;
    let size = r.i32()?;
    if size < 0 {
        return Err("negative Unreal property size".into());
    }
    let index = r.i32()?;
    let mut header = TagHeader {
        name,
        type_name: type_name.clone(),
        size,
        index,
        struct_name: None,
        struct_guid: None,
        bool_val: false,
        enum_name: None,
        inner_type: None,
        map_value_type: None,
        property_guid: None,
        data_start: 0,
        data_end: 0,
    };
    match type_name.as_str() {
        "StructProperty" => {
            header.struct_name = Some(r.fstr()?);
            header.struct_guid = Some(r.guid()?);
        }
        "BoolProperty" => header.bool_val = r.u8()? != 0,
        "ByteProperty" | "EnumProperty" => {
            header.enum_name = Some(r.fstr()?);
        }
        "ArrayProperty" | "SetProperty" => {
            header.inner_type = Some(r.fstr()?);
        }
        "MapProperty" => {
            let key = r.fstr()?;
            let value = r.fstr()?;
            header.inner_type = Some(key);
            header.map_value_type = Some(value);
        }
        _ => {}
    }
    let has_guid = r.u8()?;
    if has_guid != 0 {
        header.property_guid = Some(r.guid()?);
    }
    header.data_start = r.pos;
    header.data_end = header
        .data_start
        .checked_add(size as usize)
        .ok_or_else(|| "Unreal property size overflow".to_string())?;
    if header.data_end > r.end {
        return Err(format!("Unreal property {} exceeds data", header.name));
    }
    Ok(Some(header))
}

fn parse_property_list(
    r: &mut Reader,
    end: usize,
) -> Result<Vec<(UnrealProperty, Value)>, String> {
    if end > r.end {
        return Err("Unreal property list past end".into());
    }
    let mut out = Vec::new();
    while r.pos < end {
        let Some(h) = parse_tag_header(r)? else {
            return Ok(out);
        };
        let (kind, value) = parse_value(r, &h)?;
        if r.pos != h.data_end {
            return Err(format!(
                "Unreal property {} size mismatch ({} != {})",
                h.name, r.pos, h.data_end
            ));
        }
        out.push((
            UnrealProperty {
                name: h.name,
                type_name: h.type_name,
                index: h.index,
                property_guid: h.property_guid,
                kind,
            },
            value,
        ));
    }
    Err("Unreal property list is missing its None terminator".into())
}

fn parse_value(
    r: &mut Reader,
    h: &TagHeader,
) -> Result<(UnrealKind, Value), String> {
    r.pos = h.data_start;
    let (kind, value) = match h.type_name.as_str() {
        "BoolProperty" => (UnrealKind::Bool, Value::Bool(h.bool_val)),
        "Int8Property" => {
            let v = r.u8()? as i8 as i64;
            (UnrealKind::Int8, Value::Number(v.into()))
        }
        "Int16Property" => {
            let b = r.take(2)?;
            let v = i16::from_le_bytes([b[0], b[1]]) as i64;
            (UnrealKind::Int16, Value::Number(v.into()))
        }
        "IntProperty" => {
            let v = r.i32()? as i64;
            (UnrealKind::Int32, Value::Number(v.into()))
        }
        "Int64Property" => {
            let v = r.i64()?;
            (UnrealKind::Int64, Value::Number(v.into()))
        }
        "ByteProperty" => {
            let ename = h.enum_name.clone().unwrap_or_default();
            if h.size == 1 {
                let v = r.u8()?;
                (
                    UnrealKind::UInt8 { enum_name: ename },
                    Value::Number(v.into()),
                )
            } else {
                let v = r.fstr()?;
                (
                    UnrealKind::UInt8 { enum_name: ename },
                    Value::String(v),
                )
            }
        }
        "EnumProperty" => {
            let ename = h.enum_name.clone().unwrap_or_default();
            let v = r.fstr()?;
            (UnrealKind::Enum { enum_name: ename }, Value::String(v))
        }
        "UInt16Property" => {
            let b = r.take(2)?;
            let v = u16::from_le_bytes([b[0], b[1]]) as u64;
            (UnrealKind::UInt16, Value::Number(v.into()))
        }
        "UInt32Property" => {
            let v = r.u32()? as u64;
            (UnrealKind::UInt32, Value::Number(v.into()))
        }
        "UInt64Property" => {
            let v = r.u64()?;
            (UnrealKind::UInt64, Value::Number(v.into()))
        }
        "FloatProperty" => {
            let v = r.f32()? as f64;
            (UnrealKind::Float, num_f64(v)?)
        }
        "DoubleProperty" => {
            let v = r.f64()?;
            (UnrealKind::Double, num_f64(v)?)
        }
        "StrProperty" => (UnrealKind::Str, Value::String(r.fstr()?)),
        "NameProperty" => (UnrealKind::Name, Value::String(r.fstr()?)),
        "TextProperty" => {
            if h.size < 13 {
                return Err("unsupported TextProperty layout".into());
            }
            let prefix = r.take(9)?.to_vec();
            let text = r.fstr()?;
            (UnrealKind::Text { prefix }, Value::String(text))
        }
        "SoftObjectProperty" => {
            let asset = r.fstr()?;
            let sub = r.fstr()?;
            let extra = r.fstr()?;
            (
                UnrealKind::SoftObject { sub, extra },
                Value::String(asset),
            )
        }
        "ArrayProperty" => parse_array(r, h)?,
        "SetProperty" => {
            let inner = h.inner_type.clone().unwrap_or_default();
            let count = r.i32()?;
            if count < 0 {
                return Err("negative Unreal set count".into());
            }
            let mut vals = Vec::with_capacity(count as usize);
            for _ in 0..count {
                vals.push(read_scalar(r, &inner)?);
            }
            (
                UnrealKind::Set {
                    inner_type: inner,
                },
                Value::Array(vals),
            )
        }
        "MapProperty" => parse_map(r, h)?,
        "StructProperty" => parse_struct(r, h)?,
        _ => {
            let bytes = r.take(h.data_end - h.data_start)?.to_vec();
            (
                UnrealKind::Raw { bytes: bytes.clone() },
                Value::String(hex_bytes(&bytes)),
            )
        }
    };
    Ok((kind, value))
}

