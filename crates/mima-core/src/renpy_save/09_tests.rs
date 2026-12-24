#[cfg(test)]
mod tests {
    use super::*;
    use crate::savefile::{
        apply_save_edits, insert_save_value, load_save_path, save_entry_text, serialize_loaded_save,
        LoadedSave, SaveEdit, SaveKey,
    };

    fn obj_new(class: &str, args: Vec<RValue>, state: Option<RValue>) -> RValue {
        RValue::Object(Rc::new(RefCell::new(RObject {
            kind: ObjectKind::NewObj,
            ctor: RValue::Global(Rc::from(class)),
            args,
            kwargs: None,
            state,
            list_items: Vec::new(),
            dict_items: Vec::new(),
            set_items: Vec::new(),
        })))
    }

    fn dict_value(items: Vec<(&str, RValue)>) -> RValue {
        RValue::Dict(Rc::new(RefCell::new(
            items
                .into_iter()
                .map(|(k, v)| (RValue::Str(Rc::from(k)), v))
                .collect(),
        )))
    }

    fn s(v: &str) -> RValue {
        RValue::Str(Rc::from(v))
    }
    fn i(v: i64) -> RValue {
        RValue::Int(BigInt::from(v))
    }

    fn synthetic_save() -> Vec<u8> {
        let items = RValue::Object(Rc::new(RefCell::new(RObject {
            kind: ObjectKind::NewObj,
            ctor: RValue::Global(Rc::from("renpy.revertable.RevertableList")),
            args: Vec::new(),
            kwargs: None,
            state: None,
            list_items: vec![s("Sword"), i(3)],
            dict_items: Vec::new(),
            set_items: Vec::new(),
        })));
        let player = RValue::Object(Rc::new(RefCell::new(RObject {
            kind: ObjectKind::NewObj,
            ctor: RValue::Global(Rc::from("renpy.revertable.RevertableDict")),
            args: Vec::new(),
            kwargs: None,
            state: None,
            list_items: Vec::new(),
            dict_items: vec![
                (s("name"), s("Alex")),
                (s("hp"), i(5)),
                (s("items"), items),
            ],
            set_items: Vec::new(),
        })));
        let opaque = obj_new(
            "renpy.display.layout.Null",
            Vec::new(),
            Some(dict_value(vec![("hidden", i(99))])),
        );
        let roots = RValue::Dict(Rc::new(RefCell::new(vec![
            (s("store.gold"), i(10)),
            (s("store.player"), player),
            (s("store.deleted"), RValue::Global(Rc::from("renpy.rollback.deleted"))),
            (s("store.opaque"), opaque),
        ])));
        let log = obj_new(
            "renpy.rollback.RollbackLog",
            Vec::new(),
            Some(dict_value(vec![("rollback_limit", i(0))])),
        );
        let top = RValue::Tuple(Rc::new(vec![roots, log]));
        let log_bytes = encode_pickle(&top).unwrap();

        let archive = ZipArchive {
            entries: vec![
                ZipEntry {
                    name: "json".into(),
                    name_bytes: b"json".to_vec(),
                    version_made: 0x031e,
                    version_needed: 20,
                    flags: 0,
                    method: 8,
                    mod_time: 0,
                    mod_date: 0,
                    crc: crc32(b"{}"),
                    uncompressed: b"{}".to_vec(),
                    compressed: deflate_bytes(b"{}").unwrap(),
                    local_extra: Vec::new(),
                    central_extra: Vec::new(),
                    comment: Vec::new(),
                    internal_attrs: 0,
                    external_attrs: 0x1800000,
                },
                ZipEntry {
                    name: "renpy_version".into(),
                    name_bytes: b"renpy_version".to_vec(),
                    version_made: 0x031e,
                    version_needed: 20,
                    flags: 0,
                    method: 8,
                    mod_time: 0,
                    mod_date: 0,
                    crc: crc32(b"Ren'Py 8.5.3"),
                    uncompressed: b"Ren'Py 8.5.3".to_vec(),
                    compressed: deflate_bytes(b"Ren'Py 8.5.3").unwrap(),
                    local_extra: Vec::new(),
                    central_extra: Vec::new(),
                    comment: Vec::new(),
                    internal_attrs: 0,
                    external_attrs: 0x1800000,
                },
                ZipEntry {
                    name: "log".into(),
                    name_bytes: b"log".to_vec(),
                    version_made: 0x031e,
                    version_needed: 20,
                    flags: 0,
                    method: 8,
                    mod_time: 0,
                    mod_date: 0,
                    crc: crc32(&log_bytes),
                    uncompressed: log_bytes.clone(),
                    compressed: deflate_bytes(&log_bytes).unwrap(),
                    local_extra: Vec::new(),
                    central_extra: Vec::new(),
                    comment: Vec::new(),
                    internal_attrs: 0,
                    external_attrs: 0x1800000,
                },
            ],
            comment: Vec::new(),
        };
        write_zip(&archive).unwrap()
    }

    #[test]
    fn sha1_known_vectors() {
        let abc = sha1(b"abc");
        assert_eq!(
            abc,
            [
                0xa9, 0x99, 0x3e, 0x36, 0x47, 0x06, 0x81, 0x6a, 0xba, 0x3e,
                0x25, 0x71, 0x78, 0x50, 0xc2, 0x6c, 0x9c, 0xd0, 0xd8, 0x9d
            ]
        );
        assert_eq!(
            sha1(b""),
            [
                0xda, 0x39, 0xa3, 0xee, 0x5e, 0x6b, 0x4b, 0x0d, 0x32, 0x55,
                0xbf, 0xef, 0x95, 0x60, 0x18, 0x90, 0xaf, 0xd8, 0x07, 0x09
            ]
        );
    }

    #[test]
    fn zip_roundtrip_and_update() {
        let save = synthetic_save();
        assert!(is_renpy_save(&save));
        let mut zip = read_zip(&save).unwrap();
        assert_eq!(zip.entries.len(), 3);
        assert_eq!(zip_entry(&zip, "log").unwrap().first().copied(), Some(0x80));
        zip_set(&mut zip, "signatures", b"abc").unwrap();
        let out = write_zip(&zip).unwrap();
        let back = read_zip(&out).unwrap();
        assert_eq!(back.entries.len(), 4);
        assert_eq!(zip_entry(&back, "signatures").unwrap(), b"abc");
        assert_eq!(zip_entry(&back, "json").unwrap(), b"{}");
    }

    #[test]
    fn pickle_roundtrip_preserves_cycles_aliases_and_objects() {
        let shared = RValue::List(Rc::new(RefCell::new(vec![i(1), s("x")])));
        let cyc = RValue::List(Rc::new(RefCell::new(Vec::new())));
        if let RValue::List(l) = &cyc {
            l.borrow_mut().push(i(7));
            l.borrow_mut().push(cyc.clone());
        }
        let roots = RValue::Dict(Rc::new(RefCell::new(vec![
            (s("store.a"), shared.clone()),
            (s("store.b"), shared),
            (s("store.cycle"), cyc),
            (
                s("store.obj"),
                obj_new(
                    "renpy.curry.Partial",
                    vec![RValue::Global(Rc::from("renpy.display.transition.Fade"))],
                    Some(RValue::Tuple(Rc::new(vec![s("state"), i(2)]))),
                ),
            ),
        ])));
        let top = RValue::Tuple(Rc::new(vec![
            roots,
            obj_new(
                "renpy.rollback.RollbackLog",
                Vec::new(),
                Some(dict_value(vec![("x", i(1))])),
            ),
        ]));
        let bytes = encode_pickle(&top).unwrap();
        let parsed = parse_pickle(&bytes).unwrap();
        let json = roots_to_json(&parsed).unwrap();
        assert_eq!(json["store.a"], serde_json::json!([1, "x"]));
        assert_eq!(json["store.b"], serde_json::json!([1, "x"]));
        // Cycle is represented as a hidden null placeholder without hanging.
        assert_eq!(json["store.cycle"], serde_json::json!([7, null]));
        // Opaque object state is not exposed, but survives parse/write.
        let encoded_again = encode_pickle(&parsed).unwrap();
        let reparsed = parse_pickle(&encoded_again).unwrap();
        let mut visiting = HashSet::new();
        let rv = match &reparsed {
            RValue::Tuple(t) => &t[0],
            _ => panic!("not tuple"),
        };
        assert!(rvalue_to_json(rv, &mut visiting).is_some());
    }

    #[test]
    fn persistent_decode_sync_and_hidden_fields() {
        let state = dict_value(vec![
            ("_version", s("V1.0")),
            ("_preferences", i(5)),
            ("name", s("Ray")),
            ("lory", RValue::Bool(true)),
            ("urm", dict_value(vec![("seen", i(2))])),
        ]);
        let top = obj_new(
            "renpy.persistent.Persistent",
            Vec::new(),
            Some(state),
        );
        let data = encode_pickle(&top).unwrap();
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::new(3));
        encoder.write_all(&data).unwrap();
        let compressed = encoder.finish().unwrap();
        assert!(is_renpy_persistent(&compressed));
        assert!(!is_renpy_save(&compressed));

        let (root, _) = decode_persistent(&compressed).unwrap();
        assert_eq!(root["persistent.name"], "Ray");
        assert_eq!(root["persistent.lory"], true);
        assert_eq!(root["persistent.urm"]["seen"], 2);
        assert!(root.get("persistent._version").is_none());
        assert!(root.get("persistent._preferences").is_none());

        let mut edited = root;
        edited["persistent.name"] = Value::String("Mima".into());
        edited["persistent.lory"] = Value::Bool(false);
        edited["persistent.urm"]["seen"] = Value::from(9);
        edited["persistent.new_field"] = Value::String("hello".into());
        edited["plain_new_field"] = Value::from(3);
        let mut top = top;
        sync_persistent(&mut top, &edited).unwrap();
        let data2 = encode_pickle(&top).unwrap();
        let parsed = parse_pickle(&data2).unwrap();
        let root2 = persistent_to_json(&parsed).unwrap();
        assert_eq!(root2["persistent.name"], "Mima");
        assert_eq!(root2["persistent.lory"], false);
        assert_eq!(root2["persistent.urm"]["seen"], 9);
        assert_eq!(root2["persistent.new_field"], "hello");
        assert_eq!(root2["persistent.plain_new_field"], 3);
        // Hidden internal fields stay in the graph untouched.
        let state = persistent_state_map(&parsed).unwrap();
        assert!(state
            .borrow()
            .iter()
            .any(|(k, _)| rvalue_key_string(k).as_deref() == Some("_preferences")));
    }

    #[test]
    fn synthetic_renpy_save_loads_edits_and_reserializes() {
        let dir = std::env::temp_dir().join(format!(
            "mima-renpy-save-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("slot.save");
        let original = synthetic_save();
        std::fs::write(&path, &original).unwrap();

        let loaded = load_save_path(&path).unwrap();
        assert!(matches!(loaded.format, crate::savefile::SaveFormat::RenPy(_)));
        let displays: Vec<&str> = loaded.entries.iter().map(|e| e.display.as_str()).collect();
        assert_eq!(
            displays,
            vec![
                "store.gold",
                "store.player.name",
                "store.player.hp",
                "store.player.items[0]",
                "store.player.items[1]"
            ]
        );
        let unedited = serialize_loaded_save(&loaded.root, &loaded.style, &loaded.format).unwrap();
        assert_eq!(unedited, original);

        let mut edited: LoadedSave = loaded;
        let gold = edited.entries[0].clone();
        let hp = edited
            .entries
            .iter()
            .find(|e| e.display == "store.player.hp")
            .unwrap()
            .clone();
        apply_save_edits(
            &mut edited.root,
            &[
                (gold.path, SaveEdit::Int(999)),
                (hp.path, SaveEdit::Int(42)),
            ],
        )
        .unwrap();
        insert_save_value(
            &mut edited.root,
            &[
                SaveKey::Key("store.player".into()),
                SaveKey::Key("mana".into()),
            ],
            Value::from(12),
        )
        .unwrap();
        insert_save_value(
            &mut edited.root,
            &[
                SaveKey::Key("store.player".into()),
                SaveKey::Key("items".into()),
                SaveKey::Index(2),
            ],
            Value::String("Shield".into()),
        )
        .unwrap();
        insert_save_value(
            &mut edited.root,
            &[SaveKey::Key("store.new_var".into())],
            Value::from(true),
        )
        .unwrap();

        let bytes = serialize_loaded_save(&edited.root, &edited.style, &edited.format).unwrap();
        assert!(is_renpy_save(&bytes));
        std::fs::write(&path, &bytes).unwrap();
        let reloaded = load_save_path(&path).unwrap();
        let get = |d: &str| {
            reloaded
                .entries
                .iter()
                .find(|e| e.display == d)
                .map(|e| save_entry_text(&reloaded.root, e))
                .unwrap_or_default()
        };
        assert_eq!(get("store.gold"), "999");
        assert_eq!(get("store.player.hp"), "42");
        assert_eq!(get("store.player.mana"), "12");
        assert_eq!(get("store.player.items[2]"), "Shield");
        assert_eq!(get("store.new_var"), "true");
        // The opaque custom object remains present in the rewritten pickle.
        let zip = read_zip(&bytes).unwrap();
        let top = parse_pickle(zip_entry(&zip, "log").unwrap()).unwrap();
        let roots = match &top {
            RValue::Tuple(t) => match &t[0] {
                RValue::Dict(d) => d.clone(),
                _ => panic!("roots not dict"),
            },
            _ => panic!("top not tuple"),
        };
        assert!(roots
            .borrow()
            .iter()
            .any(|(k, _)| rvalue_key_string(k).as_deref() == Some("store.opaque")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
