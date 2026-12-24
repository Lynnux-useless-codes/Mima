/// Replace many entries across Tyrano asar archives, rewriting each archive
/// only once. Image apply uses this so a batch of translated images does not
/// copy a multi-gigabyte `app.asar` once per image.
pub fn replace_archive_entries_batch(
    root: &Path,
    replacements: &[(String, Vec<u8>)],
) -> Result<()> {
    let mut by_archive: std::collections::BTreeMap<String, HashMap<String, Vec<u8>>> =
        std::collections::BTreeMap::new();
    for (rel_path, data) in replacements {
        let (archive_rel, internal) = split_tyrano_path(rel_path)
            .ok_or_else(|| anyhow!("not an asar path: {rel_path}"))?;
        by_archive
            .entry(archive_rel.to_string())
            .or_default()
            .insert(internal.to_string(), data.clone());
    }
    for (archive_rel, entries) in by_archive {
        let archive_path = root.join(&archive_rel);
        replace_asar_entries(&archive_path, &entries)?;
    }
    Ok(())
}

fn tyrano_update_count(updates: &BTreeMap<usize, TyranoLineUpdate>) -> usize {
    updates
        .values()
        .map(|u| {
            if u.whole.is_some() {
                1
            } else {
                u.attrs.len() + u.exprs.len() + u.js.len()
            }
        })
        .sum()
}
