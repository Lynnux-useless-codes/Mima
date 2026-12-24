/// Whether two OCR regions describe the same visible text at roughly the same
/// place, used when merging targeted crop-OCR results into an image's list.
fn image_text_regions_match(a: &ImageTextRegion, b: &ImageTextRegion) -> bool {
    let normalize = |s: &str| -> String {
        s.chars()
            .filter(|c| !c.is_whitespace())
            .flat_map(|c| c.to_lowercase())
            .collect()
    };
    if normalize(&a.text) != normalize(&b.text) {
        return false;
    }
    let ix = (a.x1.min(b.x1) - a.x0.max(b.x0)).max(0.0);
    let iy = (a.y1.min(b.y1) - a.y0.max(b.y0)).max(0.0);
    let min_area = ((a.x1 - a.x0) * (a.y1 - a.y0))
        .min((b.x1 - b.x0) * (b.y1 - b.y0))
        .max(0.001);
    if ix * iy / min_area >= 0.25 {
        return true;
    }
    let acx = (a.x0 + a.x1) / 2.0;
    let acy = (a.y0 + a.y1) / 2.0;
    let bcx = (b.x0 + b.x1) / 2.0;
    let bcy = (b.y0 + b.y1) / 2.0;
    ((acx - bcx).powi(2) + (acy - bcy).powi(2)).sqrt() < 20.0
}

fn encryption_badge(text: &str) -> gpui::Div {
    gpui::div()
        .flex()
        .items_center()
        .gap_1()
        .flex_shrink_0()
        .px_2()
        .py_1()
        .rounded_full()
        .bg(rgb(surface_alt()))
        .text_xs()
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(rgb(yellow()))
        .child(
            gpui::img("assets/svgs/encryption.svg@14")
                .w(px(12.))
                .h(px(12.))
                .flex_shrink_0(),
        )
        .child(text.to_string())
}

fn image_empty_state(icon: &str, title: &str, subtitle: &str) -> gpui::Div {
    // Asset paths (e.g. "assets/svgs/image.svg@72") render as SVG images;
    // anything else is treated as a literal emoji/glyph.
    let icon_el: gpui::AnyElement = if icon.starts_with("assets/") {
        gpui::img(icon).w(px(36.)).h(px(36.)).into_any_element()
    } else {
        gpui::div().text_2xl().child(icon.to_string()).into_any_element()
    };
    let mut col = gpui::div()
        .flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_2()
        .p_6()
        .child(icon_el)
        .child(
            gpui::div()
                .text_sm()
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(rgb(text_secondary()))
                .child(title.to_string()),
        );
    if !subtitle.is_empty() {
        col = col.child(
            gpui::div()
                .text_xs()
                .text_color(rgb(text_faint()))
                .cjk_font_for(subtitle)
                .child(subtitle.to_string()),
        );
    }
    col
}

/// In-flight scrollbar drag (thumb or track click).
#[derive(Clone, Copy)]
struct ScrollDrag {
    target: ScrollTarget,
    /// Pointer y (window coords) when the drag started.
    start_y: f32,
    /// Scroll position (px from top, positive) when the drag started.
    start_pos: f32,
    /// Maximum scroll position.
    max: f32,
    /// Available thumb travel in px (track length - thumb length).
    travel: f32,
}

#[derive(Clone)]
struct ContextMenuState {
    target: MenuTarget,
    x: f32,
    y: f32,
    /// "Translate with model" submenu opened (hover or click).
    submenu_open: bool,
}

/// Snapshot of an MCP-started translation job, shown in the editor header.
#[derive(Clone, Default)]
struct McpJobView {
    project_id: String,
    status: String,
    processed: usize,
    total: usize,
    failed: usize,
    current_file: Option<String>,
}

impl McpJobView {
    fn from_status(value: &serde_json::Value) -> Option<Self> {
        let status = value.get("status").and_then(|v| v.as_str())?;
        if !matches!(status, "starting" | "running" | "cancelling") {
            return None;
        }
        let num = |key: &str| {
            value
                .get(key)
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize
        };
        Some(Self {
            project_id: value
                .get("project")
                .and_then(|p| p.get("id"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            status: status.to_string(),
            processed: num("processed"),
            total: num("total"),
            failed: num("failed"),
            current_file: value
                .get("current_file")
                .and_then(|v| v.as_str())
                .map(str::to_string),
        })
    }

    fn text(&self) -> String {
        if self.status == "cancelling" {
            return format!(
                "MCP: cancelling — {}/{}",
                self.processed, self.total
            );
        }
        let mut text = if self.total > 0 {
            format!("MCP: {}/{}", self.processed, self.total)
        } else {
            "MCP: translating…".to_string()
        };
        if let Some(file) = &self.current_file {
            text.push_str(" · ");
            text.push_str(file);
        }
        if self.failed > 0 {
            text.push_str(&format!(" · {} failed", self.failed));
        }
        text
    }
}

