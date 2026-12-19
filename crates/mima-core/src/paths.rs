//! Mima's user config directory (`~/.config/Mima`).
//!
//! Older versions stored everything under `~/.config/Lynnux/Mima`. On first
//! access we move that directory to the new location (preserving any newer
//! files already present under `~/.config/Mima`).

use std::path::{Path, PathBuf};

/// `$HOME/.config/Mima`
pub fn config_dir_for_home(home: &Path) -> PathBuf {
    home.join(".config").join("Mima")
}

/// Legacy `$HOME/.config/Lynnux/Mima`
pub fn legacy_config_dir_for_home(home: &Path) -> PathBuf {
    home.join(".config").join("Lynnux").join("Mima")
}

/// Mima's config directory, migrating the legacy path on first use.
pub fn config_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    let home = PathBuf::from(home);
    migrate_legacy_config_for_home(&home);
    Some(config_dir_for_home(&home))
}

/// Migrate `~/.config/Lynnux/Mima` into `~/.config/Mima` for one home dir,
/// returning the new config path. Never overwrites files already present in
/// the new location.
pub fn migrate_legacy_config_for_home(home: &Path) -> PathBuf {
    let new_dir = config_dir_for_home(home);
    let legacy = legacy_config_dir_for_home(home);
    migrate_dir(&legacy, &new_dir);
    // Drop the old brand directory only if nothing else lives there.
    if let Some(parent) = legacy.parent() {
        let _ = std::fs::remove_dir(parent);
    }
    new_dir
}

fn migrate_dir(legacy: &Path, new_dir: &Path) {
    if !legacy.is_dir() {
        return;
    }
    if let Some(parent) = new_dir.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if !new_dir.exists() && std::fs::rename(legacy, new_dir).is_ok() {
        return;
    }
    if std::fs::create_dir_all(new_dir).is_err() {
        return;
    }
    let _ = move_missing(legacy, new_dir);
    let _ = std::fs::remove_dir(legacy);
}

fn move_missing(src: &Path, dst: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        let ty = entry.file_type()?;
        if ty.is_dir() {
            if dst_path.exists() {
                if dst_path.is_dir() {
                    move_missing(&src_path, &dst_path)?;
                    let _ = std::fs::remove_dir(&src_path);
                }
            } else {
                std::fs::create_dir_all(&dst_path)?;
                move_missing(&src_path, &dst_path)?;
                let _ = std::fs::remove_dir(&src_path);
            }
        } else if !dst_path.exists() {
            if std::fs::rename(&src_path, &dst_path).is_err() {
                std::fs::copy(&src_path, &dst_path)?;
                let _ = std::fs::remove_file(&src_path);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_home(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mima-paths-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn migrates_legacy_config_dir_and_removes_old_brand_folder() {
        let home = temp_home("migrate");
        let legacy = legacy_config_dir_for_home(&home);
        std::fs::create_dir_all(legacy.join("prompts")).unwrap();
        std::fs::write(legacy.join("settings.json"), "{\"old\":true}").unwrap();
        std::fs::write(legacy.join("prompts").join("generic.txt"), "prompt").unwrap();

        let new_dir = migrate_legacy_config_for_home(&home);
        assert_eq!(new_dir, config_dir_for_home(&home));
        assert_eq!(
            std::fs::read_to_string(new_dir.join("settings.json")).unwrap(),
            "{\"old\":true}"
        );
        assert_eq!(
            std::fs::read_to_string(new_dir.join("prompts").join("generic.txt")).unwrap(),
            "prompt"
        );
        assert!(!legacy.exists());
        assert!(!legacy.parent().unwrap().exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn migration_does_not_overwrite_existing_new_config() {
        let home = temp_home("merge");
        let legacy = legacy_config_dir_for_home(&home);
        let new_dir = config_dir_for_home(&home);
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::create_dir_all(&new_dir).unwrap();
        std::fs::write(legacy.join("settings.json"), "{\"old\":true}").unwrap();
        std::fs::write(legacy.join("saves.jsonl"), "legacy").unwrap();
        std::fs::write(new_dir.join("settings.json"), "{\"new\":true}").unwrap();

        migrate_legacy_config_for_home(&home);
        assert_eq!(
            std::fs::read_to_string(new_dir.join("settings.json")).unwrap(),
            "{\"new\":true}"
        );
        assert_eq!(
            std::fs::read_to_string(new_dir.join("saves.jsonl")).unwrap(),
            "legacy"
        );
        let _ = std::fs::remove_dir_all(&home);
    }
}
