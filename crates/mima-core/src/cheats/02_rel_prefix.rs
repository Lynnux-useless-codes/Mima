fn rel_prefix(root: &Path, base: &Path) -> String {
    let rel = base.strip_prefix(root).unwrap_or(Path::new(""));
    if rel.as_os_str().is_empty() {
        String::new()
    } else {
        format!("{}/", rel.to_string_lossy().replace('\\', "/"))
    }
}

/// Return the first matching `[` ... `]` span around the `$plugins` array.
fn find_plugin_array_span(text: &str) -> Result<(usize, usize), String> {
    let var_pos = text
        .find("$plugins")
        .ok_or_else(|| "plugins.js has no $plugins array".to_string())?;
    let start = text[var_pos..]
        .find('[')
        .map(|i| var_pos + i)
        .ok_or_else(|| "plugins.js has no $plugins array".to_string())?;
    let bytes = text.as_bytes();
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    for (offset, &b) in bytes[start..].iter().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return Ok((start, start + offset));
                }
            }
            _ => {}
        }
    }
    Err("plugins.js has an unterminated $plugins array".into())
}

fn parse_plugins(text: &str) -> Result<(Vec<Value>, usize, usize), String> {
    let (start, end) = find_plugin_array_span(text)?;
    let value: Value = serde_json::from_str(&text[start..=end])
        .map_err(|e| format!("cannot parse plugins.js $plugins array: {e}"))?;
    let items = value
        .as_array()
        .cloned()
        .ok_or_else(|| "plugins.js $plugins is not an array".to_string())?;
    Ok((items, start, end))
}

fn render_plugins_js(text: &str, items: &[Value], start: usize, end: usize) -> String {
    let body: Vec<String> = items
        .iter()
        .map(|item| serde_json::to_string(item).unwrap_or_default())
        .collect();
    let mut out = String::with_capacity(text.len() + 256);
    out.push_str(&text[..start]);
    out.push_str("[\n");
    out.push_str(&body.join(",\n"));
    if !body.is_empty() {
        out.push('\n');
    }
    out.push(']');
    out.push_str(&text[end + 1..]);
    out
}

fn rpgm_params(installed: &[String]) -> [(&'static str, bool); 4] {
    [
        (
            "cheatMenu",
            installed.iter().any(|id| id == "rpgm_cheat_menu"),
        ),
        (
            "walkThrough",
            installed.iter().any(|id| id == "rpgm_walk_through"),
        ),
        (
            "noEncounters",
            installed.iter().any(|id| id == "rpgm_no_encounters"),
        ),
        (
            "maxGoldStart",
            installed.iter().any(|id| id == "rpgm_max_gold_start"),
        ),
    ]
}

fn remove_path(path: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => {
            std::fs::remove_dir_all(path)
                .map_err(|e| format!("cannot remove folder {}: {e}", path.display()))
        }
        Ok(_) => std::fs::remove_file(path)
            .map_err(|e| format!("cannot remove file {}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("cannot inspect {}: {e}", path.display())),
    }
}

fn copy_tree(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst)
        .map_err(|e| format!("cannot create folder {}: {e}", dst.display()))?;
    let entries = std::fs::read_dir(src)
        .map_err(|e| format!("cannot read folder {}: {e}", src.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("cannot read folder {}: {e}", src.display()))?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        let ft = entry
            .file_type()
            .map_err(|e| format!("cannot inspect {}: {e}", from.display()))?;
        if ft.is_dir() {
            copy_tree(&from, &to)?;
        } else if ft.is_file() {
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("cannot create folder {}: {e}", parent.display()))?;
            }
            std::fs::copy(&from, &to)
                .map_err(|e| format!("cannot copy {} to {}: {e}", from.display(), to.display()))?;
        }
    }
    Ok(())
}

fn backup_tree_if_missing(root: &Path, rel: &str) -> Result<(), String> {
    let src = root.join(rel);
    if !src.is_dir() {
        return Ok(());
    }
    let dst = backup_dir(root).join(rel);
    if dst.exists() {
        return Ok(());
    }
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create cheat backup folder: {e}"))?;
    }
    copy_tree(&src, &dst)
}

fn restore_tree_or_remove(root: &Path, rel: &str) -> Result<(), String> {
    let target = root.join(rel);
    let backup = backup_dir(root).join(rel);
    if backup.is_dir() {
        remove_path(&target)?;
        copy_tree(&backup, &target)
    } else {
        remove_path(&target)
    }
}

fn patch_rpgm_mz_main(text: &str) -> Result<String, String> {
    if text.contains("cheat/init/import.js") {
        return Ok(text.to_string());
    }
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = String::with_capacity(text.len() + 32);
    let mut done = false;
    for line in text.split_inclusive('\n') {
        out.push_str(line);
        if !done && line.trim_start().starts_with("const scriptUrls = [") {
            if !line.ends_with('\n') {
                out.push_str(nl);
            }
            out.push_str("    \"cheat/init/import.js\",");
            out.push_str(nl);
            done = true;
        }
    }
    if !done {
        return Err("could not find `const scriptUrls = [` in js/main.js".into());
    }
    Ok(out)
}

fn patch_rpgm_mv_main(text: &str) -> Result<String, String> {
    if text.contains("cheat/init/import.js") {
        return Ok(text.to_string());
    }
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = String::with_capacity(text.len() + 160);
    let mut done = false;
    for line in text.split_inclusive('\n') {
        out.push_str(line);
        if !done && line.trim_start().starts_with("PluginManager.setup($plugins);") {
            let indent: String = line
                .chars()
                .take_while(|c| *c == ' ' || *c == '\t')
                .collect();
            if !line.ends_with('\n') {
                out.push_str(nl);
            }
            out.push_str(&indent);
            out.push_str("// auto generated for cheat");
            out.push_str(nl);
            out.push_str(&indent);
            out.push_str("PluginManager._path = 'js/plugins/';");
            out.push_str(nl);
            out.push_str(&indent);
            out.push_str("PluginManager.loadScript('../../cheat/init/import.js');");
            out.push_str(nl);
            done = true;
        }
    }
    if !done {
        return Err("could not find `PluginManager.setup($plugins);` in js/main.js".into());
    }
    Ok(out)
}

fn apply_rpgm_cheat_ui(
    root: &Path,
    base: &Path,
    engine: EngineId,
    active: bool,
) -> Result<(), String> {
    let prefix = rel_prefix(root, base);
    let main_rel = format!("{prefix}js/main.js");
    let cheat_rel = format!("{prefix}cheat");
    let desc_rel = format!("{prefix}cheat-version-description.json");
    let main_path = root.join(&main_rel);
    let backup_main = backup_dir(root).join(&main_rel);

    if active {
        let text = std::fs::read_to_string(&main_path).map_err(|e| {
            format!(
                "cannot read {} (Cheat UI requires an unpacked js/main.js): {e}",
                main_path.display()
            )
        })?;
        let patched = match engine {
            EngineId::RpgMakerMv => patch_rpgm_mv_main(&text)?,
            EngineId::RpgMakerMz => patch_rpgm_mz_main(&text)?,
            _ => return Err("Cheat UI is only available for RPG Maker MV/MZ".into()),
        };
        // main.js backup also marks that Mima owns the Cheat UI install.
        // Only capture pre-existing files the first time; re-applying while
        // updating other cheats must not back up our own generated files.
        if !backup_main.is_file() {
            backup_tree_if_missing(root, &cheat_rel)?;
            backup_if_missing(root, &desc_rel)?;
            backup_if_missing(root, &main_rel)?;
        }

        let cheat_dir = root.join(&cheat_rel);
        remove_path(&cheat_dir)?;
        std::fs::create_dir_all(&cheat_dir)
            .map_err(|e| format!("cannot create folder {}: {e}", cheat_dir.display()))?;
        for (rel, data) in RPGM_CHEAT_UI_FILES {
            let path = cheat_dir.join(rel);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("cannot create folder {}: {e}", parent.display()))?;
            }
            std::fs::write(&path, data)
                .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        }
        let desc_path = root.join(&desc_rel);
        std::fs::write(&desc_path, RPGM_CHEAT_UI_VERSION_JSON)
            .map_err(|e| format!("cannot write {}: {e}", desc_path.display()))?;
        if patched != text {
            std::fs::write(&main_path, patched)
                .map_err(|e| format!("cannot write {}: {e}", main_path.display()))?;
        }
    } else if backup_main.is_file() {
        restore_or_remove(root, &main_rel)?;
        restore_tree_or_remove(root, &cheat_rel)?;
        restore_or_remove(root, &desc_rel)?;
    }
    Ok(())
}

