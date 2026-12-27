//! Write translations back into an RPGM MV/MZ game, and restore the
//! originals afterwards.
//!
//! Applying is explicit: the cache always keeps the original `source` text,
//! and every data file touched by an apply is copied to a per-project backup
//! folder *before* it is rewritten. Undo copies those backups back, so the
//! game returns to its exact original text.

use crate::extract::name_pop_tags;
use crate::wrap::{ApplyOptions, MessageLayout};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

include!("apply/01_applyreport.rs");
include!("apply/02_applied_files.rs");
include!("apply/03_set_value.rs");
include!("apply/04_plan_wrap_inserts.rs");
include!("apply/05_set_dialogue.rs");

#[cfg(test)]
mod tests {
    include!("apply/tests/01_tests.rs");
    include!("apply/tests/02_apply_then_undo_restores_originals.rs");
    include!("apply/tests/03_multiple_wrapped_messages_shift_choices_once.rs");
    include!("apply/tests/04_undo_cleanup_tests.rs");
    include!("apply/tests/05_troops.rs");
}
