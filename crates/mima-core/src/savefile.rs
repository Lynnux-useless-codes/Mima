//! JSON save-file editing (Save Editor).
//!
//! Flattens a parsed JSON save into editable scalar leaves (bool / int /
//! float / string), applies edits back into the tree, and serializes with
//! the file's original formatting style: key order is preserved, compact
//! single-line files stay compact, pretty files keep their indent width
//! and trailing-newline convention.

use crate::es3_save::Es3SaveMeta;
use crate::ksd::{self, KiriKiriStyle};
use crate::nrbf::NrbfSaveMeta;
use crate::openbor_save::OpenBorSaveMeta;
use crate::renpy_save::RenPySaveMeta;
use crate::unreal_save::UnrealSaveMeta;
use serde::Serialize;
use serde_json::Value;
use std::path::Path;

include!("savefile/01_savekey.rs");
include!("savefile/02_detect_style.rs");
include!("savefile/03_tests.rs");
