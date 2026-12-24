/// Number of leading directory components shared by every path.
fn common_dir_segments<'a>(paths: impl Iterator<Item = &'a str>) -> usize {
    let mut common: Option<Vec<&'a str>> = None;
    for path in paths {
        let parts: Vec<&str> = path
            .split('/')
            .filter(|part| !part.is_empty())
            .collect();
        let dirs = if parts.len() > 1 {
            &parts[..parts.len() - 1]
        } else {
            &[][..]
        };
        match &mut common {
            None => common = Some(dirs.to_vec()),
            Some(prefix) => {
                let keep = prefix
                    .iter()
                    .zip(dirs.iter())
                    .take_while(|(a, b)| a == b)
                    .count();
                prefix.truncate(keep);
            }
        }
    }
    common.map(|p| p.len()).unwrap_or(0)
}

fn strip_source_extension(label: &str) -> String {
    let lower = label.to_ascii_lowercase();
    for ext in [".json", ".rpyc", ".rpy", ".tjs", ".ks", ".js"] {
        if lower.ends_with(ext) && label.len() > ext.len() {
            return label[..label.len() - ext.len()].to_string();
        }
    }
    label.to_string()
}

/// Compact sidebar labels for source files: remove the directory prefix all
/// files share (e.g. `resources/app.asar/data/scenario/`), keep relative
/// subdirectories, and drop the engine script extension.
fn compact_source_labels(files: &[String]) -> Vec<String> {
    let common = common_dir_segments(files.iter().map(String::as_str));
    let relative = |file: &str| -> String {
        let parts: Vec<&str> = file
            .split('/')
            .filter(|part| !part.is_empty())
            .collect();
        if parts.is_empty() {
            return file.to_string();
        }
        let start = common.min(parts.len().saturating_sub(1));
        parts[start..].join("/")
    };
    let mut labels: Vec<String> = files
        .iter()
        .map(|file| strip_source_extension(&relative(file)))
        .collect();
    let mut counts: std::collections::HashMap<String, usize> =
        std::collections::HashMap::new();
    for label in &labels {
        *counts.entry(label.clone()).or_insert(0) += 1;
    }
    if counts.values().any(|&count| count > 1) {
        for (i, file) in files.iter().enumerate() {
            if counts.get(&labels[i]).copied().unwrap_or(0) > 1 {
                labels[i] = relative(file);
            }
        }
    }
    labels
}

#[cfg(test)]
mod compact_path_tests {
    use super::*;

    #[test]
    fn source_labels_strip_shared_wrapper_and_extension() {
        let files = vec![
            "resources/app.asar/data/scenario/001.ks".to_string(),
            "resources/app.asar/data/scenario/control_help.ks".to_string(),
            "resources/app.asar/data/scenario/system/chara_define.ks".to_string(),
        ];
        assert_eq!(
            compact_source_labels(&files),
            vec!["001", "control_help", "system/chara_define"]
        );
        let rpg = vec!["Actors.json".to_string(), "CommonEvents.json".to_string()];
        assert_eq!(compact_source_labels(&rpg), vec!["Actors", "CommonEvents"]);
    }

    #[test]
    fn source_labels_keep_extension_when_compaction_collides() {
        let files = vec!["a/foo.ks".to_string(), "a/foo.rpy".to_string()];
        assert_eq!(compact_source_labels(&files), vec!["foo.ks", "foo.rpy"]);
    }
}
