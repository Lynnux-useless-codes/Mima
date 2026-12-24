//! Built-in tiny RPG Maker MV demo game for `mima --demo`.
//!
//! Generates a self-contained game in a per-session temporary folder so a new
//! tester can try extraction, translation, image OCR and apply/undo without
//! owning a game or leaving demo files, caches, translations or project
//! entries behind after Mima closes.

use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

include!("demo/01_demo_image.rs");
include!("demo/02_demo_json_files.rs");
include!("demo/03_tests.rs");
