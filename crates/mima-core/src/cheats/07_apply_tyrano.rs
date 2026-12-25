const TYRANO_MARKER_START: &str = "<!--mima-tyrano-cheats-->";
const TYRANO_SCRIPT_NAME: &str = "mima_tyrano_cheats.js";
const TYRANO_SCRIPT_HEADER: &str = "/* Mima TyranoScript Cheat Panel */";

enum TyranoIndexTarget {
    Asar {
        root: PathBuf,
        archive: PathBuf,
        virtual_path: String,
    },
    Loose {
        path: PathBuf,
    },
}

impl TyranoIndexTarget {
    fn read(&self) -> Result<Vec<u8>, String> {
        match self {
            Self::Asar {
                root, virtual_path, ..
            } => crate::tyrano::read_archive_entry_bytes(root, virtual_path)
                .map_err(|e| format!("cannot read Tyrano index.html: {e}")),
            Self::Loose { path } => std::fs::read(path)
                .map_err(|e| format!("cannot read {}: {e}", path.display())),
        }
    }

    fn write(&self, bytes: &[u8]) -> Result<(), String> {
        match self {
            Self::Asar {
                root,
                archive,
                virtual_path,
            } => {
                if crate::tyrano::replace_asar_entry_in_place(root, virtual_path, bytes)
                    .map_err(|e| format!("cannot patch {}: {e}", archive.display()))?
                {
                    return Ok(());
                }
                let mut entries = HashMap::new();
                entries.insert("index.html".to_string(), bytes.to_vec());
                crate::tyrano::replace_asar_entries(archive, &entries)
                    .map_err(|e| format!("cannot rewrite {}: {e}", archive.display()))
            }
            Self::Loose { path } => {
                let tmp = path.with_file_name(format!(
                    "{}.mima-tmp",
                    path.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "index.html".into())
                ));
                std::fs::write(&tmp, bytes)
                    .map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
                std::fs::rename(&tmp, path)
                    .map_err(|e| format!("cannot replace {}: {e}", path.display()))
            }
        }
    }

    fn script_src(&self) -> &'static str {
        match self {
            Self::Asar { .. } => "../mima_tyrano_cheats.js",
            Self::Loose { .. } => "mima_tyrano_cheats.js",
        }
    }

    fn script_path(&self) -> PathBuf {
        match self {
            Self::Asar { archive, .. } => archive
                .parent()
                .unwrap_or(Path::new("."))
                .join(TYRANO_SCRIPT_NAME),
            Self::Loose { path } => path
                .parent()
                .unwrap_or(Path::new("."))
                .join(TYRANO_SCRIPT_NAME),
        }
    }

    fn index_size_limit(&self) -> Option<usize> {
        match self {
            Self::Asar { .. } => Some(0), // filled by caller with the backup size
            Self::Loose { .. } => None,
        }
    }
}

fn tyrano_index_target(root: &Path) -> Result<TyranoIndexTarget, String> {
    if let Some(archive) = crate::tyrano::find_tyrano_asar(root) {
        let archive_rel = archive
            .strip_prefix(root)
            .unwrap_or(&archive)
            .to_string_lossy()
            .replace('\\', "/");
        return Ok(TyranoIndexTarget::Asar {
            root: root.to_path_buf(),
            archive,
            virtual_path: format!("{archive_rel}/index.html"),
        });
    }
    let (base, _) = crate::tyrano::find_tyrano_loose(root)
        .ok_or_else(|| "cannot find a TyranoScript game folder".to_string())?;
    let path = base.join("index.html");
    if !path.is_file() {
        return Err(format!("TyranoScript index.html not found: {}", path.display()));
    }
    Ok(TyranoIndexTarget::Loose { path })
}

fn tyrano_index_backup_path(root: &Path) -> PathBuf {
    backup_dir(root).join("tyrano").join("index.html")
}

fn tyrano_script_backup_path(root: &Path) -> PathBuf {
    backup_dir(root).join("tyrano").join(TYRANO_SCRIPT_NAME)
}

fn strip_html_comments(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut pos = 0usize;
    let mut in_raw = false;
    while pos < text.len() {
        if !in_raw && text[pos..].starts_with("<!--") {
            if let Some(rel_end) = text[pos + 4..].find("-->") {
                pos = pos + 4 + rel_end + 3;
                continue;
            }
            break;
        }
        for tag in ["<script", "</script", "<style", "</style"] {
            if lower[pos..].starts_with(tag) {
                in_raw = !tag.starts_with("</");
                break;
            }
        }
        let ch = text[pos..].chars().next().unwrap();
        out.push(ch);
        pos += ch.len_utf8();
    }
    out
}

fn tyrano_cheat_block(src: &str) -> String {
    format!(
        "{TYRANO_MARKER_START}<script type=\"text/javascript\" src=\"{src}\"></script>"
    )
}

fn insert_tyrano_cheat_block(text: &str, src: &str) -> String {
    let block = tyrano_cheat_block(src);
    let mut base = text.to_string();
    if let Some(start) = base.find(TYRANO_MARKER_START) {
        if let Some(rel_end) = base[start..].find("</script>") {
            let end = start + rel_end + "</script>".len();
            base.replace_range(start..end, "");
        }
    }
    if let Some(pos) = base.to_ascii_lowercase().rfind("</body>") {
        base.insert_str(pos, &block);
    } else {
        base.push_str(&block);
    }
    base
}

/// Build the patched index. For ASAR we keep the exact original byte length by
/// stripping harmless HTML comments and padding trailing whitespace, allowing
/// a fast in-place patch instead of rewriting a multi-gigabyte archive.
fn patched_tyrano_index(original: &str, src: &str, size_limit: Option<usize>) -> Vec<u8> {
    let Some(limit) = size_limit else {
        return insert_tyrano_cheat_block(original, src).into_bytes();
    };
    let direct = insert_tyrano_cheat_block(original, src);
    let mut candidate = if direct.len() <= limit {
        direct
    } else {
        insert_tyrano_cheat_block(&strip_html_comments(original), src)
    };
    if candidate.len() <= limit {
        candidate.extend(std::iter::repeat('\n').take(limit - candidate.len()));
        return candidate.into_bytes();
    }
    candidate.into_bytes()
}

fn strip_tyrano_cheat_block(text: &str) -> String {
    let mut out = text.to_string();
    while let Some(start) = out.find(TYRANO_MARKER_START) {
        if let Some(rel_end) = out[start..].find("</script>") {
            let end = start + rel_end + "</script>".len();
            out.replace_range(start..end, "");
        } else {
            out.replace_range(start..start + TYRANO_MARKER_START.len(), "");
        }
    }
    out
}

fn apply_tyrano_cheats(root: &Path, active: bool) -> Result<(), String> {
    let target = tyrano_index_target(root)?;
    let backup_path = tyrano_index_backup_path(root);
    let script_path = target.script_path();
    let script_backup = tyrano_script_backup_path(root);
    if active {
        let current = target.read()?;
        let original = if backup_path.is_file() {
            std::fs::read(&backup_path)
                .map_err(|e| format!("cannot read Tyrano index.html backup: {e}"))?
        } else {
            let text = String::from_utf8_lossy(&current).into_owned();
            let stripped = strip_tyrano_cheat_block(&text).into_bytes();
            if let Some(parent) = backup_path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("cannot create cheat backup folder: {e}"))?;
            }
            std::fs::write(&backup_path, &stripped)
                .map_err(|e| format!("cannot back up Tyrano index.html: {e}"))?;
            stripped
        };
        if script_path.is_file() {
            let existing = std::fs::read_to_string(&script_path).unwrap_or_default();
            if !existing.starts_with(TYRANO_SCRIPT_HEADER) && !script_backup.is_file() {
                if let Some(parent) = script_backup.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| format!("cannot create cheat backup folder: {e}"))?;
                }
                std::fs::copy(&script_path, &script_backup)
                    .map_err(|e| format!("cannot back up {}: {e}", script_path.display()))?;
            }
        }
        if let Some(parent) = script_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
        std::fs::write(&script_path, TYRANO_CHEAT_JS)
            .map_err(|e| format!("cannot write {}: {e}", script_path.display()))?;
        let original_text = String::from_utf8_lossy(&original).into_owned();
        let limit = match target.index_size_limit() {
            Some(_) => Some(original.len()),
            None => None,
        };
        let patched = patched_tyrano_index(&original_text, target.script_src(), limit);
        if patched != current {
            target.write(&patched)?;
        }
        return Ok(());
    }
    let script_generated = std::fs::read_to_string(&script_path)
        .map(|t| t.starts_with(TYRANO_SCRIPT_HEADER))
        .unwrap_or(false);
    if script_backup.is_file() {
        if let Some(parent) = script_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
        std::fs::copy(&script_backup, &script_path)
            .map_err(|e| format!("cannot restore {}: {e}", script_path.display()))?;
    } else if script_generated {
        let _ = std::fs::remove_file(&script_path);
    }
    let current = target.read()?;
    let restored = if backup_path.is_file() {
        std::fs::read(&backup_path)
            .map_err(|e| format!("cannot read Tyrano index.html backup: {e}"))?
    } else {
        let text = String::from_utf8_lossy(&current).into_owned();
        strip_tyrano_cheat_block(&text).into_bytes()
    };
    if restored != current {
        target.write(&restored)?;
    }
    Ok(())
}
