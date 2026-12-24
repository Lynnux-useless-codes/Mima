//! MCP tool definitions and implementations.

use crate::store::{self, LoadedTable, DEFAULT_LIMIT, MAX_LIMIT};
use mima_core::model::{GameString, Origin, StringTable};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

// ─── Tool catalogue ──────────────────────────────────────────────────────

include!("tools/01_project_arg.rs");
include!("tools/02_definitions.rs");
include!("tools/03_call.rs");
include!("tools/04_script_cipher_label.rs");
include!("tools/05_create_project.rs");
include!("tools/06_translation_cancel.rs");
