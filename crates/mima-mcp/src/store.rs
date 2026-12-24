//! Read-only access to the state the Mima desktop app keeps on disk.
//!
//! Nothing in here writes to the config directory. Caches are keyed by the
//! strings file's size + mtime so repeated MCP calls are cheap while still
//! picking up edits the UI saves.

use mima_core::model::{GameString, Origin, StringTable};
use mima_core::provider::{AiProvider, ProviderConfig};
use mima_core::EngineId;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

include!("store/01_extracting.rs");
include!("store/02_start_extraction.rs");
include!("store/03_translate_settings.rs");
include!("store/04_glossary_summary.rs");
