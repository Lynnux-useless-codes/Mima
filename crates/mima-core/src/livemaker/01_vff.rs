// VFF archive reading and rewriting.
//
// Directory fields are obfuscated with LiveMaker's 32-bit key stream. File
// payloads use compression codes 0=zlib, 1=stored, 2/3=encrypted (unsupported;
// untouched encrypted entries are still copied byte-for-byte on rewrite).

const LM_SEED: u32 = 0x75D6_EE39;
const SPLIT_PART_SIZE: u64 = 1024 * 1024 * 1024;
pub(crate) const LM_COMP_ZLIB: u8 = 0;
pub(crate) const LM_COMP_NONE: u8 = 1;

struct KeyStream {
    key: u32,
}

impl KeyStream {
    fn new() -> Self {
        Self { key: 0 }
    }
    fn next(&mut self) -> u32 {
        self.key = self.key.wrapping_mul(5).wrapping_add(LM_SEED);
        self.key
    }
}

#[derive(Clone, Debug)]
pub(crate) struct LmEntry {
    pub(crate) name_raw: Vec<u8>,
    pub(crate) name: String,
    pub(crate) norm_name: String,
    pub(crate) offset: u64,
    pub(crate) compressed_size: u64,
    pub(crate) compress_type: u8,
    pub(crate) unk1: u32,
    pub(crate) checksum: u32,
    pub(crate) encrypt_flag: u8,
}

pub(crate) struct LmArchive {
    pub(crate) path: PathBuf,
    pub(crate) version: u32,
    pub(crate) archive_offset: u64,
    pub(crate) entries: Vec<LmEntry>,
    pub(crate) parts: Vec<PathBuf>,
    pub(crate) split: bool,
    pub(crate) is_exe: bool,
}

impl LmArchive {
    pub(crate) fn open(path: &Path) -> Result<Self> {
        let mut file =
            File::open(path).with_context(|| format!("cannot open archive {}", path.display()))?;
        let mut sig = [0u8; 2];
        file.read_exact(&mut sig)?;
        let mut archive_offset = 0u64;
        let mut is_exe = false;
        if &sig == b"MZ" {
            let len = file.metadata()?.len();
            if len < 6 {
                bail!("truncated LiveMaker executable: {}", path.display());
            }
            file.seek(SeekFrom::End(-2))?;
            let mut tail = [0u8; 2];
            file.read_exact(&mut tail)?;
            if &tail != b"lv" {
                bail!("no LiveMaker archive trailer: {}", path.display());
            }
            file.seek(SeekFrom::End(-6))?;
            let mut off = [0u8; 4];
            file.read_exact(&mut off)?;
            archive_offset = u32::from_le_bytes(off) as u64;
            is_exe = true;
        } else if &sig != b"vf" {
            bail!("not a VFF archive: {}", path.display());
        }

        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let split = !is_exe && (ext == "dat" || ext == "ext");
        if split && ext == "ext" {
            bail!("LiveMaker .ext split archives are not supported yet: {}", path.display());
        }
        let parts = if split {
            collect_split_parts(path)?
        } else {
            vec![path.to_path_buf()]
        };
        let first = parts.first().cloned().unwrap_or_else(|| path.to_path_buf());
        let mut dir_file = File::open(&first)?;
        dir_file.seek(SeekFrom::Start(archive_offset))?;

        let mut head = [0u8; 2];
        dir_file.read_exact(&mut head)?;
        if &head != b"vf" {
            bail!("not a VFF archive: {}", path.display());
        }
        let version = read_u32(&mut dir_file)?;
        let count = read_u32(&mut dir_file)? as usize;
        if version < 100 || count > 5_000_000 {
            bail!("unsupported VFF directory (version {version}, {count} entries)");
        }

        let mut names_raw = Vec::with_capacity(count);
        let mut names = Vec::with_capacity(count);
        let mut norm_names = Vec::with_capacity(count);
        let mut name_keys = KeyStream::new();
        for _ in 0..count {
            let len = read_u32(&mut dir_file)? as usize;
            if len > 16 * 1024 * 1024 {
                bail!("VFF filename too long ({len} bytes)");
            }
            let mut raw = vec![0u8; len];
            dir_file.read_exact(&mut raw)?;
            for b in &mut raw {
                *b ^= name_keys.next() as u8;
            }
            let name = decode_cp932(&raw);
            let norm = name.replace('\\', "/");
            names_raw.push(raw);
            names.push(name);
            norm_names.push(norm);
        }

        let mut offsets = Vec::with_capacity(count + 1);
        let mut low_keys = KeyStream::new();
        let mut high_keys = KeyStream::new();
        for _ in 0..=count {
            let raw_low = read_u32(&mut dir_file)?.to_le_bytes();
            let key = low_keys.next().to_le_bytes();
            let mut low_bytes = [0u8; 4];
            for i in 0..4 {
                low_bytes[i] = raw_low[i] ^ key[i];
            }
            let low = u32::from_le_bytes(low_bytes) as u64;
            let mut high = 0u64;
            if version >= 101 {
                let raw_high = read_u32(&mut dir_file)?.to_le_bytes();
                let key_hi = high_keys.next().to_le_bytes();
                let mut high_bytes = [0u8; 4];
                for i in 0..4 {
                    high_bytes[i] = raw_high[i] ^ key_hi[i];
                }
                if u32::from_le_bytes(high_bytes) & 0x8000_0000 != 0 {
                    high = 1u64 << 63;
                }
            }
            offsets.push(low | high);
        }

        let mut comp_types = Vec::with_capacity(count);
        for _ in 0..count {
            let mut b = [0u8; 1];
            dir_file.read_exact(&mut b)?;
            comp_types.push(b[0]);
        }
        let mut unk1s = Vec::with_capacity(count);
        for _ in 0..count {
            unk1s.push(read_u32(&mut dir_file)?);
        }
        let mut checksums = Vec::with_capacity(count);
        for _ in 0..count {
            checksums.push(read_u32(&mut dir_file)?);
        }
        let mut encrypt_flags = Vec::with_capacity(count);
        for _ in 0..count {
            let mut b = [0u8; 1];
            dir_file.read_exact(&mut b)?;
            encrypt_flags.push(b[0]);
        }

        let mut entries = Vec::with_capacity(count);
        for i in 0..count {
            let next = offsets[i + 1];
            let size = next.checked_sub(offsets[i]).ok_or_else(|| {
                anyhow!("invalid VFF offset order at entry {}", names[i])
            })?;
            entries.push(LmEntry {
                name_raw: names_raw[i].clone(),
                name: names[i].clone(),
                norm_name: norm_names[i].clone(),
                offset: offsets[i],
                compressed_size: size,
                compress_type: comp_types[i],
                unk1: unk1s[i],
                checksum: checksums[i],
                encrypt_flag: encrypt_flags[i],
            });
        }
        Ok(Self {
            path: path.to_path_buf(),
            version,
            archive_offset,
            entries,
            parts,
            split,
            is_exe,
        })
    }

    pub(crate) fn find(&self, norm_name: &str) -> Option<&LmEntry> {
        self.entries.iter().find(|e| e.norm_name == norm_name)
    }

    pub(crate) fn read_raw(&self, entry: &LmEntry) -> Result<Vec<u8>> {
        if entry.compressed_size > 1024 * 1024 * 1024 {
            bail!("VFF entry too large: {}", entry.name);
        }
        let mut out = vec![0u8; entry.compressed_size as usize];
        self.read_at(self.archive_offset + entry.offset, &mut out)?;
        Ok(out)
    }

    pub(crate) fn read_entry(&self, entry: &LmEntry) -> Result<Vec<u8>> {
        let raw = self.read_raw(entry)?;
        match entry.compress_type {
            LM_COMP_NONE => Ok(raw),
            LM_COMP_ZLIB => {
                let mut dec = ZlibDecoder::new(raw.as_slice());
                let mut out = Vec::new();
                dec.read_to_end(&mut out)
                    .with_context(|| format!("cannot decompress {}", entry.name))?;
                Ok(out)
            }
            other => bail!("unsupported LiveMaker compression {other} for {}", entry.name),
        }
    }

    fn read_at(&self, mut logical: u64, out: &mut [u8]) -> Result<()> {
        let mut done = 0usize;
        while done < out.len() {
            let (part_idx, part_off) = if self.split {
                (
                    (logical / SPLIT_PART_SIZE) as usize,
                    logical % SPLIT_PART_SIZE,
                )
            } else {
                (0usize, logical)
            };
            let Some(part) = self.parts.get(part_idx) else {
                bail!("truncated VFF archive {}", self.path.display());
            };
            let mut f = File::open(part)?;
            f.seek(SeekFrom::Start(part_off))?;
            let want = if self.split {
                let boundary = (SPLIT_PART_SIZE - part_off) as usize;
                (out.len() - done).min(boundary).min(1024 * 1024)
            } else {
                (out.len() - done).min(1024 * 1024)
            };
            f.read_exact(&mut out[done..done + want])?;
            done += want;
            logical += want as u64;
        }
        Ok(())
    }
}

fn collect_split_parts(path: &Path) -> Result<Vec<PathBuf>> {
    let mut parts = vec![path.to_path_buf()];
    let base = path.with_extension("");
    for i in 1..100u32 {
        let candidate = PathBuf::from(format!("{}.{i:03}", base.display()));
        if candidate.is_file() {
            parts.push(candidate);
        }
    }
    Ok(parts)
}

fn read_u32(f: &mut File) -> Result<u32> {
    let mut b = [0u8; 4];
    f.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn decode_cp932(bytes: &[u8]) -> String {
    let (cow, _, _) = encoding_rs::SHIFT_JIS.decode(bytes);
    cow.into_owned()
}

fn encode_cp932_lossy(text: &str) -> Vec<u8> {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if ch == '\r' || ch == '\n' || ch == '\t' {
            out.push(ch);
            continue;
        }
        let mut buf = [0u8; 4];
        let s = ch.encode_utf8(&mut buf);
        let (_, _, had_errors) = encoding_rs::SHIFT_JIS.encode(s);
        out.push(if had_errors { '?' } else { ch });
    }
    let (bytes, _, _) = encoding_rs::SHIFT_JIS.encode(&out);
    bytes.into_owned()
}

fn zlib_compress(data: &[u8]) -> Result<Vec<u8>> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(data)?;
    Ok(enc.finish()?)
}

