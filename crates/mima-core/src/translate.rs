//! Translation client: batches strings, sends them to the selected AI
//! provider (Ollama, OpenCode or Claude), parses the JSON answer, applies the guard,
//! stores results.

use crate::guard;
use serde_json::Value;
use std::time::Instant;

include!("translate/01_translateitem.rs");
include!("translate/02_provider_denial_reason.rs");
include!("translate/03_translate_batch.rs");
include!("translate/04_tests.rs");
include!("translate/05_artemis_prompt.rs");
include!("translate/05_image_prompt.rs");
include!("translate/06_pronoun_rules.rs");
include!("translate/07_context.rs");
include!("translate/08_review.rs");
include!("translate/09_review_tests.rs");
include!("translate/10_colon_markup.rs");
