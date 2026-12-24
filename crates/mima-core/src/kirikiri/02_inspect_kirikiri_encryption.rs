/// Inspect root-level XP3 archives without decoding their payloads.
pub fn inspect_kirikiri_encryption(root: &Path) -> Xp3EncryptionInfo {
    let filtered = xp3_filter_enabled(root);
    let mut report = Xp3EncryptionInfo::default();
    for archive_path in collect_archives(root) {
        let name = archive_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let Ok(mut file) = File::open(&archive_path) else {
            report.archives.push(Xp3ArchiveEncryptionInfo {
                name,
                ..Default::default()
            });
            continue;
        };
        let Ok(len) = file.metadata().map(|m| m.len()) else {
            report.archives.push(Xp3ArchiveEncryptionInfo {
                name,
                ..Default::default()
            });
            continue;
        };
        let Ok(index) = parse_xp3(&mut file, len) else {
            report.archives.push(Xp3ArchiveEncryptionInfo {
                name,
                ..Default::default()
            });
            continue;
        };
        let mut info = Xp3ArchiveEncryptionInfo {
            name,
            readable: true,
            entries: index.entries.len(),
            ..Default::default()
        };
        let mut modes = Vec::new();
        for entry in &index.entries {
            if entry.name.contains(XP3_PROTECTED_MARKER) {
                info.marker = true;
            }
            if !entry_is_encrypted(entry) {
                continue;
            }
            info.protected_entries += 1;
            if is_protected_script_name(&entry.name) {
                info.protected_scripts += 1;
                if modes.is_empty() {
                    if let Ok(outer) = read_entry_outer(&mut file, entry, filtered) {
                        if let Some(mode) = protected_script_mode(&outer) {
                            modes.push(mode);
                        }
                    }
                }
            }
        }
        modes.sort_unstable();
        modes.dedup();
        info.protected_assets = info
            .protected_entries
            .saturating_sub(info.protected_scripts);
        info.protected = info.protected_entries > 0 || info.marker;
        info.script_cipher_modes = modes.clone();
        for mode in modes {
            if !report.script_cipher_modes.contains(&mode) {
                report.script_cipher_modes.push(mode);
            }
        }
        report.protected |= info.protected;
        report.archives.push(info);
    }
    report.script_cipher_modes.sort_unstable();
    report
}

/// Per-archive result of a read-only protected-entry round-trip check.
#[derive(Debug, Clone, Default)]
pub struct Xp3ArchiveRoundtrip {
    pub name: String,
    pub readable: bool,
    pub error: Option<String>,
    pub protected_entries: usize,
    pub script_entries: usize,
    pub verified: usize,
    pub mismatches: Vec<String>,
}

/// Round-trip verification across protected XP3 entries.
#[derive(Debug, Clone, Default)]
pub struct Xp3RoundtripReport {
    pub archives: Vec<Xp3ArchiveRoundtrip>,
    pub protected_entries: usize,
    pub script_entries: usize,
    pub verified: usize,
    pub mismatch_count: usize,
    pub ok: bool,
}

/// Verify that every protected entry can be decrypted and re-encrypted back to
/// the exact stored outer payload, ciphertext, Adler-32 and zlib stream. Read
/// only: nothing on disk is modified.
pub fn verify_kirikiri_roundtrip(
    root: &Path,
    archive_filter: Option<&str>,
) -> Result<Xp3RoundtripReport> {
    let filtered = xp3_filter_enabled(root);
    let mut report = Xp3RoundtripReport::default();
    let mut matched = false;
    for archive_path in collect_archives(root) {
        let name = archive_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if let Some(filter) = archive_filter {
            if !name.eq_ignore_ascii_case(filter) {
                continue;
            }
        }
        matched = true;
        let original = std::fs::read(&archive_path)
            .with_context(|| format!("cannot read {}", archive_path.display()))?;
        let mut cursor = Cursor::new(original.as_slice());
        let mut archive = Xp3ArchiveRoundtrip {
            name,
            ..Default::default()
        };
        let index = match parse_xp3(&mut cursor, original.len() as u64) {
            Ok(index) => index,
            Err(e) => {
                archive.error = Some(e.to_string());
                report.archives.push(archive);
                continue;
            }
        };
        archive.readable = true;
        for entry in &index.entries {
            if !entry_is_encrypted(entry) {
                continue;
            }
            archive.protected_entries += 1;
            let check = (|| -> Result<()> {
                let outer = read_entry_outer(&mut cursor, entry, filtered)?;
                let encoded = match protected_script_mode(&outer) {
                    Some(mode) => {
                        archive.script_entries += 1;
                        let decoded = decode_protected_script(outer.clone())?;
                        encode_protected_script(&decoded, mode)?
                    }
                    None => outer.clone(),
                };
                if encoded != outer {
                    bail!("inner script round-trip mismatch");
                }
                let adler = adler32(&encoded);
                if Some(adler) != entry.adler {
                    bail!("adler32 mismatch");
                }
                let mut cipher = encoded;
                let key = ((adler >> 3) & 0xff) as u8;
                for byte in &mut cipher {
                    *byte ^= key;
                }
                if filtered {
                    let key = adler as u8;
                    for byte in &mut cipher {
                        *byte ^= key;
                    }
                }
                let mut stored_cipher = Vec::new();
                for seg in &entry.segments {
                    cursor.seek(SeekFrom::Start(seg.offset))?;
                    let mut raw = vec![0u8; seg.stored_size as usize];
                    cursor.read_exact(&mut raw)?;
                    if seg.compressed {
                        let mut decoder = ZlibDecoder::new(&raw[..]);
                        let mut part = Vec::new();
                        decoder.read_to_end(&mut part)?;
                        stored_cipher.extend_from_slice(&part);
                    } else {
                        stored_cipher.extend_from_slice(&raw);
                    }
                }
                if cipher != stored_cipher {
                    bail!("outer ciphertext mismatch");
                }
                let recompressed = zlib_compress(&cipher)?;
                let mut decoder = ZlibDecoder::new(&recompressed[..]);
                let mut inflated = Vec::new();
                decoder.read_to_end(&mut inflated)?;
                if inflated != stored_cipher {
                    bail!("zlib round-trip mismatch");
                }
                Ok(())
            })();
            match check {
                Ok(()) => archive.verified += 1,
                Err(e) => archive.mismatches.push(format!("{}: {e}", entry.name)),
            }
        }
        report.protected_entries += archive.protected_entries;
        report.script_entries += archive.script_entries;
        report.verified += archive.verified;
        report.mismatch_count += archive.mismatches.len();
        report.archives.push(archive);
    }
    if let Some(filter) = archive_filter {
        if !matched {
            bail!("archive not found under game root: {filter}");
        }
    }
    report.ok = report.mismatch_count == 0
        && report
            .archives
            .iter()
            .all(|a| a.readable && a.error.is_none());
    Ok(report)
}

fn read_entry_outer<R: Read + Seek>(
    reader: &mut R,
    entry: &Xp3Entry,
    filtered: bool,
) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(entry.original_size.min(64 * 1024 * 1024) as usize);
    for seg in &entry.segments {
        reader.seek(SeekFrom::Start(seg.offset))?;
        let mut raw = vec![0u8; seg.stored_size as usize];
        reader.read_exact(&mut raw)?;
        if seg.compressed {
            let mut decoder = ZlibDecoder::new(&raw[..]);
            let mut part = Vec::new();
            decoder.read_to_end(&mut part)?;
            out.extend_from_slice(&part);
        } else {
            out.extend_from_slice(&raw);
        }
    }
    if entry_is_encrypted(entry) {
        // Protected XP3 entries XOR the decompressed payload with
        // `((adler32 >> 3) & 0xff)`. The stored adler is the plaintext one.
        let adler = entry
            .adler
            .ok_or_else(|| anyhow!("XP3 entry has no adler32: {}", entry.name))?;
        let key = ((adler >> 3) & 0xff) as u8;
        for byte in &mut out {
            *byte ^= key;
        }
    }
    if filtered {
        // Games shipping xp3dec.tpm register an extraction filter that XORs
        // every decompressed byte with the low byte of the entry's Adler-32.
        let key = entry
            .adler
            .ok_or_else(|| anyhow!("XP3 entry has no adler32: {}", entry.name))?
            as u8;
        for byte in &mut out {
            *byte ^= key;
        }
    }
    Ok(out)
}

fn read_entry_data<R: Read + Seek>(
    reader: &mut R,
    entry: &Xp3Entry,
    filtered: bool,
) -> Result<Vec<u8>> {
    let out = read_entry_outer(reader, entry, filtered)?;
    if entry_is_encrypted(entry) {
        decode_protected_script(out)
    } else {
        Ok(out)
    }
}

fn adler32(data: &[u8]) -> u32 {
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in data {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn zlib_compress(data: &[u8]) -> Result<Vec<u8>> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(data)?;
    Ok(encoder.finish()?)
}

