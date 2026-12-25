const TYRANO_MARKER_START: &str = "<!-- MIMA_TYRANO_CHEATS_START -->";
const TYRANO_MARKER_END: &str = "<!-- MIMA_TYRANO_CHEATS_END -->";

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
            Self::Asar { archive, .. } => {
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

fn patch_tyrano_index_html(text: &str) -> String {
    let mut base = text.to_string();
    if let Some(start) = base.find(TYRANO_MARKER_START) {
        if let Some(rel_end) = base[start..].find(TYRANO_MARKER_END) {
            let end = start + rel_end + TYRANO_MARKER_END.len();
            base.replace_range(start..end, "");
        }
    }
    let block = format!(
        "\n{TYRANO_MARKER_START}\n<script type=\"text/javascript\">\n{TYRANO_CHEAT_JS}\n</script>\n{TYRANO_MARKER_END}\n"
    );
    if let Some(pos) = base.to_ascii_lowercase().rfind("</body>") {
        base.insert_str(pos, &block);
    } else {
        base.push_str(&block);
    }
    base
}

fn strip_tyrano_cheat_block(text: &str) -> String {
    let mut out = text.to_string();
    if let Some(start) = out.find(TYRANO_MARKER_START) {
        if let Some(rel_end) = out[start..].find(TYRANO_MARKER_END) {
            let end = start + rel_end + TYRANO_MARKER_END.len();
            out.replace_range(start..end, "");
        }
    }
    out
}

fn apply_tyrano_cheats(root: &Path, active: bool) -> Result<(), String> {
    let target = tyrano_index_target(root)?;
    let backup_path = tyrano_index_backup_path(root);
    if active {
        let bytes = target.read()?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if !text.contains(TYRANO_MARKER_START) && !backup_path.is_file() {
            if let Some(parent) = backup_path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("cannot create cheat backup folder: {e}"))?;
            }
            std::fs::write(&backup_path, &bytes)
                .map_err(|e| format!("cannot back up Tyrano index.html: {e}"))?;
        }
        let patched = patch_tyrano_index_html(&text);
        let patched_bytes = patched.into_bytes();
        if patched_bytes != bytes {
            target.write(&patched_bytes)?;
        }
        return Ok(());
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
