//! AI provider abstraction.
//!
//! Mima uses one active AI provider at a time (selected in Settings). All AI
//! features — translation, image OCR and save-field explanations — go through
//! [`ProviderHandler`]. Each backend implements the small [`ProviderBackend`]
//! trait; adding or removing a provider means adding/removing its backend
//! implementation and one entry in [`ProviderConfig::handler`], without
//! touching the translation, OCR, UI or MCP code.

use anyhow::{anyhow, bail, Result};
use base64::Engine as _;
use reqwest::blocking::{Client, RequestBuilder, Response};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Duration;

include!("provider/01_aiprovider.rs");
include!("provider/02_parse_reply_usage.rs");
include!("provider/03_ollamabackend.rs");
include!("provider/04_opencodebackend.rs");
include!("provider/05_opencodebackend.rs");
include!("provider/06_claude_model_supports_vision.rs");
include!("provider/07_show_supports_vision.rs");
include!("provider/08_tests.rs");
