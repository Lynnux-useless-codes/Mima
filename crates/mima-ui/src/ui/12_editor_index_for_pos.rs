/// Map a window position to a char index in the editor buffer.
fn editor_index_for_pos(
    w: &mut gpui::Window,
    bounds: gpui::Bounds<gpui::Pixels>,
    lines: &[String],
    font_family: &'static str,
    position: gpui::Point<gpui::Pixels>,
    line_h: f32,
) -> usize {
    let local = position - bounds.origin;
    let line = ((f32::from(local.y) / line_h).floor().max(0.0) as usize)
        .min(lines.len().saturating_sub(1));
    let text = &lines[line];
    let font_size = px(14.);
    let font = gpui::font(font_family);
    let color = gpui::Hsla::from(rgb(text_primary()));
    let runs = [gpui::TextRun {
        len: text.len(),
        font,
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    }];
    let layout = w
        .text_system()
        .layout_line(text, font_size, &runs, None);
    let mut byte = layout.closest_index_for_x(local.x);
    byte = byte.min(text.len());
    while byte > 0 && !text.is_char_boundary(byte) {
        byte -= 1;
    }
    let col = text[..byte].chars().count();
    let mut line_start_char = 0usize;
    for l in lines.iter().take(line) {
        line_start_char += l.chars().count() + 1;
    }
    line_start_char + col
}

/// What a context menu was opened on.
#[derive(Clone, Debug)]
enum MenuTarget {
    String(usize),
    StringRange(usize, usize),
    File(String),
    Project(usize),
    TranslateButton,
    ImageArea {
        rel: String,
        include: bool,
        index: usize,
    },
    ImageText {
        rel: String,
        index: usize,
    },
    SaveKey(String),
}

/// Which virtualized list a scrollbar drag controls.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ScrollTarget {
    Table,
    Files,
    Images,
    CheatLocale,
    Models,
}

/// Top section of the project editor sidebar: translatable strings or image
/// assets.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ProjectTab {
    Strings,
    Images,
}

#[derive(Clone)]
struct ImageFileNode {
    name: String,
    size: u64,
}

#[derive(Clone, Default)]
struct ImageDirNode {
    dirs: BTreeMap<String, ImageDirNode>,
    files: Vec<ImageFileNode>,
    count: usize,
}

/// One visible row of the flattened image tree sidebar.
#[derive(Clone)]
struct ImageTreeRow {
    path: String,
    name: String,
    depth: usize,
    is_dir: bool,
    size: u64,
    count: usize,
}

#[derive(Clone)]
struct ImagePreviewState {
    rel_path: String,
    state: ImagePreviewStatus,
}

#[derive(Clone)]
enum ImagePreviewStatus {
    Loading,
    Ready(ImagePreviewInfo),
    Error(String),
}

/// In-progress drag to redraw a detected image-text box. Coordinates are
/// normalized 0..1000 relative to the image.
#[derive(Clone, Copy)]
struct ImageBoxDrag {
    start_x: f32,
    start_y: f32,
    cur_x: f32,
    cur_y: f32,
}

/// In-progress pan drag of a zoomed image preview.
#[derive(Clone, Copy)]
struct ImagePanDrag {
    start_x: f32,
    start_y: f32,
    start_pan_x: f32,
    start_pan_y: f32,
}

/// One undo/redo snapshot of an image's editable metadata: OCR text boxes,
/// detected/style overrides (translations are preserved across restore where
/// still applicable), check areas and hidden areas.
#[derive(Clone)]
struct ImageEditSnapshot {
    has_texts: bool,
    texts: Vec<ImageTextRegion>,
    include: Vec<ImageMaskRegion>,
    exclude: Vec<ImageMaskRegion>,
    selected_ocr_item: Option<usize>,
}

#[derive(Clone, Default)]
struct ImageEditHistory {
    undo: Vec<ImageEditSnapshot>,
    redo: Vec<ImageEditSnapshot>,
}

const IMAGE_HISTORY_LIMIT: usize = 100;

/// What dragging on the image preview does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ImageTool {
    Box,
    Include,
    Exclude,
}

/// Inline modal state for renaming a check/hide area.
struct AreaRenameState {
    rel_path: String,
    include: bool,
    index: usize,
    value: String,
    focus: gpui::FocusHandle,
}

/// Modal state for manually editing one extracted image text region.
struct ImageTextEditState {
    rel_path: String,
    index: usize,
    source: String,
    source_edit: LineEditState,
    translation: String,
    translation_edit: LineEditState,
    active_field: usize,
    focus: gpui::FocusHandle,
}

/// Modal state for editing a text region's font/color overrides.
struct TextStyleEditState {
    rel_path: String,
    index: usize,
    fonts: Vec<String>,
    font: Option<String>,
    fill: String,
    outline: String,
    /// Rotation text as typed/displayed, in degrees (-180..180).
    rotation: String,
    /// True while rotation is still automatic (AI hint or 0).
    rotation_auto: bool,
    /// Wrap translated text across multiple lines to fit the box.
    wrap: bool,
    /// Manual maximum text size in px; empty = auto-fit.
    font_size: String,
    active_field: usize,
    focus: gpui::FocusHandle,
}

fn format_rotation_degrees(value: f32) -> String {
    let v = if value.is_finite() {
        value.clamp(-180.0, 180.0)
    } else {
        0.0
    };
    let v = if v.abs() < 0.05 { 0.0 } else { v };
    if (v - v.round()).abs() < 0.05 {
        format!("{:.0}", v)
    } else {
        let s = format!("{:.1}", v);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn format_font_size_px(value: f32) -> String {
    if !value.is_finite() {
        return String::new();
    }
    if (value - value.round()).abs() < 0.05 {
        format!("{:.0}", value)
    } else {
        let text = format!("{:.1}", value);
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn rotation_from_slider_x(x: f32, left: f32, width: f32) -> f32 {
    if width <= 0.0 {
        return 0.0;
    }
    let frac = ((x - left) / width).clamp(0.0, 1.0);
    (frac * 360.0 - 180.0).round()
}

fn build_image_tree(assets: &[ImageAsset]) -> ImageDirNode {
    let mut root = ImageDirNode::default();
    for asset in assets {
        let parts: Vec<&str> = asset
            .rel_path
            .split('/')
            .filter(|part| !part.is_empty())
            .collect();
        if parts.is_empty() {
            continue;
        }
        let mut node = &mut root;
        for (i, part) in parts.iter().enumerate() {
            if i + 1 == parts.len() {
                node.files.push(ImageFileNode {
                    name: (*part).to_string(),
                    size: asset.size,
                });
            } else {
                node = node.dirs.entry((*part).to_string()).or_default();
            }
        }
    }
    sort_and_count_image_tree(&mut root);
    root
}

fn sort_and_count_image_tree(node: &mut ImageDirNode) -> usize {
    node.files.sort_by(|a, b| a.name.cmp(&b.name));
    let mut count = node.files.len();
    for child in node.dirs.values_mut() {
        count += sort_and_count_image_tree(child);
    }
    node.count = count;
    count
}

fn flatten_image_tree(
    node: &ImageDirNode,
    prefix: &str,
    depth: usize,
    expanded: &HashSet<String>,
    out: &mut Vec<ImageTreeRow>,
) {
    for (name, child) in &node.dirs {
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        out.push(ImageTreeRow {
            path: path.clone(),
            name: name.clone(),
            depth,
            is_dir: true,
            size: 0,
            count: child.count,
        });
        if expanded.contains(&path) {
            flatten_image_tree(child, &path, depth + 1, expanded, out);
        }
    }
    for file in &node.files {
        let path = if prefix.is_empty() {
            file.name.clone()
        } else {
            format!("{prefix}/{}", file.name)
        };
        out.push(ImageTreeRow {
            path,
            name: file.name.clone(),
            depth,
            is_dir: false,
            size: file.size,
            count: 0,
        });
    }
}

/// Show `foo.png_` as `foo.png`; the trailing underscore is only the engine's
/// encrypted-asset marker.
fn display_image_name(name: &str) -> String {
    if let Some(stripped) = name.strip_suffix('_') {
        let lower = stripped.to_lowercase();
        if [".png", ".jpg", ".jpeg", ".webp", ".bmp", ".gif"]
            .iter()
            .any(|ext| lower.ends_with(ext))
        {
            return stripped.to_string();
        }
    }
    name.to_string()
}

fn image_info_badge(text: String) -> gpui::Div {
    gpui::div()
        .px_2()
        .py_1()
        .rounded_md()
        .bg(rgb(surface_alt()))
        .text_xs()
        .text_color(rgb(text_secondary()))
        .child(text)
}

