//! RPGM MV/MZ string extraction.
//! Walks data/*.json, pulls every translatable string with its key,
//! groups them by source file, computes keep-codes from control codes.

use crate::model::{GameString, StringTable, Origin};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

include!("extract/01_extractoptions.rs");
include!("extract/02_add_known_field_skips.rs");
include!("extract/03_collect_plugin_params.rs");
include!("extract/04_extract_troops.rs");
include!("extract/05_tests.rs");
include!("extract/06_originals.rs");
