// Speaker directives like `#【田中さん】` reference a character by its old
// Japanese `jname` (via Tyrano's `jcharas` alias map). Once `chara_new`'s
// jname is translated that lookup fails and the engine displays the raw old
// name. Rewrite those directive aliases to the character's stable `name` id
// before applying direct translations.

pub(crate) fn scan_chara_aliases(bytes: &[u8], out: &mut HashMap<String, String>) {
    let (text, _, _) = crate::kirikiri::decode_script(bytes);
    for line in text.split('\n') {
        let mut pos = 0usize;
        while pos < line.len() {
            let ch = line[pos..].chars().next().unwrap();
            if ch == '[' {
                if let Some(end) = crate::kirikiri::tag_end(line, pos) {
                    let tag = &line[pos..end];
                    let tag_name = tag
                        .strip_prefix('[')
                        .unwrap_or(tag)
                        .split(|c: char| c.is_whitespace() || c == ']')
                        .next()
                        .unwrap_or("");
                    if tag_name == "chara_new" {
                        let attrs = crate::kirikiri::parse_tag_attrs(tag);
                        let name = attrs
                            .iter()
                            .find(|a| a.name == "name" && a.literal)
                            .map(|a| a.value.clone());
                        let jname = attrs
                            .iter()
                            .find(|a| a.name == "jname" && a.literal)
                            .map(|a| a.value.clone());
                        if let (Some(name), Some(jname)) = (name, jname) {
                            if !name.is_empty()
                                && !jname.is_empty()
                                && jname != name
                                && !jname.starts_with('&')
                            {
                                out.insert(jname, name);
                            }
                        }
                    }
                    pos = end;
                    continue;
                }
            }
            pos += ch.len_utf8();
        }
    }
}

/// Collect jname -> chara-id aliases from current scenarios and from backups
/// of previously applied scenarios (so re-applying after an old direct apply
/// still fixes speaker directives whose jname was already translated).
pub(crate) fn collect_tyrano_chara_aliases(
    root: &Path,
    backup_dir: &Path,
) -> (HashMap<String, String>, Vec<String>) {
    let mut aliases = HashMap::new();
    let mut labels = Vec::new();
    if let Some(archive) = find_tyrano_asar(root) {
        let archive_rel = archive
            .strip_prefix(root)
            .unwrap_or(&archive)
            .to_string_lossy()
            .replace('\\', "/");
        if let Ok(info) = read_asar_info(&archive) {
            let entries: Vec<AsarFile> = list_asar_files(&info.header)
                .into_iter()
                .filter(|f| is_scenario_ks(&f.path) && !f.unpacked && f.size <= 4 * 1024 * 1024)
                .collect();
            for entry in &entries {
                if let Ok(bytes) = read_asar_entry(&archive, info.data_base, entry) {
                    scan_chara_aliases(&bytes, &mut aliases);
                }
                labels.push(format!("{archive_rel}/{}", entry.path));
            }
        }
        let backup_archive = backup_dir.join("files").join(&archive_rel);
        if backup_archive.is_file() {
            if let Ok(info) = read_asar_info(&backup_archive) {
                for entry in list_asar_files(&info.header)
                    .into_iter()
                    .filter(|f| is_scenario_ks(&f.path) && !f.unpacked && f.size <= 4 * 1024 * 1024)
                {
                    if let Ok(bytes) =
                        read_asar_entry(&backup_archive, info.data_base, &entry)
                    {
                        scan_chara_aliases(&bytes, &mut aliases);
                    }
                }
            }
        }
    } else if let Some((base, prefix)) = find_tyrano_loose(root) {
        let mut files = Vec::new();
        collect_ks_files(&base.join("data").join("scenario"), &mut files);
        files.sort();
        for path in files {
            let rel = path
                .strip_prefix(&base)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let label = format!("{prefix}{rel}");
            if let Ok(bytes) = std::fs::read(&path) {
                scan_chara_aliases(&bytes, &mut aliases);
            }
            let backup_path = backup_dir.join("files").join(&label);
            if backup_path.is_file() {
                if let Ok(bytes) = std::fs::read(&backup_path) {
                    scan_chara_aliases(&bytes, &mut aliases);
                }
            }
            labels.push(label);
        }
    }
    labels.sort();
    labels.dedup();
    (aliases, labels)
}

pub(crate) fn rewrite_tyrano_speaker_aliases(
    bytes: &[u8],
    aliases: &HashMap<String, String>,
) -> Result<Vec<u8>> {
    if aliases.is_empty() {
        return Ok(bytes.to_vec());
    }
    let (text, encoding, bom) = crate::kirikiri::decode_script(bytes);
    let mut out = String::with_capacity(text.len());
    let mut changed = false;
    for piece in text.split_inclusive('\n') {
        let (content, ending) = crate::kirikiri::split_line_piece(piece);
        let leading = content.len() - content.trim_start().len();
        let rest = &content[leading..];
        let mut replaced = None;
        if let Some(after) = rest.strip_prefix('#') {
            if !after.is_empty() {
                let name_part = after.split(':').next().unwrap_or(after);
                if let Some(id) = aliases.get(name_part.trim()) {
                    replaced = Some(format!(
                        "{}#{}{}",
                        &content[..leading],
                        id,
                        &after[name_part.len()..]
                    ));
                }
            }
        }
        if let Some(new_content) = replaced {
            out.push_str(&new_content);
            changed = true;
        } else {
            out.push_str(content);
        }
        out.push_str(ending);
    }
    if !changed {
        return Ok(bytes.to_vec());
    }
    Ok(crate::kirikiri::encode_script(&out, encoding, &bom))
}
