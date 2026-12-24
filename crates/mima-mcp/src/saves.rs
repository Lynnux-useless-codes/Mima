//! MCP Save Editor tools: load one direct save file, inspect its editable
//! fields, stage value changes in memory, and write them back only after an
//! explicit confirmation. Every write keeps a `.bak` backup via
//! `mima_core::write_loaded_save_file`.

use mima_core::savefile::{
    LoadedSave, SaveEdit, SaveEntry, SaveFormat, SaveKey, SaveKind, load_save_path,
    save_entry_text, save_value_at, serialize_loaded_save, write_loaded_save_file,
};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::SystemTime;

include!("saves/01_default_limit.rs");
include!("saves/02_ensure_session.rs");
include!("saves/03_set_save_values.rs");
include!("saves/04_tests.rs");
