pub(crate) fn is_unreal_save(bytes: &[u8]) -> bool {
    if bytes.len() < BLOCK_HEADER_LEN + 2 {
        return false;
    }
    let magic = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let marker = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    magic == BLOCK_MAGIC
        && marker == BLOCK_MARKER
        && bytes[BLOCK_HEADER_LEN] == 0x78
        && matches!(
            bytes[BLOCK_HEADER_LEN + 1],
            0x01 | 0x5e | 0x9c | 0xda
        )
}

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
    end: usize,
}

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8], pos: usize, end: usize) -> Self {
        Self { buf, pos, end }
    }
    fn remaining(&self) -> usize {
        self.end.saturating_sub(self.pos)
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if n > self.remaining() {
            return Err("unexpected end of Unreal save data".into());
        }
        let start = self.pos;
        self.pos += n;
        Ok(&self.buf[start..start + n])
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn i32(&mut self) -> Result<i32, String> {
        let b = self.take(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn u32(&mut self) -> Result<u32, String> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn i64(&mut self) -> Result<i64, String> {
        let b = self.take(8)?;
        Ok(i64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
    fn u64(&mut self) -> Result<u64, String> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
    fn f32(&mut self) -> Result<f32, String> {
        let b = self.take(4)?;
        Ok(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn f64(&mut self) -> Result<f64, String> {
        let b = self.take(8)?;
        Ok(f64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
    fn fstr(&mut self) -> Result<String, String> {
        let n = self.i32()?;
        if n == 0 {
            return Ok(String::new());
        }
        if n > 0 {
            let raw = self.take(n as usize)?;
            let raw = raw.strip_suffix(&[0]).unwrap_or(raw);
            return Ok(String::from_utf8_lossy(raw).into_owned());
        }
        let units = (-n) as usize;
        if units > self.remaining() / 2 {
            return Err("bad Unreal FString length".into());
        }
        let raw = self.take(units * 2)?;
        let mut u16s = Vec::with_capacity(units);
        for pair in raw.chunks_exact(2) {
            u16s.push(u16::from_le_bytes([pair[0], pair[1]]));
        }
        if u16s.last() == Some(&0) {
            u16s.pop();
        }
        Ok(String::from_utf16_lossy(&u16s))
    }
    fn guid(&mut self) -> Result<[u8; 16], String> {
        let raw = self.take(16)?;
        let mut out = [0u8; 16];
        out.copy_from_slice(raw);
        Ok(out)
    }
}

fn num_f64(v: f64) -> Result<Value, String> {
    Number::from_f64(v)
        .map(Value::Number)
        .ok_or_else(|| "non-finite float in Unreal save".to_string())
}

fn split_props(
    pairs: Vec<(UnrealProperty, Value)>,
) -> (Vec<UnrealProperty>, Value) {
    let mut props = Vec::with_capacity(pairs.len());
    let mut map = Map::new();
    for (prop, value) in pairs {
        map.insert(prop.name.clone(), value);
        props.push(prop);
    }
    (props, Value::Object(map))
}

fn decompress_container(
    bytes: &[u8],
) -> Result<(Vec<u8>, u32, u64, u8), String> {
    let mut off = 0usize;
    let mut out = Vec::new();
    let mut marker = BLOCK_MARKER;
    let mut block_size = 0u64;
    let mut compression_flag = 0u8;
    let mut first = true;
    while off < bytes.len() {
        if bytes.len() - off < BLOCK_HEADER_LEN {
            return Err("truncated Unreal save block header".into());
        }
        let h = &bytes[off..off + BLOCK_HEADER_LEN];
        let u32_at = |i: usize| {
            u32::from_le_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]])
        };
        let u64_at = |i: usize| {
            u64::from_le_bytes([
                h[i], h[i + 1], h[i + 2], h[i + 3], h[i + 4], h[i + 5],
                h[i + 6], h[i + 7],
            ])
        };
        if u32_at(0) != BLOCK_MAGIC {
            return Err("bad Unreal save block magic".into());
        }
        if first {
            marker = u32_at(4);
            block_size = u64_at(8);
            compression_flag = h[16];
            first = false;
        }
        let compressed = u64_at(17);
        let uncompressed = u64_at(25);
        let compressed2 = u64_at(33);
        let uncompressed2 = u64_at(41);
        if compressed != compressed2 || uncompressed != uncompressed2 {
            return Err("inconsistent Unreal save block sizes".into());
        }
        let comp_len = usize::try_from(compressed)
            .map_err(|_| "Unreal save block too large".to_string())?;
        let start = off + BLOCK_HEADER_LEN;
        let end = start
            .checked_add(comp_len)
            .ok_or_else(|| "Unreal save block overflow".to_string())?;
        if end > bytes.len() {
            return Err("truncated Unreal save block".into());
        }
        let mut decoder = flate2::read::ZlibDecoder::new(&bytes[start..end]);
        let mut block = Vec::with_capacity(uncompressed as usize);
        decoder
            .read_to_end(&mut block)
            .map_err(|e| format!("Unreal save zlib error: {e}"))?;
        if block.len() as u64 != uncompressed {
            return Err("Unreal save block size mismatch".into());
        }
        out.extend_from_slice(&block);
        off = end;
    }
    if out.is_empty() {
        return Err("empty Unreal save".into());
    }
    Ok((out, marker, block_size, compression_flag))
}

pub fn load_save(bytes: &[u8]) -> Result<crate::savefile::LoadedSave, String> {
    let (data, marker, block_size, compression_flag) =
        decompress_container(bytes)?;
    if data.len() < 12 {
        return Err("Unreal save payload is too short".into());
    }
    let size1 = u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as usize;
    let size2 = u32::from_le_bytes([data[4], data[5], data[6], data[7]]) as usize;
    if size1 != data.len() - 4 || size2 != data.len() - 8 {
        return Err("Unreal save length header mismatch".into());
    }
    let property_end = data.len() - 4;
    let mut reader = Reader::new(&data, 8, property_end);
    let pairs = parse_property_list(&mut reader, property_end)?;
    if reader.pos != property_end {
        return Err("trailing bytes after Unreal save properties".into());
    }
    let (root_props, root_value) = split_props(pairs);
    let meta = UnrealSaveMeta {
        block_marker: marker,
        block_size,
        compression_flag,
        root: root_props,
    };
    let format = crate::savefile::SaveFormat::Unreal(meta);
    let entries = crate::savefile::flatten_save_for_format(&root_value, &format);
    Ok(crate::savefile::LoadedSave {
        root: root_value,
        entries,
        style: crate::savefile::SaveStyle {
            indent: None,
            trailing_newline: false,
            crlf: false,
            bom: false,
        },
        format,
    })
}

