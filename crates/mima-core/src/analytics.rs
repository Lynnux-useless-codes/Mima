//! Local-only usage analytics.
//!
//! Events are appended to `~/.config/Mima/analytics.jsonl` and never leave
//! the computer. Recording can be disabled from Settings → Storage; existing
//! history remains readable locally.

use crate::provider::UsageTokens;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

include!("analytics/01_demo_session.rs");
include!("analytics/02_month_short.rs");
