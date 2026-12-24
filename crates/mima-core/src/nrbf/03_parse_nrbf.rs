fn parse_nrbf(bytes: &[u8]) -> Result<NrbfGraph, String> {
    let mut p = Parser {
        r: Reader { data: bytes, pos: 0 },
        libraries: Vec::new(),
        nodes: HashMap::new(),
        class_anchors: HashMap::new(),
        max_id: 0,
        root_id: None,
        header_seen: false,
        end_seen: false,
    };
    while p.r.pos < bytes.len() {
        let rec = p.read_record()?;
        if matches!(rec, Record::End) {
            break;
        }
    }
    if !p.header_seen {
        return Err("missing .NET serialization header".into());
    }
    if !p.end_seen {
        return Err("missing .NET MessageEnd record".into());
    }
    if p.r.pos != bytes.len() {
        return Err("trailing bytes after .NET save stream".into());
    }
    let root_id = p.root_id.ok_or_else(|| "missing .NET root id".to_string())?;
    resolve_all_refs(&p.nodes)?;
    let root = match p.nodes.get(&root_id) {
        Some(NodeRef::Object(rc)) => GraphNode::Object(rc.clone()),
        Some(NodeRef::Array(rc)) => GraphNode::Array(rc.clone()),
        Some(NodeRef::Str(_)) => {
            return Err("root .NET save value is a string, not an object".into())
        }
        None => return Err("missing .NET save root object".into()),
    };
    Ok(NrbfGraph {
        root,
        libraries: p.libraries,
        max_id: p.max_id,
    })
}

// ── Writer ──────────────────────────────────────────────────────────────────

struct Writer {
    out: Vec<u8>,
    next_string_id: i32,
    class_ids: HashMap<usize, i32>,
    scheduled: HashSet<usize>,
    emitted: HashSet<usize>,
    queue: VecDeque<GraphNode>,
}

