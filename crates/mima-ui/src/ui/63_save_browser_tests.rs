#[cfg(test)]
mod save_browser_tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mima-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    include!("save_browser_tests_parts/01_scan_and_tree.rs");
    include!("save_browser_tests_parts/02_cheats_and_helpers.rs");
}
