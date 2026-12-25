/// Replace one image asset with externally edited bytes (for example a
/// hand-translated logo/title PNG). Backs up the original so the normal
/// Undo/Restore flow can put it back byte-for-byte.
pub fn replace_image_asset(
    root: &Path,
    rel_path: &str,
    new_bytes: &[u8],
    backup_dir: &Path,
) -> Result<ImageApplyReport> {
    let rel = Path::new(rel_path);
    if rel.as_os_str().is_empty()
        || rel.components().any(|c| !matches!(c, Component::Normal(_)))
    {
        anyhow::bail!("unsafe image path: {rel_path}");
    }
    let embedded = crate::kirikiri::split_xp3_path(rel_path).is_some()
        || crate::renpy::split_archive_path(rel_path).is_some()
        || crate::tyrano::split_tyrano_path(rel_path).is_some();
    let live_path = root.join(rel_path);
    if !embedded && !live_path.is_file() {
        anyhow::bail!("image not found: {}", live_path.display());
    }
    let (existing_raw, _, _) = images::read_image_source(root, rel_path)?;
    let new_img = if images::is_tlg_bytes(new_bytes) {
        images::decode_tlg_image(new_bytes)
            .with_context(|| format!("failed to decode replacement image for {rel_path}"))?
    } else {
        image::load_from_memory(new_bytes)
            .with_context(|| format!("replacement file is not a supported image: {rel_path}"))?
    };
    let existing_tlg = images::is_tlg_bytes(&existing_raw);
    let encrypted = !embedded && existing_raw.starts_with(&images::RPGMV_HEADER);
    let output_bytes = if existing_tlg {
        images::encode_tlg_image(&existing_raw, &new_img)?
    } else if encrypted {
        let mut png = Vec::new();
        new_img
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .context("failed to encode replacement image")?;
        images::encrypt_asset_bytes(root, &png)?
    } else {
        new_bytes.to_vec()
    };

    if embedded {
        let backup = backup_dir.join("embedded").join(rel_path);
        if !backup.is_file() {
            if let Some(parent) = backup.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&backup, &existing_raw)?;
        }
        if crate::kirikiri::split_xp3_path(rel_path).is_some() {
            crate::kirikiri::replace_archive_entry_bytes(root, rel_path, &output_bytes)?;
        } else if crate::renpy::split_archive_path(rel_path).is_some() {
            crate::renpy::replace_archive_entry_bytes(root, rel_path, &output_bytes)?;
        } else {
            crate::tyrano::replace_archive_entry_bytes(root, rel_path, &output_bytes)?;
        }
    } else {
        crate::apply::backup_root_file(root, &live_path, backup_dir)?;
        if let Some(parent) = live_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = live_path.with_file_name(format!(
            "{}.mima-tmp",
            live_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "image".into())
        ));
        std::fs::write(&tmp, &output_bytes)?;
        std::fs::rename(&tmp, &live_path)?;
    }
    crate::apply::save_manifest(backup_dir, &[format!("root:{rel_path}")])?;
    Ok(ImageApplyReport {
        applied: 1,
        files: 1,
    })
}
