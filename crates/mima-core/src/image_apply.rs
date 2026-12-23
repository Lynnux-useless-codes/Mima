//! Apply image-text translations by erasing the old glyphs and rendering the
//! translated text with the game's own font, then backing up the original
//! asset so the existing Undo/Restore flow can put it back byte-for-byte.

use crate::images::{self, ImageRecord};
use crate::ocr::ImageTextRegion;
use anyhow::{anyhow, Context, Result};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Cursor;
use std::path::{Component, Path};
use std::process::Command;
use ttf_parser::OutlineBuilder;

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
    let mut touched: Vec<String> = Vec::new();
    let mut applied = 0usize;
    let mut font_cache: HashMap<Option<String>, LoadedFont> = HashMap::new();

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
            || crate::renpy::split_archive_path(&record.key).is_some();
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
            } else {
                crate::renpy::replace_archive_entry_bytes(root, &record.key, &output_bytes)?;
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

    if !touched.is_empty() {
        crate::apply::save_manifest(backup_dir, &touched)?;
    }
    Ok(ImageApplyReport {
        applied,
        files: touched.len(),
    })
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

fn load_font_file(
    path: &Path,
    face_index: Option<u32>,
    weight: Option<f32>,
) -> Option<LoadedFont> {
    let raw = std::fs::read(path).ok()?;
    let data = crate::wrap::decode_font(raw)?;
    let face_index = face_index.unwrap_or(0);
    if ttf_parser::Face::parse(&data, face_index).is_err() {
        return None;
    }
    Some(LoadedFont {
        data,
        face_index,
        weight,
    })
}

fn font_supports_cjk(font: &LoadedFont) -> bool {
    let Ok(face) = ttf_parser::Face::parse(&font.data, font.face_index) else {
        return false;
    };
    ['日', '本', '語', 'あ', 'ア', '漢']
        .iter()
        .all(|ch| face.glyph_index(*ch).is_some())
}

fn load_named_game_font(root: &Path, name: &str) -> Option<LoadedFont> {
    let raw = if crate::renpy::split_archive_path(name).is_some() {
        crate::renpy::read_archive_entry_bytes(root, name).ok()
    } else {
        let path = Path::new(name);
        let safe = !path.is_absolute()
            && path
                .components()
                .all(|c| matches!(c, Component::Normal(_)));
        if !safe {
            None
        } else {
            let direct = root.join(path);
            if direct.is_file() {
                std::fs::read(&direct).ok()
            } else {
                std::fs::read(root.join("fonts").join(path)).ok()
            }
        }
    };
    let raw = raw?;
    let data = crate::wrap::decode_font(raw)?;
    if ttf_parser::Face::parse(&data, 0).is_err() {
        return None;
    }
    Some(LoadedFont {
        data,
        face_index: 0,
        weight: None,
    })
}

fn resolve_system_family(name: &str) -> Option<LoadedFont> {
    let query = format!("{name}:lang=ja");
    let output = Command::new("fc-match")
        .args(["-f", "%{file}\t%{index}\n", &query])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let line = stdout.lines().next()?;
    let mut parts = line.split('\t');
    let file = parts.next()?.trim();
    let index: u32 = parts.next().unwrap_or("0").trim().parse().unwrap_or(0);
    let font = load_font_file(Path::new(file), Some(index & 0xffff), Some(700.0))?;
    font_supports_cjk(&font).then_some(font)
}

fn load_font_bytes(root: &Path, wanted: Option<&str>) -> Result<LoadedFont> {
    let mut candidates: Vec<String> = Vec::new();
    if let Some(name) = wanted {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            candidates.push(trimmed.to_string());
        }
    }
    candidates.extend(list_game_fonts(root));
    candidates.extend(list_system_cjk_families());
    for name in ["Noto Sans CJK JP", "Noto Serif CJK JP", "Noto Sans CJK SC"] {
        candidates.push(name.to_string());
    }
    let mut seen: HashSet<String> = HashSet::new();
    for name in candidates {
        if !seen.insert(name.clone()) {
            continue;
        }
        if let Some(font) = load_named_game_font(root, &name) {
            return Ok(font);
        }
        if let Some(font) = resolve_system_family(&name) {
            return Ok(font);
        }
    }
    Err(anyhow!(
        "no usable font found in {} or installed system fonts",
        root.join("fonts").display()
    ))
}

fn has_transparent_background(img: &image::RgbaImage, rect: (u32, u32, u32, u32)) -> bool {
    let (w, h) = img.dimensions();
    let (x0, y0, x1, y1) = rect;
    let ring = 4i32;
    let rx0 = (x0 as i32 - ring).max(0) as u32;
    let ry0 = (y0 as i32 - ring).max(0) as u32;
    let rx1 = (x1 as i32 + ring).min(w as i32) as u32;
    let ry1 = (y1 as i32 + ring).min(h as i32) as u32;
    let mut total = 0u64;
    let mut clear = 0u64;
    for y in ry0..ry1 {
        for x in rx0..rx1 {
            let inside = x >= x0 && x < x1 && y >= y0 && y < y1;
            if inside {
                continue;
            }
            total += 1;
            if img.get_pixel(x, y).0[3] < 32 {
                clear += 1;
            }
        }
    }
    total > 0 && clear as f64 / total as f64 > 0.6
}

fn max_alpha_in_rect(img: &image::RgbaImage, rect: (u32, u32, u32, u32)) -> u8 {
    let (w, h) = img.dimensions();
    let (x0, y0, x1, y1) = rect;
    let mut max_a = 0u8;
    for y in y0..y1.min(h) {
        for x in x0..x1.min(w) {
            max_a = max_a.max(img.get_pixel(x, y).0[3]);
        }
    }
    max_a
}

fn median_ring_alpha(img: &image::RgbaImage, rect: (u32, u32, u32, u32)) -> u8 {
    let (w, h) = img.dimensions();
    let (x0, y0, x1, y1) = rect;
    let rx0 = (x0 as i32 - 4).max(0) as u32;
    let ry0 = (y0 as i32 - 4).max(0) as u32;
    let rx1 = (x1 as i32 + 4).min(w as i32) as u32;
    let ry1 = (y1 as i32 + 4).min(h as i32) as u32;
    let mut alphas = Vec::new();
    for y in ry0..ry1 {
        for x in rx0..rx1 {
            if x >= x0 && x < x1 && y >= y0 && y < y1 {
                continue;
            }
            let a = img.get_pixel(x, y).0[3];
            if a >= 4 {
                alphas.push(a);
            }
        }
    }
    if alphas.is_empty() {
        return 255;
    }
    alphas.sort_unstable();
    alphas[alphas.len() / 2]
}

fn parse_hex_color(spec: &str) -> Option<[u8; 4]> {
    let raw = spec.trim();
    let raw = raw.strip_prefix('#').unwrap_or(raw);
    if raw.len() == 6 && raw.chars().all(|c| c.is_ascii_hexdigit()) {
        let r = u8::from_str_radix(&raw[0..2], 16).ok()?;
        let g = u8::from_str_radix(&raw[2..4], 16).ok()?;
        let b = u8::from_str_radix(&raw[4..6], 16).ok()?;
        Some([r, g, b, 255])
    } else {
        None
    }
}

fn color_dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dr = a[0] - b[0];
    let dg = a[1] - b[1];
    let db = a[2] - b[2];
    (dr * dr + dg * dg + db * db).sqrt()
}

/// True when `p` lies close to the line segment between `a` and `b` (used to
/// recognize anti-aliased blend clusters between two pure text colors or
/// between a text color and the background).
fn near_segment(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> bool {
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let ap = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
    let denom = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
    if denom < 1.0 {
        return false;
    }
    let t = (ap[0] * ab[0] + ap[1] * ab[1] + ap[2] * ab[2]) / denom;
    if !(0.08..=0.92).contains(&t) {
        return false;
    }
    let proj = [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t];
    color_dist(p, proj) < 28.0
}

fn infer_style(
    img: &image::RgbaImage,
    rect: (u32, u32, u32, u32),
    transparent_bg: bool,
    region: &ImageTextRegion,
) -> TextStyle {
    let ai_fill = region.ai_fill_color.as_deref().and_then(parse_hex_color);
    let ai_outline = region
        .ai_outline_color
        .as_deref()
        .and_then(parse_hex_color);
    let (w, h) = img.dimensions();
    let (x0, y0, x1, y1) = rect;
    let avg = |sum: [u64; 3], n: u64| -> [u8; 3] {
        if n == 0 {
            [0, 0, 0]
        } else {
            [
                (sum[0] / n) as u8,
                (sum[1] / n) as u8,
                (sum[2] / n) as u8,
            ]
        }
    };

    if transparent_bg {
        let mut interior = ([0u64; 3], 0u64);
        let mut boundary = ([0u64; 3], 0u64);
        let alpha_at = |x: i32, y: i32| -> u8 {
            if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                0
            } else {
                img.get_pixel(x as u32, y as u32).0[3]
            }
        };
        for y in y0..y1.min(h) {
            for x in x0..x1.min(w) {
                let [r, g, b, a] = img.get_pixel(x, y).0;
                if a < 128 {
                    continue;
                }
                let xi = x as i32;
                let yi = y as i32;
                let is_boundary = alpha_at(xi - 1, yi) < 128
                    || alpha_at(xi + 1, yi) < 128
                    || alpha_at(xi, yi - 1) < 128
                    || alpha_at(xi, yi + 1) < 128;
                let target = if is_boundary {
                    &mut boundary
                } else {
                    &mut interior
                };
                target.0[0] += r as u64;
                target.0[1] += g as u64;
                target.0[2] += b as u64;
                target.1 += 1;
            }
        }
        if interior.1 >= 4 {
            let f = avg(interior.0, interior.1);
            let o = if boundary.1 >= 4 {
                Some(avg(boundary.0, boundary.1))
            } else {
                None
            };
            let has_outline = o
                .map(|o| {
                    (o[0] as i32 - f[0] as i32).abs()
                        + (o[1] as i32 - f[1] as i32).abs()
                        + (o[2] as i32 - f[2] as i32).abs()
                        > 90
                })
                .unwrap_or(false);
            return TextStyle {
                fill: [f[0], f[1], f[2], 255],
                outline: if has_outline {
                    o.map(|o| [o[0], o[1], o[2], 255])
                } else {
                    None
                },
            };
        }
        if let Some(fill) = ai_fill {
            return TextStyle {
                fill,
                outline: ai_outline,
            };
        }
        let f = if boundary.1 > 0 {
            avg(boundary.0, boundary.1)
        } else {
            [45, 45, 45]
        };
        return TextStyle {
            fill: [f[0], f[1], f[2], 255],
            outline: None,
        };
    }

    // Opaque background: estimate the background color from a ring outside
    // an expanded glyph box, then segment glyph pixels by contrast from it.
    let style_rect = (
        (x0 as i32 - 4).clamp(0, w as i32 - 1) as u32,
        (y0 as i32 - 4).clamp(0, h as i32 - 1) as u32,
        (x1 as i32 + 4).clamp(1, w as i32) as u32,
        (y1 as i32 + 4).clamp(1, h as i32) as u32,
    );
    let bg = average_ring(img, style_rect);
    let dist_bg = |r: u8, g: u8, b: u8| -> f32 {
        let dr = r as f32 - bg[0] as f32;
        let dg = g as f32 - bg[1] as f32;
        let db = b as f32 - bg[2] as f32;
        (dr * dr + dg * dg + db * db).sqrt()
    };
    let (sx0, sy0, sx1, sy1) = style_rect;
    let sw = sx1.saturating_sub(sx0) as usize;
    let sh = sy1.saturating_sub(sy0) as usize;
    if sw == 0 || sh == 0 {
        return TextStyle {
            fill: [255, 255, 255, 255],
            outline: None,
        };
    }
    let mut mask = vec![false; sw * sh];
    let mut mask_count = 0u64;
    for y in sy0..sy1 {
        for x in sx0..sx1 {
            let [r, g, b, a] = img.get_pixel(x, y).0;
            if a < 128 {
                continue;
            }
            if dist_bg(r, g, b) > 65.0 {
                mask[(y - sy0) as usize * sw + (x - sx0) as usize] = true;
                mask_count += 1;
            }
        }
    }
    if mask_count == 0 {
        if let Some(fill) = ai_fill {
            return TextStyle {
                fill,
                outline: ai_outline,
            };
        }
        let mut sum = [0u64; 3];
        let mut n = 0u64;
        for y in y0..y1.min(h) {
            for x in x0..x1.min(w) {
                let [r, g, b, a] = img.get_pixel(x, y).0;
                if a < 128 {
                    continue;
                }
                sum[0] += r as u64;
                sum[1] += g as u64;
                sum[2] += b as u64;
                n += 1;
            }
        }
        let f = if n > 0 { avg(sum, n) } else { [45, 45, 45] };
        return TextStyle {
            fill: [f[0], f[1], f[2], 255],
            outline: None,
        };
    }

    // Flood-fill background from the borders of the style rect. Internal
    // seams between glyph fill and outline can accidentally look close to the
    // background color, but they are enclosed by text and not exterior.
    let mut exterior = vec![false; sw * sh];
    let mut queue: VecDeque<(usize, usize)> = VecDeque::new();
    let mut add_exterior = |x: usize, y: usize, exterior: &mut Vec<bool>, queue: &mut VecDeque<(usize, usize)>| {
        let idx = y * sw + x;
        if !mask[idx] && !exterior[idx] {
            exterior[idx] = true;
            queue.push_back((x, y));
        }
    };
    for x in 0..sw {
        add_exterior(x, 0, &mut exterior, &mut queue);
        add_exterior(x, sh - 1, &mut exterior, &mut queue);
    }
    for y in 0..sh {
        add_exterior(0, y, &mut exterior, &mut queue);
        add_exterior(sw - 1, y, &mut exterior, &mut queue);
    }
    while let Some((x, y)) = queue.pop_front() {
        if x > 0 {
            add_exterior(x - 1, y, &mut exterior, &mut queue);
        }
        if x + 1 < sw {
            add_exterior(x + 1, y, &mut exterior, &mut queue);
        }
        if y > 0 {
            add_exterior(x, y - 1, &mut exterior, &mut queue);
        }
        if y + 1 < sh {
            add_exterior(x, y + 1, &mut exterior, &mut queue);
        }
    }

    // Distance of each cell from the exterior background. Outline pixels are
    // a shell close to the exterior; fill pixels sit deeper inside glyphs.
    let mut depth = vec![-1i32; sw * sh];
    let mut queue: VecDeque<(usize, usize)> = VecDeque::new();
    for y in 0..sh {
        for x in 0..sw {
            let idx = y * sw + x;
            if exterior[idx] {
                depth[idx] = 0;
                queue.push_back((x, y));
            }
        }
    }
    while let Some((x, y)) = queue.pop_front() {
        let next_depth = depth[y * sw + x] + 1;
        for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
            let nx = x as i32 + dx;
            let ny = y as i32 + dy;
            if nx < 0 || ny < 0 || nx >= sw as i32 || ny >= sh as i32 {
                continue;
            }
            let idx = ny as usize * sw + nx as usize;
            if depth[idx] < 0 {
                depth[idx] = next_depth;
                queue.push_back((nx as usize, ny as usize));
            }
        }
    }

    // Find dominant pure color peaks among masked text pixels.
    let mut bins: HashMap<(u8, u8, u8), ([u64; 3], u64)> = HashMap::new();
    for y in sy0..sy1 {
        for x in sx0..sx1 {
            let idx = (y - sy0) as usize * sw + (x - sx0) as usize;
            if !mask[idx] {
                continue;
            }
            let [r, g, b, a] = img.get_pixel(x, y).0;
            let _ = a;
            let entry = bins.entry((r / 16, g / 16, b / 16)).or_insert(([0; 3], 0));
            entry.0[0] += r as u64;
            entry.0[1] += g as u64;
            entry.0[2] += b as u64;
            entry.1 += 1;
        }
    }
    let mut bin_list: Vec<([f32; 3], u64)> = bins
        .into_values()
        .filter(|(_, n)| *n >= 2)
        .map(|(sum, n)| {
            (
                [
                    sum[0] as f32 / n as f32,
                    sum[1] as f32 / n as f32,
                    sum[2] as f32 / n as f32,
                ],
                n,
            )
        })
        .collect();
    bin_list.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let mut seeds: Vec<[f32; 3]> = Vec::new();
    for (col, _) in bin_list {
        if seeds.iter().all(|s| color_dist(col, *s) > 55.0) {
            seeds.push(col);
            if seeds.len() >= 4 {
                break;
            }
        }
    }

    let mut acc: Vec<([f64; 3], u64, f64)> = vec![([0.0; 3], 0, 0.0); seeds.len()];
    for y in sy0..sy1 {
        for x in sx0..sx1 {
            let idx = (y - sy0) as usize * sw + (x - sx0) as usize;
            if !mask[idx] {
                continue;
            }
            let [r, g, b, a] = img.get_pixel(x, y).0;
            let _ = a;
            let col = [r as f32, g as f32, b as f32];
            let mut best = usize::MAX;
            let mut best_dist = f32::INFINITY;
            for (i, seed) in seeds.iter().enumerate() {
                let d = color_dist(col, *seed);
                if d < best_dist {
                    best_dist = d;
                    best = i;
                }
            }
            if best != usize::MAX && best_dist <= 70.0 {
                acc[best].0[0] += r as f64;
                acc[best].0[1] += g as f64;
                acc[best].0[2] += b as f64;
                acc[best].1 += 1;
                acc[best].2 += depth[idx].max(0) as f64;
            }
        }
    }
    let min_cluster = 4u64.max(mask_count / 60);
    let mut clusters: Vec<([f32; 3], u64, f32)> = acc
        .into_iter()
        .filter(|(_, n, _)| *n >= min_cluster)
        .map(|(sum, n, depth_sum)| {
            (
                [
                    (sum[0] / n as f64) as f32,
                    (sum[1] / n as f64) as f32,
                    (sum[2] / n as f64) as f32,
                ],
                n,
                (depth_sum / n as f64) as f32,
            )
        })
        .collect();
    clusters.sort_by_key(|(_, n, _)| std::cmp::Reverse(*n));

    // Keep pure text colors; discard anti-aliased blend clusters that sit on
    // the segment between a pure color and the background (or two pure colors).
    let bg_f = [bg[0] as f32, bg[1] as f32, bg[2] as f32];
    let mut pure: Vec<([f32; 3], u64, f32)> = Vec::new();
    for cand in clusters {
        let mut is_blend = pure
            .iter()
            .any(|(p, _, _)| near_segment(cand.0, *p, bg_f));
        if !is_blend {
            'pairs: for i in 0..pure.len() {
                for j in (i + 1)..pure.len() {
                    if near_segment(cand.0, pure[i].0, pure[j].0) {
                        is_blend = true;
                        break 'pairs;
                    }
                }
            }
        }
        if !is_blend {
            pure.push(cand);
            if pure.len() >= 3 {
                break;
            }
        }
    }

    let to_rgba = |c: [f32; 3]| -> [u8; 4] {
        [
            c[0].round().clamp(0.0, 255.0) as u8,
            c[1].round().clamp(0.0, 255.0) as u8,
            c[2].round().clamp(0.0, 255.0) as u8,
            255,
        ]
    };

    if pure.len() >= 2 {
        let mut outline_idx = 0usize;
        for i in 1..pure.len() {
            if pure[i].2 < pure[outline_idx].2 {
                outline_idx = i;
            }
        }
        let mut fill_idx = if outline_idx == 0 { 1 } else { 0 };
        for i in 0..pure.len() {
            if i != outline_idx && pure[i].1 > pure[fill_idx].1 {
                fill_idx = i;
            }
        }
        let fill = pure[fill_idx];
        let outline = pure[outline_idx];
        if color_dist(fill.0, outline.0) > 45.0 && fill.2 > outline.2 + 0.5 {
            return TextStyle {
                fill: to_rgba(fill.0),
                outline: Some(to_rgba(outline.0)),
            };
        }
        return TextStyle {
            fill: to_rgba(fill.0),
            outline: None,
        };
    }
    if pure.len() == 1 {
        return TextStyle {
            fill: to_rgba(pure[0].0),
            outline: None,
        };
    }

    // No stable color clusters: fall back to the AI hint, then to the
    // strongest mask color or the raw box average.
    if let Some(fill) = ai_fill {
        return TextStyle {
            fill,
            outline: ai_outline,
        };
    }
    let mut sum = [0u64; 3];
    let mut n = 0u64;
    let mut max_dist = 0.0f32;
    for y in sy0..sy1 {
        for x in sx0..sx1 {
            let idx = (y - sy0) as usize * sw + (x - sx0) as usize;
            if mask[idx] {
                let [r, g, b, a] = img.get_pixel(x, y).0;
                let _ = a;
                max_dist = max_dist.max(dist_bg(r, g, b));
            }
        }
    }
    for y in sy0..sy1 {
        for x in sx0..sx1 {
            let idx = (y - sy0) as usize * sw + (x - sx0) as usize;
            if !mask[idx] {
                continue;
            }
            let [r, g, b, a] = img.get_pixel(x, y).0;
            let _ = a;
            if dist_bg(r, g, b) >= max_dist * 0.90 {
                sum[0] += r as u64;
                sum[1] += g as u64;
                sum[2] += b as u64;
                n += 1;
            }
        }
    }
    let f = if n > 0 { avg(sum, n) } else { [45, 45, 45] };
    TextStyle {
        fill: [f[0], f[1], f[2], 255],
        outline: None,
    }
}

fn transparent_ring_rgb(img: &image::RgbaImage, rect: (u32, u32, u32, u32)) -> [u8; 3] {
    let (w, h) = img.dimensions();
    let (x0, y0, x1, y1) = rect;
    let rx0 = (x0 as i32 - 4).max(0) as u32;
    let ry0 = (y0 as i32 - 4).max(0) as u32;
    let rx1 = (x1 as i32 + 4).min(w as i32) as u32;
    let ry1 = (y1 as i32 + 4).min(h as i32) as u32;
    let mut sum = [0u64; 3];
    let mut n = 0u64;
    for y in ry0..ry1 {
        for x in rx0..rx1 {
            let [r, g, b, a] = img.get_pixel(x, y).0;
            if a >= 32 {
                continue;
            }
            sum[0] += r as u64;
            sum[1] += g as u64;
            sum[2] += b as u64;
            n += 1;
        }
    }
    if n == 0 {
        [255, 255, 255]
    } else {
        [(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8]
    }
}

fn erase_opaque_items(
    out: &mut image::RgbaImage,
    base: &image::RgbaImage,
    items: &[&Prepared],
) {
    let (w, h) = out.dimensions();
    if w == 0 || h == 0 {
        return;
    }
    let wi = w as usize;
    let hi = h as usize;
    let mut mask_global = vec![false; wi * hi];
    let mut bounds: Option<(u32, u32, u32, u32)> = None;
    let mut fallback_rects: Vec<(u32, u32, u32, u32)> = Vec::new();

    for item in items {
        let (px0, py0, px1, py1) = item.padded;
        let box_h = item.rect.3.saturating_sub(item.rect.1).max(1) as f32;
        let expand = ((box_h * 0.08).round() as i32).clamp(2, 12);
        let rad = ((box_h * 0.14).round() as i32).clamp(2, 18);
        let ex0 = (px0 as i32 - expand).clamp(0, w as i32 - 1) as u32;
        let ey0 = (py0 as i32 - expand).clamp(0, h as i32 - 1) as u32;
        let ex1 = (px1 as i32 + expand).clamp(1, w as i32) as u32;
        let ey1 = (py1 as i32 + expand).clamp(1, h as i32) as u32;
        if ex1 <= ex0 || ey1 <= ey0 {
            fallback_rects.push(item.padded);
            continue;
        }

        // Colors that represent the original glyph fill/outline. Explicit
        // overrides win, then vision hints, then inferred pixel colors.
        let mut colors: Vec<[u8; 3]> = Vec::new();
        let fill = item
            .region
            .fill_color
            .as_deref()
            .and_then(parse_hex_color)
            .or_else(|| {
                item.region
                    .ai_fill_color
                    .as_deref()
                    .and_then(parse_hex_color)
            })
            .unwrap_or(item.style.fill);
        colors.push([fill[0], fill[1], fill[2]]);
        match item.region.outline_color.as_deref() {
            Some(spec) if spec.trim().eq_ignore_ascii_case("none") => {}
            Some(spec) => {
                if let Some(c) = parse_hex_color(spec) {
                    colors.push([c[0], c[1], c[2]]);
                }
            }
            None => {
                if let Some(c) = item
                    .region
                    .ai_outline_color
                    .as_deref()
                    .and_then(parse_hex_color)
                {
                    colors.push([c[0], c[1], c[2]]);
                } else if let Some(c) = item.style.outline {
                    colors.push([c[0], c[1], c[2]]);
                }
            }
        }

        let ew = (ex1 - ex0) as usize;
        let eh = (ey1 - ey0) as usize;
        let mut seed = vec![false; ew * eh];
        let mut seed_count = 0u64;
        let thresh = 100i32 * 100;
        for gy in ey0..ey1 {
            for gx in ex0..ex1 {
                let [r, g, b, a] = base.get_pixel(gx, gy).0;
                if a < 4 {
                    continue;
                }
                let matched = colors.iter().any(|c| {
                    let dr = r as i32 - c[0] as i32;
                    let dg = g as i32 - c[1] as i32;
                    let db = b as i32 - c[2] as i32;
                    dr * dr + dg * dg + db * db <= thresh
                });
                if matched {
                    let idx = (gy - ey0) as usize * ew + (gx - ex0) as usize;
                    seed[idx] = true;
                    seed_count += 1;
                }
            }
        }
        if seed_count == 0 {
            fallback_rects.push(item.padded);
            continue;
        }

        // Separable box dilation around matched glyph pixels so antialiasing,
        // gradients and the black outline are covered too.
        let mut hrow = vec![false; ew * eh];
        for y in 0..eh {
            let row = y * ew;
            let mut count = 0i32;
            for x in 0..=rad.min(ew as i32 - 1) {
                count += seed[row + x as usize] as i32;
            }
            for x in 0..ew {
                if x > 0 {
                    let add = x as i32 + rad;
                    if add >= 0 && (add as usize) < ew {
                        count += seed[row + add as usize] as i32;
                    }
                    let rem = x as i32 - rad - 1;
                    if rem >= 0 && (rem as usize) < ew {
                        count -= seed[row + rem as usize] as i32;
                    }
                }
                hrow[row + x] = count > 0;
            }
        }
        let mut mg = vec![false; ew * eh];
        let mut covered = 0u64;
        for x in 0..ew {
            let mut count = 0i32;
            for y in 0..=rad.min(eh as i32 - 1) {
                count += hrow[y as usize * ew + x] as i32;
            }
            for y in 0..eh {
                if y > 0 {
                    let add = y as i32 + rad;
                    if add >= 0 && (add as usize) < eh {
                        count += hrow[add as usize * ew + x] as i32;
                    }
                    let rem = y as i32 - rad - 1;
                    if rem >= 0 && (rem as usize) < eh {
                        count -= hrow[rem as usize * ew + x] as i32;
                    }
                }
                let idx = y * ew + x;
                if count > 0 {
                    mg[idx] = true;
                    covered += 1;
                }
            }
        }
        let area = (ew * eh) as f32;
        if covered == 0 || covered as f32 / area > 0.92 {
            fallback_rects.push(item.padded);
            continue;
        }
        for y in 0..eh {
            for x in 0..ew {
                if mg[y * ew + x] {
                    mask_global[(ey0 + y as u32) as usize * wi + (ex0 + x as u32) as usize] =
                        true;
                }
            }
        }
        bounds = Some(match bounds {
            Some((bx0, by0, bx1, by1)) => {
                (bx0.min(ex0), by0.min(ey0), bx1.max(ex1), by1.max(ey1))
            }
            None => (ex0, ey0, ex1, ey1),
        });
    }

    for rect in fallback_rects {
        fill_opaque_rect_gradient(out, base, rect);
    }

    let Some((bx0, by0, bx1, by1)) = bounds else {
        return;
    };
    // Include a small known border around the mask for interpolation/diffusion.
    let margin = 2i32;
    let mx0 = (bx0 as i32 - margin).clamp(0, w as i32 - 1) as u32;
    let my0 = (by0 as i32 - margin).clamp(0, h as i32 - 1) as u32;
    let mx1 = (bx1 as i32 + margin).clamp(1, w as i32) as u32;
    let my1 = (by1 as i32 + margin).clamp(1, h as i32) as u32;
    let cw = (mx1 - mx0) as usize;
    let ch = (my1 - my0) as usize;
    if cw == 0 || ch == 0 {
        return;
    }
    let mut lm = vec![false; cw * ch];
    let mut pix = vec![[0.0f32; 4]; cw * ch];
    for y in 0..ch {
        for x in 0..cw {
            let gx = mx0 + x as u32;
            let gy = my0 + y as u32;
            let p = base.get_pixel(gx, gy).0;
            pix[y * cw + x] = [
                p[0] as f32,
                p[1] as f32,
                p[2] as f32,
                p[3] as f32,
            ];
            lm[y * cw + x] = mask_global[gy as usize * wi + gx as usize];
        }
    }
    let idxs: Vec<usize> = lm
        .iter()
        .enumerate()
        .filter(|(_, m)| **m)
        .map(|(i, _)| i)
        .collect();
    if idxs.is_empty() {
        return;
    }

    // Initial fill: linear interpolation across each masked run, horizontally
    // and vertically, averaged together. Includes alpha so translucent layers
    // keep their opacity.
    let mut hbuf = vec![[0.0f32; 4]; cw * ch];
    for y in 0..ch {
        let row = y * cw;
        let mut x = 0;
        while x < cw {
            if !lm[row + x] {
                x += 1;
                continue;
            }
            let start = x;
            while x < cw && lm[row + x] {
                x += 1;
            }
            let end = x;
            let left = (start > 0).then(|| pix[row + start - 1]);
            let right = (end < cw).then(|| pix[row + end]);
            let denom = (end - start + 1) as f32;
            for xx in start..end {
                let t = (xx - start + 1) as f32 / denom;
                hbuf[row + xx] = match (left, right) {
                    (Some(l), Some(r)) => [
                        l[0] + (r[0] - l[0]) * t,
                        l[1] + (r[1] - l[1]) * t,
                        l[2] + (r[2] - l[2]) * t,
                        l[3] + (r[3] - l[3]) * t,
                    ],
                    (Some(l), None) => l,
                    (None, Some(r)) => r,
                    (None, None) => [96.0, 96.0, 96.0, 255.0],
                };
            }
        }
    }
    let mut vbuf = vec![[0.0f32; 4]; cw * ch];
    for x in 0..cw {
        let mut y = 0;
        while y < ch {
            if !lm[y * cw + x] {
                y += 1;
                continue;
            }
            let start = y;
            while y < ch && lm[y * cw + x] {
                y += 1;
            }
            let end = y;
            let up = (start > 0).then(|| pix[(start - 1) * cw + x]);
            let down = (end < ch).then(|| pix[end * cw + x]);
            let denom = (end - start + 1) as f32;
            for yy in start..end {
                let t = (yy - start + 1) as f32 / denom;
                vbuf[yy * cw + x] = match (up, down) {
                    (Some(u), Some(d)) => [
                        u[0] + (d[0] - u[0]) * t,
                        u[1] + (d[1] - u[1]) * t,
                        u[2] + (d[2] - u[2]) * t,
                        u[3] + (d[3] - u[3]) * t,
                    ],
                    (Some(u), None) => u,
                    (None, Some(d)) => d,
                    (None, None) => [96.0, 96.0, 96.0, 255.0],
                };
            }
        }
    }
    for &i in &idxs {
        let hv = hbuf[i];
        let vv = vbuf[i];
        pix[i] = [
            (hv[0] + vv[0]) * 0.5,
            (hv[1] + vv[1]) * 0.5,
            (hv[2] + vv[2]) * 0.5,
            (hv[3] + vv[3]) * 0.5,
        ];
    }

    // Smooth the glyph holes while keeping the surrounding untouched pixels.
    for _ in 0..100 {
        for &i in &idxs {
            let x = i % cw;
            let y = i / cw;
            let mut sum = [0.0f32; 4];
            let mut n = 0.0f32;
            if x > 0 {
                let p = pix[i - 1];
                sum[0] += p[0];
                sum[1] += p[1];
                sum[2] += p[2];
                sum[3] += p[3];
                n += 1.0;
            }
            if x + 1 < cw {
                let p = pix[i + 1];
                sum[0] += p[0];
                sum[1] += p[1];
                sum[2] += p[2];
                sum[3] += p[3];
                n += 1.0;
            }
            if y > 0 {
                let p = pix[i - cw];
                sum[0] += p[0];
                sum[1] += p[1];
                sum[2] += p[2];
                sum[3] += p[3];
                n += 1.0;
            }
            if y + 1 < ch {
                let p = pix[i + cw];
                sum[0] += p[0];
                sum[1] += p[1];
                sum[2] += p[2];
                sum[3] += p[3];
                n += 1.0;
            }
            if n > 0.0 {
                pix[i] = [
                    sum[0] / n,
                    sum[1] / n,
                    sum[2] / n,
                    sum[3] / n,
                ];
            }
        }
    }

    for &i in &idxs {
        let gx = mx0 + (i % cw) as u32;
        let gy = my0 + (i / cw) as u32;
        let p = pix[i];
        *out.get_pixel_mut(gx, gy) = image::Rgba([
            p[0].round().clamp(0.0, 255.0) as u8,
            p[1].round().clamp(0.0, 255.0) as u8,
            p[2].round().clamp(0.0, 255.0) as u8,
            p[3].round().clamp(0.0, 255.0) as u8,
        ]);
    }
}

fn fill_opaque_rect_gradient(
    out: &mut image::RgbaImage,
    base: &image::RgbaImage,
    rect: (u32, u32, u32, u32),
) {
    let (w, h) = out.dimensions();
    let (x0, y0, x1, y1) = rect;
    let fallback = average_ring_rgba(base, rect);
    for y in y0..y1.min(h) {
        let left = if x0 > 0 {
            sample_column_rgba(base, x0 - 1, y)
        } else {
            None
        };
        let right = if x1 < w {
            sample_column_rgba(base, x1, y)
        } else {
            None
        };
        let (c0, c1) = match (left, right) {
            (Some(l), Some(r)) => (l, r),
            (Some(l), None) => (l, l),
            (None, Some(r)) => (r, r),
            (None, None) => (fallback, fallback),
        };
        let span = (x1.saturating_sub(x0)).max(1) as f32;
        for x in x0..x1.min(w) {
            let t = if x1 > x0 {
                (x - x0) as f32 / span
            } else {
                0.0
            };
            let mix = |a: u8, b: u8| -> u8 {
                (a as f32 + (b as f32 - a as f32) * t).round() as u8
            };
            out.put_pixel(
                x,
                y,
                image::Rgba([
                    mix(c0[0], c1[0]),
                    mix(c0[1], c1[1]),
                    mix(c0[2], c1[2]),
                    mix(c0[3], c1[3]),
                ]),
            );
        }
    }
}

fn erase_box(out: &mut image::RgbaImage, item: &Prepared, base: &image::RgbaImage) {
    if item.transparent_bg {
        let (w, h) = out.dimensions();
        let (x0, y0, x1, y1) = item.padded;
        let bg = transparent_ring_rgb(base, item.padded);
        for y in y0..y1.min(h) {
            for x in x0..x1.min(w) {
                out.put_pixel(x, y, image::Rgba([bg[0], bg[1], bg[2], 0]));
            }
        }
    } else {
        fill_opaque_rect_gradient(out, base, item.padded);
    }
}

fn sample_column_rgba(img: &image::RgbaImage, x: u32, y: u32) -> Option<[u8; 4]> {
    let (w, h) = img.dimensions();
    if x >= w || y >= h {
        return None;
    }
    let mut sum = [0u64; 4];
    let mut n = 0u64;
    let y0 = y.saturating_sub(1);
    let y1 = (y + 1).min(h.saturating_sub(1));
    for yy in y0..=y1 {
        let [r, g, b, a] = img.get_pixel(x, yy).0;
        if a < 4 {
            continue;
        }
        sum[0] += r as u64;
        sum[1] += g as u64;
        sum[2] += b as u64;
        sum[3] += a as u64;
        n += 1;
    }
    (n > 0).then(|| {
        [
            (sum[0] / n) as u8,
            (sum[1] / n) as u8,
            (sum[2] / n) as u8,
            (sum[3] / n) as u8,
        ]
    })
}

fn average_ring_rgba(img: &image::RgbaImage, rect: (u32, u32, u32, u32)) -> [u8; 4] {
    let (w, h) = img.dimensions();
    let (x0, y0, x1, y1) = rect;
    let rx0 = (x0 as i32 - 3).max(0) as u32;
    let ry0 = (y0 as i32 - 3).max(0) as u32;
    let rx1 = (x1 as i32 + 3).min(w as i32) as u32;
    let ry1 = (y1 as i32 + 3).min(h as i32) as u32;
    let mut sum = [0u64; 4];
    let mut n = 0u64;
    for y in ry0..ry1 {
        for x in rx0..rx1 {
            if x >= x0 && x < x1 && y >= y0 && y < y1 {
                continue;
            }
            let [r, g, b, a] = img.get_pixel(x, y).0;
            if a < 4 {
                continue;
            }
            sum[0] += r as u64;
            sum[1] += g as u64;
            sum[2] += b as u64;
            sum[3] += a as u64;
            n += 1;
        }
    }
    if n == 0 {
        [96, 96, 96, 255]
    } else {
        [
            (sum[0] / n) as u8,
            (sum[1] / n) as u8,
            (sum[2] / n) as u8,
            (sum[3] / n) as u8,
        ]
    }
}

fn average_ring(img: &image::RgbaImage, rect: (u32, u32, u32, u32)) -> [u8; 3] {
    let (w, h) = img.dimensions();
    let (x0, y0, x1, y1) = rect;
    let rx0 = (x0 as i32 - 3).max(0) as u32;
    let ry0 = (y0 as i32 - 3).max(0) as u32;
    let rx1 = (x1 as i32 + 3).min(w as i32) as u32;
    let ry1 = (y1 as i32 + 3).min(h as i32) as u32;
    let mut sum = [0u64; 3];
    let mut n = 0u64;
    for y in ry0..ry1 {
        for x in rx0..rx1 {
            if x >= x0 && x < x1 && y >= y0 && y < y1 {
                continue;
            }
            let [r, g, b, a] = img.get_pixel(x, y).0;
            if a < 128 {
                continue;
            }
            sum[0] += r as u64;
            sum[1] += g as u64;
            sum[2] += b as u64;
            n += 1;
        }
    }
    if n == 0 {
        [96, 96, 96]
    } else {
        [(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8]
    }
}

fn restore_hidden(
    out: &mut image::RgbaImage,
    base: &image::RgbaImage,
    exclude: &[crate::images::ImageMaskRegion],
) {
    let (w, h) = out.dimensions();
    for mask in exclude {
        let (x0, y0, x1, y1) = mask.pixel_rect(w, h);
        for y in y0..y1.min(h) {
            for x in x0..x1.min(w) {
                *out.get_pixel_mut(x, y) = *base.get_pixel(x, y);
            }
        }
    }
}

fn measure_text(face: &ttf_parser::Face, text: &str, scale: f32) -> f32 {
    let mut width = 0.0;
    for ch in text.chars() {
        let glyph = face
            .glyph_index(ch)
            .or_else(|| face.glyph_index('?'));
        if let Some(glyph) = glyph {
            if let Some(adv) = face.glyph_hor_advance(glyph) {
                width += adv as f32 * scale;
            }
        }
    }
    width
}

struct GlyphBuilder<'a> {
    builder: &'a mut tiny_skia::PathBuilder,
    origin_x: f32,
    baseline_y: f32,
    scale: f32,
}

impl GlyphBuilder<'_> {
    fn tx(&self, x: f32) -> f32 {
        self.origin_x + x * self.scale
    }
    fn ty(&self, y: f32) -> f32 {
        self.baseline_y - y * self.scale
    }
}

impl OutlineBuilder for GlyphBuilder<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let _ = self.builder.move_to(self.tx(x), self.ty(y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let _ = self.builder.line_to(self.tx(x), self.ty(y));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let _ = self
            .builder
            .quad_to(self.tx(x1), self.ty(y1), self.tx(x), self.ty(y));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let _ = self.builder.cubic_to(
            self.tx(x1),
            self.ty(y1),
            self.tx(x2),
            self.ty(y2),
            self.tx(x),
            self.ty(y),
        );
    }
    fn close(&mut self) {
        self.builder.close();
    }
}

/// Effective rotation in degrees: manual override, then the vision model's
/// hint, else 0. Positive angles tilt clockwise (right side lower).
pub fn effective_rotation(region: &ImageTextRegion) -> f32 {
    let raw = region.rotation.or(region.ai_rotation).unwrap_or(0.0);
    if raw.is_finite() {
        raw.clamp(-180.0, 180.0)
    } else {
        0.0
    }
}

fn build_centered_text_path(
    face: &ttf_parser::Face,
    line: &str,
    scale: f32,
    asc: f32,
    desc: f32,
    center_x: f32,
    center_y: f32,
) -> Option<tiny_skia::Path> {
    let width = measure_text(face, line, scale);
    let baseline_y = center_y + (asc + desc) * scale * 0.5;
    let mut pen_x = center_x - width / 2.0;
    let mut path_builder = tiny_skia::PathBuilder::new();
    for ch in line.chars() {
        let glyph = face
            .glyph_index(ch)
            .or_else(|| face.glyph_index('?'));
        let Some(glyph) = glyph else {
            continue;
        };
        let advance = face.glyph_hor_advance(glyph).unwrap_or(0) as f32 * scale;
        if ch != ' ' {
            let mut builder = GlyphBuilder {
                builder: &mut path_builder,
                origin_x: pen_x,
                baseline_y,
                scale,
            };
            face.outline_glyph(glyph, &mut builder);
        }
        pen_x += advance;
    }
    path_builder.finish()
}

fn paint_text_path(
    pixmap: &mut tiny_skia::Pixmap,
    path: &tiny_skia::Path,
    style: &TextStyle,
    font_px: f32,
    transform: tiny_skia::Transform,
    opacity: u8,
) {
    let scale_alpha = |c: [u8; 4]| -> u8 {
        ((c[3] as u32 * opacity as u32 + 127) / 255).min(255) as u8
    };
    if let Some(outline) = style.outline {
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(outline[0], outline[1], outline[2], scale_alpha(outline));
        paint.anti_alias = true;
        let stroke = tiny_skia::Stroke {
            width: (font_px * 0.10).clamp(1.2, 4.0),
            line_cap: tiny_skia::LineCap::Round,
            line_join: tiny_skia::LineJoin::Round,
            ..Default::default()
        };
        pixmap.stroke_path(path, &paint, &stroke, transform, None);
    }
    let fill = style.fill;
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8(fill[0], fill[1], fill[2], scale_alpha(fill));
    paint.anti_alias = true;
    pixmap.fill_path(
        path,
        &paint,
        tiny_skia::FillRule::Winding,
        transform,
        None,
    );
}

fn composite_pixmap(
    out: &mut image::RgbaImage,
    pixmap: &tiny_skia::Pixmap,
    dest_x: i64,
    dest_y: i64,
    pw: u32,
    ph: u32,
    preserve_dst_alpha: bool,
) {
    let (ow, oh) = out.dimensions();
    let pixels = pixmap.pixels();
    for py in 0..ph {
        for px in 0..pw {
            let src = pixels[(py * pw + px) as usize].demultiply();
            if src.alpha() == 0 {
                continue;
            }
            let dx = dest_x + px as i64;
            let dy = dest_y + py as i64;
            if dx < 0 || dy < 0 || dx >= ow as i64 || dy >= oh as i64 {
                continue;
            }
            let dst = out.get_pixel_mut(dx as u32, dy as u32);
            if preserve_dst_alpha {
                blend_pixel_preserve_alpha(dst, src);
            } else {
                blend_pixel(dst, src);
            }
        }
    }
}

fn wrap_text_lines_with<F>(text: &str, max_width: f32, measure: &F) -> Vec<String>
where
    F: Fn(&str) -> f32,
{
    let max_width = max_width.max(1.0);
    let mut lines: Vec<String> = Vec::new();
    for paragraph in text.split('\n') {
        let paragraph = paragraph.trim();
        if paragraph.is_empty() {
            continue;
        }
        let mut current = String::new();
        for word in paragraph.split_whitespace() {
            let candidate = if current.is_empty() {
                word.to_string()
            } else {
                format!("{current} {word}")
            };
            if measure(&candidate) <= max_width {
                current = candidate;
                continue;
            }
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            if measure(word) <= max_width {
                current = word.to_string();
            } else {
                for ch in word.chars() {
                    let mut next = current.clone();
                    next.push(ch);
                    if !current.is_empty() && measure(&next) > max_width {
                        lines.push(std::mem::take(&mut current));
                    }
                    current.push(ch);
                }
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn wrap_lines_for_face(
    face: &ttf_parser::Face,
    text: &str,
    scale: f32,
    max_width: f32,
) -> Vec<String> {
    wrap_text_lines_with(text, max_width, &|line| measure_text(face, line, scale))
}

fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3040..=0x30ff | 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff | 0xac00..=0xd7af
    )
}

/// How much the font must shrink so every space-separated non-CJK word fits
/// on one line. CJK text is allowed to break between characters.
fn latin_word_fit_factor(
    face: &ttf_parser::Face,
    text: &str,
    scale: f32,
    max_width: f32,
) -> f32 {
    let mut fit = 1.0_f32;
    for paragraph in text.split('\n') {
        for word in paragraph.split_whitespace() {
            if word.chars().any(is_cjk_char) {
                continue;
            }
            let width = measure_text(face, word, scale);
            if width > max_width && width > 0.0 {
                fit = fit.min(max_width / width);
            }
        }
    }
    fit.clamp(0.01, 1.0)
}

fn manual_font_px(item: &Prepared, auto_px: f32) -> f32 {
    item.region
        .font_size
        .filter(|v| v.is_finite() && *v >= 4.0)
        .unwrap_or(auto_px)
}

fn fit_wrapped_font_px(
    face: &ttf_parser::Face,
    text: &str,
    units: f32,
    asc: f32,
    desc: f32,
    avail_w: f32,
    avail_h: f32,
    upper: f32,
) -> f32 {
    let min_px = 4.0_f32;
    let upper = upper.max(min_px);
    let try_fit = |require_whole_words: bool| -> Option<f32> {
        let mut lo = min_px;
        let mut hi = upper;
        let mut best: Option<f32> = None;
        for _ in 0..24 {
            let mid = (lo + hi) * 0.5;
            let scale = mid / units;
            let (_, widest, total_h) =
                wrapped_layout_metrics(face, text, scale, avail_w, asc, desc);
            let whole_words_ok = !require_whole_words
                || latin_word_fit_factor(face, text, scale, avail_w) >= 0.999;
            if widest <= avail_w + 0.01
                && total_h <= avail_h + 0.01
                && whole_words_ok
            {
                best = Some(mid);
                lo = mid;
            } else {
                hi = mid;
            }
        }
        best
    };
    try_fit(true).or_else(|| try_fit(false)).unwrap_or(min_px)
}

fn wrapped_layout_metrics(
    face: &ttf_parser::Face,
    text: &str,
    scale: f32,
    max_width: f32,
    asc: f32,
    desc: f32,
) -> (Vec<String>, f32, f32) {
    let lines = wrap_lines_for_face(face, text, scale, max_width);
    let widest = lines
        .iter()
        .map(|line| measure_text(face, line, scale))
        .fold(0.0_f32, f32::max);
    let line_height = (asc - desc).max(1.0) * scale;
    let line_step = line_height * 1.06;
    let total_h = if lines.is_empty() {
        0.0
    } else {
        line_height + (lines.len().saturating_sub(1) as f32) * line_step
    };
    (lines, widest, total_h)
}

fn build_centered_lines_path(
    face: &ttf_parser::Face,
    lines: &[String],
    scale: f32,
    asc: f32,
    desc: f32,
    center_x: f32,
    center_y: f32,
    line_step: f32,
) -> Option<tiny_skia::Path> {
    let line_height = (asc - desc).max(1.0) * scale;
    let total_h =
        line_height + (lines.len().saturating_sub(1) as f32) * line_step;
    let top = center_y - total_h * 0.5;
    let first_baseline = top + asc * scale;
    let mut path_builder = tiny_skia::PathBuilder::new();
    let mut has_ink = false;
    for (line_index, line) in lines.iter().enumerate() {
        let baseline_y = first_baseline + line_index as f32 * line_step;
        let width = measure_text(face, line, scale);
        let mut pen_x = center_x - width / 2.0;
        for ch in line.chars() {
            let glyph = face
                .glyph_index(ch)
                .or_else(|| face.glyph_index('?'));
            let Some(glyph) = glyph else {
                continue;
            };
            let advance = face.glyph_hor_advance(glyph).unwrap_or(0) as f32 * scale;
            if ch != ' ' {
                let mut builder = GlyphBuilder {
                    builder: &mut path_builder,
                    origin_x: pen_x,
                    baseline_y,
                    scale,
                };
                face.outline_glyph(glyph, &mut builder);
                has_ink = true;
            }
            pen_x += advance;
        }
    }
    if has_ink {
        path_builder.finish()
    } else {
        None
    }
}

fn draw_wrapped_text(
    out: &mut image::RgbaImage,
    item: &Prepared,
    face: &ttf_parser::Face,
    translation: &str,
    rotation: f32,
    box_w: f32,
    box_h: f32,
    units: f32,
    asc: f32,
    desc: f32,
) -> bool {
    let (x0, y0, _, _) = item.rect;
    let avail_w = box_w + 4.0;
    let avail_h = box_h + 4.0;

    if rotation.abs() < 0.01 {
        let upper = manual_font_px(item, (box_h * 1.25).max(6.0));
        let font_px = fit_wrapped_font_px(
            face, translation, units, asc, desc, avail_w, avail_h, upper,
        );
        let scale = font_px / units;
        let lines = wrap_lines_for_face(face, translation, scale, avail_w);
        let line_step = (asc - desc).max(1.0) * scale * 1.06;
        let pad = 4i32;
        let pw = (box_w as u32 + (pad * 2) as u32).max(1);
        let ph = (box_h as u32 + (pad * 2) as u32).max(1);
        let Some(mut pixmap) = tiny_skia::Pixmap::new(pw, ph) else {
            return false;
        };
        let center_x = pad as f32 + box_w / 2.0;
        let center_y = pad as f32 + box_h / 2.0;
        let Some(path) = build_centered_lines_path(
            face, &lines, scale, asc, desc, center_x, center_y, line_step,
        ) else {
            return false;
        };
        paint_text_path(
            &mut pixmap,
            &path,
            &item.style,
            font_px,
            tiny_skia::Transform::identity(),
            item.text_opacity,
        );
        composite_pixmap(
            out,
            &pixmap,
            x0 as i64 - pad as i64,
            y0 as i64 - pad as i64,
            pw,
            ph,
            item.preserve_bg_alpha,
        );
        return true;
    }

    let rotate_transform = tiny_skia::Transform::from_rotate(rotation);
    let mut font_px = manual_font_px(item, (box_h * 1.25).max(6.0));
    let mut chosen: Option<tiny_skia::Path> = None;
    let mut chosen_font_px = font_px;
    for _ in 0..12 {
        let scale = font_px / units;
        let lines = wrap_lines_for_face(face, translation, scale, avail_w);
        let line_step = (asc - desc).max(1.0) * scale * 1.06;
        let Some(base_path) = build_centered_lines_path(
            face, &lines, scale, asc, desc, 0.0, 0.0, line_step,
        ) else {
            break;
        };
        let Some(rotated) = base_path.transform(rotate_transform) else {
            break;
        };
        let bounds = rotated.bounds();
        if bounds.width() <= 0.0 || bounds.height() <= 0.0 {
            break;
        }
        let fit_w = if bounds.width() > avail_w {
            avail_w / bounds.width()
        } else {
            1.0
        };
        let fit_h = if bounds.height() > avail_h {
            avail_h / bounds.height()
        } else {
            1.0
        };
        let word_fit = latin_word_fit_factor(face, translation, scale, avail_w);
        let fit = fit_w.min(fit_h).min(word_fit).min(1.0);
        chosen = Some(rotated);
        chosen_font_px = font_px;
        if fit >= 0.995 {
            break;
        }
        let next = (font_px * fit).max(4.0);
        if (font_px - next).abs() < 0.05 {
            break;
        }
        font_px = next;
    }
    let Some(path) = chosen else {
        return false;
    };
    font_px = chosen_font_px;
    let bounds = path.bounds();
    if bounds.width() <= 0.0 || bounds.height() <= 0.0 {
        return false;
    }
    let outline_w = if item.style.outline.is_some() {
        (font_px * 0.10).clamp(1.2, 4.0)
    } else {
        0.0
    };
    let margin = outline_w * 0.5 + 2.0;
    let center_img_x = x0 as f32 + box_w / 2.0;
    let center_img_y = y0 as f32 + box_h / 2.0;
    let min_x = bounds.left() - margin;
    let min_y = bounds.top() - margin;
    let max_x = bounds.right() + margin;
    let max_y = bounds.bottom() + margin;
    let dest_x = (center_img_x + min_x).floor() as i64;
    let dest_y = (center_img_y + min_y).floor() as i64;
    let pw = ((center_img_x + max_x).ceil() as i64 - dest_x).max(1) as u32;
    let ph = ((center_img_y + max_y).ceil() as i64 - dest_y).max(1) as u32;
    let Some(mut pixmap) = tiny_skia::Pixmap::new(pw, ph) else {
        return false;
    };
    let transform = tiny_skia::Transform::from_translate(
        center_img_x - dest_x as f32,
        center_img_y - dest_y as f32,
    );
    paint_text_path(
        &mut pixmap,
        &path,
        &item.style,
        font_px,
        transform,
        item.text_opacity,
    );
    composite_pixmap(
        out,
        &pixmap,
        dest_x,
        dest_y,
        pw,
        ph,
        item.preserve_bg_alpha,
    );
    true
}

fn draw_text(out: &mut image::RgbaImage, item: &Prepared, font: &LoadedFont) -> bool {
    let translation = item
        .region
        .translation
        .as_deref()
        .unwrap_or("")
        .trim();
    if translation.is_empty() {
        return false;
    }
    let Ok(mut face) = ttf_parser::Face::parse(&font.data, font.face_index) else {
        return false;
    };
    if let Some(weight) = font.weight {
        face.set_variation(ttf_parser::Tag::from_bytes(b"wght"), weight);
    }
    let units = face.units_per_em() as f32;
    if units <= 0.0 {
        return false;
    }
    let (x0, y0, x1, y1) = item.rect;
    let box_w = (x1.saturating_sub(x0)).max(1) as f32;
    let box_h = (y1.saturating_sub(y0)).max(1) as f32;
    let line = translation.replace('\n', " ");
    let asc = face.ascender() as f32;
    let desc = face.descender() as f32;
    let rotation = effective_rotation(item.region);
    if item.region.wrap {
        return draw_wrapped_text(
            out, item, &face, translation, rotation, box_w, box_h, units, asc, desc,
        );
    }

    if rotation.abs() < 0.01 {
        let mut font_px = manual_font_px(item, (box_h * 1.25).max(6.0));
        let mut scale = font_px / units;
        let width = measure_text(&face, &line, scale);
        let avail_w = box_w + 4.0;
        if width > avail_w && width > 0.0 {
            font_px = (font_px * avail_w / width).max(4.0);
            scale = font_px / units;
        }

        let pad = 4i32;
        let pw = (box_w as u32 + (pad * 2) as u32).max(1);
        let ph = (box_h as u32 + (pad * 2) as u32).max(1);
        let Some(mut pixmap) = tiny_skia::Pixmap::new(pw, ph) else {
            return false;
        };
        let center_x = pad as f32 + box_w / 2.0;
        let center_y = pad as f32 + box_h / 2.0;
        let Some(path) =
            build_centered_text_path(&face, &line, scale, asc, desc, center_x, center_y)
        else {
            return false;
        };
        paint_text_path(
            &mut pixmap,
            &path,
            &item.style,
            font_px,
            tiny_skia::Transform::identity(),
            item.text_opacity,
        );
        composite_pixmap(
            out,
            &pixmap,
            x0 as i64 - pad as i64,
            y0 as i64 - pad as i64,
            pw,
            ph,
            item.preserve_bg_alpha,
        );
        return true;
    }

    // Tilted text: rotate around the box center and fit the rotated ink
    // bounds inside the original box (plus a little padding for antialiasing).
    let mut font_px = manual_font_px(item, (box_h * 1.25).max(6.0));
    let mut scale = font_px / units;
    let avail_w = box_w + 4.0;
    let avail_h = box_h + 4.0;
    let rotate_transform = tiny_skia::Transform::from_rotate(rotation);
    let build_rotated = |scale: f32| -> Option<tiny_skia::Path> {
        build_centered_text_path(&face, &line, scale, asc, desc, 0.0, 0.0)?
            .transform(rotate_transform)
    };
    let Some(mut path) = build_rotated(scale) else {
        return false;
    };
    let bounds = path.bounds();
    let mut fit = 1.0f32;
    if bounds.width() > avail_w && bounds.width() > 0.0 {
        fit = fit.min(avail_w / bounds.width());
    }
    if bounds.height() > avail_h && bounds.height() > 0.0 {
        fit = fit.min(avail_h / bounds.height());
    }
    if fit < 1.0 {
        font_px = (font_px * fit).max(4.0);
        scale = font_px / units;
        let Some(scaled) = build_rotated(scale) else {
            return false;
        };
        path = scaled;
    }
    let bounds = path.bounds();
    if bounds.width() <= 0.0 || bounds.height() <= 0.0 {
        return false;
    }
    let outline_w = if item.style.outline.is_some() {
        (font_px * 0.10).clamp(1.2, 4.0)
    } else {
        0.0
    };
    let margin = outline_w * 0.5 + 2.0;
    let center_img_x = x0 as f32 + box_w / 2.0;
    let center_img_y = y0 as f32 + box_h / 2.0;
    let min_x = bounds.left() - margin;
    let min_y = bounds.top() - margin;
    let max_x = bounds.right() + margin;
    let max_y = bounds.bottom() + margin;
    let dest_x = (center_img_x + min_x).floor() as i64;
    let dest_y = (center_img_y + min_y).floor() as i64;
    let pw = ((center_img_x + max_x).ceil() as i64 - dest_x).max(1) as u32;
    let ph = ((center_img_y + max_y).ceil() as i64 - dest_y).max(1) as u32;
    let Some(mut pixmap) = tiny_skia::Pixmap::new(pw, ph) else {
        return false;
    };
    let transform = tiny_skia::Transform::from_translate(
        center_img_x - dest_x as f32,
        center_img_y - dest_y as f32,
    );
    paint_text_path(
        &mut pixmap,
        &path,
        &item.style,
        font_px,
        transform,
        item.text_opacity,
    );
    composite_pixmap(
        out,
        &pixmap,
        dest_x,
        dest_y,
        pw,
        ph,
        item.preserve_bg_alpha,
    );
    true
}

/// Source-over RGB blending that keeps the destination pixel's alpha. Used
/// when lettering shares a semi-transparent layer's opacity (e.g. a faded UI
/// panel): text changes color without making the panel more opaque.
fn blend_pixel_preserve_alpha(dst: &mut image::Rgba<u8>, src: tiny_skia::ColorU8) {
    let sa = src.alpha() as f32 / 255.0;
    if sa <= 0.0 {
        return;
    }
    if dst.0[3] == 0 {
        blend_pixel(dst, src);
        return;
    }
    let sr = src.red() as f32;
    let sg = src.green() as f32;
    let sb = src.blue() as f32;
    let r = sr * sa + dst.0[0] as f32 * (1.0 - sa);
    let g = sg * sa + dst.0[1] as f32 * (1.0 - sa);
    let b = sb * sa + dst.0[2] as f32 * (1.0 - sa);
    *dst = image::Rgba([
        r.round().clamp(0.0, 255.0) as u8,
        g.round().clamp(0.0, 255.0) as u8,
        b.round().clamp(0.0, 255.0) as u8,
        dst.0[3],
    ]);
}

fn blend_pixel(dst: &mut image::Rgba<u8>, src: tiny_skia::ColorU8) {
    let sa = src.alpha() as f32 / 255.0;
    let da = dst.0[3] as f32 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 0.0 {
        *dst = image::Rgba([0, 0, 0, 0]);
        return;
    }
    let sr = src.red() as f32;
    let sg = src.green() as f32;
    let sb = src.blue() as f32;
    let r = (sr * sa + dst.0[0] as f32 * da * (1.0 - sa)) / out_a;
    let g = (sg * sa + dst.0[1] as f32 * da * (1.0 - sa)) / out_a;
    let b = (sb * sa + dst.0[2] as f32 * da * (1.0 - sa)) / out_a;
    *dst = image::Rgba([
        r.round().clamp(0.0, 255.0) as u8,
        g.round().clamp(0.0, 255.0) as u8,
        b.round().clamp(0.0, 255.0) as u8,
        (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn region(fill: Option<&str>, outline: Option<&str>) -> ImageTextRegion {
        ImageTextRegion {
            text: "Test".into(),
            x0: 0.0,
            y0: 0.0,
            x1: 1000.0,
            y1: 1000.0,
            translation: None,
            font: None,
            fill_color: fill.map(str::to_string),
            outline_color: outline.map(str::to_string),
            ai_fill_color: None,
            ai_outline_color: None,
            rotation: None,
            ai_rotation: None,
            wrap: false,
            font_size: None,
        }
    }

    /// Dark glyph filled with a white outline on a colored background.
    fn outlined_glyph(fill: [u8; 4], outline: [u8; 4], bg: [u8; 4]) -> image::RgbaImage {
        let mut img = image::RgbaImage::from_pixel(120, 80, image::Rgba(bg));
        for y in 24..56 {
            for x in 28..92 {
                img.put_pixel(x, y, image::Rgba(outline));
            }
        }
        for y in 30..50 {
            for x in 36..84 {
                img.put_pixel(x, y, image::Rgba(fill));
            }
        }
        img
    }

    #[test]
    fn infers_dark_fill_with_light_outline() {
        let img = outlined_glyph(
            [46, 55, 64, 255],
            [255, 255, 255, 255],
            [146, 186, 159, 255],
        );
        let style = infer_style(&img, (25, 21, 95, 59), false, &region(None, None));
        assert_eq!(style.fill, [46, 55, 64, 255]);
        assert_eq!(style.outline, Some([255, 255, 255, 255]));
    }

    #[test]
    fn infers_light_fill_with_dark_outline() {
        let img = outlined_glyph(
            [250, 250, 250, 255],
            [28, 36, 52, 255],
            [96, 140, 120, 255],
        );
        let style = infer_style(&img, (25, 21, 95, 59), false, &region(None, None));
        assert_eq!(style.fill, [250, 250, 250, 255]);
        assert_eq!(style.outline, Some([28, 36, 52, 255]));
    }

    #[test]
    fn infers_plain_fill_without_outline() {
        let mut img = image::RgbaImage::from_pixel(120, 80, image::Rgba([96, 140, 120, 255]));
        for y in 30..50 {
            for x in 28..92 {
                img.put_pixel(x, y, image::Rgba([250, 220, 40, 255]));
            }
        }
        let style = infer_style(&img, (25, 21, 95, 59), false, &region(None, None));
        assert_eq!(style.fill, [250, 220, 40, 255]);
        assert_eq!(style.outline, None);
    }

    #[test]
    fn word_wrap_prefers_word_boundaries_and_splits_long_words() {
        let measure = |s: &str| s.chars().count() as f32 * 10.0;
        assert_eq!(
            wrap_text_lines_with("Mina's Secret Base", 60.0, &measure),
            vec!["Mina's", "Secret", "Base"]
        );
        assert_eq!(
            wrap_text_lines_with("Mina's\nSecret Base", 120.0, &measure),
            vec!["Mina's", "Secret Base"]
        );
        assert_eq!(
            wrap_text_lines_with("ミナの秘密基地", 50.0, &measure),
            vec!["ミナの秘密", "基地"]
        );
        assert_eq!(
            wrap_text_lines_with("Supercalifragilistic", 50.0, &measure),
            vec!["Super", "calif", "ragil", "istic"]
        );
    }

    #[test]
    fn effective_rotation_prefers_manual_then_ai_hint() {
        let mut r = region(None, None);
        assert_eq!(effective_rotation(&r), 0.0);
        r.ai_rotation = Some(-14.5);
        assert_eq!(effective_rotation(&r), -14.5);
        r.rotation = Some(30.0);
        assert_eq!(effective_rotation(&r), 30.0);
        r.rotation = Some(240.0);
        assert_eq!(effective_rotation(&r), 180.0);
        r.rotation = Some(-240.0);
        assert_eq!(effective_rotation(&r), -180.0);
    }

    #[test]
    fn gradient_fill_preserves_translucent_background_alpha() {
        let base = image::RgbaImage::from_pixel(100, 60, image::Rgba([40, 80, 120, 128]));
        let mut out = base.clone();
        fill_opaque_rect_gradient(&mut out, &base, (20, 20, 70, 45));
        assert_eq!(out.get_pixel(45, 32).0, [40, 80, 120, 128]);
    }

    #[test]
    fn glyph_erase_preserves_layer_alpha() {
        let mut img = image::RgbaImage::from_pixel(120, 80, image::Rgba([40, 80, 120, 128]));
        for y in 30..50 {
            for x in 40..70 {
                img.put_pixel(x, y, image::Rgba([250, 250, 250, 128]));
            }
        }
        let mut region = region(None, None);
        region.ai_fill_color = Some("#fafafa".into());
        region.outline_color = Some("none".into());
        let style = TextStyle {
            fill: [250, 250, 250, 255],
            outline: None,
        };
        let item = Prepared {
            region: &region,
            rect: (40, 30, 70, 50),
            padded: (38, 28, 72, 52),
            transparent_bg: false,
            style,
            text_opacity: 255,
            preserve_bg_alpha: true,
        };
        let base = img.clone();
        let mut out = img;
        erase_opaque_items(&mut out, &base, &[&item]);
        assert_eq!(out.get_pixel(55, 40).0[3], 128);
        assert_eq!(out.get_pixel(42, 32).0[3], 128);
    }

    #[test]
    fn preserve_alpha_blend_keeps_layer_opacity() {
        let mut dst = image::Rgba([10, 20, 30, 128]);
        blend_pixel_preserve_alpha(
            &mut dst,
            tiny_skia::ColorU8::from_rgba(255, 255, 255, 255),
        );
        assert_eq!(dst.0, [255, 255, 255, 128]);

        let mut normal = image::Rgba([10, 20, 30, 128]);
        blend_pixel(
            &mut normal,
            tiny_skia::ColorU8::from_rgba(255, 255, 255, 128),
        );
        assert!(normal.0[3] > 128);
    }

    #[test]
    fn opacity_probes_detect_text_and_background_alpha() {
        let mut img = image::RgbaImage::from_pixel(100, 60, image::Rgba([10, 20, 30, 128]));
        for y in 20..40 {
            for x in 30..70 {
                img.put_pixel(x, y, image::Rgba([255, 255, 255, 255]));
            }
        }
        assert_eq!(max_alpha_in_rect(&img, (30, 20, 70, 40)), 255);
        assert_eq!(median_ring_alpha(&img, (28, 18, 72, 42)), 128);
    }

    #[test]
    fn parses_hex_colors() {
        assert_eq!(parse_hex_color("#12abEF"), Some([0x12, 0xab, 0xef, 255]));
        assert_eq!(parse_hex_color("ffd166"), Some([0xff, 0xd1, 0x66, 255]));
        assert_eq!(parse_hex_color("none"), None);
        assert_eq!(parse_hex_color(""), None);
        assert_eq!(parse_hex_color("#12345"), None);
    }
}
