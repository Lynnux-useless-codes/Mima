//! Save Editor field knowledge: persisted user notes + AI possible meanings
//! (`~/.config/Mima/saves.jsonl`) and the local Ollama helper that
//! proposes evidence-backed field meanings.

use crate::savefile::{load_save_path, save_entry_text, LoadedSave, SaveEntry, SaveKey, SaveKind};
use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

include!("save_knowledge/01_save_knowledge_version.rs");
include!("save_knowledge/02_facts_for_group.rs");
include!("save_knowledge/03_parse_item_meanings.rs");
include!("save_knowledge/04_tests.rs");
