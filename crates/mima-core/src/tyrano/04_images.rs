/// List image entries in a TyranoScript Electron `app.asar` archive using
/// virtual paths (`resources/app.asar/data/bgimage/foo.png`).
pub fn scan_asar_image_entries(root: &Path) -> Vec<(String, u64)> {
    let Some(archive) = find_tyrano_asar(root) else {
        return Vec::new();
    };
    let Ok(info) = read_asar_info(&archive) else {
        return Vec::new();
    };
    let archive_rel = archive
        .strip_prefix(root)
        .unwrap_or(&archive)
        .to_string_lossy()
        .replace('\\', "/");
    let mut out = Vec::new();
    for file in list_asar_files(&info.header) {
        let lower = file.path.to_ascii_lowercase();
        if !is_tyrano_image_path(&lower) {
            continue;
        }
        out.push((format!("{archive_rel}/{}", file.path), file.size));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn is_tyrano_image_path(lower: &str) -> bool {
    let ext = lower.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    if !matches!(
        ext,
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "tga" | "dds" | "ico" | "svg" | "tlg"
    ) {
        return false;
    }
    lower.starts_with("data/bgimage/")
        || lower.starts_with("data/fgimage/")
        || lower.starts_with("data/image/")
}

/// List loose TyranoScript image files under `data/bgimage`, `data/fgimage`,
/// and `data/image`.
pub(crate) fn scan_loose_image_entries(root: &Path) -> Vec<(String, u64)> {
    let Some((base, prefix)) = find_tyrano_loose(root) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for sub in ["data/bgimage", "data/fgimage", "data/image"] {
        let dir = base.join(sub);
        if !dir.is_dir() {
            continue;
        }
        collect_loose_images(&base, &dir, &prefix, &mut out);
    }
    out
}

fn collect_loose_images(
    base: &Path,
    dir: &Path,
    prefix: &str,
    out: &mut Vec<(String, u64)>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            collect_loose_images(base, &path, prefix, out);
            continue;
        }
        let lower = name.to_ascii_lowercase();
        let ext = lower.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
        if !matches!(
            ext,
            "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "tga" | "dds" | "ico" | "svg"
        ) {
            continue;
        }
        let Ok(rel) = path.strip_prefix(base) else {
            continue;
        };
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        out.push((
            format!(
                "{prefix}{}",
                rel.to_string_lossy().replace('\\', "/")
            ),
            size,
        ));
    }
}
