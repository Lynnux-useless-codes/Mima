fn encode_value(
    kind: &UnrealKind,
    value: &Value,
    out: &mut Vec<u8>,
) -> Result<bool, String> {
    match kind {
        UnrealKind::Bool => Ok(value
            .as_bool()
            .ok_or_else(|| "expected bool value".to_string())?),
        UnrealKind::Int8 => {
            let n = as_i64(value, "Int8")? as i8;
            out.push(n as u8);
            Ok(false)
        }
        UnrealKind::Int16 => {
            let n = as_i64(value, "Int16")? as i16;
            out.extend_from_slice(&n.to_le_bytes());
            Ok(false)
        }
        UnrealKind::Int32 => {
            let n = as_i64(value, "Int32")? as i32;
            out.extend_from_slice(&n.to_le_bytes());
            Ok(false)
        }
        UnrealKind::Int64 => {
            let n = as_i64(value, "Int64")?;
            out.extend_from_slice(&n.to_le_bytes());
            Ok(false)
        }
        UnrealKind::UInt8 { .. } => {
            if let Some(n) = value.as_u64() {
                let n = u8::try_from(n)
                    .map_err(|_| "ByteProperty value out of range".to_string())?;
                out.push(n);
            } else {
                write_fstring(out, as_str(value, "ByteProperty")?);
            }
            Ok(false)
        }
        UnrealKind::UInt16 => {
            let n = u16::try_from(as_u64(value, "UInt16")?)
                .map_err(|_| "UInt16 value out of range".to_string())?;
            out.extend_from_slice(&n.to_le_bytes());
            Ok(false)
        }
        UnrealKind::UInt32 => {
            let n = u32::try_from(as_u64(value, "UInt32")?)
                .map_err(|_| "UInt32 value out of range".to_string())?;
            out.extend_from_slice(&n.to_le_bytes());
            Ok(false)
        }
        UnrealKind::UInt64 => {
            let n = as_u64(value, "UInt64")?;
            out.extend_from_slice(&n.to_le_bytes());
            Ok(false)
        }
        UnrealKind::Float => {
            let n = as_f64(value, "Float")? as f32;
            out.extend_from_slice(&n.to_le_bytes());
            Ok(false)
        }
        UnrealKind::Double => {
            let n = as_f64(value, "Double")?;
            out.extend_from_slice(&n.to_le_bytes());
            Ok(false)
        }
        UnrealKind::Str => {
            write_fstring(out, as_str(value, "StrProperty")?);
            Ok(false)
        }
        UnrealKind::Name => {
            write_fstring(out, as_str(value, "NameProperty")?);
            Ok(false)
        }
        UnrealKind::Enum { .. } => {
            write_fstring(out, as_str(value, "EnumProperty")?);
            Ok(false)
        }
        UnrealKind::Text { prefix } => {
            out.extend_from_slice(prefix);
            write_fstring(out, as_str(value, "TextProperty")?);
            Ok(false)
        }
        UnrealKind::SoftObject { sub, extra } => {
            write_fstring(out, as_str(value, "SoftObjectProperty")?);
            write_fstring(out, sub);
            write_fstring(out, extra);
            Ok(false)
        }
        UnrealKind::Struct { body, .. } => {
            match body {
                UnrealStructBody::Properties(props) => {
                    encode_property_list(props, value, out)?;
                }
                UnrealStructBody::DateTime => {
                    let n = as_i64(value, "DateTime")?;
                    out.extend_from_slice(&n.to_le_bytes());
                }
                UnrealStructBody::GameplayTagContainer => {
                    let tags = value
                        .as_array()
                        .ok_or_else(|| "expected tag array".to_string())?;
                    out.extend_from_slice(&(tags.len() as i32).to_le_bytes());
                    for tag in tags {
                        write_fstring(out, as_str(tag, "GameplayTag")?);
                    }
                }
                UnrealStructBody::Raw => {
                    return Err("raw Unreal struct cannot be edited".into())
                }
            }
            Ok(false)
        }
        UnrealKind::Array(kind) => {
            if let UnrealArrayKind::Scalars { inner_type } = kind {
                if inner_type == "ByteProperty" {
                    use base64::Engine as _;
                    let raw = if let Some(s) = value.as_str() {
                        base64::engine::general_purpose::STANDARD
                            .decode(s)
                            .map_err(|_| "invalid base64 in Unreal byte array".to_string())?
                    } else if let Some(items) = value.as_array() {
                        let mut raw = Vec::with_capacity(items.len());
                        for item in items {
                            let n = item
                                .as_u64()
                                .ok_or_else(|| "expected byte array".to_string())?;
                            raw.push(
                                u8::try_from(n)
                                    .map_err(|_| "byte array value out of range".to_string())?,
                            );
                        }
                        raw
                    } else {
                        return Err("expected base64 byte array".into());
                    };
                    out.extend_from_slice(&(raw.len() as i32).to_le_bytes());
                    out.extend_from_slice(&raw);
                    return Ok(false);
                }
            }
            let array = value
                .as_array()
                .ok_or_else(|| "expected array value".to_string())?;
            match kind {
                UnrealArrayKind::Scalars { inner_type } => {
                    out.extend_from_slice(&(array.len() as i32).to_le_bytes());
                    for item in array {
                        encode_scalar(inner_type, item, out)?;
                    }
                }
                UnrealArrayKind::Structs {
                    sub_name,
                    sub_index,
                    sub_property_guid,
                    struct_name,
                    struct_guid,
                    elements,
                    ..
                } => {
                    if array.len() != elements.len() {
                        return Err(
                            "Unreal struct array length cannot be changed".into()
                        );
                    }
                    out.extend_from_slice(&(array.len() as i32).to_le_bytes());
                    let mut element_bytes = Vec::new();
                    for (item, schema) in array.iter().zip(elements.iter()) {
                        encode_property_list(schema, item, &mut element_bytes)?;
                    }
                    write_fstring(out, sub_name);
                    write_fstring(out, "StructProperty");
                    out.extend_from_slice(&(element_bytes.len() as i32).to_le_bytes());
                    out.extend_from_slice(&sub_index.to_le_bytes());
                    write_fstring(out, struct_name);
                    out.extend_from_slice(struct_guid);
                    if let Some(guid) = sub_property_guid {
                        out.push(1);
                        out.extend_from_slice(guid);
                    } else {
                        out.push(0);
                    }
                    out.extend_from_slice(&element_bytes);
                }
                UnrealArrayKind::Raw { bytes, .. } => {
                    out.extend_from_slice(bytes);
                }
            }
            Ok(false)
        }
        UnrealKind::Set { inner_type } => {
            let array = value
                .as_array()
                .ok_or_else(|| "expected set array".to_string())?;
            out.extend_from_slice(&(array.len() as i32).to_le_bytes());
            for item in array {
                encode_scalar(inner_type, item, out)?;
            }
            Ok(false)
        }
        UnrealKind::Map {
            key_type,
            value_type,
            lead,
        } => {
            let map = value
                .as_object()
                .ok_or_else(|| "expected map object".to_string())?;
            out.extend_from_slice(lead);
            out.extend_from_slice(&(map.len() as i32).to_le_bytes());
            for (key, val) in map {
                let key_val = if key_type == "NameProperty"
                    || key_type == "StrProperty"
                    || key_type == "EnumProperty"
                {
                    Value::String(key.clone())
                } else if key_type == "FloatProperty"
                    || key_type == "DoubleProperty"
                {
                    let n: f64 = key
                        .parse()
                        .map_err(|_| format!("bad numeric map key {key:?}"))?;
                    Number::from_f64(n)
                        .map(Value::Number)
                        .ok_or_else(|| format!("bad numeric map key {key:?}"))?
                } else if key_type == "IntProperty"
                    || key_type == "UInt32Property"
                    || key_type == "Int64Property"
                    || key_type == "UInt64Property"
                {
                    let n: i64 = key
                        .parse()
                        .map_err(|_| format!("bad map key {key:?}"))?;
                    Value::Number(n.into())
                } else {
                    Value::String(key.clone())
                };
                encode_scalar(key_type, &key_val, out)?;
                encode_scalar(value_type, val, out)?;
            }
            Ok(false)
        }
        UnrealKind::Raw { bytes } => {
            if let Some(s) = value.as_str() {
                if let Some(decoded) = decode_hex(s) {
                    out.extend_from_slice(&decoded);
                } else {
                    out.extend_from_slice(bytes);
                }
            } else {
                out.extend_from_slice(bytes);
            }
            Ok(false)
        }
    }
}

