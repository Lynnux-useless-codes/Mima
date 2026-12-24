/// True if a TyranoScript cache exists, matches the options, and is at least
/// as new as the app.asar archive and loose `.ks` scripts.
pub fn cache_fresh_tyrano(cache: &Path, root: &Path, translate_plugins: bool) -> bool {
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
                && header.engine.to_ascii_lowercase().contains("tyrano") => {}
        _ => return false,
    }
    for rel in ["resources/app.asar", "app.asar"] {
        let archive = root.join(rel);
        if archive.is_file() {
            if let Ok(t) = archive.metadata().and_then(|m| m.modified()) {
                if t > cache_time {
                    return false;
                }
            }
        }
    }
    fn ks_newer(dir: &Path, cache_time: std::time::SystemTime) -> bool {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return false;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if name.starts_with('.') {
                    continue;
                }
                if ks_newer(&path, cache_time) {
                    return true;
                }
            } else if path
                .extension()
                .map(|x| x.eq_ignore_ascii_case("ks"))
                .unwrap_or(false)
            {
                if let Ok(t) = path.metadata().and_then(|m| m.modified()) {
                    if t > cache_time {
                        return true;
                    }
                }
            }
        }
        false
    }
    for dir in [
        root.join("data").join("scenario"),
        root.join("resources").join("app").join("data").join("scenario"),
        root.join("app").join("data").join("scenario"),
    ] {
        if dir.is_dir() && ks_newer(&dir, cache_time) {
            return false;
        }
    }
    true
}

