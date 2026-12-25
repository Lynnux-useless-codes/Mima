fn directory_size(version: u32, names: &[Vec<u8>], count: usize) -> u64 {
    let names_size: usize = names.iter().map(|n| 4 + n.len()).sum();
    let mut size = 2 + 4 + 4 + names_size;
    size += (count + 1) * 8;
    size += count;
    size += count * 4;
    size += count * 4;
    size += count;
    if version < 101 {
        size -= (count + 1) * 4;
    }
    size as u64
}

fn encode_directory(
    version: u32,
    names_raw: &[Vec<u8>],
    offsets: &[u64],
    comp_types: &[u8],
    unk1s: &[u32],
    checksums: &[u32],
    encrypt_flags: &[u8],
) -> Vec<u8> {
    let count = names_raw.len();
    let mut out = Vec::with_capacity(directory_size(version, names_raw, count) as usize);
    out.extend_from_slice(b"vf");
    out.extend_from_slice(&version.to_le_bytes());
    out.extend_from_slice(&(count as u32).to_le_bytes());
    let mut name_keys = KeyStream::new();
    for name in names_raw {
        out.extend_from_slice(&(name.len() as u32).to_le_bytes());
        for &b in name {
            out.push(b ^ (name_keys.next() as u8));
        }
    }
    let mut low_keys = KeyStream::new();
    let mut high_keys = KeyStream::new();
    for &offset in offsets {
        let low = (offset & 0xFFFF_FFFF) as u32;
        let low_bytes = low.to_le_bytes();
        let key = low_keys.next().to_le_bytes();
        for i in 0..4 {
            out.push(low_bytes[i] ^ key[i]);
        }
        if version >= 101 {
            let split_high = ((offset >> 32) << 31) as u32;
            let high_bytes = split_high.to_le_bytes();
            let key_hi = high_keys.next().to_le_bytes();
            let mut d = [0u8; 4];
            for i in 0..4 {
                d[i] = high_bytes[i] ^ key_hi[i];
            }
            if d[3] & 0x80 != 0 {
                out.extend_from_slice(&[0xff; 4]);
            } else {
                out.extend_from_slice(&[0; 4]);
            }
        }
    }
    out.extend_from_slice(comp_types);
    for &v in unk1s {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for &v in checksums {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(encrypt_flags);
    out
}

struct PreparedEntry {
    orig_index: usize,
    compressed_size: u64,
    offset: u64,
    checksum: u32,
    compress_type: u8,
    replacement: Option<Vec<u8>>,
}

pub(crate) struct LmRewriteOutcome {
    pub(crate) created: Vec<PathBuf>,
}

/// Rewrite selected entries inside a VFF archive, preserving untouched
/// entries byte-for-byte and handling split 1 GiB parts.
pub(crate) fn rewrite_archive(
    archive: &LmArchive,
    replacements: &HashMap<String, Vec<u8>>,
) -> Result<LmRewriteOutcome> {
    let mut prepared = Vec::with_capacity(archive.entries.len());
    for (idx, entry) in archive.entries.iter().enumerate() {
        if let Some(data) = replacements.get(&entry.norm_name) {
            if entry.encrypt_flag != 0
                || (entry.compress_type != LM_COMP_NONE && entry.compress_type != LM_COMP_ZLIB)
            {
                bail!("cannot rewrite encrypted VFF entry {}", entry.name);
            }
            let raw = if entry.compress_type == LM_COMP_ZLIB {
                zlib_compress(data)?
            } else {
                data.clone()
            };
            prepared.push(PreparedEntry {
                orig_index: idx,
                compressed_size: raw.len() as u64,
                offset: 0,
                checksum: crc32fast::hash(&raw),
                compress_type: entry.compress_type,
                replacement: Some(raw),
            });
        } else {
            prepared.push(PreparedEntry {
                orig_index: idx,
                compressed_size: entry.compressed_size,
                offset: 0,
                checksum: entry.checksum,
                compress_type: entry.compress_type,
                replacement: None,
            });
        }
    }
    let names_raw: Vec<Vec<u8>> = archive
        .entries
        .iter()
        .map(|e| e.name_raw.clone())
        .collect();
    let dir_size = directory_size(archive.version, &names_raw, names_raw.len());
    let mut offsets = Vec::with_capacity(prepared.len() + 1);
    let mut cursor = dir_size;
    for p in &mut prepared {
        p.offset = cursor;
        offsets.push(cursor);
        cursor = cursor.checked_add(p.compressed_size).ok_or_else(|| anyhow!("VFF too large"))?;
    }
    offsets.push(cursor);
    let comp_types: Vec<u8> = prepared.iter().map(|p| p.compress_type).collect();
    let unk1s: Vec<u32> = archive.entries.iter().map(|e| e.unk1).collect();
    let checksums: Vec<u32> = prepared.iter().map(|p| p.checksum).collect();
    let encrypt_flags: Vec<u8> = archive.entries.iter().map(|e| e.encrypt_flag).collect();
    let directory = encode_directory(
        archive.version,
        &names_raw,
        &offsets,
        &comp_types,
        &unk1s,
        &checksums,
        &encrypt_flags,
    );
    if directory.len() as u64 != dir_size {
        bail!("internal VFF directory size mismatch");
    }
    let total_size = cursor;

    if archive.split {
        let part_count = (((total_size + SPLIT_PART_SIZE - 1) / SPLIT_PART_SIZE).max(1)) as usize;
        let base = archive.path.with_extension("");
        let mut finals = Vec::with_capacity(part_count);
        for i in 0..part_count {
            if i == 0 {
                finals.push(archive.path.clone());
            } else {
                finals.push(PathBuf::from(format!("{}.{i:03}", base.display())));
            }
        }
        let mut writers: Vec<(PathBuf, PathBuf, BufWriter<File>, u64)> =
            Vec::with_capacity(part_count);
        for final_path in &finals {
            let tmp = temp_path(final_path);
            let file = File::create(&tmp)
                .with_context(|| format!("cannot create {}", tmp.display()))?;
            if let Ok(meta) = std::fs::metadata(final_path) {
                let _ = std::fs::set_permissions(&tmp, meta.permissions());
            }
            writers.push((final_path.clone(), tmp, BufWriter::new(file), 0));
        }
        let mut out = SplitWriter { writers, idx: 0 };
        out.write_all(&directory)?;
        for p in &prepared {
            if let Some(raw) = &p.replacement {
                out.write_all(raw)?;
            } else {
                copy_archive_range(archive, p.orig_index, &mut out)?;
            }
        }
        if out.written_total() != total_size {
            bail!("VFF rewrite size mismatch");
        }
        out.finish()?;
        let final_set: HashSet<PathBuf> = finals.iter().cloned().collect();
        for old in &archive.parts {
            if !final_set.contains(old) {
                if old.is_file() {
                    let _ = std::fs::remove_file(old);
                }
            }
        }
        let created = finals
            .iter()
            .filter(|p| !archive.parts.contains(p))
            .cloned()
            .collect();
        Ok(LmRewriteOutcome { created })
    } else {
        let tmp = temp_path(&archive.path);
        let runner = || -> Result<()> {
            let file = File::create(&tmp)
                .with_context(|| format!("cannot create {}", tmp.display()))?;
            if let Ok(meta) = std::fs::metadata(&archive.path) {
                let _ = std::fs::set_permissions(&tmp, meta.permissions());
            }
            let mut dst = BufWriter::new(file);
            let mut written = 0u64;
            if archive.is_exe {
                let mut src = File::open(&archive.path)?;
                let mut left = archive.archive_offset;
                let mut buf = vec![0u8; 1024 * 1024];
                while left > 0 {
                    let want = (left as usize).min(buf.len());
                    src.read_exact(&mut buf[..want])?;
                    dst.write_all(&buf[..want])?;
                    left -= want as u64;
                }
            }
            dst.write_all(&directory)?;
            written += directory.len() as u64;
            for p in &prepared {
                if let Some(raw) = &p.replacement {
                    dst.write_all(raw)?;
                    written += raw.len() as u64;
                } else {
                    let entry = &archive.entries[p.orig_index];
                    let mut left = entry.compressed_size;
                    let mut logical = archive.archive_offset + entry.offset;
                    let mut buf = vec![0u8; 1024 * 1024];
                    while left > 0 {
                        let part_idx = if archive.split {
                            (logical / SPLIT_PART_SIZE) as usize
                        } else {
                            0
                        };
                        let part_off = if archive.split {
                            logical % SPLIT_PART_SIZE
                        } else {
                            logical
                        };
                        let part = archive
                            .parts
                            .get(part_idx)
                            .ok_or_else(|| anyhow!("truncated VFF source archive"))?;
                        let mut src = File::open(part)?;
                        src.seek(SeekFrom::Start(part_off))?;
                        let boundary = if archive.split {
                            (SPLIT_PART_SIZE - part_off).min(left)
                        } else {
                            left
                        };
                        let want = (boundary as usize).min(buf.len());
                        src.read_exact(&mut buf[..want])?;
                        dst.write_all(&buf[..want])?;
                        written += want as u64;
                        left -= want as u64;
                        logical += want as u64;
                    }
                }
            }
            if archive.is_exe {
                dst.write_all(&(archive.archive_offset as u32).to_le_bytes())?;
                dst.write_all(b"lv")?;
                written += 6;
            }
            dst.flush()?;
            let expected = total_size + if archive.is_exe { 6 } else { 0 };
            if written != expected {
                bail!("VFF rewrite size mismatch");
            }
            std::fs::rename(&tmp, &archive.path)
                .with_context(|| format!("cannot replace {}", archive.path.display()))?;
            Ok(())
        };
        runner()?;
        Ok(LmRewriteOutcome {
            created: Vec::new(),
        })
    }
}

fn temp_path(final_path: &Path) -> PathBuf {
    final_path.with_file_name(format!(
        "{}.mima-tmp",
        final_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "archive".into())
    ))
}

struct SplitWriter {
    writers: Vec<(PathBuf, PathBuf, BufWriter<File>, u64)>,
    idx: usize,
}

impl SplitWriter {
    fn written_total(&self) -> u64 {
        self.writers.iter().map(|w| w.3).sum()
    }

    fn write_all(&mut self, mut data: &[u8]) -> Result<()> {
        while !data.is_empty() {
            if self.idx >= self.writers.len() {
                bail!("VFF output has no space left");
            }
            let space = SPLIT_PART_SIZE - self.writers[self.idx].3;
            if space == 0 {
                self.writers[self.idx].2.flush()?;
                self.idx += 1;
                continue;
            }
            let take = (data.len() as u64).min(space) as usize;
            self.writers[self.idx].2.write_all(&data[..take])?;
            self.writers[self.idx].3 += take as u64;
            data = &data[take..];
        }
        Ok(())
    }

    fn finish(mut self) -> Result<()> {
        for (_, _, writer, _) in &mut self.writers {
            writer.flush()?;
        }
        for (final_path, tmp, _, _) in &self.writers {
            std::fs::rename(tmp, final_path)
                .with_context(|| format!("cannot replace {}", final_path.display()))?;
        }
        Ok(())
    }
}

fn copy_archive_range(
    archive: &LmArchive,
    entry_index: usize,
    out: &mut SplitWriter,
) -> Result<()> {
    let entry = &archive.entries[entry_index];
    let mut left = entry.compressed_size;
    let mut logical = archive.archive_offset + entry.offset;
    let mut buf = vec![0u8; 1024 * 1024];
    while left > 0 {
        let (part_idx, part_off) = if archive.split {
            (
                (logical / SPLIT_PART_SIZE) as usize,
                logical % SPLIT_PART_SIZE,
            )
        } else {
            (0usize, logical)
        };
        let part = archive
            .parts
            .get(part_idx)
            .ok_or_else(|| anyhow!("truncated VFF source archive"))?;
        let mut f = File::open(part)?;
        f.seek(SeekFrom::Start(part_off))?;
        let boundary = if archive.split {
            (SPLIT_PART_SIZE - part_off).min(left)
        } else {
            left
        };
        let want = (boundary as usize).min(buf.len());
        f.read_exact(&mut buf[..want])?;
        out.write_all(&buf[..want])?;
        left -= want as u64;
        logical += want as u64;
    }
    Ok(())
}
