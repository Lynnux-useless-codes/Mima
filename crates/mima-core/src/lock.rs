//! One translation run per project at a time.
//!
//! The desktop app and the MCP server share a project cache, so they must not
//! translate the same project concurrently: both write the whole
//! `strings.jsonl` after each batch. A small lock file next to the cache is
//! enough; stale locks from a crashed process are reclaimed.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const STALE_AFTER: Duration = Duration::from_secs(12 * 60 * 60);

/// Lock file that sits next to `strings.jsonl`.
pub fn translation_lock_path(cache: &Path) -> PathBuf {
    cache.with_file_name("translation.lock")
}

/// True when the project's translation lock exists and its holder is alive.
/// A stale lock left behind by a crashed process is removed instead of being
/// reported as a running job.
pub fn translation_lock_active(cache: &Path) -> bool {
    let path = translation_lock_path(cache);
    if !path.exists() {
        return false;
    }
    if lock_is_stale(&path) {
        let _ = std::fs::remove_file(&path);
        return false;
    }
    true
}

/// Exclusive translation lock for one project cache.
pub struct TranslationLock {
    path: PathBuf,
}

impl TranslationLock {
    /// Acquire the lock for the project owning `cache`.
    pub fn acquire(cache: &Path) -> anyhow::Result<Self> {
        let path = translation_lock_path(cache);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        for attempt in 0..2 {
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(mut file) => {
                    let now = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    let _ = writeln!(file, "{} {}", std::process::id(), now);
                    return Ok(Self { path });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    if attempt == 0 && lock_is_stale(&path) {
                        let _ = std::fs::remove_file(&path);
                        continue;
                    }
                    let holder = std::fs::read_to_string(&path).unwrap_or_default();
                    anyhow::bail!(
                        "a translation is already running for this project ({}); \
                         wait for it to finish or cancel it",
                        holder.trim()
                    );
                }
                Err(e) => return Err(e.into()),
            }
        }

        anyhow::bail!("could not acquire the project translation lock")
    }
}

impl Drop for TranslationLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn lock_is_stale(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return true;
    };
    if let Ok(modified) = meta.modified() {
        if modified
            .elapsed()
            .map(|age| age > STALE_AFTER)
            .unwrap_or(false)
        {
            return true;
        }
    }

    let text = std::fs::read_to_string(path).unwrap_or_default();
    let pid = text
        .split_whitespace()
        .next()
        .and_then(|p| p.parse::<u32>().ok());
    match pid {
        // Linux lives here; the desktop app targets Linux.
        Some(pid) => !Path::new("/proc").join(pid.to_string()).exists(),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_dir() -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("mima-lock-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn lock_is_exclusive_and_released() {
        let dir = test_dir();
        let cache = dir.join("strings.jsonl");
        std::fs::write(&cache, b"").unwrap();

        let lock = TranslationLock::acquire(&cache).unwrap();
        assert!(TranslationLock::acquire(&cache).is_err());
        drop(lock);

        let lock = TranslationLock::acquire(&cache).unwrap();
        drop(lock);
        assert!(!translation_lock_path(&cache).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_lock_from_dead_process_is_reclaimed() {
        let dir = test_dir();
        let cache = dir.join("strings.jsonl");
        std::fs::write(&cache, b"").unwrap();
        std::fs::write(translation_lock_path(&cache), b"99999999 0\n").unwrap();

        let lock = TranslationLock::acquire(&cache).expect("stale lock should be reclaimed");
        drop(lock);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn active_lock_helper_ignores_stale_lock() {
        let dir = test_dir();
        let cache = dir.join("strings.jsonl");
        std::fs::write(&cache, b"").unwrap();
        assert!(!translation_lock_active(&cache));

        std::fs::write(translation_lock_path(&cache), b"99999999 0\n").unwrap();
        assert!(!translation_lock_active(&cache));
        assert!(!translation_lock_path(&cache).exists());

        std::fs::write(
            translation_lock_path(&cache),
            format!("{} 0\n", std::process::id()),
        )
        .unwrap();
        assert!(translation_lock_active(&cache));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
