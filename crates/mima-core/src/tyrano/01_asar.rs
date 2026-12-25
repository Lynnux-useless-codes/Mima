// Electron ASAR archive reading/rewriting used by TyranoScript games.
//
// The archive header is a Chromium pickle containing a JSON file tree; file
// data follows the header. Rewriting rebuilds the header with fresh offsets
// and streams unchanged entries byte-for-byte, so only translated `.ks`
// scripts change while media entries stay identical.

use serde_json::Value;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub(crate) struct AsarInfo {
    pub(crate) header: Value,
    pub(crate) data_base: u64,
}

#[derive(Clone)]
pub(crate) struct AsarFile {
    pub(crate) path: String,
    pub(crate) size: u64,
    pub(crate) offset: u64,
    pub(crate) unpacked: bool,
}

fn read_asar_info(path: &Path) -> Result<AsarInfo> {
    let mut file =
        File::open(path).with_context(|| format!("cannot open asar {}", path.display()))?;
    let mut size_buf = [0u8; 8];
    file.read_exact(&mut size_buf)
        .with_context(|| format!("not an asar archive: {}", path.display()))?;
    let outer_size = u32::from_le_bytes(size_buf[0..4].try_into().unwrap());
    let header_size = u32::from_le_bytes(size_buf[4..8].try_into().unwrap());
    if outer_size != 4 || header_size < 8 || header_size > 256 * 1024 * 1024 {
        bail!("not an asar archive (bad header): {}", path.display());
    }
    let mut hbuf = vec![0u8; header_size as usize];
    file.read_exact(&mut hbuf)
        .with_context(|| format!("truncated asar header: {}", path.display()))?;
    let payload_size = u32::from_le_bytes(hbuf[0..4].try_into().unwrap());
    let json_len = u32::from_le_bytes(hbuf[4..8].try_into().unwrap()) as usize;
    if payload_size.checked_add(4) != Some(header_size) || json_len.saturating_add(8) > hbuf.len()
    {
        bail!("malformed asar header: {}", path.display());
    }
    let header: Value = serde_json::from_slice(&hbuf[8..8 + json_len])
        .with_context(|| format!("invalid asar header JSON: {}", path.display()))?;
    Ok(AsarInfo {
        header,
        data_base: 8 + u64::from(header_size),
    })
}

fn lookup_asar_entry<'a>(root: &'a Value, internal: &str) -> Option<&'a Value> {
    let mut node = root;
    for part in internal.split('/').filter(|p| !p.is_empty()) {
        node = node.get("files")?.get(part)?;
    }
    Some(node)
}

fn collect_asar_files(node: &Value, prefix: &str, out: &mut Vec<AsarFile>) {
    let Some(files) = node.get("files").and_then(Value::as_object) else {
        return;
    };
    for (name, child) in files {
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        if child.get("files").is_some() {
            collect_asar_files(child, &path, out);
            continue;
        }
        if child.get("link").is_some() {
            continue;
        }
        let Some(size) = child.get("size").and_then(Value::as_u64) else {
            continue;
        };
        let unpacked = child
            .get("unpacked")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let offset = child
            .get("offset")
            .and_then(|v| {
                v.as_str()
                    .and_then(|s| s.parse::<u64>().ok())
                    .or_else(|| v.as_u64())
            })
            .unwrap_or(0);
        out.push(AsarFile {
            path,
            size,
            offset,
            unpacked,
        });
    }
}

pub(crate) fn list_asar_files(header: &Value) -> Vec<AsarFile> {
    let mut out = Vec::new();
    collect_asar_files(header, "", &mut out);
    out
}

fn read_asar_entry(path: &Path, data_base: u64, entry: &AsarFile) -> Result<Vec<u8>> {
    if entry.size > 64 * 1024 * 1024 {
        bail!("asar entry too large: {}", entry.path);
    }
    let mut buf = vec![0u8; entry.size as usize];
    if entry.unpacked {
        let unpacked = PathBuf::from(format!("{}.unpacked", path.to_string_lossy()));
        let file = unpacked.join(&entry.path);
        let mut f = File::open(&file)
            .with_context(|| format!("missing unpacked asar file {}", file.display()))?;
        f.read_exact(&mut buf)?;
    } else {
        let mut file = File::open(path)?;
        file.seek(SeekFrom::Start(data_base + entry.offset))?;
        file.read_exact(&mut buf)?;
    }
    Ok(buf)
}

/// Find `resources/app.asar` (or `app.asar` when the user picked `resources`).
pub(crate) fn find_tyrano_asar(root: &Path) -> Option<PathBuf> {
    for rel in ["resources/app.asar", "app.asar"] {
        let path = root.join(rel);
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

pub(crate) fn is_tyrano_asar_path(path: &Path) -> bool {
    read_asar_info(path)
        .map(|info| asar_is_tyrano(&info.header))
        .unwrap_or(false)
}

/// Find a loose TyranoScript project directory (`data/scenario` with `.ks`).
pub(crate) fn find_tyrano_loose(root: &Path) -> Option<(PathBuf, String)> {
    for (base, prefix) in [
        (root.to_path_buf(), String::new()),
        (root.join("resources").join("app"), "resources/app/".into()),
        (root.join("app"), "app/".into()),
    ] {
        let scenario = base.join("data").join("scenario");
        if scenario.is_dir() && dir_has_ks(&scenario) {
            return Some((base, prefix));
        }
    }
    None
}

fn dir_has_ks(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if dir_has_ks(&path) {
                return true;
            }
        } else if path
            .extension()
            .map(|e| e.eq_ignore_ascii_case("ks"))
            .unwrap_or(false)
        {
            return true;
        }
    }
    false
}

/// True when an asar header looks like a TyranoScript bundle.
pub(crate) fn asar_is_tyrano(header: &Value) -> bool {
    let has_tyrano = header
        .get("files")
        .and_then(|f| f.get("tyrano"))
        .is_some();
    let has_scenario = list_asar_files(header).iter().any(|f| {
        let lower = f.path.to_ascii_lowercase();
        lower.starts_with("data/scenario/") && lower.ends_with(".ks")
    });
    has_scenario && (has_tyrano || header.get("files").and_then(|f| f.get("package.json")).is_some())
}

/// Split `resources/app.asar/data/scenario/foo.ks` into archive and entry.
pub fn split_tyrano_path(rel_path: &str) -> Option<(&str, &str)> {
    let lower = rel_path.to_ascii_lowercase();
    let idx = lower.find(".asar/")?;
    let cut = idx + 5;
    Some((&rel_path[..cut], &rel_path[cut + 1..]))
}

/// Read one file entry from a Tyrano `.asar` archive.
pub fn read_archive_entry_bytes(root: &Path, rel_path: &str) -> Result<Vec<u8>> {
    let (archive_rel, internal) =
        split_tyrano_path(rel_path).ok_or_else(|| anyhow!("not an asar path: {rel_path}"))?;
    let archive_path = root.join(archive_rel);
    let info = read_asar_info(&archive_path)?;
    let node = lookup_asar_entry(&info.header, internal)
        .ok_or_else(|| anyhow!("asar entry not found: {rel_path}"))?;
    let entry = collect_single_file(node, internal)?;
    read_asar_entry(&archive_path, info.data_base, &entry)
}

fn collect_single_file(node: &Value, path: &str) -> Result<AsarFile> {
    if node.get("files").is_some() || node.get("link").is_some() {
        bail!("asar entry is not a regular file: {path}");
    }
    let size = node
        .get("size")
        .and_then(Value::as_u64)
        .ok_or_else(|| anyhow!("asar entry has no size: {path}"))?;
    let unpacked = node
        .get("unpacked")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let offset = node
        .get("offset")
        .and_then(|v| {
            v.as_str()
                .and_then(|s| s.parse::<u64>().ok())
                .or_else(|| v.as_u64())
        })
        .unwrap_or(0);
    Ok(AsarFile {
        path: path.to_string(),
        size,
        offset,
        unpacked,
    })
}

/// Rewrite selected entries inside an asar archive, preserving everything
/// else. Used by text apply and image apply.
pub(crate) fn replace_asar_entries(
    archive: &Path,
    replacements: &HashMap<String, Vec<u8>>,
) -> Result<()> {
    let info = read_asar_info(archive)?;
    let old_files: HashMap<String, AsarFile> = list_asar_files(&info.header)
        .into_iter()
        .map(|f| (f.path.clone(), f))
        .collect();
    for (path, _) in replacements {
        let parts: Vec<&str> = path.split('/').collect();
        if path.is_empty()
            || parts
                .iter()
                .any(|p| p.is_empty() || *p == "." || *p == "..")
        {
            bail!("unsafe asar entry path: {path}");
        }
        if let Some(entry) = old_files.get(path) {
            if entry.unpacked {
                bail!("cannot rewrite unpacked asar entry: {path}");
            }
        }
    }

    let mut new_header = info.header.clone();
    for path in replacements.keys() {
        if !old_files.contains_key(path) {
            ensure_asar_file(&mut new_header, path)?;
        }
    }
    let mut order: Vec<(String, u64)> = Vec::new();
    let mut offset = 0u64;
    assign_offsets(
        &mut new_header,
        "",
        replacements,
        &mut offset,
        &mut order,
    )?;

    let json = serde_json::to_vec(&new_header)?;
    let json_len = json.len();
    let padded = (8 + json_len + 3) & !3;
    if padded > u32::MAX as usize {
        bail!("asar header too large");
    }
    let header_size = padded as u32;
    let mut hbuf = Vec::with_capacity(padded);
    hbuf.extend_from_slice(&(header_size - 4).to_le_bytes());
    hbuf.extend_from_slice(&(json_len as u32).to_le_bytes());
    hbuf.extend_from_slice(&json);
    hbuf.resize(padded, 0);
    let mut size_buf = [0u8; 8];
    size_buf[0..4].copy_from_slice(&4u32.to_le_bytes());
    size_buf[4..8].copy_from_slice(&header_size.to_le_bytes());

    let tmp = archive.with_file_name(format!(
        "{}.mima-tmp",
        archive
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "app.asar".into())
    ));
    let write_result = (|| -> Result<()> {
        let mut src = File::open(archive)?;
        let mut dst = File::create(&tmp)?;
        dst.write_all(&size_buf)?;
        dst.write_all(&hbuf)?;
        for (path, size) in &order {
            if let Some(bytes) = replacements.get(path) {
                if bytes.len() as u64 != *size {
                    bail!("internal asar size mismatch for {path}");
                }
                dst.write_all(bytes)?;
            } else {
                let Some(old) = old_files.get(path) else {
                    bail!("internal asar entry vanished: {path}");
                };
                src.seek(SeekFrom::Start(info.data_base + old.offset))?;
                let copied = std::io::copy(&mut (&mut src).take(*size), &mut dst)?;
                if copied != *size {
                    bail!("truncated asar entry: {path}");
                }
            }
        }
        dst.flush()?;
        Ok(())
    })();
    if let Err(e) = write_result {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, archive)
        .with_context(|| format!("failed to replace asar {}", archive.display()))?;
    Ok(())
}

fn assign_offsets(
    node: &mut Value,
    prefix: &str,
    replacements: &HashMap<String, Vec<u8>>,
    offset: &mut u64,
    order: &mut Vec<(String, u64)>,
) -> Result<()> {
    let Some(files) = node.get_mut("files").and_then(Value::as_object_mut) else {
        return Ok(());
    };
    for (name, child) in files.iter_mut() {
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        if child.get("files").is_some() {
            assign_offsets(child, &path, replacements, offset, order)?;
            continue;
        }
        if child.get("link").is_some()
            || child
                .get("unpacked")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        {
            continue;
        }
        let size = if let Some(bytes) = replacements.get(&path) {
            let size = bytes.len() as u64;
            child["size"] = Value::from(size);
            size
        } else {
            child
                .get("size")
                .and_then(Value::as_u64)
                .ok_or_else(|| anyhow!("asar entry has no size: {path}"))?
        };
        child["offset"] = Value::String(offset.to_string());
        order.push((path, size));
        *offset += size;
    }
    Ok(())
}

/// Replace one file entry in an asar archive addressed by virtual path.
pub fn replace_archive_entry_bytes(root: &Path, rel_path: &str, data: &[u8]) -> Result<()> {
    let (archive_rel, internal) =
        split_tyrano_path(rel_path).ok_or_else(|| anyhow!("not an asar path: {rel_path}"))?;
    let archive_path = root.join(archive_rel);
    let mut replacements = HashMap::new();
    replacements.insert(internal.to_string(), data.to_vec());
    replace_asar_entries(&archive_path, &replacements)
}