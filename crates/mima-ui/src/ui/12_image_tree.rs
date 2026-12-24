#[derive(Clone)]
struct ImageFileNode {
    name: String,
    path: String,
    size: u64,
}

#[derive(Clone, Default)]
struct ImageDirNode {
    path: String,
    dirs: BTreeMap<String, ImageDirNode>,
    files: Vec<ImageFileNode>,
    count: usize,
}

/// One visible row of the flattened image tree sidebar.
#[derive(Clone)]
struct ImageTreeRow {
    path: String,
    name: String,
    depth: usize,
    is_dir: bool,
    size: u64,
    count: usize,
}

fn build_image_tree(assets: &[ImageAsset]) -> ImageDirNode {
    let common = common_dir_segments(assets.iter().map(|a| a.rel_path.as_str()));
    let mut root = ImageDirNode::default();
    for asset in assets {
        let parts: Vec<&str> = asset
            .rel_path
            .split('/')
            .filter(|part| !part.is_empty())
            .collect();
        if parts.is_empty() {
            continue;
        }
        let mut node = &mut root;
        for (i, part) in parts.iter().enumerate() {
            if i + 1 == parts.len() {
                node.files.push(ImageFileNode {
                    name: (*part).to_string(),
                    path: asset.rel_path.clone(),
                    size: asset.size,
                });
            } else if i >= common {
                let full_path = parts[..=i].join("/");
                let child = node
                    .dirs
                    .entry((*part).to_string())
                    .or_insert_with(|| ImageDirNode {
                        path: full_path.clone(),
                        ..Default::default()
                    });
                if child.path.is_empty() {
                    child.path = full_path;
                }
                node = child;
            }
        }
    }
    sort_and_count_image_tree(&mut root);
    root
}

fn sort_and_count_image_tree(node: &mut ImageDirNode) -> usize {
    node.files.sort_by(|a, b| a.name.cmp(&b.name));
    let mut count = node.files.len();
    for child in node.dirs.values_mut() {
        count += sort_and_count_image_tree(child);
    }
    node.count = count;
    count
}

fn flatten_image_tree(
    node: &ImageDirNode,
    depth: usize,
    expanded: &HashSet<String>,
    out: &mut Vec<ImageTreeRow>,
) {
    for (name, child) in &node.dirs {
        let path = child.path.clone();
        out.push(ImageTreeRow {
            path: path.clone(),
            name: name.clone(),
            depth,
            is_dir: true,
            size: 0,
            count: child.count,
        });
        if expanded.contains(&path) {
            flatten_image_tree(child, depth + 1, expanded, out);
        }
    }
    for file in &node.files {
        out.push(ImageTreeRow {
            path: file.path.clone(),
            name: file.name.clone(),
            depth,
            is_dir: false,
            size: file.size,
            count: 0,
        });
    }
}

/// Show `foo.png_` as `foo.png`; the trailing underscore is only the engine's
/// encrypted-asset marker.
fn display_image_name(name: &str) -> String {
    if let Some(stripped) = name.strip_suffix('_') {
        let lower = stripped.to_lowercase();
        if [".png", ".jpg", ".jpeg", ".webp", ".bmp", ".gif"]
            .iter()
            .any(|ext| lower.ends_with(ext))
        {
            return stripped.to_string();
        }
    }
    name.to_string()
}

#[cfg(test)]
mod image_tree_tests {
    use super::*;

    fn asset(rel_path: &str) -> ImageAsset {
        ImageAsset {
            rel_path: rel_path.to_string(),
            size: 10,
            encrypted: false,
        }
    }

    #[test]
    fn image_tree_hides_shared_archive_wrapper_but_keeps_full_paths() {
        let assets = vec![
            asset("resources/app.asar/data/bgimage/bg.png"),
            asset("resources/app.asar/data/fgimage/chara/22/a.png"),
            asset("resources/app.asar/data/image/icon.png"),
        ];
        let tree = build_image_tree(&assets);
        assert!(tree.dirs.contains_key("bgimage"));
        assert!(!tree.dirs.contains_key("resources"));
        let mut expanded = HashSet::new();
        let mut rows = Vec::new();
        flatten_image_tree(&tree, 0, &expanded, &mut rows);
        let bg = rows.iter().find(|r| r.name == "bgimage").unwrap();
        assert_eq!(bg.depth, 0);
        assert_eq!(bg.path, "resources/app.asar/data/bgimage");
        expanded.insert(bg.path.clone());
        rows.clear();
        flatten_image_tree(&tree, 0, &expanded, &mut rows);
        let file = rows.iter().find(|r| r.name == "bg.png").unwrap();
        assert_eq!(file.path, "resources/app.asar/data/bgimage/bg.png");
        assert_eq!(file.depth, 1);
    }
}
