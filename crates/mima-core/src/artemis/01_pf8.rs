// PF8 archive reading, payload decryption, and atomic rewrite with a fresh
// directory-derived XOR key.

#[derive(Clone, Debug)]
pub(crate) struct Pf8Entry {
    pub(crate) name_raw: Vec<u8>,
    pub(crate) name: String,
    pub(crate) norm_name: String,
    pub(crate) pad: [u8; 4],
    pub(crate) offset: u32,
    pub(crate) size: u32,
}

pub(crate) struct Pf8Archive {
    pub(crate) path: PathBuf,
    pub(crate) magic: [u8; 3],
    pub(crate) index_size: u32,
    pub(crate) entries: Vec<Pf8Entry>,
    pub(crate) trailer: Vec<u8>,
    pub(crate) encrypted: bool,
    pub(crate) key: Option<[u8; 20]>,
}

impl Pf8Archive {
    pub(crate) fn open(path: &Path) -> Result<Self> {
        let mut file = File::open(path)
            .with_context(|| format!("cannot open PF8 archive {}", path.display()))?;
        let file_len = file.metadata()?.len();
        let mut head = [0u8; 7];
        file.read_exact(&mut head)?;
        if &head[0..2] != b"pf" || (head[2] != b'6' && head[2] != b'8') {
            bail!("not a PF8 archive: {}", path.display());
        }
        let magic = [head[0], head[1], head[2]];
        let index_size = u32::from_le_bytes([head[3], head[4], head[5], head[6]]);
        if index_size < 4 || 7u64 + index_size as u64 > file_len {
            bail!("invalid PF8 index size in {}", path.display());
        }
        let mut index = vec![0u8; index_size as usize];
        file.read_exact(&mut index)?;
        let count = i32::from_le_bytes([index[0], index[1], index[2], index[3]]);
        if count < 0 || count > 5_000_000 {
            bail!("invalid PF8 entry count {count} in {}", path.display());
        }
        let data_start = 7u64 + index_size as u64;
        let mut entries = Vec::with_capacity(count as usize);
        let mut pos = 4usize;
        for i in 0..count as usize {
            if pos + 4 > index.len() {
                bail!("truncated PF8 directory at entry {i} in {}", path.display());
            }
            let name_len = i32::from_le_bytes([
                index[pos],
                index[pos + 1],
                index[pos + 2],
                index[pos + 3],
            ]);
            if name_len < 0 || name_len > 16 * 1024 * 1024 {
                bail!("invalid PF8 filename length at entry {i} in {}", path.display());
            }
            let name_len = name_len as usize;
            let rec_end = pos
                .checked_add(4 + name_len + 12)
                .ok_or_else(|| anyhow!("PF8 directory size overflow"))?;
            if rec_end > index.len() {
                bail!("truncated PF8 directory at entry {i} in {}", path.display());
            }
            let name_raw = index[pos + 4..pos + 4 + name_len].to_vec();
            let pad_at = pos + 4 + name_len;
            let mut pad = [0u8; 4];
            pad.copy_from_slice(&index[pad_at..pad_at + 4]);
            let offset = u32::from_le_bytes([
                index[pad_at + 4],
                index[pad_at + 5],
                index[pad_at + 6],
                index[pad_at + 7],
            ]);
            let size = u32::from_le_bytes([
                index[pad_at + 8],
                index[pad_at + 9],
                index[pad_at + 10],
                index[pad_at + 11],
            ]);
            if check_pf8_placement(offset, size, data_start, file_len).is_err() {
                bail!(
                    "invalid PF8 entry placement at entry {i} ({offset}+{size}) in {}",
                    path.display()
                );
            }
            let name = decode_pf8_name(&name_raw);
            let norm_name = name.replace('\\', "/");
            entries.push(Pf8Entry {
                name_raw,
                name,
                norm_name,
                pad,
                offset,
                size,
            });
            pos = rec_end;
        }
        let trailer = index[pos..].to_vec();
        // PF8 version 8 encrypts every entry payload by XORing it with the
        // SHA-1 of the complete directory block (including its trailer).
        let encrypted = head[2] == b'8';
        let key = if encrypted {
            Some(sha1(&index))
        } else {
            None
        };
        Ok(Self {
            path: path.to_path_buf(),
            magic,
            index_size,
            entries,
            trailer,
            encrypted,
            key,
        })
    }

    #[cfg(test)]
    pub(crate) fn find(&self, norm_name: &str) -> Option<&Pf8Entry> {
        self.entries.iter().find(|e| e.norm_name == norm_name)
    }

    pub(crate) fn read_entry(&self, entry: &Pf8Entry) -> Result<Vec<u8>> {
        if entry.size as u64 > 512 * 1024 * 1024 {
            bail!("PF8 entry too large: {} ({} bytes)", entry.name, entry.size);
        }
        let mut file = File::open(&self.path)?;
        file.seek(SeekFrom::Start(entry.offset as u64))?;
        let mut data = vec![0u8; entry.size as usize];
        file.read_exact(&mut data)
            .with_context(|| format!("truncated PF8 entry {}", entry.name))?;
        if let Some(key) = self.key {
            for (i, b) in data.iter_mut().enumerate() {
                *b ^= key[i % key.len()];
            }
        }
        Ok(data)
    }
}

fn check_pf8_placement(offset: u32, size: u32, data_start: u64, file_len: u64) -> Result<()> {
    let end = offset as u64 + size as u64;
    if (offset as u64) < data_start || end > file_len {
        bail!("PF8 entry out of bounds");
    }
    Ok(())
}

fn decode_pf8_name(raw: &[u8]) -> String {
    match std::str::from_utf8(raw) {
        Ok(text) => text.to_string(),
        Err(_) => {
            let (cow, _, _) = encoding_rs::SHIFT_JIS.decode(raw);
            cow.into_owned()
        }
    }
}

/// Rewrite selected entries, preserving untouched payloads exactly (apart
/// from the XOR delta needed when the directory-derived key changes).
pub(crate) fn rewrite_pf8(
    archive: &Pf8Archive,
    replacements: &HashMap<String, Vec<u8>>,
) -> Result<()> {
    if replacements.is_empty() {
        return Ok(());
    }
    let file_len = std::fs::metadata(&archive.path)?.len();
    let old_data_start = 7u64 + archive.index_size as u64;
    let mut order: Vec<usize> = (0..archive.entries.len()).collect();
    order.sort_by_key(|&i| (archive.entries[i].offset, i));
    let mut old_cursor = old_data_start;
    let mut gaps: Vec<u64> = Vec::with_capacity(order.len());
    for &i in &order {
        let e = &archive.entries[i];
        let offset = e.offset as u64;
        if offset < old_cursor {
            bail!("overlapping PF8 entries near {}", e.name);
        }
        gaps.push(offset - old_cursor);
        old_cursor = offset + e.size as u64;
    }
    let tail_gap = file_len
        .checked_sub(old_cursor)
        .ok_or_else(|| anyhow!("invalid PF8 entry extent in {}", archive.path.display()))?;

    let new_index_len: u64 = 4
        + archive
            .entries
            .iter()
            .map(|e| e.name_raw.len() as u64 + 16)
            .sum::<u64>()
        + archive.trailer.len() as u64;
    let new_data_start = 7u64 + new_index_len;
    let mut new_offsets = vec![0u32; archive.entries.len()];
    let mut new_sizes = vec![0u32; archive.entries.len()];
    let mut cursor = new_data_start;
    for (pos, &i) in order.iter().enumerate() {
        let e = &archive.entries[i];
        cursor = cursor
            .checked_add(gaps[pos])
            .ok_or_else(|| anyhow!("PF8 archive too large"))?;
        let size = replacements
            .get(&e.norm_name)
            .map(|d| d.len() as u64)
            .unwrap_or(e.size as u64);
        if cursor + size > u32::MAX as u64 {
            bail!("PF8 archive would exceed 4 GiB");
        }
        new_offsets[i] = cursor as u32;
        new_sizes[i] = size as u32;
        cursor += size;
    }
    let total_size = cursor
        .checked_add(tail_gap)
        .ok_or_else(|| anyhow!("PF8 archive too large"))?;

    let mut index = Vec::with_capacity(new_index_len as usize);
    index.extend_from_slice(&(archive.entries.len() as u32).to_le_bytes());
    for (i, e) in archive.entries.iter().enumerate() {
        index.extend_from_slice(&(e.name_raw.len() as u32).to_le_bytes());
        index.extend_from_slice(&e.name_raw);
        index.extend_from_slice(&e.pad);
        index.extend_from_slice(&new_offsets[i].to_le_bytes());
        index.extend_from_slice(&new_sizes[i].to_le_bytes());
    }
    index.extend_from_slice(&archive.trailer);
    if index.len() as u64 != new_index_len {
        bail!("internal PF8 directory size mismatch");
    }
    let new_key = if archive.encrypted {
        Some(sha1(&index))
    } else {
        None
    };
    let old_key = archive.key;
    let tmp = archive.path.with_file_name(format!(
        "{}.mima-tmp",
        archive
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "archive.pfs".into())
    ));
    {
        let file = File::create(&tmp)
            .with_context(|| format!("cannot create {}", tmp.display()))?;
        if let Ok(meta) = std::fs::metadata(&archive.path) {
            let _ = std::fs::set_permissions(&tmp, meta.permissions());
        }
        let mut dst = BufWriter::new(file);
        dst.write_all(&archive.magic)?;
        dst.write_all(&(new_index_len as u32).to_le_bytes())?;
        dst.write_all(&index)?;
        let mut src = File::open(&archive.path)?;
        let mut buf = vec![0u8; 1024 * 1024];
        let mut written = new_data_start;
        let mut src_cursor = old_data_start;
        for (pos, &i) in order.iter().enumerate() {
            let gap = gaps[pos];
            copy_raw_range(&mut src, src_cursor, gap, &mut dst, &mut buf)?;
            written += gap;
            let e = &archive.entries[i];
            if let Some(plain) = replacements.get(&e.norm_name) {
                write_encrypted_payload(&mut dst, plain, new_key.as_ref())?;
                written += plain.len() as u64;
            } else {
                src.seek(SeekFrom::Start(e.offset as u64))?;
                let mut left = e.size as usize;
                let mut done = 0usize;
                while left > 0 {
                    let want = left.min(buf.len());
                    src.read_exact(&mut buf[..want])?;
                    if let (Some(old), Some(new)) = (old_key.as_ref(), new_key.as_ref()) {
                        for (j, b) in buf[..want].iter_mut().enumerate() {
                            let k = (done + j) % 20;
                            *b ^= old[k] ^ new[k];
                        }
                    }
                    dst.write_all(&buf[..want])?;
                    left -= want;
                    done += want;
                }
                written += e.size as u64;
            }
            src_cursor = e.offset as u64 + e.size as u64;
        }
        copy_raw_range(&mut src, src_cursor, tail_gap, &mut dst, &mut buf)?;
        written += tail_gap;
        dst.flush()?;
        if written != total_size {
            let _ = std::fs::remove_file(&tmp);
            bail!("PF8 rewrite size mismatch");
        }
    }
    std::fs::rename(&tmp, &archive.path)
        .with_context(|| format!("cannot replace {}", archive.path.display()))?;
    Ok(())
}

fn copy_raw_range<W: Write>(
    src: &mut File,
    offset: u64,
    mut len: u64,
    dst: &mut W,
    buf: &mut [u8],
) -> Result<()> {
    if len == 0 {
        return Ok(());
    }
    src.seek(SeekFrom::Start(offset))?;
    while len > 0 {
        let want = (len as usize).min(buf.len());
        src.read_exact(&mut buf[..want])?;
        dst.write_all(&buf[..want])?;
        len -= want as u64;
    }
    Ok(())
}

fn write_encrypted_payload<W: Write>(
    dst: &mut W,
    plain: &[u8],
    key: Option<&[u8; 20]>,
) -> Result<()> {
    let mut buf = vec![0u8; plain.len().min(1024 * 1024)];
    let mut done = 0usize;
    while done < plain.len() {
        let want = (plain.len() - done).min(buf.len());
        buf[..want].copy_from_slice(&plain[done..done + want]);
        if let Some(key) = key {
            for (j, b) in buf[..want].iter_mut().enumerate() {
                *b ^= key[(done + j) % 20];
            }
        }
        dst.write_all(&buf[..want])?;
        done += want;
    }
    Ok(())
}

pub(crate) fn find_archives(root: &Path) -> Vec<Pf8Archive> {
    let Ok(rd) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.path())
        .collect();
    paths.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    let mut archives = Vec::new();
    for path in paths {
        let Ok(mut f) = File::open(&path) else {
            continue;
        };
        let mut head = [0u8; 4];
        if f.read_exact(&mut head).is_err() {
            continue;
        }
        if &head[0..2] != b"pf" || (head[2] != b'6' && head[2] != b'8') {
            continue;
        }
        if let Ok(archive) = Pf8Archive::open(&path) {
            archives.push(archive);
        }
    }
    archives
}

pub(crate) fn detect(root: &Path) -> bool {
    !find_archives(root).is_empty()
}

pub(crate) fn archive_source_paths(root: &Path) -> Vec<PathBuf> {
    find_archives(root).into_iter().map(|a| a.path).collect()
}

pub(crate) fn archive_label(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}


