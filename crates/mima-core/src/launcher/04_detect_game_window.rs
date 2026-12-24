/// Ask Hyprland for a mapped window owned by any process in the tree rooted
/// at `root_pid`. Returns its title (or class when the title is empty).
/// Returns None when no window has appeared yet or `hyprctl` is unavailable.
pub fn detect_game_window(root_pid: u32) -> Option<String> {
    let tracked = process_tree(root_pid);
    if tracked.is_empty() {
        return None;
    }
    let pids: std::collections::HashSet<u32> = tracked.into_iter().map(|t| t.pid).collect();
    let output = Command::new("hyprctl")
        .args(["clients", "-j"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let clients: Vec<Value> = serde_json::from_slice(&output.stdout).ok()?;
    for client in clients {
        let Some(pid) = client.get("pid").and_then(Value::as_u64).map(|p| p as u32) else {
            continue;
        };
        if !pids.contains(&pid) {
            continue;
        }
        if client.get("mapped").and_then(Value::as_bool) == Some(false) {
            continue;
        }
        if client.get("hidden").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let title = client
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if !title.is_empty() {
            return Some(title.to_string());
        }
        let class = client
            .get("class")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if !class.is_empty() {
            return Some(class.to_string());
        }
        return Some("game window".into());
    }
    None
}

