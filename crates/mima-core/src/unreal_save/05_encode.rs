fn write_fstring(out: &mut Vec<u8>, text: &str) {
    if text.is_empty() {
        out.extend_from_slice(&0i32.to_le_bytes());
        return;
    }
    if text.is_ascii() {
        out.extend_from_slice(&((text.len() + 1) as i32).to_le_bytes());
        out.extend_from_slice(text.as_bytes());
        out.push(0);
    } else {
        let units: Vec<u16> = text.encode_utf16().collect();
        out.extend_from_slice(&(-((units.len() + 1) as i32)).to_le_bytes());
        for u in units {
            out.extend_from_slice(&u.to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
}

fn as_i64(v: &Value, what: &str) -> Result<i64, String> {
    v.as_i64()
        .or_else(|| v.as_u64().and_then(|u| i64::try_from(u).ok()))
        .ok_or_else(|| format!("expected integer for {what}"))
}

fn as_u64(v: &Value, what: &str) -> Result<u64, String> {
    v.as_u64()
        .or_else(|| v.as_i64().and_then(|i| u64::try_from(i).ok()))
        .ok_or_else(|| format!("expected unsigned integer for {what}"))
}

fn as_f64(v: &Value, what: &str) -> Result<f64, String> {
    v.as_f64()
        .ok_or_else(|| format!("expected number for {what}"))
}

fn as_str<'a>(v: &'a Value, what: &str) -> Result<&'a str, String> {
    v.as_str()
        .ok_or_else(|| format!("expected string for {what}"))
}

fn encode_property_list(
    props: &[UnrealProperty],
    value: &Value,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    let obj = value
        .as_object()
        .ok_or_else(|| "Unreal property list expects an object".to_string())?;
    for prop in props {
        let val = obj
            .get(&prop.name)
            .ok_or_else(|| format!("missing Unreal save field {}", prop.name))?;
        encode_property(prop, val, out)
            .map_err(|e| format!("{e} (in Unreal field {})", prop.name))?;
    }
    write_fstring(out, "None");
    Ok(())
}

fn encode_property(
    prop: &UnrealProperty,
    value: &Value,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    let mut data = Vec::new();
    let bool_val = encode_value(&prop.kind, value, &mut data)?;
    write_fstring(out, &prop.name);
    write_fstring(out, &prop.type_name);
    out.extend_from_slice(&(data.len() as i32).to_le_bytes());
    out.extend_from_slice(&prop.index.to_le_bytes());
    match &prop.kind {
        UnrealKind::Struct { name, guid, .. } => {
            write_fstring(out, name);
            out.extend_from_slice(guid);
        }
        UnrealKind::Bool => {
            out.push(if bool_val { 1 } else { 0 });
        }
        UnrealKind::UInt8 { enum_name }
        | UnrealKind::Enum { enum_name } => {
            write_fstring(out, enum_name);
        }
        UnrealKind::Array(kind) => {
            let inner = match kind {
                UnrealArrayKind::Scalars { inner_type }
                | UnrealArrayKind::Structs { inner_type, .. }
                | UnrealArrayKind::Raw { inner_type, .. } => inner_type,
            };
            write_fstring(out, inner);
        }
        UnrealKind::Set { inner_type } => {
            write_fstring(out, inner_type);
        }
        UnrealKind::Map {
            key_type,
            value_type,
            ..
        } => {
            write_fstring(out, key_type);
            write_fstring(out, value_type);
        }
        _ => {}
    }
    if let Some(guid) = &prop.property_guid {
        out.push(1);
        out.extend_from_slice(guid);
    } else {
        out.push(0);
    }
    out.extend_from_slice(&data);
    Ok(())
}

