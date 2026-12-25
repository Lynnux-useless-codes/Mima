// Helpers for adding new entries (e.g. data/others/lang/mima.json) to an ASAR.

fn ensure_asar_file(node: &mut Value, path: &str) -> Result<()> {
    let parts: Vec<&str> = path.split('/').collect();
    ensure_asar_parts(node, &parts)
}

fn ensure_asar_parts(node: &mut Value, parts: &[&str]) -> Result<()> {
    let Some(part) = parts.first() else {
        return Ok(());
    };
    let Some(files) = node.get_mut("files").and_then(Value::as_object_mut) else {
        bail!("asar path parent is not a directory");
    };
    if parts.len() == 1 {
        if let Some(existing) = files.get(*part) {
            if existing.get("files").is_some() {
                bail!("asar path conflicts with existing directory: {}", part);
            }
            if existing.get("link").is_some() {
                bail!("asar path conflicts with existing link: {}", part);
            }
        } else {
            files.insert(
                (*part).to_string(),
                serde_json::json!({"size": 0, "offset": "0"}),
            );
        }
        return Ok(());
    }
    if !files.contains_key(*part) {
        files.insert((*part).to_string(), serde_json::json!({"files": {}}));
    }
    let child = files.get_mut(*part).unwrap();
    if child.get("files").is_none() {
        bail!("asar path component is not a directory: {}", part);
    }
    ensure_asar_parts(child, &parts[1..])
}

