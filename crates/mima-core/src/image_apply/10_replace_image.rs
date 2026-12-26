use image::GenericImageView;

fn image_format_from_magic(data: &[u8]) -> image::ImageFormat {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        image::ImageFormat::Png
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        image::ImageFormat::Jpeg
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        image::ImageFormat::Gif
    } else if data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        image::ImageFormat::WebP
    } else if data.starts_with(b"BM") {
        image::ImageFormat::Bmp
    } else {
        image::ImageFormat::Png
    }
}

fn encode_like_image(img: &image::DynamicImage, fmt: image::ImageFormat) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), fmt)
        .context("failed to encode replacement image")?;
    Ok(out)
}

/// Replace one image asset with externally edited bytes (for example a
/// hand-translated logo/title PNG). The replacement is resized to the
/// original asset's pixel dimensions when needed and encoded with the
/// original format/encryption/TLG container. Backs up the original so the
/// normal Undo/Restore flow can put it back byte-for-byte.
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
        || crate::tyrano::split_tyrano_path(rel_path).is_some()
        || crate::artemis::split_artemis_path(rel_path).is_some();
    let live_path = root.join(rel_path);
    if !embedded && !live_path.is_file() {
        anyhow::bail!("image not found: {}", live_path.display());
    }
    let embedded_backup = backup_dir.join("embedded").join(rel_path);
    let loose_backup = backup_dir.join("files").join(rel);
    let existing_raw = if embedded && embedded_backup.is_file() {
        std::fs::read(&embedded_backup)?
    } else if !embedded && loose_backup.is_file() {
        std::fs::read(&loose_backup)?
    } else {
        images::read_image_source(root, rel_path)?.0
    };
    let existing_tlg = images::is_tlg_bytes(&existing_raw);
    let encrypted = !embedded && existing_raw.starts_with(&images::RPGMV_HEADER);
    let existing_plain = if existing_tlg {
        Vec::new()
    } else {
        images::decode_asset_bytes(root, &existing_raw)?
    };
    let existing_img = if existing_tlg {
        images::decode_tlg_image(&existing_raw)
            .with_context(|| format!("failed to decode original image {rel_path}"))?
    } else {
        image::load_from_memory(&existing_plain)
            .with_context(|| format!("failed to decode original image {rel_path}"))?
    };
    let (orig_w, orig_h) = existing_img.dimensions();
    let new_img = if images::is_tlg_bytes(new_bytes) {
        images::decode_tlg_image(new_bytes)
            .with_context(|| format!("failed to decode replacement image for {rel_path}"))?
    } else {
        image::load_from_memory(new_bytes)
            .with_context(|| format!("replacement file is not a supported image: {rel_path}"))?
    };
    let needs_resize = new_img.dimensions() != (orig_w, orig_h);
    let sized_img = if needs_resize {
        image::DynamicImage::ImageRgba8(image::imageops::resize(
            &new_img.to_rgba8(),
            orig_w,
            orig_h,
            image::imageops::FilterType::Lanczos3,
        ))
    } else {
        new_img
    };
    let output_bytes = if existing_tlg {
        images::encode_tlg_image(&existing_raw, &sized_img)?
    } else if encrypted {
        let fmt = image_format_from_magic(&existing_plain);
        let encoded = encode_like_image(&sized_img, fmt)?;
        images::encrypt_asset_bytes(root, &encoded)?
    } else if needs_resize {
        let fmt = image_format_from_magic(&existing_plain);
        encode_like_image(&sized_img, fmt)?
    } else {
        new_bytes.to_vec()
    };

    if embedded {
        let backup = embedded_backup;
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
        } else if crate::tyrano::split_tyrano_path(rel_path).is_some() {
            crate::tyrano::replace_archive_entry_bytes(root, rel_path, &output_bytes)?;
        } else {
            crate::artemis::replace_archive_entry_bytes(root, rel_path, &output_bytes)?;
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
