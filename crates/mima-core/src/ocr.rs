//! Detect and extract text baked into game images using the active
//! vision-capable AI provider.

use crate::images::ImageMaskRegion;
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;

include!("ocr/01_imagetextregion.rs");
include!("ocr/02_ocr_rect_all.rs");
include!("ocr/03_detect_text_lines.rs");
include!("ocr/04_bright_text_bbox.rs");
include!("ocr/05_parse_ocr_answer.rs");
include!("ocr/06_tests.rs");
