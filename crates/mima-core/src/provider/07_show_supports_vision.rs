/// Parse the Ollama `/api/show` response to determine whether the model can
/// accept images. Recent Ollama versions report a `capabilities` array; older
/// ones expose a vision projector / clip metadata.
pub(crate) fn show_supports_vision(show: &Value) -> bool {
    if let Some(caps) = show.get("capabilities").and_then(|v| v.as_array()) {
        if !caps.is_empty() {
            return caps
                .iter()
                .filter_map(|v| v.as_str())
                .any(|c| c.eq_ignore_ascii_case("vision"));
        }
    }
    if let Some(proj) = show.get("projector_info") {
        if !proj.is_null() {
            return true;
        }
    }
    if let Some(info) = show.get("model_info").and_then(|v| v.as_object()) {
        if info.keys().any(|k| {
            let lower = k.to_ascii_lowercase();
            lower.starts_with("clip.") || lower.contains("vision")
        }) {
            return true;
        }
    }
    if let Some(details) = show.get("details") {
        if let Some(family) = details.get("family").and_then(|v| v.as_str()) {
            let family = family.to_ascii_lowercase();
            if family.contains("vision")
                || family.contains("llava")
                || family.contains("clip")
                || family == "mllama"
            {
                return true;
            }
        }
        if let Some(families) = details.get("families").and_then(|v| v.as_array()) {
            if families.iter().filter_map(|v| v.as_str()).any(|f| {
                let f = f.to_ascii_lowercase();
                f.contains("vision") || f.contains("clip") || f == "mllama"
            }) {
                return true;
            }
        }
    }
    false
}

