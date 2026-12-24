fn level_record_to_json(rec: &[u8]) -> Value {
    let mut m = Map::new();
    m.insert(
        "dName".into(),
        Value::String(read_fixed_string(rec, SL_DNAME, 50)),
    );
    for (name, off) in [
        ("level", SL_LEVEL),
        ("stage", SL_STAGE),
        ("credits", SL_CREDITS),
        ("times_completed", SL_TIMES),
        ("which_set", SL_WHICHSET),
    ] {
        m.insert(name.into(), Value::from(rd_u32(rec, off)));
    }
    for (name, off, signed) in [
        ("flag", SL_FLAG, true),
        ("selectFlag", SL_SELECTFLAG, true),
    ] {
        if signed {
            m.insert(name.into(), Value::from(rd_i32(rec, off)));
        } else {
            m.insert(name.into(), Value::from(rd_u32(rec, off)));
        }
    }
    let uarr = |off: usize| -> Value {
        Value::Array((0..4).map(|i| Value::from(rd_u32(rec, off + i * 4))).collect())
    };
    let iarr = |off: usize| -> Value {
        Value::Array((0..4).map(|i| Value::from(rd_i32(rec, off + i * 4))).collect())
    };
    let sarr = |off: usize, slen: usize| -> Value {
        Value::Array(
            (0..4)
                .map(|i| Value::String(read_fixed_string(rec, off + i * slen, slen)))
                .collect(),
        )
    };
    m.insert("pLives".into(), uarr(SL_PLIVES));
    m.insert("pCredits".into(), uarr(SL_PCREDITS));
    m.insert("pScores".into(), uarr(SL_PSCORES));
    m.insert("pName".into(), sarr(SL_PNAME, 50));
    m.insert("pSpawnhealth".into(), iarr(SL_PSPAWNHP));
    m.insert("pSpawnmp".into(), iarr(SL_PSPAWNMP));
    m.insert("pWeapnum".into(), iarr(SL_PWEAP));
    m.insert("pColourmap".into(), iarr(SL_PCOLOUR));
    m.insert(
        "allowSelectArgs".into(),
        Value::String(read_fixed_string(rec, SL_ALLOWSELECT, 1024)),
    );
    m.insert(
        "selectMusic".into(),
        Value::String(read_fixed_string(rec, SL_SELECTMUSIC, 512)),
    );
    m.insert(
        "selectBackground".into(),
        Value::String(read_fixed_string(rec, SL_SELECTBG, 512)),
    );
    let count = rd_i32(rec, SL_SELECTLOADCOUNT).clamp(0, 512) as usize;
    let mut last = 0usize;
    for i in 0..512 {
        let off = SL_SELECTLOAD + i * 512;
        if rec[off] != 0 {
            last = i + 1;
        }
    }
    let load_len = count.max(last);
    m.insert(
        "selectLoad".into(),
        Value::Array(
            (0..load_len)
                .map(|i| {
                    Value::String(read_fixed_string(rec, SL_SELECTLOAD + i * 512, 512))
                })
                .collect(),
        ),
    );
    m.insert("selectLoadCount".into(), Value::from(rd_i32(rec, SL_SELECTLOADCOUNT)));
    m.insert(
        "selectSkipSelect".into(),
        Value::String(read_fixed_string(rec, SL_SKIPSELECT, 512)),
    );
    Value::Object(m)
}

fn levels_to_json(bytes: &[u8]) -> Result<Value, String> {
    if !looks_like_levels(bytes) {
        return Err("not an OpenBOR level-select save".into());
    }
    let count = bytes.len() / SAVELEVEL_SIZE;
    let mut root = Map::new();
    for i in 0..count {
        let rec = &bytes[i * SAVELEVEL_SIZE..(i + 1) * SAVELEVEL_SIZE];
        root.insert(format!("record_{i}"), level_record_to_json(rec));
    }
    Ok(Value::Object(root))
}

fn sync_level_record(rec: &mut [u8], obj: &Map<String, Value>) -> Result<(), String> {
    for (key, v) in obj {
        match key.as_str() {
            "dName" => set_str(rec, SL_DNAME, 50, v, "dName")?,
            "level" => set_u32(rec, SL_LEVEL, v, "level")?,
            "stage" => set_u32(rec, SL_STAGE, v, "stage")?,
            "credits" => set_u32(rec, SL_CREDITS, v, "credits")?,
            "times_completed" => set_u32(rec, SL_TIMES, v, "times_completed")?,
            "which_set" => set_u32(rec, SL_WHICHSET, v, "which_set")?,
            "flag" => set_i32(rec, SL_FLAG, v, "flag")?,
            "selectFlag" => set_i32(rec, SL_SELECTFLAG, v, "selectFlag")?,
            "pLives" => set_array_u32(rec, SL_PLIVES, 4, v, "pLives")?,
            "pCredits" => set_array_u32(rec, SL_PCREDITS, 4, v, "pCredits")?,
            "pScores" => set_array_u32(rec, SL_PSCORES, 4, v, "pScores")?,
            "pName" => set_array_str(rec, SL_PNAME, 4, 50, v, "pName")?,
            "pSpawnhealth" => set_array_i32(rec, SL_PSPAWNHP, 4, v, "pSpawnhealth")?,
            "pSpawnmp" => set_array_i32(rec, SL_PSPAWNMP, 4, v, "pSpawnmp")?,
            "pWeapnum" => set_array_i32(rec, SL_PWEAP, 4, v, "pWeapnum")?,
            "pColourmap" => set_array_i32(rec, SL_PCOLOUR, 4, v, "pColourmap")?,
            "allowSelectArgs" => set_str(rec, SL_ALLOWSELECT, 1024, v, "allowSelectArgs")?,
            "selectMusic" => set_str(rec, SL_SELECTMUSIC, 512, v, "selectMusic")?,
            "selectBackground" => set_str(rec, SL_SELECTBG, 512, v, "selectBackground")?,
            "selectLoad" => set_array_str(rec, SL_SELECTLOAD, 512, 512, v, "selectLoad")?,
            "selectLoadCount" => set_i32(rec, SL_SELECTLOADCOUNT, v, "selectLoadCount")?,
            "selectSkipSelect" => set_str(rec, SL_SKIPSELECT, 512, v, "selectSkipSelect")?,
            other => return Err(format!("unsupported OpenBOR .sav field {other:?}")),
        }
    }
    Ok(())
}

// ── High scores (.hi, s_savescore) ─────────────────────────────────────────

fn highscore_to_json(bytes: &[u8]) -> Result<Value, String> {
    if !looks_like_highscore(bytes) {
        return Err("not an OpenBOR high-score file".into());
    }
    let mut m = Map::new();
    m.insert(
        "highsc".into(),
        Value::Array(
            (0..10)
                .map(|i| Value::from(rd_u32(bytes, 4 + i * 4)))
                .collect(),
        ),
    );
    m.insert(
        "hscoren".into(),
        Value::Array(
            (0..10)
                .map(|i| Value::String(read_fixed_string(bytes, 44 + i * 50, 50)))
                .collect(),
        ),
    );
    Ok(Value::Object(m))
}

fn sync_highscore(out: &mut [u8], map: &Map<String, Value>) -> Result<(), String> {
    for (key, v) in map {
        match key.as_str() {
            "highsc" => {
                let Value::Array(arr) = v else {
                    return Err("highsc must be an array".into());
                };
                if arr.len() > 10 {
                    return Err("highsc has at most 10 entries".into());
                }
                for (i, item) in arr.iter().enumerate() {
                    set_u32(out, 4 + i * 4, item, &format!("highsc[{i}]"))?;
                }
            }
            "hscoren" => {
                let Value::Array(arr) = v else {
                    return Err("hscoren must be an array".into());
                };
                if arr.len() > 10 {
                    return Err("hscoren has at most 10 entries".into());
                }
                for (i, item) in arr.iter().enumerate() {
                    set_str(out, 44 + i * 50, 50, item, &format!("hscoren[{i}]"))?;
                }
            }
            other => return Err(format!("unsupported OpenBOR .hi field {other:?}")),
        }
    }
    Ok(())
}

// ── Engine settings (.cfg, s_savedata) ─────────────────────────────────────

const CFG_FIELDS: &[(&str, usize)] = &[
    ("gamma", 4),
    ("brightness", 8),
    ("soundvol", 12),
    ("usemusic", 16),
    ("musicvol", 20),
    ("effectvol", 24),
    ("usejoy", 28),
    ("mode", 32),
    ("windowpos", 36),
    ("showtitles", 264),
    ("videoNTSC", 268),
    ("swfilter", 272),
    ("logo", 276),
    ("uselog", 280),
    ("debuginfo", 284),
    ("fullscreen", 288),
    ("stretch", 292),
    ("vsync", 304),
    ("fpslimit", 308),
    ("usegl", 312),
    ("hwfilter", 320),
];

fn config_to_json(bytes: &[u8]) -> Result<Value, String> {
    if !looks_like_config(bytes) {
        return Err("not an OpenBOR config file".into());
    }
    let mut m = Map::new();
    for (name, off) in CFG_FIELDS {
        m.insert((*name).into(), Value::from(rd_i32(bytes, *off)));
    }
    m.insert(
        "keys".into(),
        Value::Array(
            (0..4)
                .map(|p| {
                    Value::Array(
                        (0..13)
                            .map(|k| Value::from(rd_i32(bytes, 40 + (p * 13 + k) * 4)))
                            .collect(),
                    )
                })
                .collect(),
        ),
    );
    m.insert(
        "joyrumble".into(),
        Value::Array((0..4).map(|i| Value::from(rd_i32(bytes, 248 + i * 4))).collect()),
    );
    m.insert(
        "screen".into(),
        Value::Array(vec![Value::Array(vec![
            Value::from(rd_i32(bytes, 296)),
            Value::from(rd_i32(bytes, 300)),
        ])]),
    );
    m.insert(
        "hwscale".into(),
        Number::from_f64(rd_f32(bytes, 316) as f64)
            .map(Value::Number)
            .unwrap_or(Value::Null),
    );
    Ok(Value::Object(m))
}

fn sync_config(out: &mut [u8], map: &Map<String, Value>) -> Result<(), String> {
    for (key, v) in map {
        let mut known = false;
        for (name, off) in CFG_FIELDS {
            if key == name {
                set_i32(out, *off, v, key)?;
                known = true;
                break;
            }
        }
        if known {
            continue;
        }
        match key.as_str() {
            "keys" => {
                let Value::Array(players) = v else {
                    return Err("keys must be an array".into());
                };
                if players.len() > 4 {
                    return Err("keys has at most 4 players".into());
                }
                for (p, row) in players.iter().enumerate() {
                    let Value::Array(row) = row else {
                        return Err(format!("keys[{p}] must be an array"));
                    };
                    if row.len() > 13 {
                        return Err(format!("keys[{p}] has at most 13 buttons"));
                    }
                    for (k, item) in row.iter().enumerate() {
                        set_i32(
                            out,
                            40 + (p * 13 + k) * 4,
                            item,
                            &format!("keys[{p}][{k}]"),
                        )?;
                    }
                }
            }
            "joyrumble" => set_array_i32(out, 248, 4, v, "joyrumble")?,
            "screen" => {
                let Value::Array(rows) = v else {
                    return Err("screen must be an array".into());
                };
                if rows.len() > 1 {
                    return Err("screen has at most 1 row".into());
                }
                if let Some(first) = rows.first() {
                    let Value::Array(vals) = first else {
                        return Err("screen[0] must be an array".into());
                    };
                    if vals.len() > 2 {
                        return Err("screen[0] has at most 2 entries".into());
                    }
                    for (i, item) in vals.iter().enumerate() {
                        set_i32(out, 296 + i * 4, item, &format!("screen[0][{i}]"))?;
                    }
                }
            }
            "hwscale" => {
                let Value::Number(n) = v else {
                    return Err("hwscale must be a number".into());
                };
                let f = n
                    .as_f64()
                    .filter(|f| f.is_finite())
                    .ok_or_else(|| "hwscale must be finite".to_string())?;
                wr_f32(out, 316, f as f32);
            }
            other => return Err(format!("unsupported OpenBOR .cfg field {other:?}")),
        }
    }
    Ok(())
}

// ── Script globals + selectable models (.s00, .s01, ...) ───────────────────

#[derive(Clone, Debug)]
enum ScriptEntryKind {
    NamedGlobal(String),
    IndexedGlobal(i64),
    ModelSelect(String),
}

#[derive(Clone, Debug)]
struct ScriptEntry {
    kind: ScriptEntryKind,
    line_idx: usize,
    value_start: usize,
    value_end: usize,
    value: Value,
}

struct ScriptDoc {
    lines: Vec<String>,
    entries: Vec<ScriptEntry>,
    root: Value,
    newline: String,
    indent: String,
}

