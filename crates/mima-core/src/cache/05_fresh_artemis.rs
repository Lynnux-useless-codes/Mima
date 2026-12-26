/// True if an Artemis cache exists, matches the options, and is at least as
/// new as every root-level PF8 archive part.
pub fn cache_fresh_artemis(cache: &Path, root: &Path, translate_plugins: bool) -> bool {
    let Ok(cache_time) = std::fs::metadata(cache).and_then(|m| m.modified()) else {
        return false;
    };
    let Ok(file) = std::fs::File::open(cache) else {
        return false;
    };
    let mut first = String::new();
    if BufReader::new(file).read_line(&mut first).unwrap_or(0) == 0 {
        return false;
    }
    match serde_json::from_str::<Header>(&first) {
        Ok(header)
            if header.version == CACHE_VERSION
                && header.plugins == translate_plugins
                && header.engine.to_ascii_lowercase().contains("artemis") => {}
        _ => return false,
    }
    let parts = crate::artemis::archive_source_paths(root);
    if parts.is_empty() {
        return false;
    }
    for part in parts {
        if let Ok(t) = std::fs::metadata(&part).and_then(|m| m.modified()) {
            if t > cache_time {
                return false;
            }
        } else {
            return false;
        }
    }
    true
}
