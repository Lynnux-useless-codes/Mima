/// Resolve a data/*.json path, preferring the original backed up by Apply so
/// re-extracting an applied game yields the untranslated source again.
fn original_data_path(
    root: &Path,
    backup_dir: Option<&Path>,
    fname: &str,
) -> PathBuf {
    if let Some(dir) = backup_dir {
        let candidate = dir.join("data").join(fname);
        if candidate.is_file() {
            return candidate;
        }
    }
    root.join("data").join(fname)
}

/// Resolve a game-root relative file (js/plugins.js, plugins/*.js, bookshelf
/// text) from the Apply backup when present.
fn original_root_path(
    root: &Path,
    backup_dir: Option<&Path>,
    rel: &str,
) -> PathBuf {
    if let Some(dir) = backup_dir {
        let candidate = dir.join("files").join(rel);
        if candidate.is_file() {
            return candidate;
        }
    }
    root.join(rel)
}
