//! The guard: mechanical validation and repair of model answers.
//!
//! Ported (and hardened) from think_off_proxy.py — every rule in here
//! was learned the hard way:
//!   - keep-codes must match the source counts exactly
//!   - no control codes may be added or dropped (tokenizer capped at
//!     1-2 letters so `\acYou` splits into code + word)
//!   - leading/trailing whitespace must survive
//!   - `\ac`/`\ar` glued to English text gets a separating space
//!   - `%1` placeholders must survive

use std::collections::HashMap;

include!("guard/01_guarded.rs");
include!("guard/02_enforce.rs");
include!("guard/03_colon_markup.rs");
