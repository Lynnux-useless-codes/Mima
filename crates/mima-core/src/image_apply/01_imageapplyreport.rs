/// Result of applying image translations.
pub struct ImageApplyReport {
    pub applied: usize,
    pub files: usize,
}

#[derive(Clone, Copy, Debug)]
struct TextStyle {
    fill: [u8; 4],
    outline: Option<[u8; 4]>,
}

#[derive(Clone)]
struct LoadedFont {
    data: Vec<u8>,
    face_index: u32,
    /// Extra `wght` axis value for variable system fonts (bold fallback).
    weight: Option<f32>,
}

struct Prepared<'a> {
    region: &'a ImageTextRegion,
    rect: (u32, u32, u32, u32),
    padded: (u32, u32, u32, u32),
    transparent_bg: bool,
    style: TextStyle,
    /// Alpha multiplier for rendered fill/outline (0..255), from the original
    /// text/layer opacity.
    text_opacity: u8,
    /// True when the text shares the background layer's alpha (semi-transparent
    /// panel/banner): blend RGB while keeping destination alpha.
    preserve_bg_alpha: bool,
}

const PAD: i32 = 2;
/// Write translated image text into the game's image files. Originals are
/// copied into `backup_dir` first so `undo_rpgm` / `undo_file_rpgm` restore
/// them exactly.
pub fn apply_images(
    root: &Path,
    records: &[ImageRecord],
    backup_dir: &Path,
) -> Result<ImageApplyReport> {
    let (report, pending_tyrano, touched) = render_images(root, records, backup_dir)?;
    if !pending_tyrano.is_empty() {
        crate::tyrano::replace_archive_entries_batch(root, &pending_tyrano)?;
    }
    if !touched.is_empty() {
        crate::apply::save_manifest(backup_dir, &touched)?;
    }
    Ok(report)
}

/// Apply TyranoScript text and images with a single `app.asar` rewrite.
pub fn apply_tyrano_and_images(
    root: &Path,
    translations: &[(String, String)],
    records: &[ImageRecord],
    backup_dir: &Path,
    wrap_dialogue: bool,
    force_tyrano_replace: bool,
) -> Result<(crate::apply::ApplyReport, ImageApplyReport)> {
    let (image_report, pending_tyrano, touched) =
        render_images(root, records, backup_dir)?;
    let text_report = crate::tyrano::apply_tyrano_with_entries(
        root,
        translations,
        &pending_tyrano,
        &touched,
        wrap_dialogue,
        force_tyrano_replace,
        backup_dir,
    )?;
    Ok((text_report, image_report))
}

pub(crate) fn render_images(
    root: &Path,
    records: &[ImageRecord],
    backup_dir: &Path,
) -> Result<(ImageApplyReport, Vec<(String, Vec<u8>)>, Vec<String>)> {
    let mut touched: Vec<String> = Vec::new();
    let mut applied = 0usize;
    let mut font_cache: HashMap<Option<String>, LoadedFont> = HashMap::new();
    let mut pending_tyrano: Vec<(String, Vec<u8>)> = Vec::new();

    for record in records {
        let translated: Vec<&ImageTextRegion> = record
            .texts
            .iter()
            .filter(|region| {
                let tr = region.translation.as_deref().unwrap_or("").trim();
                !tr.is_empty() && tr != region.text.trim()
            })
            .collect();
        if translated.is_empty() {
            continue;
        }
        let rel = Path::new(&record.key);
        if rel.as_os_str().is_empty()
            || rel
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
        {
            continue;
        }
        let embedded = crate::kirikiri::split_xp3_path(&record.key).is_some()
            || crate::renpy::split_archive_path(&record.key).is_some()
            || crate::tyrano::split_tyrano_path(&record.key).is_some();
        let live_path = root.join(&record.key);
        if !embedded && !live_path.is_file() {
            continue;
        }
        let backup_embedded = backup_dir.join("embedded").join(&record.key);
        let backup_path = backup_dir.join("files").join(rel);
        let base_raw = if embedded {
            if backup_embedded.is_file() {
                std::fs::read(&backup_embedded)?
            } else {
                images::read_image_source(root, &record.key)?.0
            }
        } else if backup_path.is_file() {
            std::fs::read(&backup_path)?
        } else {
            std::fs::read(&live_path)?
        };
        let encrypted = !embedded && base_raw.starts_with(&images::RPGMV_HEADER);
        let base_is_tlg = images::is_tlg_bytes(&base_raw);
        let base_img = if base_is_tlg {
            images::decode_tlg_image(&base_raw)
                .with_context(|| format!("failed to decode TLG image {}", record.key))?
                .to_rgba8()
        } else {
            let decoded = images::decode_asset_bytes(root, &base_raw)?;
            image::load_from_memory(&decoded)
                .with_context(|| format!("failed to decode image {}", record.key))?
                .to_rgba8()
        };
        let (w, h) = base_img.dimensions();
        if w == 0 || h == 0 {
            continue;
        }

        let mut prepared = Vec::new();
        for region in translated {
            let (x0, y0, x1, y1) = region.pixel_rect(w, h);
            if x1 <= x0 + 1 || y1 <= y0 + 1 {
                continue;
            }
            let px0 = (x0 as i32 - PAD).clamp(0, w as i32 - 1) as u32;
            let py0 = (y0 as i32 - PAD).clamp(0, h as i32 - 1) as u32;
            let px1 = (x1 as i32 + PAD).clamp(1, w as i32) as u32;
            let py1 = (y1 as i32 + PAD).clamp(1, h as i32) as u32;
            if px1 <= px0 || py1 <= py0 {
                continue;
            }
            let padded = (px0, py0, px1, py1);
            let transparent_bg = has_transparent_background(&base_img, padded);
            let text_alpha = max_alpha_in_rect(&base_img, (x0, y0, x1, y1));
            let (text_opacity, preserve_bg_alpha) = if transparent_bg {
                (if text_alpha == 0 { 255 } else { text_alpha }, false)
            } else {
                let bg_alpha = median_ring_alpha(&base_img, padded);
                if text_alpha as u16 > bg_alpha as u16 + 24 {
                    // Text is more opaque than the background layer (e.g.
                    // opaque lettering on a translucent panel).
                    (if text_alpha == 0 { 255 } else { text_alpha }, false)
                } else {
                    // Text shares the panel/layer opacity; keep destination
                    // alpha and only blend the glyph colors.
                    (255, true)
                }
            };
            let mut style = infer_style(
                &base_img,
                (x0, y0, x1, y1),
                transparent_bg,
                region,
            );
            if let Some(fill) = region
                .fill_color
                .as_deref()
                .and_then(parse_hex_color)
            {
                style.fill = fill;
            }
            if let Some(spec) = region.outline_color.as_deref() {
                let spec = spec.trim();
                if spec.is_empty() || spec.eq_ignore_ascii_case("none") {
                    style.outline = None;
                } else if let Some(color) = parse_hex_color(spec) {
                    style.outline = Some(color);
                }
            }
            prepared.push(Prepared {
                region,
                rect: (x0, y0, x1, y1),
                padded,
                transparent_bg,
                style,
                text_opacity,
                preserve_bg_alpha,
            });
        }
        if prepared.is_empty() {
            continue;
        }
        if !font_cache.contains_key(&None) {
            let data = load_font_bytes(root, None)?;
            font_cache.insert(None, data);
        }
        for item in &prepared {
            if let Some(name) = &item.region.font {
                let key = Some(name.clone());
                if !font_cache.contains_key(&key) {
                    let data = load_font_bytes(root, Some(name))
                        .unwrap_or_else(|_| font_cache[&None].clone());
                    font_cache.insert(key, data);
                }
            }
        }

        let mut out = base_img.clone();
        // 1. Erase every old text box first so later erasures cannot clip text
        //    that was drawn for an earlier region.
        let mut opaque_items: Vec<&Prepared> = Vec::new();
        for item in &prepared {
            if item.transparent_bg {
                erase_box(&mut out, item, &base_img);
            } else {
                opaque_items.push(item);
            }
        }
        if !opaque_items.is_empty() {
            erase_opaque_items(&mut out, &base_img, &opaque_items);
        }
        // 2. Render each translation into its box.
        let mut drawn = 0usize;
        for item in &prepared {
            let key = item.region.font.clone();
            let Some(font) = font_cache
                .get(&key)
                .or_else(|| font_cache.get(&None))
            else {
                continue;
            };
            if draw_text(&mut out, item, font) {
                drawn += 1;
            }
        }
        if drawn == 0 {
            continue;
        }
        // 3. Hidden areas are protected: copy their original pixels back.
        restore_hidden(&mut out, &base_img, &record.exclude);

        let output_bytes = if base_is_tlg {
            let dynamic = image::DynamicImage::ImageRgba8(out);
            images::encode_tlg_image(&base_raw, &dynamic)?
        } else {
            let mut png = Vec::new();
            image::DynamicImage::ImageRgba8(out)
                .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
                .context("failed to encode translated image")?;
            if encrypted {
                images::encrypt_asset_bytes(root, &png)?
            } else {
                png
            }
        };
        if embedded {
            if !backup_embedded.is_file() {
                if let Some(parent) = backup_embedded.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(&backup_embedded, &base_raw)?;
            }
            if crate::kirikiri::split_xp3_path(&record.key).is_some() {
                crate::kirikiri::replace_archive_entry_bytes(root, &record.key, &output_bytes)?;
            } else if crate::renpy::split_archive_path(&record.key).is_some() {
                crate::renpy::replace_archive_entry_bytes(root, &record.key, &output_bytes)?;
            } else {
                pending_tyrano.push((record.key.clone(), output_bytes));
            }
        } else {
            crate::apply::backup_root_file(root, &live_path, backup_dir)?;
            if let Some(parent) = live_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&live_path, &output_bytes)?;
        }
        touched.push(format!("root:{}", record.key));
        applied += drawn;
    }

    Ok((
        ImageApplyReport {
            applied,
            files: touched.len(),
        },
        pending_tyrano,
        touched,
    ))
}

/// List usable font filenames shipped in the game's `fonts/` folder.
/// If the game ships no fonts (common for KiriKiri, which uses system fonts),
/// fall back to installed CJK font families from fontconfig.
pub fn list_game_fonts(root: &Path) -> Vec<String> {
    let dir = root.join("fonts");
    let mut names: Vec<String> = Vec::new();
    let is_font_file = |name: &str| {
        let lower = name.to_lowercase();
        [".ttf", ".otf", ".ttc", ".woff"]
            .iter()
            .any(|ext| lower.ends_with(ext))
    };
    if let Ok(entries) = std::fs::read_dir(&dir) {
        names = entries
            .flatten()
            .filter_map(|e| e.file_name().to_str().map(str::to_string))
            .filter(|name| is_font_file(name))
            .collect();
    }
    // Ren'Py can ship fonts inside game/ or its .rpa archive.
    let game_fonts = root.join("game").join("fonts");
    if let Ok(entries) = std::fs::read_dir(&game_fonts) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                if is_font_file(name) {
                    names.push(format!("game/fonts/{name}"));
                }
            }
        }
    }
    names.extend(crate::renpy::list_rpa_fonts(root));
    names.sort_by_key(|name| {
        let lower = name.to_lowercase();
        let bold_rank = if lower.contains("bold") { 0 } else { 1 };
        (bold_rank, lower)
    });
    names.dedup();
    if names.is_empty() {
        names = list_system_cjk_families();
    }
    names
}

fn list_system_cjk_families() -> Vec<String> {
    let Ok(output) = Command::new("fc-list")
        .args(["-f", "%{family}\n", ":lang=ja"])
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut names: Vec<String> = Vec::new();
    for line in stdout.lines() {
        let Some(name) = line
            .split(',')
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        if lower == "fixed" || lower.starts_with("unifont") {
            continue;
        }
        names.push(name.to_string());
    }
    names.sort_by_key(|name| system_family_rank(name));
    names.dedup();
    names
}

fn system_family_rank(name: &str) -> (u8, String) {
    let lower = name.to_ascii_lowercase();
    let rank = if lower == "noto sans cjk jp" {
        0
    } else if lower == "noto serif cjk jp" {
        1
    } else if lower.contains("sans") && lower.contains("cjk jp") && !lower.contains("mono") {
        2
    } else if lower.contains("serif") && lower.contains("cjk jp") {
        3
    } else if lower.contains("sans") && lower.contains("cjk sc") && !lower.contains("mono") {
        4
    } else if lower.contains("serif") && lower.contains("cjk sc") {
        5
    } else {
        6
    };
    (rank, lower)
}

