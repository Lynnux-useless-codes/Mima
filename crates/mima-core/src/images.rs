//! Image asset discovery and preview decoding for RPG Maker MV/MZ games.
//!
//! MV/MZ games can store images encrypted (`hasEncryptedImages`), where the
//! engine fetches `<name>.png_` and XOR-decrypts the first 16 bytes of the
//! body with `System.json`'s `encryptionKey`. The preview cache written here
//! is a normal PNG/JPEG/etc. under the OS temp folder, so the UI can display
//! it without touching the game files.

use anyhow::{anyhow, Context, Result};
use image::GenericImageView;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{BufRead, BufReader, BufWriter, Cursor, Write};
use std::path::{Path, PathBuf};
use tlg::{TlgReader, TlgType, TlgWriter};

include!("images/01_rpgmv_header.rs");
include!("images/02_load_image_preview.rs");
include!("images/03_jpeg_dimensions.rs");
