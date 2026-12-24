fn sync_value(
    slot: &mut NrbfValue,
    new: &Value,
    old: &Value,
    field: &str,
) -> Result<(), String> {
    if new == old {
        return Ok(());
    }
    if new.is_null() && !matches!(slot, NrbfValue::Null) {
        return Ok(());
    }
    match slot {
        NrbfValue::Null => Ok(()),
        NrbfValue::Prim(p) => update_primitive(p, new, field),
        NrbfValue::Boxed(_, p) => update_primitive(p, new, field),
        NrbfValue::Str(s) => match new {
            Value::String(ns) => {
                *s = ns.clone();
                Ok(())
            }
            _ => Err(format!("{field} must be a string")),
        },
        NrbfValue::Ref(id) => Err(format!("unresolved .NET reference {id}")),
        NrbfValue::Object(rc) => {
            let rc = rc.clone();
            let (list, enm) = {
                let b = rc.borrow();
                (is_list_meta(&b.meta), is_enum_obj(&b))
            };
            if list {
                sync_list(&rc, new, old, field)
            } else if enm {
                let mut vals = {
                    let mut b = rc.borrow_mut();
                    std::mem::take(&mut b.values)
                };
                let mut slot = vals
                    .first()
                    .cloned()
                    .ok_or_else(|| format!("{field}: invalid enum object"))?;
                let res = sync_value(&mut slot, new, old, field);
                if !vals.is_empty() {
                    vals[0] = slot;
                }
                rc.borrow_mut().values = vals;
                res
            } else {
                sync_object(&rc, new, old, field)
            }
        }
        NrbfValue::Array(rc) => {
            let rc = rc.clone();
            sync_array(&rc, new, old, field)
        }
    }
}

fn sync_object(
    rc: &Rc<RefCell<NrbfObject>>,
    new: &Value,
    old: &Value,
    field: &str,
) -> Result<(), String> {
    let new_map = new
        .as_object()
        .ok_or_else(|| format!("{field}: expected object for .NET type"))?;
    let old_map = old.as_object();
    let (meta, mut values) = {
        let mut b = rc.borrow_mut();
        (b.meta.clone(), std::mem::take(&mut b.values))
    };
    // Reject adding/removing members on fixed .NET object classes.
    for k in new_map.keys() {
        if member_index(&meta, k).is_none() {
            rc.borrow_mut().values = values;
            return Err(format!(
                "Adding field {:?} to .NET type {} is not supported",
                k, meta.name
            ));
        }
    }
    for (i, name) in meta.member_names.iter().enumerate() {
        let new_m = new_map.get(name);
        let old_m = old_map.and_then(|m| m.get(name));
        let (Some(nv), Some(ov)) = (new_m, old_m) else {
            continue;
        };
        if nv == ov {
            continue;
        }
        if i >= values.len() {
            rc.borrow_mut().values = values;
            return Err(format!(
                "{field}.{name}: member missing from .NET object graph"
            ));
        }
        let mut slot = std::mem::replace(&mut values[i], NrbfValue::Null);
        let res = if matches!(slot, NrbfValue::Null) && !nv.is_null() {
            match meta.member_types.get(i) {
                Some(mt) => match make_member_value(mt, nv, &format!("{field}.{name}")) {
                    Ok(v) => {
                        slot = v;
                        Ok(())
                    }
                    Err(e) => Err(e),
                },
                None => Err(format!("{field}.{name}: .NET member type missing")),
            }
        } else {
            sync_value(&mut slot, nv, ov, &format!("{field}.{name}"))
        };
        values[i] = slot;
        if let Err(e) = res {
            rc.borrow_mut().values = values;
            return Err(e);
        }
    }
    rc.borrow_mut().values = values;
    Ok(())
}

fn sync_list(
    rc: &Rc<RefCell<NrbfObject>>,
    new: &Value,
    old: &Value,
    field: &str,
) -> Result<(), String> {
    let new_arr = new
        .as_array()
        .ok_or_else(|| format!("{field}: expected array for .NET List"))?;
    let old_arr = old
        .as_array()
        .ok_or_else(|| format!("{field}: old .NET List value is not an array"))?;
    if new_arr.len() < old_arr.len() {
        return Err(format!("{field}: removing .NET list items is not supported"));
    }
    let (items_rc, size_idx) = {
        let obj = rc.borrow();
        let items_idx = member_index(&obj.meta, "_items")
            .ok_or_else(|| format!("{field}: .NET List has no _items"))?;
        let size_idx = member_index(&obj.meta, "_size")
            .ok_or_else(|| format!("{field}: .NET List has no _size"))?;
        let items_rc = match obj.values.get(items_idx) {
            Some(NrbfValue::Array(a)) => a.clone(),
            _ => return Err(format!("{field}: .NET List _items is not an array")),
        };
        (items_rc, size_idx)
    };
    let mut items = items_rc.borrow().items.clone();
    let elem_info = {
        let a = items_rc.borrow();
        (a.binary_type, a.type_info.clone())
    };
    let elem_type_arr = NrbfArray {
        id: 0,
        form: ArrayForm::General,
        array_type: 0,
        rank: 1,
        lengths: vec![],
        lower_bounds: vec![],
        binary_type: elem_info.0,
        type_info: elem_info.1,
        items: Vec::new(),
    };
    for i in 0..old_arr.len() {
        if new_arr[i] == old_arr[i] {
            continue;
        }
        if i >= items.len() {
            return Err(format!("{field}[{i}]: .NET list item missing"));
        }
        let mut slot = std::mem::replace(&mut items[i], NrbfValue::Null);
        let res = if matches!(slot, NrbfValue::Null) && !new_arr[i].is_null() {
            match make_new_element(&elem_type_arr, &new_arr[i], &format!("{field}[{i}]")) {
                Ok(v) => {
                    slot = v;
                    Ok(())
                }
                Err(e) => Err(e),
            }
        } else {
            sync_value(&mut slot, &new_arr[i], &old_arr[i], &format!("{field}[{i}]"))
        };
        items[i] = slot;
        res?;
    }
    if new_arr.len() > old_arr.len() {
        for i in old_arr.len()..new_arr.len() {
            let item = make_new_element(&elem_type_arr, &new_arr[i], &format!("{field}[{i}]"))?;
            if i < items.len() {
                items[i] = item;
            } else {
                items.push(item);
            }
        }
    }
    {
        let mut a = items_rc.borrow_mut();
        let old_capacity = a.items.len();
        a.items = items;
        if a.items.len() != old_capacity {
            let len = a.items.len() as i32;
            if a.rank == 1 {
                if let Some(first) = a.lengths.first_mut() {
                    *first = len;
                }
            }
        }
    }
    let mut obj = rc.borrow_mut();
    if size_idx >= obj.values.len() {
        return Err(format!("{field}: .NET List size field missing"));
    }
    if let NrbfValue::Prim(p) = obj.values.get_mut(size_idx).unwrap() {
        update_primitive(p, &Value::from(new_arr.len() as i64), &format!("{field}._size"))?;
    }
    Ok(())
}

fn sync_array(
    rc: &Rc<RefCell<NrbfArray>>,
    new: &Value,
    old: &Value,
    field: &str,
) -> Result<(), String> {
    let new_arr = new
        .as_array()
        .ok_or_else(|| format!("{field}: expected array for .NET array"))?;
    let old_arr = old
        .as_array()
        .ok_or_else(|| format!("{field}: old .NET array is not an array"))?;
    if new_arr.len() < old_arr.len() {
        return Err(format!("{field}: removing .NET array items is not supported"));
    }
    let (mut items, shape) = {
        let mut b = rc.borrow_mut();
        (std::mem::take(&mut b.items), (
            b.binary_type,
            b.type_info.clone(),
            b.rank,
        ))
    };
    let arr_meta = NrbfArray {
        id: 0,
        form: ArrayForm::General,
        array_type: 0,
        rank: 1,
        lengths: vec![],
        lower_bounds: vec![],
        binary_type: shape.0,
        type_info: shape.1.clone(),
        items: Vec::new(),
    };
    for i in 0..old_arr.len() {
        if new_arr[i] == old_arr[i] {
            continue;
        }
        if i >= items.len() {
            rc.borrow_mut().items = items;
            return Err(format!("{field}[{i}]: .NET array item missing"));
        }
        let mut slot = std::mem::replace(&mut items[i], NrbfValue::Null);
        let res = if matches!(slot, NrbfValue::Null) && !new_arr[i].is_null() {
            match make_new_element(&arr_meta, &new_arr[i], &format!("{field}[{i}]")) {
                Ok(v) => {
                    slot = v;
                    Ok(())
                }
                Err(e) => Err(e),
            }
        } else {
            sync_value(&mut slot, &new_arr[i], &old_arr[i], &format!("{field}[{i}]"))
        };
        items[i] = slot;
        if let Err(e) = res {
            rc.borrow_mut().items = items;
            return Err(e);
        }
    }
    if new_arr.len() > old_arr.len() {
        for i in old_arr.len()..new_arr.len() {
            let item = match make_new_element(&arr_meta, &new_arr[i], &format!("{field}[{i}]")) {
                Ok(v) => v,
                Err(e) => {
                    rc.borrow_mut().items = items;
                    return Err(e);
                }
            };
            items.push(item);
        }
    }
    let mut b = rc.borrow_mut();
    let old_len = b.items.len();
    b.items = items;
    if shape.2 == 1 && b.items.len() != old_len {
        let len = b.items.len() as i32;
        if let Some(first) = b.lengths.first_mut() {
            *first = len;
        } else {
            b.lengths = vec![len];
        }
    }
    Ok(())
}

fn sync_graph(graph: &mut NrbfGraph, old_root: &Value, new_root: &Value) -> Result<(), String> {
    match &graph.root {
        GraphNode::Object(rc) => {
            let mut slot = NrbfValue::Object(rc.clone());
            sync_value(&mut slot, new_root, old_root, "$")?;
        }
        GraphNode::Array(rc) => {
            let mut slot = NrbfValue::Array(rc.clone());
            sync_value(&mut slot, new_root, old_root, "$")?;
        }
    }
    Ok(())
}

// ── Public load/serialize ──────────────────────────────────────────────────

pub fn load_save(bytes: &[u8]) -> Result<LoadedSave, String> {
    let graph = parse_nrbf(bytes)?;
    let root = graph_to_json(&graph)?;
    let entries = crate::savefile::flatten_save(&root);
    Ok(LoadedSave {
        root,
        entries,
        style: SaveStyle {
            indent: None,
            trailing_newline: false,
            crlf: false,
            bom: false,
        },
        format: SaveFormat::DotNet(NrbfSaveMeta {
            original_bytes: bytes.to_vec(),
        }),
    })
}

pub fn serialize(meta: &NrbfSaveMeta, new_root: &Value) -> Result<Vec<u8>, String> {
    let mut graph = parse_nrbf(&meta.original_bytes)?;
    let old_root = graph_to_json(&graph)?;
    if &old_root == new_root {
        return Ok(meta.original_bytes.clone());
    }
    sync_graph(&mut graph, &old_root, new_root)?;
    encode_nrbf(&graph)
}

