/// Files that currently have an original backed up, sorted.
pub fn applied_files(backup_dir: &Path) -> Vec<String> {
    read_manifest(backup_dir)
        .map(|m| {
            let mut all = m.files;
            for f in m.created {
                if !all.contains(&f) {
                    all.push(f);
                }
            }
            all
        })
        .unwrap_or_default()
}

/// Restore several embedded archive entries in one archive rewrite and remove
/// their temporary backup copies afterwards.
fn restore_embedded_batch(
    root: &Path,
    label: &str,
    restores: &[(String, Vec<u8>, PathBuf)],
    apply: impl FnOnce(&Path, &[(String, Vec<u8>)]) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    if restores.is_empty() {
        return Ok(());
    }
    let batch: Vec<(String, Vec<u8>)> = restores
        .iter()
        .map(|(key, bytes, _)| (key.clone(), bytes.clone()))
        .collect();
    if let Err(e) = apply(root, &batch) {
        return Err(e.context(format!("cannot restore {label} embedded files")));
    }
    for (_, _, src) in restores {
        let _ = std::fs::remove_file(src);
    }
    Ok(())
}

fn restore_manifest_file(
    root: &Path,
    data: Option<&Path>,
    backup_dir: &Path,
    rel: &str,
) -> anyhow::Result<()> {
    let rel_path = Path::new(rel);
    // Only plain relative paths written by us are allowed.
    if rel_path
        .components()
        .any(|c| !matches!(c, Component::Normal(_)))
    {
        anyhow::bail!("backup manifest contains an unsafe path: {rel}");
    }
    let (src, dst) = if let Some(extra) = rel.strip_prefix("root:") {
        let extra_path = Path::new(extra);
        if extra_path
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
        {
            anyhow::bail!("backup manifest contains an unsafe path: {rel}");
        }
        // Images inside engines' archives are backed up individually;
        // restoring one rebuilds/updates the archive with its original bytes.
        if crate::kirikiri::split_xp3_path(extra).is_some() {
            let src = backup_dir.join("embedded").join(extra);
            if !src.is_file() {
                anyhow::bail!("backup file is missing: {}", src.display());
            }
            let bytes = std::fs::read(&src)?;
            crate::kirikiri::replace_archive_entry_bytes(root, extra, &bytes)?;
            let _ = std::fs::remove_file(&src);
            return Ok(());
        }
        if crate::renpy::split_archive_path(extra).is_some() {
            let src = backup_dir.join("embedded").join(extra);
            if !src.is_file() {
                anyhow::bail!("backup file is missing: {}", src.display());
            }
            let bytes = std::fs::read(&src)?;
            crate::renpy::replace_archive_entry_bytes(root, extra, &bytes)?;
            let _ = std::fs::remove_file(&src);
            return Ok(());
        }
        if crate::tyrano::split_tyrano_path(extra).is_some() {
            let src = backup_dir.join("embedded").join(extra);
            if !src.is_file() {
                anyhow::bail!("backup file is missing: {}", src.display());
            }
            let bytes = std::fs::read(&src)?;
            crate::tyrano::replace_archive_entry_bytes(root, extra, &bytes)?;
            let _ = std::fs::remove_file(&src);
            return Ok(());
        }
        if crate::artemis::split_artemis_path(extra).is_some() {
            let src = backup_dir.join("embedded").join(extra);
            if !src.is_file() {
                anyhow::bail!("backup file is missing: {}", src.display());
            }
            let bytes = std::fs::read(&src)?;
            crate::artemis::replace_archive_entry_bytes(root, extra, &bytes)?;
            let _ = std::fs::remove_file(&src);
            return Ok(());
        }
        (
            backup_dir.join("files").join(extra_path),
            root.join(extra_path),
        )
    } else {
        let data = data.ok_or_else(|| anyhow::anyhow!("no data/ folder found at {}", root.display()))?;
        (
            backup_dir.join("data").join(rel_path),
            data.join(rel_path),
        )
    };

    if !src.is_file() {
        anyhow::bail!("backup file is missing: {}", src.display());
    }
    if let Some(extra) = rel.strip_prefix("root:") {
        restore_split_archive_siblings(root, backup_dir, extra)?;
    }
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = dst.with_file_name(format!(
        "{}.mima-restore",
        dst.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "data".into())
    ));
    std::fs::copy(&src, &tmp)?;
    std::fs::rename(&tmp, &dst)?;
    Ok(())
}

/// LiveMaker split archives (`game.dat` + `game.001`, ...) are applied as one
/// unit; restore all backed-up numeric continuation parts with the index.
fn restore_split_archive_siblings(
    root: &Path,
    backup_dir: &Path,
    extra: &str,
) -> anyhow::Result<()> {
    let path = Path::new(extra);
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if ext != "dat" && ext != "exe" {
        return Ok(());
    }
    let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
        return Ok(());
    };
    let Some((stem, _)) = file_name.rsplit_once('.') else {
        return Ok(());
    };
    let parent = path.parent().unwrap_or_else(|| Path::new(""));
    let backup_parent = backup_dir.join("files").join(parent);
    let Ok(entries) = std::fs::read_dir(&backup_parent) else {
        return Ok(());
    };
    let mut siblings = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(suffix) = name.strip_prefix(&format!("{stem}.")) else {
            continue;
        };
        if suffix.len() == 3 && suffix.chars().all(|c| c.is_ascii_digit()) {
            siblings.push((entry.path(), root.join(parent).join(&name), name));
        }
    }
    for (src, dst, name) in siblings {
        if let Some(p) = dst.parent() {
            std::fs::create_dir_all(p)?;
        }
        let tmp = dst.with_file_name(format!("{name}.mima-restore"));
        std::fs::copy(&src, &tmp)?;
        std::fs::rename(&tmp, &dst)?;
    }
    Ok(())
}

/// Finish an Undo after the live files are restored. Remove the manifest
/// first so the project is definitely no longer marked as applied; deleting
/// the backup folder itself is best-effort because on FUSE filesystems an
/// open hard-linked backup (e.g. a large `app.asar`) can briefly turn into a
/// `.fuse_hidden` entry and make `remove_dir_all` return ENOTEMPTY.
fn clear_backup_dir(backup_dir: &Path) -> anyhow::Result<()> {
    let manifest = manifest_path(backup_dir);
    if manifest.is_file() {
        std::fs::remove_file(&manifest)?;
    }
    if backup_dir.exists() {
        if let Err(e) = std::fs::remove_dir_all(backup_dir) {
            eprintln!(
                "[mima] note: restored files, but could not fully remove backup folder {}: {e}",
                backup_dir.display()
            );
        }
    }
    Ok(())
}

fn manifest_path(backup_dir: &Path) -> PathBuf {
    backup_dir.join("manifest.json")
}

fn read_manifest(backup_dir: &Path) -> Option<Manifest> {
    let text = std::fs::read_to_string(manifest_path(backup_dir)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Merge newly touched files into the manifest, preserving earlier backups.
pub(crate) fn save_manifest(backup_dir: &Path, touched: &[String]) -> anyhow::Result<()> {
    let mut manifest = read_manifest(backup_dir).unwrap_or(Manifest {
        version: 1,
        files: Vec::new(),
        created: Vec::new(),
    });
    manifest.version = 1;
    for file in touched {
        if !manifest.files.contains(file) {
            manifest.files.push(file.clone());
        }
    }
    manifest.files.sort();

    write_manifest(backup_dir, &manifest)
}

/// Persist a manifest as-is.
fn write_manifest(backup_dir: &Path, manifest: &Manifest) -> anyhow::Result<()> {
    std::fs::create_dir_all(backup_dir)?;
    let mut out = Manifest {
        version: if manifest.version == 0 { 1 } else { manifest.version },
        files: manifest.files.clone(),
        created: manifest.created.clone(),
    };
    out.created.sort();
    out.created.dedup();
    let text = serde_json::to_string_pretty(&out)?;
    std::fs::write(manifest_path(backup_dir), text)?;
    Ok(())
}

/// Record files created by Apply that did not exist before; Undo deletes them.
pub(crate) fn record_created_files(
    backup_dir: &Path,
    created: &[String],
) -> anyhow::Result<()> {
    let mut manifest = read_manifest(backup_dir).unwrap_or(Manifest {
        version: 1,
        files: Vec::new(),
        created: Vec::new(),
    });
    manifest.version = 1;
    for file in created {
        if !manifest.created.contains(file) && !manifest.files.contains(file) {
            manifest.created.push(file.clone());
        }
    }
    write_manifest(backup_dir, &manifest)
}

/// Copy a data file to the backup folder unless it was saved before.
fn backup_file(data: &Path, file: &Path, backup_dir: &Path) -> anyhow::Result<()> {
    let rel = file.strip_prefix(data)?;
    let dst = backup_dir.join("data").join(rel);
    if dst.exists() {
        return Ok(());
    }
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(file, &dst)?;
    Ok(())
}

/// Back up a file outside data/ (e.g. bookshelf text) by root-relative path.
pub(crate) fn backup_root_file(root: &Path, file: &Path, backup_dir: &Path) -> anyhow::Result<()> {
    let rel = file.strip_prefix(root)?;
    let dst = backup_dir.join("files").join(rel);
    if dst.exists() {
        return Ok(());
    }
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(file, &dst)?;
    Ok(())
}

/// Back up a root file that the caller will replace atomically (write temp +
/// rename). Prefer a hard link so large archives (e.g. Electron app.asar) do
/// not duplicate disk space; fall back to a byte copy across filesystems.
pub(crate) fn backup_root_file_link_or_copy(
    root: &Path,
    file: &Path,
    backup_dir: &Path,
) -> anyhow::Result<()> {
    let rel = file.strip_prefix(root)?;
    let dst = backup_dir.join("files").join(rel);
    if dst.exists() {
        return Ok(());
    }
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    match std::fs::hard_link(file, &dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            std::fs::copy(file, &dst)?;
            Ok(())
        }
    }
}

/// Replace line `L<n>` (0-based) in a text document, preserving the rest.
fn apply_text_file(path: &Path, entries: &[(&str, &str)]) -> anyhow::Result<usize> {
    let raw = std::fs::read_to_string(path)?;
    let trailing_newline = raw.ends_with('\n');
    let mut lines: Vec<String> = raw.split('\n').map(|s| s.to_string()).collect();
    if trailing_newline {
        lines.pop();
    }

    let mut changed = 0usize;
    for (rest, text) in entries {
        let Some(idx) = rest.strip_prefix('L').and_then(|v| v.parse::<usize>().ok()) else {
            continue;
        };
        if let Some(line) = lines.get_mut(idx) {
            let trimmed = line.trim_end_matches('\r');
            let cr = trimmed.len() != line.len();
            *line = if cr { format!("{text}\r") } else { text.to_string() };
            changed += 1;
        }
    }
    if changed == 0 {
        return Ok(0);
    }

    let mut out = lines.join("\n");
    if trailing_newline {
        out.push('\n');
    }
    let tmp = path.with_file_name(format!(
        "{}.mima-tmp",
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".into())
    ));
    std::fs::write(&tmp, out)?;
    std::fs::rename(&tmp, path)?;
    Ok(changed)
}

fn write_text(path: &Path, text: &str) -> anyhow::Result<()> {
    let tmp = path.with_file_name(format!(
        "{}.mima-tmp",
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".into())
    ));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

fn write_json(path: &Path, json: &Value) -> anyhow::Result<()> {
    let bytes = serde_json::to_vec(json)?;
    let tmp = path.with_file_name(format!(
        "{}.mima-tmp",
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "data".into())
    ));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

