//! Easy Save 3 (`.es3`) save editing.
//!
//! Unity's Easy Save 3 plugin stores saves as compact JSON wrapped in an
//! optional GZip layer and an optional AES-128-CBC layer:
//!
//! ```text
//! file = IV[16] || AES-CBC(key, IV, PKCS7(plaintext))
//! key  = PBKDF2-HMAC-SHA1(password, salt = IV, 100 iterations, 16 bytes)
//! ```
//!
//! ES3 JSON wraps each top-level value in `{"__type": "...", "value": ...}` and
//! writes integer dictionary keys without quotes. Those bare keys are restored
//! when writing back so the game's ES3 reader keeps accepting the file.

use crate::savefile::{LoadedSave, SaveFormat, SaveStyle};
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use serde_json::Value;
use std::collections::HashSet;
use std::fmt;
use std::io::{Read, Write};
use std::num::NonZeroU32;
use ring::rand::SecureRandom;

include!("es3_save/01_aes128cbcenc.rs");
include!("es3_save/02_decode_file.rs");
include!("es3_save/03_tests.rs");
