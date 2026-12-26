/// Parse the model's JSON answer into normalized text regions. Accepts raw
/// JSON or JSON wrapped in markdown fences, tolerates missing closing
/// braces/brackets, nested bbox arrays, and pixel coordinates.
pub fn parse_ocr_answer(
    content: &str,
    width: u32,
    height: u32,
) -> Result<Vec<ImageTextRegion>> {
    let value: serde_json::Value = parse_ocr_json(content).map_err(|e| {
        let preview: String = content.chars().take(300).collect();
        anyhow!(
            "could not parse OCR answer: {e} — got: {}",
            preview.replace('\n', " ")
        )
    })?;
    let items = value
        .get("items")
        .and_then(|v| v.as_array())
        .or_else(|| value.as_array())
        .cloned()
        .unwrap_or_default();

    let mut regions = Vec::new();
    for item in items {
        let text = item
            .get("text")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("");
        if text.is_empty() {
            continue;
        }
        let mut numbers: Vec<f64> = Vec::new();
        if let Some(bbox) = item.get("bbox") {
            collect_bbox_numbers(bbox, &mut numbers);
        }
        if numbers.len() < 4 {
            continue;
        }
        let (mut x0, mut y0, mut x1, mut y1) =
            (numbers[0], numbers[1], numbers[2], numbers[3]);
        // Some vision models return image pixels despite the normalized
        // coordinate prompt.
        if numbers.iter().any(|&n| n > 1000.5) && width > 0 && height > 0 {
            x0 = x0 / width as f64 * 1000.0;
            x1 = x1 / width as f64 * 1000.0;
            y0 = y0 / height as f64 * 1000.0;
            y1 = y1 / height as f64 * 1000.0;
        }
        let x0 = x0.clamp(0.0, 1000.0) as f32;
        let y0 = y0.clamp(0.0, 1000.0) as f32;
        let x1 = x1.clamp(0.0, 1000.0) as f32;
        let y1 = y1.clamp(0.0, 1000.0) as f32;
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        let color_field = |keys: &[&str]| -> Option<String> {
            let raw = keys
                .iter()
                .find_map(|key| item.get(*key).and_then(|v| v.as_str()))?
                .trim();
            let raw = raw.strip_prefix('#').unwrap_or(raw);
            let expanded;
            let hex = if raw.len() == 3 && raw.chars().all(|c| c.is_ascii_hexdigit()) {
                expanded = raw.chars().flat_map(|c| [c, c]).collect::<String>();
                expanded.as_str()
            } else {
                raw
            };
            if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
                Some(format!("#{}", hex.to_ascii_lowercase()))
            } else {
                None
            }
        };
        let ai_rotation = ["rotation", "angle", "tilt", "rotate"]
            .iter()
            .find_map(|key| item.get(*key))
            .and_then(|v| {
                v.as_f64().or_else(|| {
                    v.as_str().and_then(|raw| {
                        raw.trim()
                            .trim_end_matches('°')
                            .trim()
                            .parse::<f64>()
                            .ok()
                    })
                })
            })
            .filter(|v| v.is_finite())
            .map(|v| {
                let deg = v.clamp(-180.0, 180.0) as f32;
                if deg.abs() < 0.05 {
                    0.0
                } else {
                    deg
                }
            });
        regions.push(ImageTextRegion {
            text: text.to_string(),
            x0,
            y0,
            x1,
            y1,
            translation: None,
            font: None,
            fill_color: None,
            outline_color: None,
            ai_fill_color: color_field(&["fill", "fill_color", "inner", "inner_color"]),
            ai_outline_color: color_field(&["outline", "outline_color", "outer", "outer_color"]),
            rotation: None,
            ai_rotation,
                    wrap: false,
                    font_size: None,
            alignment: None,
        });
    }
    regions.sort_by(|a, b| {
        a.y0.partial_cmp(&b.y0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(
                a.x0.partial_cmp(&b.x0)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
    });
    Ok(regions)
}

