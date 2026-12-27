// Unreal Engine SaveGame container support (the EasyMultiSave / zlib-block
// layout used by games such as AV Director Life).
//
// The file is a sequence of 49-byte headers + zlib blocks. The decompressed
// stream holds two length words, a standard UE property-tag stream and a
// four-byte trailer. A sibling `Name.hash` is an HMAC-SHA256 of the file.

use serde_json::{Map, Number, Value};
use std::io::{Read as _, Write as _};

const BLOCK_MAGIC: u32 = 0x9E2A_83C1;
const BLOCK_MARKER: u32 = 0x2222_2222;
const BLOCK_HEADER_LEN: usize = 49;
/// Concatenation of the game's configured `+HashKeys=AVC` / `AVDirectorLife`.
const HASH_KEY: &[u8] = b"AVCAVDirectorLife";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnrealSaveMeta {
    pub block_marker: u32,
    pub block_size: u64,
    pub compression_flag: u8,
    pub root: Vec<UnrealProperty>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnrealProperty {
    pub name: String,
    pub type_name: String,
    pub index: i32,
    pub property_guid: Option<[u8; 16]>,
    pub kind: UnrealKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnrealKind {
    Bool,
    Int8,
    Int16,
    Int32,
    Int64,
    UInt8 { enum_name: String },
    UInt16,
    UInt32,
    UInt64,
    Float,
    Double,
    Str,
    Name,
    Enum { enum_name: String },
    Text { prefix: Vec<u8> },
    SoftObject { sub: String, extra: String },
    Struct {
        name: String,
        guid: [u8; 16],
        body: UnrealStructBody,
    },
    Array(UnrealArrayKind),
    Set { inner_type: String },
    Map {
        key_type: String,
        value_type: String,
        lead: [u8; 4],
    },
    Raw { bytes: Vec<u8> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnrealStructBody {
    Properties(Vec<UnrealProperty>),
    DateTime,
    GameplayTagContainer,
    Raw,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnrealArrayKind {
    Scalars {
        inner_type: String,
    },
    Structs {
        inner_type: String,
        sub_name: String,
        sub_index: i32,
        sub_property_guid: Option<[u8; 16]>,
        struct_name: String,
        struct_guid: [u8; 16],
        elements: Vec<Vec<UnrealProperty>>,
    },
    Raw {
        inner_type: String,
        bytes: Vec<u8>,
    },
}

#[derive(Clone, Debug)]
struct TagHeader {
    name: String,
    type_name: String,
    size: i32,
    index: i32,
    struct_name: Option<String>,
    struct_guid: Option<[u8; 16]>,
    bool_val: bool,
    enum_name: Option<String>,
    inner_type: Option<String>,
    map_value_type: Option<String>,
    property_guid: Option<[u8; 16]>,
    data_start: usize,
    data_end: usize,
}
