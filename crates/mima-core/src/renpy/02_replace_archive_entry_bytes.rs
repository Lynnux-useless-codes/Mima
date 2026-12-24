/// Replace one entry inside a Ren'Py RPA-3.x archive without copying the
/// whole archive: append the new payload and index at the end and point the
/// header at the new index. Old payload data stays as unreferenced space.
pub fn replace_archive_entry_bytes(root: &Path, rel_path: &str, data: &[u8]) -> Result<()> {
    let (archive_rel, internal) =
        split_archive_path(rel_path).ok_or_else(|| anyhow!("not an RPA archive path: {rel_path}"))?;
    let archive_path = root.join(archive_rel);
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&archive_path)
        .with_context(|| format!("missing archive {}", archive_path.display()))?;
    let original_len = file.metadata()?.len();
    let mut header = Vec::new();
    {
        let mut reader = BufReader::new(&mut file);
        reader.read_until(b'\n', &mut header)?;
    }
    let header_line = String::from_utf8_lossy(&header).trim().to_string();
    let parts: Vec<&str> = header_line.split_whitespace().collect();
    if parts.len() < 3 || !(parts[0] == "RPA-3.0" || parts[0] == "RPA-3.2") {
        bail!("unsupported RPA version for editing: {header_line}");
    }
    let index_offset = u64::from_str_radix(parts[1], 16)?;
    let key = u64::from_str_radix(parts[2], 16)?;
    file.seek(SeekFrom::Start(index_offset))?;
    let mut compressed = Vec::new();
    file.read_to_end(&mut compressed)?;
    let index_bytes = zlib_decompress(&compressed)?;
    let value = parse_pickle(&index_bytes)?;
    let PVal::Dict(dict) = value else {
        bail!("unexpected RPA index type");
    };
    let mut pairs = dict.borrow().clone();
    let mut found = false;
    for (k, v) in pairs.iter_mut() {
        if k.as_str() == Some(internal) {
            let stored_off = (original_len as i64) ^ (key as i64);
            let stored_len = (data.len() as i64) ^ (key as i64);
            *v = PVal::List(Rc::new(RefCell::new(vec![PVal::Tuple(Rc::new(vec![
                PVal::Int(stored_off),
                PVal::Int(stored_len),
                PVal::Bytes(Rc::new(Vec::new())),
            ]))])));
            found = true;
            break;
        }
    }
    if !found {
        bail!("archive entry not found: {rel_path}");
    }
    let new_index = encode_rpa_index(&pairs)?;
    file.seek(SeekFrom::End(0))?;
    let data_offset = file.stream_position()?;
    file.write_all(data)?;
    let new_index_offset = data_offset + data.len() as u64;
    file.write_all(&new_index)?;
    let version_token = parts[0];
    let new_header = format!("{version_token} {new_index_offset:016x} {key:08x}\n");
    if new_header.len() != header.len() {
        bail!("RPA header length would change");
    }
    file.seek(SeekFrom::Start(0))?;
    file.write_all(new_header.as_bytes())?;
    file.flush()?;
    Ok(())
}

fn zlib_decompress(data: &[u8]) -> Result<Vec<u8>> {
    let mut decoder = ZlibDecoder::new(data);
    let mut out = Vec::new();
    decoder.read_to_end(&mut out)?;
    Ok(out)
}

// ─── Minimal pickle reader ───────────────────────────────────────────────

#[derive(Clone)]
enum PVal {
    Null,
    Bool(bool),
    Int(i64),
    Str(Rc<str>),
    Bytes(Rc<Vec<u8>>),
    Tuple(Rc<Vec<PVal>>),
    List(Rc<RefCell<Vec<PVal>>>),
    Dict(Rc<RefCell<Vec<(PVal, PVal)>>>),
    Set(Rc<RefCell<Vec<PVal>>>),
    Global(String),
    Object(Rc<RefCell<PyObj>>),
}

#[derive(Clone)]
struct PyObj {
    class: String,
    args: Vec<PVal>,
    fields: Vec<(String, PVal)>,
    /// Original BUILD state (which for some Ren'Py classes, e.g. PyCode,
    /// is a tuple rather than a field dict).
    state_raw: Option<PVal>,
}

impl PVal {
    fn as_str(&self) -> Option<&str> {
        match self {
            PVal::Str(s) => Some(s),
            _ => None,
        }
    }
    fn as_i64(&self) -> Option<i64> {
        match self {
            PVal::Int(i) => Some(*i),
            _ => None,
        }
    }
    fn as_int(&self) -> Option<i64> {
        self.as_i64()
    }
    fn as_bool(&self) -> Option<bool> {
        match self {
            PVal::Bool(b) => Some(*b),
            _ => None,
        }
    }
    fn as_list(&self) -> Option<Vec<PVal>> {
        match self {
            PVal::List(l) => Some(l.borrow().clone()),
            PVal::Tuple(t) => Some(t.as_ref().clone()),
            _ => None,
        }
    }
}

impl PyObj {
    fn field(&self, key: &str) -> Option<PVal> {
        self.fields
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
    }
    fn field_str(&self, key: &str) -> Option<String> {
        self.field(key).and_then(|v| v.as_str().map(str::to_string))
    }
}

enum SItem {
    Val(PVal),
    Mark,
}

struct PickleParser<'a> {
    data: &'a [u8],
    pos: usize,
    stack: Vec<SItem>,
    memo: Vec<Option<PVal>>,
}

