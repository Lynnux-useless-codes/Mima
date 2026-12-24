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

fn source_basename(file: &str) -> &str {
    file.rsplit('/').next().unwrap_or(file)
}

/// Compact sidebar labels for source files: show the basename when unique
/// (e.g. `control_help.ks` -> `control_help`), and fall back to the minimal
/// path suffix when two files share a name.
fn compact_source_labels(files: &[String]) -> Vec<String> {
    let base: Vec<String> = files
        .iter()
        .map(|file| strip_source_extension(source_basename(file)))
        .collect();
    let mut counts: std::collections::HashMap<String, usize> =
        std::collections::HashMap::new();
    for label in &base {
        *counts.entry(label.clone()).or_insert(0) += 1;
    }
    if counts.values().all(|&count| count == 1) {
        return base;
    }
    let parts: Vec<Vec<&str>> = files
        .iter()
        .map(|file| {
            file.split('/')
                .filter(|part| !part.is_empty())
                .collect()
        })
        .collect();
    let max_depth = parts.iter().map(Vec::len).max().unwrap_or(0);
    let mut labels = vec![String::new(); files.len()];
    for depth in 1..=max_depth {
        for i in 0..files.len() {
            if !labels[i].is_empty() {
                continue;
            }
            let p = &parts[i];
            let take = depth.min(p.len());
            let candidate =
                strip_source_extension(&p[p.len() - take..].join("/"));
            let unique = (0..files.len())
                .filter(|&j| {
                    let q = &parts[j];
                    let t = depth.min(q.len());
                    strip_source_extension(&q[q.len() - t..].join("/"))
                        == candidate
                })
                .count()
                == 1;
            if unique {
                labels[i] = candidate;
            }
        }
    }
    // Same stem with different extensions: keep the extension, then the
    // full path if even that collides.
    let names: Vec<String> = files
        .iter()
        .map(|file| source_basename(file).to_string())
        .collect();
    let mut name_counts: std::collections::HashMap<String, usize> =
        std::collections::HashMap::new();
    for name in &names {
        *name_counts.entry(name.clone()).or_insert(0) += 1;
    }
    for i in 0..files.len() {
        if labels[i].is_empty() {
            labels[i] = if name_counts.get(&names[i]).copied().unwrap_or(0) == 1 {
                names[i].clone()
            } else {
                files[i].clone()
            };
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
            "resources/app.asar/tyrano/lang.js".to_string(),
        ];
        assert_eq!(
            compact_source_labels(&files),
            vec!["001", "control_help", "chara_define", "lang"]
        );
        let rpg = vec!["Actors.json".to_string(), "CommonEvents.json".to_string()];
        assert_eq!(compact_source_labels(&rpg), vec!["Actors", "CommonEvents"]);
    }

    #[test]
    fn source_labels_keep_extension_when_compaction_collides() {
        let files = vec!["a/foo.ks".to_string(), "a/foo.rpy".to_string()];
        assert_eq!(compact_source_labels(&files), vec!["foo.ks", "foo.rpy"]);
        let files = vec!["one/dup.ks".to_string(), "two/dup.rpy".to_string()];
        assert_eq!(compact_source_labels(&files), vec!["one/dup", "two/dup"]);
    }
}
