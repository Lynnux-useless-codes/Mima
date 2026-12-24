//! Background translation jobs started through MCP.
//!
//! Only one job runs at a time. The job translates with the project's saved
//! settings and glossary, writes `strings.jsonl` after every batch, and keeps
//! a snapshot readable through `translation_status`.

use crate::store;
use mima_core::model::{Origin, StringTable};
use mima_core::translate::{TranslateControl, TranslateItem, TranslateOptions};
use mima_core::{EngineId, GlossaryEntry, TranslationLock};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

include!("jobs/01_current.rs");
include!("jobs/02_run_job.rs");
