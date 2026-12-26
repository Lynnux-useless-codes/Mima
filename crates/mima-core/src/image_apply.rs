//! Apply image-text translations by erasing the old glyphs and rendering the
//! translated text with the game's own font, then backing up the original
//! asset so the existing Undo/Restore flow can put it back byte-for-byte.

use crate::images::{self, ImageRecord};
use crate::ocr::{ImageTextAlign, ImageTextRegion};
use anyhow::{anyhow, Context, Result};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Cursor;
use std::path::{Component, Path};
use std::process::Command;
use crate::font::FontFace;
use skrifa::outline::OutlinePen;

include!("image_apply/01_imageapplyreport.rs");
include!("image_apply/02a_font_list.rs");
include!("image_apply/02_load_font_file.rs");
include!("image_apply/03_infer_style.rs");
include!("image_apply/04_transparent_ring_rgb.rs");
include!("image_apply/05_erase_opaque_items.rs");
include!("image_apply/06_fill_opaque_rect_gradient.rs");
include!("image_apply/07_wrap_text_lines_with.rs");
include!("image_apply/08_draw_text.rs");
include!("image_apply/09_tests.rs");
include!("image_apply/10_replace_image.rs");
include!("image_apply/10_replace_image_tests.rs");
