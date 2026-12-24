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

    if transparent_bg {
        infer_style_transparent(img, rect, ai_fill, ai_outline)
    } else {
        infer_style_opaque(img, rect, ai_fill, ai_outline)
    }
}

include!("infer_style_parts/transparent.rs");
include!("infer_style_parts/opaque.rs");
