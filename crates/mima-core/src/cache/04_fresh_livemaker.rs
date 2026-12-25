/// True if a LiveMaker cache exists, matches the options, and is at least as
/// new as every part of the game's VFF archive.
pub fn cache_fresh_livemaker(cache: &Path, root: &Path, translate_plugins: bool) -> bool {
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
                && (header.engine.to_ascii_lowercase().contains("livemaker")
                    || header.engine.to_ascii_lowercase().contains("live maker")) => {}
        _ => return false,
    }
    let Some(parts) = crate::livemaker::archive_source_paths(root) else {
        return false;
    };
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
