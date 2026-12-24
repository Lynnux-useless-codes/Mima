fn rvalue_to_json(v: &RValue, visiting: &mut HashSet<(u8, usize)>) -> Option<Value> {
    match v {
        RValue::None | RValue::Global(_) | RValue::Bytes(_) | RValue::Set(_) => None,
        RValue::Bool(b) => Some(Value::Bool(*b)),
        RValue::Int(n) => {
            if let Some(i) = n.to_i64() {
                Some(Value::Number(i.into()))
            } else {
                n.to_u64().map(|u| Value::Number(u.into()))
            }
        }
        RValue::Float(f) => serde_json::Number::from_f64(*f).map(Value::Number),
        RValue::Str(s) => Some(Value::String(s.to_string())),
        RValue::Tuple(t) => {
            let key = (6u8, Rc::as_ptr(t) as usize);
            if !visiting.insert(key) {
                return None;
            }
            let arr = t
                .iter()
                .map(|x| rvalue_to_json(x, visiting).unwrap_or(Value::Null))
                .collect();
            visiting.remove(&key);
            Some(Value::Array(arr))
        }
        RValue::List(l) => {
            let key = (TAG_LIST, Rc::as_ptr(l) as usize);
            if !visiting.insert(key) {
                return None;
            }
            let arr = l
                .borrow()
                .iter()
                .map(|x| rvalue_to_json(x, visiting).unwrap_or(Value::Null))
                .collect();
            visiting.remove(&key);
            Some(Value::Array(arr))
        }
        RValue::Dict(d) => {
            let key = (TAG_DICT, Rc::as_ptr(d) as usize);
            if !visiting.insert(key) {
                return None;
            }
            let mut map = Map::new();
            for (k, val) in d.borrow().iter() {
                let Some(ks) = rvalue_key_string(k) else {
                    continue;
                };
                let jv = rvalue_to_json(val, visiting).unwrap_or(Value::Null);
                map.insert(ks, jv);
            }
            visiting.remove(&key);
            Some(Value::Object(map))
        }
        RValue::Object(o) => {
            let kind = object_container_kind(&o.borrow());
            let key = (TAG_OBJECT, Rc::as_ptr(o) as usize);
            match kind {
                Some(ContainerKind::List) => {
                    if !visiting.insert(key) {
                        return None;
                    }
                    let arr = o
                        .borrow()
                        .list_items
                        .iter()
                        .map(|x| rvalue_to_json(x, visiting).unwrap_or(Value::Null))
                        .collect();
                    visiting.remove(&key);
                    Some(Value::Array(arr))
                }
                Some(ContainerKind::Dict) => {
                    if !visiting.insert(key) {
                        return None;
                    }
                    let mut map = Map::new();
                    for (k, val) in o.borrow().dict_items.iter() {
                        let Some(ks) = rvalue_key_string(k) else {
                            continue;
                        };
                        let jv = rvalue_to_json(val, visiting).unwrap_or(Value::Null);
                        map.insert(ks, jv);
                    }
                    visiting.remove(&key);
                    Some(Value::Object(map))
                }
                None => None,
            }
        }
    }
}

fn json_has_editable(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Array(a) => a.is_empty() || a.iter().any(json_has_editable),
        Value::Object(o) => o.is_empty() || o.values().any(json_has_editable),
        _ => true,
    }
}

fn roots_to_json(top: &RValue) -> Result<Value, String> {
    let RValue::Tuple(t) = top else {
        return Err("Ren'Py save log is not a (roots, log) tuple".into());
    };
    let Some(RValue::Dict(roots)) = t.first() else {
        return Err("Ren'Py save roots are not a dict".into());
    };
    let mut out = Map::new();
    let mut visiting = HashSet::new();
    for (k, v) in roots.borrow().iter() {
        let Some(key) = rvalue_key_string(k) else {
            continue;
        };
        if let Some(json) = rvalue_to_json(v, &mut visiting) {
            if json_has_editable(&json) {
                out.insert(key, json);
            }
        }
    }
    Ok(Value::Object(out))
}

fn json_to_rvalue(v: &Value) -> Result<RValue, String> {
    Ok(match v {
        Value::Null => RValue::None,
        Value::Bool(b) => RValue::Bool(*b),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                RValue::Int(BigInt::from(i))
            } else if let Some(u) = n.as_u64() {
                RValue::Int(BigInt::from(u))
            } else {
                RValue::Float(n.as_f64().ok_or_else(|| "invalid JSON number".to_string())?)
            }
        }
        Value::String(s) => RValue::Str(Rc::from(s.as_str())),
        Value::Array(items) => {
            let mut list_items = Vec::with_capacity(items.len());
            for item in items {
                list_items.push(json_to_rvalue(item)?);
            }
            RValue::Object(Rc::new(RefCell::new(RObject {
                kind: ObjectKind::NewObj,
                ctor: RValue::Global(Rc::from("renpy.revertable.RevertableList")),
                args: Vec::new(),
                kwargs: None,
                state: None,
                list_items,
                dict_items: Vec::new(),
                set_items: Vec::new(),
            })))
        }
        Value::Object(map) => {
            let mut dict_items = Vec::with_capacity(map.len());
            for (k, item) in map {
                dict_items.push((
                    RValue::Str(Rc::from(k.as_str())),
                    json_to_rvalue(item)?,
                ));
            }
            RValue::Object(Rc::new(RefCell::new(RObject {
                kind: ObjectKind::NewObj,
                ctor: RValue::Global(Rc::from("renpy.revertable.RevertableDict")),
                args: Vec::new(),
                kwargs: None,
                state: None,
                list_items: Vec::new(),
                dict_items,
                set_items: Vec::new(),
            })))
        }
    })
}

fn sync_list_items(items: &mut Vec<RValue>, arr: &[Value]) -> Result<(), String> {
    for (i, new_val) in arr.iter().enumerate() {
        if new_val.is_null() {
            continue;
        }
        if i < items.len() {
            sync_value(&mut items[i], new_val)?;
        } else {
            items.push(json_to_rvalue(new_val)?);
        }
    }
    Ok(())
}

fn sync_dict_entries(
    entries: &mut Vec<(RValue, RValue)>,
    map: &Map<String, Value>,
) -> Result<(), String> {
    for (key, new_val) in map {
        if let Some(pos) = entries
            .iter()
            .position(|(k, _)| rvalue_key_string(k).as_deref() == Some(key.as_str()))
        {
            if !new_val.is_null() {
                sync_value(&mut entries[pos].1, new_val)?;
            }
        } else if !new_val.is_null() {
            entries.push((
                RValue::Str(Rc::from(key.as_str())),
                json_to_rvalue(new_val)?,
            ));
        }
    }
    Ok(())
}

fn sync_value(slot: &mut RValue, new_val: &Value) -> Result<(), String> {
    if new_val.is_null() {
        return Ok(());
    }
    match slot {
        RValue::None => {
            *slot = json_to_rvalue(new_val)?;
            Ok(())
        }
        RValue::Bool(b) => match new_val {
            Value::Bool(nb) => {
                *b = *nb;
                Ok(())
            }
            _ => Err("expected bool value for Ren'Py save field".into()),
        },
        RValue::Int(i) => match new_val {
            Value::Number(n) => {
                if let Some(v) = n.as_i64() {
                    *i = BigInt::from(v);
                } else if let Some(v) = n.as_u64() {
                    *i = BigInt::from(v);
                } else {
                    return Err("expected integer value for Ren'Py save field".into());
                }
                Ok(())
            }
            _ => Err("expected integer value for Ren'Py save field".into()),
        },
        RValue::Float(f) => match new_val {
            Value::Number(n) => {
                *f = n
                    .as_f64()
                    .filter(|x| x.is_finite())
                    .ok_or_else(|| "expected finite number for Ren'Py save field".to_string())?;
                Ok(())
            }
            _ => Err("expected number for Ren'Py save field".into()),
        },
        RValue::Str(s) => match new_val {
            Value::String(ns) => {
                *s = Rc::from(ns.as_str());
                Ok(())
            }
            _ => Err("expected string value for Ren'Py save field".into()),
        },
        RValue::Tuple(t) => {
            let Value::Array(arr) = new_val else {
                return Err("expected array for Ren'Py save tuple".into());
            };
            let old = t.clone();
            let mut out = Vec::with_capacity(old.len().max(arr.len()));
            for (i, nv) in arr.iter().enumerate() {
                if i < old.len() {
                    if nv.is_null() {
                        out.push(old[i].clone());
                    } else {
                        let mut item = old[i].clone();
                        sync_value(&mut item, nv)?;
                        out.push(item);
                    }
                } else if !nv.is_null() {
                    out.push(json_to_rvalue(nv)?);
                }
            }
            for item in old.iter().skip(arr.len()) {
                out.push(item.clone());
            }
            *slot = RValue::Tuple(Rc::new(out));
            Ok(())
        }
        RValue::List(l) => {
            let Value::Array(arr) = new_val else {
                return Err("expected array for Ren'Py save list".into());
            };
            let mut items = l.borrow_mut();
            sync_list_items(&mut items, arr)
        }
        RValue::Dict(d) => {
            let Value::Object(map) = new_val else {
                return Err("expected object for Ren'Py save dict".into());
            };
            let mut entries = d.borrow_mut();
            sync_dict_entries(&mut entries, map)
        }
        RValue::Object(o) => {
            let kind = object_container_kind(&o.borrow());
            match kind {
                Some(ContainerKind::List) => {
                    let Value::Array(arr) = new_val else {
                        return Err("expected array for Ren'Py save list".into());
                    };
                    let mut obj = o.borrow_mut();
                    sync_list_items(&mut obj.list_items, arr)
                }
                Some(ContainerKind::Dict) => {
                    let Value::Object(map) = new_val else {
                        return Err("expected object for Ren'Py save dict".into());
                    };
                    let mut obj = o.borrow_mut();
                    sync_dict_entries(&mut obj.dict_items, map)
                }
                None => {
                    // Opaque custom classes were hidden from the JSON tree.
                    Ok(())
                }
            }
        }
        RValue::Global(_) | RValue::Bytes(_) | RValue::Set(_) => Ok(()),
    }
}

