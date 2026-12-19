//! .NET BinaryFormatter (NRBF) save editing for the Save Editor.
//!
//! Unity/Mono games such as GachaCummy store saves with
//! `System.Runtime.Serialization.Formatters.Binary.BinaryFormatter`.
//! This module parses the wire format into a typed object graph, exposes
//! scalar/enum/collection contents as JSON for editing, and writes a compatible
//! BinaryFormatter stream back.

use crate::savefile::{SaveFormat, SaveStyle, LoadedSave};
use serde_json::{Map, Number, Value};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::rc::Rc;

#[derive(Clone, PartialEq, Eq)]
pub struct NrbfSaveMeta {
    pub original_bytes: Vec<u8>,
}

impl fmt::Debug for NrbfSaveMeta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NrbfSaveMeta")
            .field("original_bytes", &self.original_bytes.len())
            .finish()
    }
}

// ── Primitive and metadata types ───────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
enum PrimValue {
    Boolean(bool),
    Byte(u8),
    Char(char),
    Decimal(String),
    Double(f64),
    Int16(i16),
    Int32(i32),
    Int64(i64),
    SByte(i8),
    Single(f32),
    TimeSpan(i64),
    DateTime(i64),
    UInt16(u16),
    UInt32(u32),
    UInt64(u64),
    Null,
    Str(String),
}

impl PrimValue {
    fn kind(&self) -> u8 {
        match self {
            PrimValue::Boolean(_) => 1,
            PrimValue::Byte(_) => 2,
            PrimValue::Char(_) => 3,
            PrimValue::Decimal(_) => 5,
            PrimValue::Double(_) => 6,
            PrimValue::Int16(_) => 7,
            PrimValue::Int32(_) => 8,
            PrimValue::Int64(_) => 9,
            PrimValue::SByte(_) => 10,
            PrimValue::Single(_) => 11,
            PrimValue::TimeSpan(_) => 12,
            PrimValue::DateTime(_) => 13,
            PrimValue::UInt16(_) => 14,
            PrimValue::UInt32(_) => 15,
            PrimValue::UInt64(_) => 16,
            PrimValue::Null => 17,
            PrimValue::Str(_) => 18,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum TypeInfo {
    None,
    Primitive(u8),
    Urt(String),
    User(String, i32),
}

#[derive(Clone, Debug)]
struct MemberType {
    binary_type: u8,
    info: TypeInfo,
}

#[derive(Debug)]
struct ClassMeta {
    name: String,
    member_names: Vec<String>,
    member_types: Vec<MemberType>,
    /// Assembly/library id written after type info for record 5 (0 = record 4).
    assem_id: i32,
}

#[derive(Clone, Debug)]
enum NrbfValue {
    Null,
    Prim(PrimValue),
    Boxed(u8, PrimValue),
    Str(String),
    Object(Rc<RefCell<NrbfObject>>),
    Array(Rc<RefCell<NrbfArray>>),
    Ref(i32),
}

#[derive(Debug)]
struct NrbfObject {
    id: i32,
    meta: Rc<ClassMeta>,
    values: Vec<NrbfValue>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArrayForm {
    SinglePrimitive,
    SingleObject,
    SingleString,
    General,
}

#[derive(Debug)]
struct NrbfArray {
    id: i32,
    form: ArrayForm,
    array_type: u8,
    rank: i32,
    lengths: Vec<i32>,
    lower_bounds: Vec<i32>,
    binary_type: u8,
    type_info: TypeInfo,
    items: Vec<NrbfValue>,
}

#[derive(Clone)]
enum NodeRef {
    Object(Rc<RefCell<NrbfObject>>),
    Array(Rc<RefCell<NrbfArray>>),
    Str(String),
}

#[derive(Clone)]
enum GraphNode {
    Object(Rc<RefCell<NrbfObject>>),
    Array(Rc<RefCell<NrbfArray>>),
}

struct NrbfGraph {
    root: GraphNode,
    libraries: Vec<(i32, String)>,
    max_id: i32,
}

fn obj_ptr(rc: &Rc<RefCell<NrbfObject>>) -> usize {
    Rc::as_ptr(rc) as usize
}
fn arr_ptr(rc: &Rc<RefCell<NrbfArray>>) -> usize {
    Rc::as_ptr(rc) as usize
}
fn meta_ptr(rc: &Rc<ClassMeta>) -> usize {
    Rc::as_ptr(rc) as usize
}

// ── Reader ──────────────────────────────────────────────────────────────────

enum Record {
    Header,
    Library,
    End,
    NullRun(usize),
    Value(NrbfValue),
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn byte(&mut self) -> Result<u8, String> {
        let b = *self
            .data
            .get(self.pos)
            .ok_or_else(|| "truncated .NET save stream".to_string())?;
        self.pos += 1;
        Ok(b)
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.pos.checked_add(n).map(|e| e > self.data.len()).unwrap_or(true) {
            return Err("truncated .NET save stream".into());
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn i16(&mut self) -> Result<i16, String> {
        let b = self.take(2)?;
        Ok(i16::from_le_bytes([b[0], b[1]]))
    }
    fn u16(&mut self) -> Result<u16, String> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn i32(&mut self) -> Result<i32, String> {
        let b = self.take(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn u32(&mut self) -> Result<u32, String> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn i64(&mut self) -> Result<i64, String> {
        let b = self.take(8)?;
        Ok(i64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
    fn u64(&mut self) -> Result<u64, String> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn len7(&mut self) -> Result<usize, String> {
        let mut value = 0usize;
        let mut shift = 0u32;
        loop {
            let b = self.byte()?;
            if shift >= 35 && (b & 0x7f) != 0 {
                return Err("invalid .NET string length".into());
            }
            value |= ((b & 0x7f) as usize) << shift;
            if b & 0x80 == 0 {
                break;
            }
            shift += 7;
        }
        Ok(value)
    }
    fn lps(&mut self) -> Result<String, String> {
        let n = self.len7()?;
        let bytes = self.take(n)?;
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }
    fn char_utf8(&mut self) -> Result<char, String> {
        let first = self.byte()?;
        let extra = if first < 0x80 {
            0
        } else if first & 0xe0 == 0xc0 {
            1
        } else if first & 0xf0 == 0xe0 {
            2
        } else if first & 0xf8 == 0xf0 {
            3
        } else {
            return Err("invalid UTF-8 character in .NET save".into());
        };
        let mut bytes = vec![first];
        bytes.extend_from_slice(self.take(extra)?);
        let s = std::str::from_utf8(&bytes).map_err(|_| "invalid UTF-8 char".to_string())?;
        s.chars().next().ok_or_else(|| "empty UTF-8 char".to_string())
    }
    fn prim(&mut self, pt: u8) -> Result<PrimValue, String> {
        Ok(match pt {
            1 => PrimValue::Boolean(self.byte()? != 0),
            2 => PrimValue::Byte(self.byte()?),
            3 => PrimValue::Char(self.char_utf8()?),
            5 => PrimValue::Decimal(self.lps()?),
            6 => PrimValue::Double(self.f64()?),
            7 => PrimValue::Int16(self.i16()?),
            8 => PrimValue::Int32(self.i32()?),
            9 => PrimValue::Int64(self.i64()?),
            10 => PrimValue::SByte(self.byte()? as i8),
            11 => PrimValue::Single(self.f32()?),
            12 => PrimValue::TimeSpan(self.i64()?),
            13 => PrimValue::DateTime(self.i64()?),
            14 => PrimValue::UInt16(self.u16()?),
            15 => PrimValue::UInt32(self.u32()?),
            16 => PrimValue::UInt64(self.u64()?),
            17 => PrimValue::Null,
            18 => PrimValue::Str(self.lps()?),
            other => return Err(format!("unsupported .NET primitive type {other}")),
        })
    }
    fn type_info(&mut self, binary_type: u8) -> Result<TypeInfo, String> {
        Ok(match binary_type {
            0 | 7 => TypeInfo::Primitive(self.byte()?),
            3 => TypeInfo::Urt(self.lps()?),
            4 => {
                let name = self.lps()?;
                let assem = self.i32()?;
                TypeInfo::User(name, assem)
            }
            1 | 2 | 5 | 6 => TypeInfo::None,
            other => return Err(format!("unsupported .NET binary type {other}")),
        })
    }
}

struct Parser<'a> {
    r: Reader<'a>,
    libraries: Vec<(i32, String)>,
    nodes: HashMap<i32, NodeRef>,
    class_anchors: HashMap<i32, Rc<ClassMeta>>,
    max_id: i32,
    root_id: Option<i32>,
    header_seen: bool,
    end_seen: bool,
}

impl<'a> Parser<'a> {
    fn note_id(&mut self, id: i32) {
        if id > self.max_id {
            self.max_id = id;
        }
    }

    fn read_member_value(&mut self, mt: &MemberType) -> Result<NrbfValue, String> {
        if mt.binary_type == 0 {
            let TypeInfo::Primitive(kind) = mt.info else {
                return Err("primitive .NET member has no primitive type info".into());
            };
            return Ok(NrbfValue::Prim(self.r.prim(kind)?));
        }
        match self.read_record()? {
            Record::Value(v) => Ok(v),
            Record::NullRun(1) => Ok(NrbfValue::Null),
            _ => Err("unexpected .NET record while reading object member".into()),
        }
    }

    fn read_array_items(&mut self, total: usize) -> Result<Vec<NrbfValue>, String> {
        let mut items = Vec::with_capacity(total.min(1_000_000));
        let mut remaining = total;
        while remaining > 0 {
            match self.read_record()? {
                Record::Value(v) => {
                    items.push(v);
                    remaining -= 1;
                }
                Record::NullRun(n) => {
                    if n == 0 || n > remaining {
                        return Err("invalid .NET null array run".into());
                    }
                    for _ in 0..n {
                        items.push(NrbfValue::Null);
                    }
                    remaining -= n;
                }
                _ => return Err("unexpected .NET record in array".into()),
            }
        }
        Ok(items)
    }

    fn new_object(
        &mut self,
        id: i32,
        meta: Rc<ClassMeta>,
    ) -> Result<Rc<RefCell<NrbfObject>>, String> {
        self.note_id(id);
        let rc = Rc::new(RefCell::new(NrbfObject {
            id,
            meta: meta.clone(),
            values: Vec::new(),
        }));
        self.nodes.insert(id, NodeRef::Object(rc.clone()));
        let mut values = Vec::with_capacity(meta.member_types.len());
        for mt in &meta.member_types {
            values.push(self.read_member_value(mt)?);
        }
        rc.borrow_mut().values = values;
        Ok(rc)
    }

    fn read_array_record(&mut self) -> Result<NrbfValue, String> {
        // record type byte already consumed
        let id = self.r.i32()?;
        self.note_id(id);
        let atype = self.r.byte()?;
        let rank = self.r.i32()?;
        if !(0..=64).contains(&rank) {
            return Err("invalid .NET array rank".into());
        }
        let rank_usize = rank as usize;
        let mut lengths = Vec::with_capacity(rank_usize);
        for _ in 0..rank_usize {
            let n = self.r.i32()?;
            if n < 0 {
                return Err("negative .NET array length".into());
            }
            lengths.push(n);
        }
        let mut lower_bounds = Vec::new();
        if matches!(atype, 3 | 4 | 5) {
            for _ in 0..rank_usize {
                lower_bounds.push(self.r.i32()?);
            }
        }
        let binary_type = self.r.byte()?;
        let info = self.r.type_info(binary_type)?;
        let mut total = 1usize;
        for &n in &lengths {
            total = total
                .checked_mul(n as usize)
                .ok_or_else(|| "oversized .NET array".to_string())?;
        }
        if total > 10_000_000 {
            return Err("oversized .NET array".into());
        }
        let items = if matches!(binary_type, 0 | 7) {
            let TypeInfo::Primitive(kind) = info.clone() else {
                return Err("primitive .NET array has no element type".into());
            };
            let mut v = Vec::with_capacity(total);
            for _ in 0..total {
                v.push(NrbfValue::Prim(self.r.prim(kind)?));
            }
            v
        } else {
            self.read_array_items(total)?
        };
        let rc = Rc::new(RefCell::new(NrbfArray {
            id,
            form: ArrayForm::General,
            array_type: atype,
            rank,
            lengths,
            lower_bounds,
            binary_type,
            type_info: info,
            items,
        }));
        self.nodes.insert(id, NodeRef::Array(rc.clone()));
        Ok(NrbfValue::Array(rc))
    }

    fn read_record(&mut self) -> Result<Record, String> {
        let rt = self.r.byte()?;
        match rt {
            0 => {
                let root_id = self.r.i32()?;
                let _header_id = self.r.i32()?;
                let major = self.r.i32()?;
                let _minor = self.r.i32()?;
                if major > 1 {
                    return Err(format!("unsupported .NET BinaryFormatter version {major}"));
                }
                self.root_id = Some(root_id);
                self.header_seen = true;
                Ok(Record::Header)
            }
            12 => {
                let id = self.r.i32()?;
                let name = self.r.lps()?;
                self.libraries.push((id, name));
                Ok(Record::Library)
            }
            11 => {
                self.end_seen = true;
                Ok(Record::End)
            }
            13 => Ok(Record::NullRun(self.r.byte()? as usize)),
            14 => {
                let n = self.r.i32()?;
                if n < 0 {
                    return Err("negative .NET null count".into());
                }
                Ok(Record::NullRun(n as usize))
            }
            10 => Ok(Record::Value(NrbfValue::Null)),
            9 => Ok(Record::Value(NrbfValue::Ref(self.r.i32()?))),
            6 => {
                let id = self.r.i32()?;
                self.note_id(id);
                let s = self.r.lps()?;
                self.nodes.insert(id, NodeRef::Str(s.clone()));
                Ok(Record::Value(NrbfValue::Str(s)))
            }
            8 => {
                let kind = self.r.byte()?;
                let p = self.r.prim(kind)?;
                Ok(Record::Value(NrbfValue::Boxed(kind, p)))
            }
            4 | 5 => {
                let id = self.r.i32()?;
                self.note_id(id);
                let name = self.r.lps()?;
                let count = self.r.i32()?;
                if !(0..=100_000).contains(&count) {
                    return Err("invalid .NET member count".into());
                }
                let count = count as usize;
                let mut member_names = Vec::with_capacity(count);
                for _ in 0..count {
                    member_names.push(self.r.lps()?);
                }
                let mut bts = Vec::with_capacity(count);
                for _ in 0..count {
                    bts.push(self.r.byte()?);
                }
                let mut member_types = Vec::with_capacity(count);
                for bt in bts {
                    let info = self.r.type_info(bt)?;
                    member_types.push(MemberType {
                        binary_type: bt,
                        info,
                    });
                }
                let assem_id = if rt == 5 { self.r.i32()? } else { 0 };
                let meta = Rc::new(ClassMeta {
                    name,
                    member_names,
                    member_types,
                    assem_id,
                });
                self.class_anchors.insert(id, meta.clone());
                let rc = self.new_object(id, meta)?;
                Ok(Record::Value(NrbfValue::Object(rc)))
            }
            1 => {
                let id = self.r.i32()?;
                let map_id = self.r.i32()?;
                let meta = self
                    .class_anchors
                    .get(&map_id)
                    .cloned()
                    .ok_or_else(|| format!("unknown .NET class metadata id {map_id}"))?;
                let rc = self.new_object(id, meta)?;
                Ok(Record::Value(NrbfValue::Object(rc)))
            }
            2 | 3 => Err("untyped .NET object maps are not supported".into()),
            7 => Ok(Record::Value(self.read_array_record()?)),
            15 => {
                let id = self.r.i32()?;
                self.note_id(id);
                let len = self.r.i32()?;
                if len < 0 {
                    return Err("negative .NET array length".into());
                }
                let kind = self.r.byte()?;
                let mut items = Vec::with_capacity(len as usize);
                for _ in 0..len {
                    items.push(NrbfValue::Prim(self.r.prim(kind)?));
                }
                let rc = Rc::new(RefCell::new(NrbfArray {
                    id,
                    form: ArrayForm::SinglePrimitive,
                    array_type: 0,
                    rank: 1,
                    lengths: vec![len],
                    lower_bounds: Vec::new(),
                    binary_type: 0,
                    type_info: TypeInfo::Primitive(kind),
                    items,
                }));
                self.nodes.insert(id, NodeRef::Array(rc.clone()));
                Ok(Record::Value(NrbfValue::Array(rc)))
            }
            16 | 17 => {
                let id = self.r.i32()?;
                self.note_id(id);
                let len = self.r.i32()?;
                if len < 0 {
                    return Err("negative .NET array length".into());
                }
                let items = self.read_array_items(len as usize)?;
                let (form, bt) = if rt == 16 {
                    (ArrayForm::SingleObject, 2)
                } else {
                    (ArrayForm::SingleString, 1)
                };
                let rc = Rc::new(RefCell::new(NrbfArray {
                    id,
                    form,
                    array_type: 0,
                    rank: 1,
                    lengths: vec![len],
                    lower_bounds: Vec::new(),
                    binary_type: bt,
                    type_info: TypeInfo::None,
                    items,
                }));
                self.nodes.insert(id, NodeRef::Array(rc.clone()));
                Ok(Record::Value(NrbfValue::Array(rc)))
            }
            other => Err(format!("unsupported .NET save record type {other}")),
        }
    }
}

fn resolve_ref_value(v: NrbfValue, nodes: &HashMap<i32, NodeRef>) -> Result<NrbfValue, String> {
    match v {
        NrbfValue::Ref(id) => match nodes.get(&id) {
            Some(NodeRef::Str(s)) => Ok(NrbfValue::Str(s.clone())),
            Some(NodeRef::Object(rc)) => Ok(NrbfValue::Object(rc.clone())),
            Some(NodeRef::Array(rc)) => Ok(NrbfValue::Array(rc.clone())),
            None => Err(format!("missing .NET object reference {id}")),
        },
        other => Ok(other),
    }
}

fn resolve_all_refs(nodes: &HashMap<i32, NodeRef>) -> Result<(), String> {
    let all: Vec<NodeRef> = nodes.values().cloned().collect();
    for node in all {
        match node {
            NodeRef::Object(rc) => {
                let vals = {
                    let mut b = rc.borrow_mut();
                    std::mem::take(&mut b.values)
                };
                let mut out = Vec::with_capacity(vals.len());
                for v in vals {
                    out.push(resolve_ref_value(v, nodes)?);
                }
                rc.borrow_mut().values = out;
            }
            NodeRef::Array(rc) => {
                let vals = {
                    let mut b = rc.borrow_mut();
                    std::mem::take(&mut b.items)
                };
                let mut out = Vec::with_capacity(vals.len());
                for v in vals {
                    out.push(resolve_ref_value(v, nodes)?);
                }
                rc.borrow_mut().items = out;
            }
            NodeRef::Str(_) => {}
        }
    }
    Ok(())
}

pub fn looks_like_nrbf_save(bytes: &[u8]) -> bool {
    bytes.len() >= 17
        && bytes[0] == 0
        && u32::from_le_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]) != 0
        && bytes[5..9] == [0xff, 0xff, 0xff, 0xff]
        && u32::from_le_bytes([bytes[9], bytes[10], bytes[11], bytes[12]]) == 1
        && u32::from_le_bytes([bytes[13], bytes[14], bytes[15], bytes[16]]) == 0
}

fn parse_nrbf(bytes: &[u8]) -> Result<NrbfGraph, String> {
    let mut p = Parser {
        r: Reader { data: bytes, pos: 0 },
        libraries: Vec::new(),
        nodes: HashMap::new(),
        class_anchors: HashMap::new(),
        max_id: 0,
        root_id: None,
        header_seen: false,
        end_seen: false,
    };
    while p.r.pos < bytes.len() {
        let rec = p.read_record()?;
        if matches!(rec, Record::End) {
            break;
        }
    }
    if !p.header_seen {
        return Err("missing .NET serialization header".into());
    }
    if !p.end_seen {
        return Err("missing .NET MessageEnd record".into());
    }
    if p.r.pos != bytes.len() {
        return Err("trailing bytes after .NET save stream".into());
    }
    let root_id = p.root_id.ok_or_else(|| "missing .NET root id".to_string())?;
    resolve_all_refs(&p.nodes)?;
    let root = match p.nodes.get(&root_id) {
        Some(NodeRef::Object(rc)) => GraphNode::Object(rc.clone()),
        Some(NodeRef::Array(rc)) => GraphNode::Array(rc.clone()),
        Some(NodeRef::Str(_)) => {
            return Err("root .NET save value is a string, not an object".into())
        }
        None => return Err("missing .NET save root object".into()),
    };
    Ok(NrbfGraph {
        root,
        libraries: p.libraries,
        max_id: p.max_id,
    })
}

// ── Writer ──────────────────────────────────────────────────────────────────

struct Writer {
    out: Vec<u8>,
    next_string_id: i32,
    class_ids: HashMap<usize, i32>,
    scheduled: HashSet<usize>,
    emitted: HashSet<usize>,
    queue: VecDeque<GraphNode>,
}

impl Writer {
    fn new(max_id: i32) -> Self {
        Self {
            out: Vec::new(),
            next_string_id: max_id.saturating_add(1).max(1),
            class_ids: HashMap::new(),
            scheduled: HashSet::new(),
            emitted: HashSet::new(),
            queue: VecDeque::new(),
        }
    }
    fn byte(&mut self, b: u8) {
        self.out.push(b);
    }
    fn i16(&mut self, v: i16) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }
    fn u16(&mut self, v: u16) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }
    fn i32(&mut self, v: i32) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }
    fn i64(&mut self, v: i64) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }
    fn f32(&mut self, v: f32) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }
    fn f64(&mut self, v: f64) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }
    fn lps(&mut self, s: &str) {
        let b = s.as_bytes();
        let mut len = b.len();
        loop {
            let mut byte = (len & 0x7f) as u8;
            len >>= 7;
            if len != 0 {
                byte |= 0x80;
            }
            self.out.push(byte);
            if len == 0 {
                break;
            }
        }
        self.out.extend_from_slice(b);
    }
    fn prim_raw(&mut self, p: &PrimValue) -> Result<(), String> {
        match p {
            PrimValue::Boolean(v) => self.byte(if *v { 1 } else { 0 }),
            PrimValue::Byte(v) => self.byte(*v),
            PrimValue::Char(c) => {
                let mut buf = [0u8; 4];
                let s = c.encode_utf8(&mut buf);
                self.out.extend_from_slice(s.as_bytes());
            }
            PrimValue::Decimal(s) => self.lps(s),
            PrimValue::Double(v) => self.f64(*v),
            PrimValue::Int16(v) => self.i16(*v),
            PrimValue::Int32(v) => self.i32(*v),
            PrimValue::Int64(v) => self.i64(*v),
            PrimValue::SByte(v) => self.byte(*v as u8),
            PrimValue::Single(v) => self.f32(*v),
            PrimValue::TimeSpan(v) | PrimValue::DateTime(v) => self.i64(*v),
            PrimValue::UInt16(v) => self.u16(*v),
            PrimValue::UInt32(v) => self.u32(*v),
            PrimValue::UInt64(v) => self.u64(*v),
            PrimValue::Null => {}
            PrimValue::Str(s) => self.lps(s),
        }
        Ok(())
    }
    fn type_info(&mut self, binary_type: u8, info: &TypeInfo) -> Result<(), String> {
        match binary_type {
            0 | 7 => match info {
                TypeInfo::Primitive(k) => self.byte(*k),
                _ => return Err("missing primitive type info".into()),
            },
            3 => match info {
                TypeInfo::Urt(name) => self.lps(name),
                _ => return Err("missing URT type info".into()),
            },
            4 => match info {
                TypeInfo::User(name, assem) => {
                    self.lps(name);
                    self.i32(*assem);
                }
                _ => return Err("missing user type info".into()),
            },
            1 | 2 | 5 | 6 => {}
            other => return Err(format!("unsupported .NET binary type {other}")),
        }
        Ok(())
    }
    fn write_fresh_string(&mut self, s: &str) {
        let id = self.next_string_id;
        self.next_string_id = self.next_string_id.saturating_add(1);
        self.byte(6);
        self.i32(id);
        self.lps(s);
    }
    fn write_member_ref(&mut self, id: i32) {
        self.byte(9);
        self.i32(id);
    }
    fn schedule(&mut self, node: GraphNode) {
        let ptr = match &node {
            GraphNode::Object(rc) => obj_ptr(rc),
            GraphNode::Array(rc) => arr_ptr(rc),
        };
        if self.emitted.contains(&ptr) || self.scheduled.contains(&ptr) {
            return;
        }
        self.scheduled.insert(ptr);
        self.queue.push_back(node);
    }
    fn write_dynamic_value(&mut self, v: &NrbfValue) -> Result<(), String> {
        match v {
            NrbfValue::Null => self.byte(10),
            NrbfValue::Str(s) => self.write_fresh_string(s),
            NrbfValue::Prim(p) => {
                // Boxed primitive appearing in an Object-typed location.
                self.byte(8);
                self.byte(p.kind());
                self.prim_raw(p)?;
            }
            NrbfValue::Boxed(kind, p) => {
                self.byte(8);
                self.byte(*kind);
                self.prim_raw(p)?;
            }
            NrbfValue::Object(rc) => {
                let (id, ptr) = {
                    let b = rc.borrow();
                    (b.id, obj_ptr(rc))
                };
                if id < 0 {
                    if !self.emitted.contains(&ptr) {
                        self.emitted.insert(ptr);
                        self.write_object_def(rc)?;
                    } else {
                        self.write_member_ref(id);
                    }
                } else {
                    self.write_member_ref(id);
                    self.schedule(GraphNode::Object(rc.clone()));
                }
            }
            NrbfValue::Array(rc) => {
                let (id, ptr) = {
                    let b = rc.borrow();
                    (b.id, arr_ptr(rc))
                };
                if id < 0 {
                    if !self.emitted.contains(&ptr) {
                        self.emitted.insert(ptr);
                        self.write_array_def(rc)?;
                    } else {
                        self.write_member_ref(id);
                    }
                } else {
                    self.write_member_ref(id);
                    self.schedule(GraphNode::Array(rc.clone()));
                }
            }
            NrbfValue::Ref(id) => return Err(format!("unresolved .NET reference {id}")),
        }
        Ok(())
    }
    fn write_member_value(&mut self, mt: &MemberType, v: &NrbfValue) -> Result<(), String> {
        if matches!(v, NrbfValue::Null) {
            if mt.binary_type == 0 {
                return Err("null value for primitive .NET member".into());
            }
            self.byte(10);
            return Ok(());
        }
        if mt.binary_type == 0 {
            if let NrbfValue::Prim(p) = v {
                self.prim_raw(p)?;
                return Ok(());
            }
            return Err("expected .NET primitive member value".into());
        }
        if mt.binary_type == 1 {
            if let NrbfValue::Str(s) = v {
                self.write_fresh_string(s);
                return Ok(());
            }
            // A few fields declared as string may still carry null/reference boxes.
            return self.write_dynamic_value(v);
        }
        self.write_dynamic_value(v)
    }
    fn write_class_header(&mut self, id: i32, meta: &Rc<ClassMeta>) -> Result<(), String> {
        let key = meta_ptr(meta);
        if let Some(&anchor) = self.class_ids.get(&key) {
            self.byte(1);
            self.i32(id);
            self.i32(anchor);
        } else {
            let record_type = if meta.assem_id > 0 { 5 } else { 4 };
            self.byte(record_type);
            self.i32(id);
            self.lps(&meta.name);
            self.i32(meta.member_names.len() as i32);
            for name in &meta.member_names {
                self.lps(name);
            }
            for mt in &meta.member_types {
                self.byte(mt.binary_type);
            }
            for mt in &meta.member_types {
                self.type_info(mt.binary_type, &mt.info)?;
            }
            if record_type == 5 {
                self.i32(meta.assem_id);
            }
            self.class_ids.insert(key, id);
        }
        Ok(())
    }
    fn write_object_def(&mut self, rc: &Rc<RefCell<NrbfObject>>) -> Result<(), String> {
        let (id, meta, values) = {
            let b = rc.borrow();
            (b.id, b.meta.clone(), b.values.clone())
        };
        self.write_class_header(id, &meta)?;
        for (mt, v) in meta.member_types.iter().zip(values.iter()) {
            self.write_member_value(mt, v)?;
        }
        Ok(())
    }
    fn write_array_def(&mut self, rc: &Rc<RefCell<NrbfArray>>) -> Result<(), String> {
        let (id, form, array_type, rank, lengths, lower_bounds, binary_type, info, items) = {
            let b = rc.borrow();
            (
                b.id,
                b.form,
                b.array_type,
                b.rank,
                b.lengths.clone(),
                b.lower_bounds.clone(),
                b.binary_type,
                b.type_info.clone(),
                b.items.clone(),
            )
        };
        match form {
            ArrayForm::SinglePrimitive => {
                self.byte(15);
                self.i32(id);
                self.i32(items.len() as i32);
                let kind = match info {
                    TypeInfo::Primitive(k) => k,
                    _ => return Err("primitive array is missing element type".into()),
                };
                self.byte(kind);
                for item in &items {
                    match item {
                        NrbfValue::Prim(p) => self.prim_raw(p)?,
                        _ => return Err("non-primitive item in primitive .NET array".into()),
                    }
                }
            }
            ArrayForm::SingleObject | ArrayForm::SingleString => {
                self.byte(if form == ArrayForm::SingleObject { 16 } else { 17 });
                self.i32(id);
                self.i32(items.len() as i32);
                for item in &items {
                    match (form, item) {
                        (ArrayForm::SingleString, NrbfValue::Str(s)) => {
                            self.write_fresh_string(s)
                        }
                        (_, NrbfValue::Null) => self.byte(10),
                        _ => self.write_dynamic_value(item)?,
                    }
                }
            }
            ArrayForm::General => {
                self.byte(7);
                self.i32(id);
                self.byte(array_type);
                self.i32(rank);
                let lengths = if rank == 1 {
                    vec![items.len() as i32]
                } else {
                    lengths
                };
                for len in &lengths {
                    self.i32(*len);
                }
                if matches!(array_type, 3 | 4 | 5) {
                    for lb in &lower_bounds {
                        self.i32(*lb);
                    }
                }
                self.byte(binary_type);
                self.type_info(binary_type, &info)?;
                if matches!(binary_type, 0 | 7) {
                    for item in &items {
                        match item {
                            NrbfValue::Prim(p) => self.prim_raw(p)?,
                            _ => return Err("non-primitive item in primitive .NET array".into()),
                        }
                    }
                } else {
                    for item in &items {
                        if matches!(item, NrbfValue::Null) {
                            self.byte(10);
                        } else {
                            self.write_dynamic_value(item)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

fn encode_nrbf(graph: &NrbfGraph) -> Result<Vec<u8>, String> {
    let mut w = Writer::new(graph.max_id);
    // SerializedStreamHeader
    w.byte(0);
    let root_id = match &graph.root {
        GraphNode::Object(rc) => rc.borrow().id,
        GraphNode::Array(rc) => rc.borrow().id,
    };
    w.i32(root_id);
    w.i32(-1);
    w.i32(1);
    w.i32(0);
    for (id, name) in &graph.libraries {
        w.byte(12);
        w.i32(*id);
        w.lps(name);
    }
    match &graph.root {
        GraphNode::Object(rc) => {
            let ptr = obj_ptr(rc);
            w.emitted.insert(ptr);
            w.write_object_def(rc)?;
        }
        GraphNode::Array(rc) => {
            let ptr = arr_ptr(rc);
            w.emitted.insert(ptr);
            w.write_array_def(rc)?;
        }
    }
    while let Some(node) = w.queue.pop_front() {
        let ptr = match &node {
            GraphNode::Object(rc) => obj_ptr(rc),
            GraphNode::Array(rc) => arr_ptr(rc),
        };
        if w.emitted.contains(&ptr) {
            continue;
        }
        w.emitted.insert(ptr);
        match node {
            GraphNode::Object(rc) => w.write_object_def(&rc)?,
            GraphNode::Array(rc) => w.write_array_def(&rc)?,
        }
    }
    w.byte(11);
    Ok(w.out)
}

// ── JSON conversion and synchronization ────────────────────────────────────

const TAG_OBJ: u8 = 1;
const TAG_ARRAY: u8 = 2;

fn is_list_meta(meta: &ClassMeta) -> bool {
    meta.name.starts_with("System.Collections.Generic.List`1")
}

fn is_enum_obj(obj: &NrbfObject) -> bool {
    obj.meta.member_names.len() == 1
        && obj.meta.member_names[0] == "value__"
        && obj.values.len() == 1
}

fn member_index(meta: &ClassMeta, name: &str) -> Option<usize> {
    meta.member_names.iter().position(|n| n == name)
}

fn prim_to_i64(p: &PrimValue) -> Option<i64> {
    match p {
        PrimValue::Byte(v) => Some(*v as i64),
        PrimValue::Int16(v) => Some(*v as i64),
        PrimValue::Int32(v) => Some(*v as i64),
        PrimValue::Int64(v) => Some(*v),
        PrimValue::SByte(v) => Some(*v as i64),
        PrimValue::UInt16(v) => Some(*v as i64),
        PrimValue::UInt32(v) => Some(*v as i64),
        PrimValue::UInt64(v) => i64::try_from(*v).ok(),
        _ => None,
    }
}

fn prim_to_json(p: &PrimValue) -> Value {
    match p {
        PrimValue::Boolean(b) => Value::Bool(*b),
        PrimValue::Byte(v) => Value::from(*v),
        PrimValue::Char(c) => Value::String(c.to_string()),
        PrimValue::Decimal(s) | PrimValue::Str(s) => Value::String(s.clone()),
        PrimValue::Double(f) => Number::from_f64(*f)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        PrimValue::Int16(v) => Value::from(*v),
        PrimValue::Int32(v) => Value::from(*v),
        PrimValue::Int64(v) => Value::from(*v),
        PrimValue::SByte(v) => Value::from(*v),
        PrimValue::Single(f) => Number::from_f64(*f as f64)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        PrimValue::TimeSpan(v) | PrimValue::DateTime(v) => Value::from(*v),
        PrimValue::UInt16(v) => Value::from(*v),
        PrimValue::UInt32(v) => Value::from(*v),
        PrimValue::UInt64(v) => Value::from(*v),
        PrimValue::Null => Value::Null,
    }
}

fn value_to_json(v: &NrbfValue, visiting: &mut HashSet<(u8, usize)>) -> Result<Value, String> {
    match v {
        NrbfValue::Null | NrbfValue::Ref(_) => Ok(Value::Null),
        NrbfValue::Prim(p) => Ok(prim_to_json(p)),
        NrbfValue::Boxed(_, p) => Ok(prim_to_json(p)),
        NrbfValue::Str(s) => Ok(Value::String(s.clone())),
        NrbfValue::Object(rc) => object_to_json(rc, visiting),
        NrbfValue::Array(rc) => array_to_json(rc, usize::MAX, visiting),
    }
}

fn array_to_json(
    rc: &Rc<RefCell<NrbfArray>>,
    limit: usize,
    visiting: &mut HashSet<(u8, usize)>,
) -> Result<Value, String> {
    let key = (TAG_ARRAY, arr_ptr(rc));
    if !visiting.insert(key) {
        return Ok(Value::Null);
    }
    let items: Vec<NrbfValue> = {
        let b = rc.borrow();
        b.items.iter().take(limit).cloned().collect()
    };
    let mut out = Vec::with_capacity(items.len());
    for item in &items {
        out.push(value_to_json(item, visiting)?);
    }
    visiting.remove(&key);
    Ok(Value::Array(out))
}

fn object_to_json(
    rc: &Rc<RefCell<NrbfObject>>,
    visiting: &mut HashSet<(u8, usize)>,
) -> Result<Value, String> {
    let key = (TAG_OBJ, obj_ptr(rc));
    if !visiting.insert(key) {
        return Ok(Value::Null);
    }
    let obj = rc.borrow();
    if is_list_meta(&obj.meta) {
        let items_i = member_index(&obj.meta, "_items");
        let size_i = member_index(&obj.meta, "_size");
        if let (Some(ii), Some(si)) = (items_i, size_i) {
            if let (Some(NrbfValue::Array(arr)), Some(NrbfValue::Prim(p))) =
                (obj.values.get(ii), obj.values.get(si))
            {
                if let Some(n) = prim_to_i64(p) {
                    if n < 0 {
                        drop(obj);
                        visiting.remove(&key);
                        return Err("negative .NET List size".into());
                    }
                    let arr_len = arr.borrow().items.len();
                    if n as usize > arr_len {
                        drop(obj);
                        visiting.remove(&key);
                        return Err("invalid .NET List size larger than backing array".into());
                    }
                    let arr = arr.clone();
                    drop(obj);
                    let out = array_to_json(&arr, n as usize, visiting)?;
                    visiting.remove(&key);
                    return Ok(out);
                }
            }
        }
    }
    if is_enum_obj(&obj) {
        let out = match obj.values.first() {
            Some(NrbfValue::Prim(p)) | Some(NrbfValue::Boxed(_, p)) => prim_to_json(p),
            Some(v) => value_to_json(v, visiting)?,
            None => Value::Null,
        };
        drop(obj);
        visiting.remove(&key);
        return Ok(out);
    }
    let mut map = Map::new();
    for (i, name) in obj.meta.member_names.iter().enumerate() {
        if let Some(v) = obj.values.get(i) {
            let jv = value_to_json(v, visiting)?;
            map.insert(name.clone(), jv);
        }
    }
    drop(obj);
    visiting.remove(&key);
    Ok(Value::Object(map))
}

fn graph_to_json(graph: &NrbfGraph) -> Result<Value, String> {
    let mut visiting = HashSet::new();
    match &graph.root {
        GraphNode::Object(rc) => object_to_json(rc, &mut visiting),
        GraphNode::Array(rc) => array_to_json(rc, usize::MAX, &mut visiting),
    }
}

fn value_u64(v: &Value, field: &str) -> Result<u64, String> {
    let Value::Number(n) = v else {
        return Err(format!("{field} must be an integer"));
    };
    n.as_u64()
        .or_else(|| n.as_i64().and_then(|i| if i >= 0 { Some(i as u64) } else { None }))
        .ok_or_else(|| format!("{field} must be a non-negative integer"))
}

fn value_i64(v: &Value, field: &str) -> Result<i64, String> {
    let Value::Number(n) = v else {
        return Err(format!("{field} must be an integer"));
    };
    n.as_i64()
        .or_else(|| n.as_u64().and_then(|u| i64::try_from(u).ok()))
        .ok_or_else(|| format!("{field} is out of range"))
}

fn value_f64(v: &Value, field: &str) -> Result<f64, String> {
    let Value::Number(n) = v else {
        return Err(format!("{field} must be a number"));
    };
    n.as_f64()
        .filter(|f| f.is_finite())
        .ok_or_else(|| format!("{field} must be a finite number"))
}

fn prim_from_json(kind: u8, v: &Value, field: &str) -> Result<PrimValue, String> {
    let out = match kind {
        1 => PrimValue::Boolean(match v {
            Value::Bool(b) => *b,
            _ => return Err(format!("{field} must be a boolean")),
        }),
        2 => PrimValue::Byte(
            u8::try_from(value_u64(v, field)?)
                .map_err(|_| format!("{field} is out of range for Byte"))?,
        ),
        3 => {
            let Value::String(s) = v else {
                return Err(format!("{field} must be a character"));
            };
            let mut chars = s.chars();
            let Some(c) = chars.next() else {
                return Err(format!("{field} must be a single character"));
            };
            if chars.next().is_some() || c as u32 > 0xffff || (0xd800..=0xdfff).contains(&(c as u32)) {
                return Err(format!("{field} must be a single UTF-16 character"));
            }
            PrimValue::Char(c)
        }
        5 => {
            let Value::String(s) = v else {
                return Err(format!("{field} must be a decimal string"));
            };
            PrimValue::Decimal(s.clone())
        }
        6 => PrimValue::Double(value_f64(v, field)?),
        7 => PrimValue::Int16(
            i16::try_from(value_i64(v, field)?)
                .map_err(|_| format!("{field} is out of range for Int16"))?,
        ),
        8 => PrimValue::Int32(
            i32::try_from(value_i64(v, field)?)
                .map_err(|_| format!("{field} is out of range for Int32"))?,
        ),
        9 => PrimValue::Int64(value_i64(v, field)?),
        10 => PrimValue::SByte(
            i8::try_from(value_i64(v, field)?)
                .map_err(|_| format!("{field} is out of range for SByte"))?,
        ),
        11 => PrimValue::Single(value_f64(v, field)? as f32),
        12 => PrimValue::TimeSpan(value_i64(v, field)?),
        13 => PrimValue::DateTime(value_i64(v, field)?),
        14 => PrimValue::UInt16(
            u16::try_from(value_u64(v, field)?)
                .map_err(|_| format!("{field} is out of range for UInt16"))?,
        ),
        15 => PrimValue::UInt32(
            u32::try_from(value_u64(v, field)?)
                .map_err(|_| format!("{field} is out of range for UInt32"))?,
        ),
        16 => PrimValue::UInt64(value_u64(v, field)?),
        17 => PrimValue::Null,
        18 => {
            let Value::String(s) = v else {
                return Err(format!("{field} must be a string"));
            };
            PrimValue::Str(s.clone())
        }
        other => return Err(format!("unsupported .NET primitive type {other}")),
    };
    Ok(out)
}

fn update_primitive(p: &mut PrimValue, new: &Value, field: &str) -> Result<(), String> {
    *p = prim_from_json(p.kind(), new, field)?;
    Ok(())
}

fn make_new_element(arr: &NrbfArray, value: &Value, field: &str) -> Result<NrbfValue, String> {
    if value.is_null() {
        return Ok(NrbfValue::Null);
    }
    match arr.binary_type {
        0 | 7 => {
            let TypeInfo::Primitive(kind) = arr.type_info else {
                return Err(format!("{field}: array has no primitive element type"));
            };
            Ok(NrbfValue::Prim(prim_from_json(kind, value, field)?))
        }
        1 => match value {
            Value::String(s) => Ok(NrbfValue::Str(s.clone())),
            _ => Err(format!("{field}: expected string array item")),
        },
        2 | 3 | 4 | 5 | 6 => {
            Err("Adding object/array items to .NET collections is not supported yet".into())
        }
        other => Err(format!("unsupported .NET array element type {other}")),
    }
}

fn make_member_value(
    mt: &MemberType,
    value: &Value,
    field: &str,
) -> Result<NrbfValue, String> {
    if value.is_null() {
        return Ok(NrbfValue::Null);
    }
    match mt.binary_type {
        0 => {
            let TypeInfo::Primitive(kind) = mt.info else {
                return Err(format!("{field}: primitive .NET field has no type info"));
            };
            Ok(NrbfValue::Prim(prim_from_json(kind, value, field)?))
        }
        1 => match value {
            Value::String(s) => Ok(NrbfValue::Str(s.clone())),
            _ => Err(format!("{field} must be a string")),
        },
        _ => Err(format!(
            "{field}: setting this null .NET field to a non-null value is not supported"
        )),
    }
}

fn sync_value(
    slot: &mut NrbfValue,
    new: &Value,
    old: &Value,
    field: &str,
) -> Result<(), String> {
    if new == old {
        return Ok(());
    }
    if new.is_null() && !matches!(slot, NrbfValue::Null) {
        return Ok(());
    }
    match slot {
        NrbfValue::Null => Ok(()),
        NrbfValue::Prim(p) => update_primitive(p, new, field),
        NrbfValue::Boxed(_, p) => update_primitive(p, new, field),
        NrbfValue::Str(s) => match new {
            Value::String(ns) => {
                *s = ns.clone();
                Ok(())
            }
            _ => Err(format!("{field} must be a string")),
        },
        NrbfValue::Ref(id) => Err(format!("unresolved .NET reference {id}")),
        NrbfValue::Object(rc) => {
            let rc = rc.clone();
            let (list, enm) = {
                let b = rc.borrow();
                (is_list_meta(&b.meta), is_enum_obj(&b))
            };
            if list {
                sync_list(&rc, new, old, field)
            } else if enm {
                let mut vals = {
                    let mut b = rc.borrow_mut();
                    std::mem::take(&mut b.values)
                };
                let mut slot = vals
                    .first()
                    .cloned()
                    .ok_or_else(|| format!("{field}: invalid enum object"))?;
                let res = sync_value(&mut slot, new, old, field);
                if !vals.is_empty() {
                    vals[0] = slot;
                }
                rc.borrow_mut().values = vals;
                res
            } else {
                sync_object(&rc, new, old, field)
            }
        }
        NrbfValue::Array(rc) => {
            let rc = rc.clone();
            sync_array(&rc, new, old, field)
        }
    }
}

fn sync_object(
    rc: &Rc<RefCell<NrbfObject>>,
    new: &Value,
    old: &Value,
    field: &str,
) -> Result<(), String> {
    let new_map = new
        .as_object()
        .ok_or_else(|| format!("{field}: expected object for .NET type"))?;
    let old_map = old.as_object();
    let (meta, mut values) = {
        let mut b = rc.borrow_mut();
        (b.meta.clone(), std::mem::take(&mut b.values))
    };
    // Reject adding/removing members on fixed .NET object classes.
    for k in new_map.keys() {
        if member_index(&meta, k).is_none() {
            rc.borrow_mut().values = values;
            return Err(format!(
                "Adding field {:?} to .NET type {} is not supported",
                k, meta.name
            ));
        }
    }
    for (i, name) in meta.member_names.iter().enumerate() {
        let new_m = new_map.get(name);
        let old_m = old_map.and_then(|m| m.get(name));
        let (Some(nv), Some(ov)) = (new_m, old_m) else {
            continue;
        };
        if nv == ov {
            continue;
        }
        if i >= values.len() {
            rc.borrow_mut().values = values;
            return Err(format!(
                "{field}.{name}: member missing from .NET object graph"
            ));
        }
        let mut slot = std::mem::replace(&mut values[i], NrbfValue::Null);
        let res = if matches!(slot, NrbfValue::Null) && !nv.is_null() {
            match meta.member_types.get(i) {
                Some(mt) => match make_member_value(mt, nv, &format!("{field}.{name}")) {
                    Ok(v) => {
                        slot = v;
                        Ok(())
                    }
                    Err(e) => Err(e),
                },
                None => Err(format!("{field}.{name}: .NET member type missing")),
            }
        } else {
            sync_value(&mut slot, nv, ov, &format!("{field}.{name}"))
        };
        values[i] = slot;
        if let Err(e) = res {
            rc.borrow_mut().values = values;
            return Err(e);
        }
    }
    rc.borrow_mut().values = values;
    Ok(())
}

fn sync_list(
    rc: &Rc<RefCell<NrbfObject>>,
    new: &Value,
    old: &Value,
    field: &str,
) -> Result<(), String> {
    let new_arr = new
        .as_array()
        .ok_or_else(|| format!("{field}: expected array for .NET List"))?;
    let old_arr = old
        .as_array()
        .ok_or_else(|| format!("{field}: old .NET List value is not an array"))?;
    if new_arr.len() < old_arr.len() {
        return Err(format!("{field}: removing .NET list items is not supported"));
    }
    let (items_rc, size_idx) = {
        let obj = rc.borrow();
        let items_idx = member_index(&obj.meta, "_items")
            .ok_or_else(|| format!("{field}: .NET List has no _items"))?;
        let size_idx = member_index(&obj.meta, "_size")
            .ok_or_else(|| format!("{field}: .NET List has no _size"))?;
        let items_rc = match obj.values.get(items_idx) {
            Some(NrbfValue::Array(a)) => a.clone(),
            _ => return Err(format!("{field}: .NET List _items is not an array")),
        };
        (items_rc, size_idx)
    };
    let mut items = items_rc.borrow().items.clone();
    let elem_info = {
        let a = items_rc.borrow();
        (a.binary_type, a.type_info.clone())
    };
    let elem_type_arr = NrbfArray {
        id: 0,
        form: ArrayForm::General,
        array_type: 0,
        rank: 1,
        lengths: vec![],
        lower_bounds: vec![],
        binary_type: elem_info.0,
        type_info: elem_info.1,
        items: Vec::new(),
    };
    for i in 0..old_arr.len() {
        if new_arr[i] == old_arr[i] {
            continue;
        }
        if i >= items.len() {
            return Err(format!("{field}[{i}]: .NET list item missing"));
        }
        let mut slot = std::mem::replace(&mut items[i], NrbfValue::Null);
        let res = if matches!(slot, NrbfValue::Null) && !new_arr[i].is_null() {
            match make_new_element(&elem_type_arr, &new_arr[i], &format!("{field}[{i}]")) {
                Ok(v) => {
                    slot = v;
                    Ok(())
                }
                Err(e) => Err(e),
            }
        } else {
            sync_value(&mut slot, &new_arr[i], &old_arr[i], &format!("{field}[{i}]"))
        };
        items[i] = slot;
        res?;
    }
    if new_arr.len() > old_arr.len() {
        for i in old_arr.len()..new_arr.len() {
            let item = make_new_element(&elem_type_arr, &new_arr[i], &format!("{field}[{i}]"))?;
            if i < items.len() {
                items[i] = item;
            } else {
                items.push(item);
            }
        }
    }
    {
        let mut a = items_rc.borrow_mut();
        let old_capacity = a.items.len();
        a.items = items;
        if a.items.len() != old_capacity {
            let len = a.items.len() as i32;
            if a.rank == 1 {
                if let Some(first) = a.lengths.first_mut() {
                    *first = len;
                }
            }
        }
    }
    let mut obj = rc.borrow_mut();
    if size_idx >= obj.values.len() {
        return Err(format!("{field}: .NET List size field missing"));
    }
    if let NrbfValue::Prim(p) = obj.values.get_mut(size_idx).unwrap() {
        update_primitive(p, &Value::from(new_arr.len() as i64), &format!("{field}._size"))?;
    }
    Ok(())
}

fn sync_array(
    rc: &Rc<RefCell<NrbfArray>>,
    new: &Value,
    old: &Value,
    field: &str,
) -> Result<(), String> {
    let new_arr = new
        .as_array()
        .ok_or_else(|| format!("{field}: expected array for .NET array"))?;
    let old_arr = old
        .as_array()
        .ok_or_else(|| format!("{field}: old .NET array is not an array"))?;
    if new_arr.len() < old_arr.len() {
        return Err(format!("{field}: removing .NET array items is not supported"));
    }
    let (mut items, shape) = {
        let mut b = rc.borrow_mut();
        (std::mem::take(&mut b.items), (
            b.binary_type,
            b.type_info.clone(),
            b.rank,
        ))
    };
    let arr_meta = NrbfArray {
        id: 0,
        form: ArrayForm::General,
        array_type: 0,
        rank: 1,
        lengths: vec![],
        lower_bounds: vec![],
        binary_type: shape.0,
        type_info: shape.1.clone(),
        items: Vec::new(),
    };
    for i in 0..old_arr.len() {
        if new_arr[i] == old_arr[i] {
            continue;
        }
        if i >= items.len() {
            rc.borrow_mut().items = items;
            return Err(format!("{field}[{i}]: .NET array item missing"));
        }
        let mut slot = std::mem::replace(&mut items[i], NrbfValue::Null);
        let res = if matches!(slot, NrbfValue::Null) && !new_arr[i].is_null() {
            match make_new_element(&arr_meta, &new_arr[i], &format!("{field}[{i}]")) {
                Ok(v) => {
                    slot = v;
                    Ok(())
                }
                Err(e) => Err(e),
            }
        } else {
            sync_value(&mut slot, &new_arr[i], &old_arr[i], &format!("{field}[{i}]"))
        };
        items[i] = slot;
        if let Err(e) = res {
            rc.borrow_mut().items = items;
            return Err(e);
        }
    }
    if new_arr.len() > old_arr.len() {
        for i in old_arr.len()..new_arr.len() {
            let item = match make_new_element(&arr_meta, &new_arr[i], &format!("{field}[{i}]")) {
                Ok(v) => v,
                Err(e) => {
                    rc.borrow_mut().items = items;
                    return Err(e);
                }
            };
            items.push(item);
        }
    }
    let mut b = rc.borrow_mut();
    let old_len = b.items.len();
    b.items = items;
    if shape.2 == 1 && b.items.len() != old_len {
        let len = b.items.len() as i32;
        if let Some(first) = b.lengths.first_mut() {
            *first = len;
        } else {
            b.lengths = vec![len];
        }
    }
    Ok(())
}

fn sync_graph(graph: &mut NrbfGraph, old_root: &Value, new_root: &Value) -> Result<(), String> {
    match &graph.root {
        GraphNode::Object(rc) => {
            let mut slot = NrbfValue::Object(rc.clone());
            sync_value(&mut slot, new_root, old_root, "$")?;
        }
        GraphNode::Array(rc) => {
            let mut slot = NrbfValue::Array(rc.clone());
            sync_value(&mut slot, new_root, old_root, "$")?;
        }
    }
    Ok(())
}

// ── Public load/serialize ──────────────────────────────────────────────────

pub fn load_save(bytes: &[u8]) -> Result<LoadedSave, String> {
    let graph = parse_nrbf(bytes)?;
    let root = graph_to_json(&graph)?;
    let entries = crate::savefile::flatten_save(&root);
    Ok(LoadedSave {
        root,
        entries,
        style: SaveStyle {
            indent: None,
            trailing_newline: false,
            crlf: false,
            bom: false,
        },
        format: SaveFormat::DotNet(NrbfSaveMeta {
            original_bytes: bytes.to_vec(),
        }),
    })
}

pub fn serialize(meta: &NrbfSaveMeta, new_root: &Value) -> Result<Vec<u8>, String> {
    let mut graph = parse_nrbf(&meta.original_bytes)?;
    let old_root = graph_to_json(&graph)?;
    if &old_root == new_root {
        return Ok(meta.original_bytes.clone());
    }
    sync_graph(&mut graph, &old_root, new_root)?;
    encode_nrbf(&graph)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAG_FIXTURE: &[u8] = include_bytes!("../tests/fixtures/nrbf_bag.bin");

    fn gacha_dir() -> std::path::PathBuf {
        std::path::PathBuf::from(
            "/home/lynnux/Games/umu/xlibrary/drive_c/users/lynnux/AppData/LocalLow/CummyStudio/GachaCummy/Tokii",
        )
    }

    #[test]
    fn nrbf_net_fixture_parses_primitives_and_preserves_roundtrip() {
        let bytes = BAG_FIXTURE.to_vec();
        assert!(looks_like_nrbf_save(&bytes));
        let loaded = crate::savefile::load_save_bytes(&bytes).unwrap();
        assert!(matches!(loaded.format, crate::savefile::SaveFormat::DotNet(_)));
        let r = &loaded.root;
        assert_eq!(r["b"], true);
        assert_eq!(r["by"], 7);
        assert_eq!(r["c"], "é");
        assert_eq!(r["dec"], "12.345");
        assert_eq!(r["d"], 1.25);
        assert_eq!(r["i16"], -123);
        assert_eq!(r["i32"], 123456);
        assert_eq!(r["i64"], -9876543210i64);
        assert_eq!(r["sb"], -5);
        assert_eq!(r["f"], 2.5);
        assert_eq!(r["ts"], 123456789);
        assert_eq!(r["dt"], 5249686018427387904i64);
        assert_eq!(r["u16"], 65000);
        assert_eq!(r["u32"], 4000000000u64);
        assert_eq!(r["u64"], 1234567890123u64);
        assert_eq!(r["s"], "héllo");
        assert!(r["nullable"].is_null());
        assert_eq!(r["nullable2"], 42);
        assert_eq!(r["ints"], serde_json::json!([1, 2, 3]));
        assert_eq!(r["strs"], serde_json::json!(["a", null, "c"]));
        assert_eq!(r["list"], serde_json::json!([5, 6, 7]));
        assert_eq!(r["slist"], serde_json::json!(["x", "y"]));
        assert!(r["child"].is_null());
        assert_eq!(r["color"], 7);
        assert_eq!(r["boxedInt"], 99);
        assert_eq!(r["sharedA"], r["sharedB"]);

        let entries = &loaded.entries;
        assert!(entries.iter().any(|e| e.display == "u64" && e.kind == crate::savefile::SaveKind::Int));
        assert!(entries.iter().any(|e| e.display == "f" && e.kind == crate::savefile::SaveKind::Float));
        assert!(entries.iter().any(|e| e.display == "s" && e.kind == crate::savefile::SaveKind::Str));

        let same = crate::savefile::serialize_loaded_save(&loaded.root, &loaded.style, &loaded.format)
            .unwrap();
        assert_eq!(same, bytes);
        // Direct .NET stream round-trip is byte-exact too.
        let meta = NrbfSaveMeta {
            original_bytes: bytes,
        };
        assert_eq!(serialize(&meta, &loaded.root).unwrap(), same);
    }

    #[test]
    fn nrbf_net_fixture_edit_roundtrip_preserves_types_and_aliases() {
        let bytes = BAG_FIXTURE.to_vec();
        let loaded = load_save(&bytes).unwrap();
        let mut root = loaded.root.clone();
        root["b"] = Value::Bool(false);
        root["by"] = Value::from(9);
        root["c"] = Value::String("z".into());
        root["dec"] = Value::String("99.5".into());
        root["d"] = Value::from(3.5);
        root["i16"] = Value::from(-5);
        root["i32"] = Value::from(55);
        root["i64"] = Value::from(-5000000000i64);
        root["sb"] = Value::from(-9);
        root["f"] = Value::from(1.5);
        root["ts"] = Value::from(777);
        root["dt"] = Value::from(888);
        root["u16"] = Value::from(65535);
        root["u32"] = Value::from(4294967295u64);
        root["u64"] = Value::from(18446744073709551615u64);
        root["s"] = Value::String("wörld".into());
        root["nullable2"] = Value::from(43);
        root["ints"][1] = Value::from(22);
        // Replacing a null array element with a real value.
        root["strs"][1] = Value::String("b".into());
        root["list"][0] = Value::from(50);
        root["list"].as_array_mut().unwrap().push(Value::from(8));
        root["slist"][1] = Value::String("Y".into());
        root["slist"].as_array_mut().unwrap().push(Value::String("z".into()));
        root["color"] = Value::from(1);
        root["boxedInt"] = Value::from(100);
        // sharedA and sharedB are the same object; editing one path updates both.
        root["sharedA"]["value"] = Value::from(77);

        let meta = NrbfSaveMeta {
            original_bytes: bytes,
        };
        let out = serialize(&meta, &root).unwrap();
        assert!(looks_like_nrbf_save(&out));
        let back = load_save(&out).unwrap();
        let r = &back.root;
        assert_eq!(r["b"], false);
        assert_eq!(r["by"], 9);
        assert_eq!(r["c"], "z");
        assert_eq!(r["dec"], "99.5");
        assert_eq!(r["d"], 3.5);
        assert_eq!(r["i16"], -5);
        assert_eq!(r["i32"], 55);
        assert_eq!(r["i64"], -5000000000i64);
        assert_eq!(r["sb"], -9);
        assert_eq!(r["f"], 1.5);
        assert_eq!(r["ts"], 777);
        assert_eq!(r["dt"], 888);
        assert_eq!(r["u16"], 65535);
        assert_eq!(r["u32"], 4294967295u64);
        assert_eq!(r["u64"], 18446744073709551615u64);
        assert_eq!(r["s"], "wörld");
        assert!(r["nullable"].is_null());
        assert_eq!(r["nullable2"], 43);
        assert_eq!(r["ints"], serde_json::json!([1, 22, 3]));
        assert_eq!(r["strs"], serde_json::json!(["a", "b", "c"]));
        assert_eq!(r["list"], serde_json::json!([50, 6, 7, 8]));
        assert_eq!(r["slist"], serde_json::json!(["x", "Y", "z"]));
        assert_eq!(r["color"], 1);
        assert_eq!(r["boxedInt"], 100);
        assert_eq!(r["sharedA"]["value"], 77);
        assert_eq!(r["sharedB"]["value"], 77);
    }

    #[test]
    fn nrbf_rejects_invalid_and_unsupported_edits() {
        let bytes = BAG_FIXTURE.to_vec();
        let loaded = load_save(&bytes).unwrap();
        assert!(!looks_like_nrbf_save(b"{\"gold\":1}"));
        assert!(load_save(b"{\"gold\":1}").is_err());
        assert!(load_save(b"not a .NET save").is_err());

        let meta = NrbfSaveMeta {
            original_bytes: bytes.clone(),
        };
        // Unknown fields cannot be added to fixed .NET classes.
        let mut root = loaded.root.clone();
        root["newField"] = Value::from(1);
        let err = serialize(&meta, &root).unwrap_err();
        assert!(err.contains("newField"), "{err}");
        // Removing List elements is rejected.
        let mut root = loaded.root.clone();
        root["list"].as_array_mut().unwrap().pop();
        assert!(serialize(&meta, &root).is_err());
        // UInt64 overflow is rejected.
        let mut root = loaded.root.clone();
        root["u64"] = Value::from("bad");
        assert!(serialize(&meta, &root).is_err());
        // Invalid char rejected before touching bytes.
        let mut root = loaded.root.clone();
        root["c"] = Value::String("ab".into());
        assert!(serialize(&meta, &root).is_err());
        // Original bytes remain usable after failed serialize attempts.
        assert_eq!(serialize(&meta, &loaded.root).unwrap(), bytes);
    }

    #[test]
    fn real_gacha_files_load_and_roundtrip_byte_exact() {
        let Ok(rd) = std::fs::read_dir(gacha_dir()) else { return; };
        let mut seen = 0;
        for entry in rd.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("sav") {
                continue;
            }
            let bytes = std::fs::read(&path).unwrap();
            let loaded = crate::savefile::load_save_path(&path)
                .unwrap_or_else(|e| panic!("{:?}: {e}", path));
            assert!(matches!(loaded.format, crate::savefile::SaveFormat::DotNet(_)));
            assert!(loaded.entries.len() > 49_000);
            let out =
                crate::savefile::serialize_loaded_save(&loaded.root, &loaded.style, &loaded.format)
                    .unwrap();
            assert_eq!(out, bytes, "unedited roundtrip {:?}", path);
            seen += 1;
        }
        if seen > 0 {
            assert!(seen >= 10);
        }
    }

    #[test]
    fn real_gacha_edit_roundtrip_and_alias_preservation() {
        let path = gacha_dir().join("Autosave_0.sav");
        let Ok(original) = std::fs::read(&path) else { return; };
        let loaded = crate::savefile::load_save_path(&path).unwrap();
        assert!(matches!(loaded.format, crate::savefile::SaveFormat::DotNet(_)));
        assert!(loaded.entries.len() > 50_000);
        assert_eq!(loaded.root["gold"], 290);
        assert_eq!(loaded.root["player"]["day"], 32);
        assert_eq!(loaded.root["player"]["timeOfTheDay"], 0);

        let mut edited = loaded.root.clone();
        edited["gold"] = Value::from(987654);
        edited["player"]["day"] = Value::from(321);
        edited["player"]["timeOfTheDay"] = Value::from(1);
        edited["player"]["isAutoUniqueAction"] = Value::Bool(true);
        edited["items"][0]["rarity"] = Value::from(5);
        edited["items"][0]["increaseStats"]["pAttack"] = Value::from(456.75);
        edited["items"][0]["equipableItemData"]["name"] = Value::String("Edited Robes".into());
        edited["materials"][0]["count"] = Value::from(4321);
        // Tamamo is shared by characters[3] and partyCharacters[2].
        edited["characters"][3]["level"] = Value::from(77);
        edited["flags"][0] = Value::String("[editedFlag]".into());
        edited["flags"]
            .as_array_mut()
            .unwrap()
            .push(Value::String("[addedFlag]".into()));
        // List<int> item edit and append.
        edited["player"]["completedQuests"][0] = Value::from(4242);
        edited["player"]["favoriteMaterials"]
            .as_array_mut()
            .unwrap()
            .push(Value::from(9999));
        edited["partyPresets"][0]["partyName"] = Value::String("Edited Group".into());

        let bytes = crate::savefile::serialize_loaded_save(&edited, &loaded.style, &loaded.format)
            .unwrap();
        assert_ne!(bytes, original);
        assert!(looks_like_nrbf_save(&bytes));
        let reloaded = load_save(&bytes).unwrap();
        let r = &reloaded.root;
        assert_eq!(r["gold"], 987654);
        assert_eq!(r["player"]["day"], 321);
        assert_eq!(r["player"]["timeOfTheDay"], 1);
        assert_eq!(r["player"]["isAutoUniqueAction"], true);
        assert_eq!(r["items"][0]["rarity"], 5);
        assert_eq!(r["items"][0]["increaseStats"]["pAttack"], 456.75);
        assert_eq!(r["items"][0]["equipableItemData"]["name"], "Edited Robes");
        assert_eq!(r["materials"][0]["count"], 4321);
        assert_eq!(r["characters"][3]["level"], 77);
        assert_eq!(r["partyCharacters"][2]["level"], 77);
        assert_eq!(r["flags"][0], "[editedFlag]");
        assert_eq!(r["flags"].as_array().unwrap().len(), 60);
        assert_eq!(r["flags"][59], "[addedFlag]");
        assert_eq!(r["player"]["completedQuests"][0], 4242);
        assert_eq!(r["player"]["favoriteMaterials"].as_array().unwrap().len(), 2);
        assert_eq!(r["player"]["favoriteMaterials"][1], 9999);
        assert_eq!(r["partyPresets"][0]["partyName"], "Edited Group");
        // Unchanged fields and list capacities/nulls survive.
        assert_eq!(r["story"], Value::Null);
        assert_eq!(r["characters"][0]["_characterName"], "Tokii");
        assert_eq!(r["items"].as_array().unwrap().len(), 73);
        assert_eq!(r["partyPresets"].as_array().unwrap().len(), 5);

        // Editing through the public file API keeps a .bak and reloads.
        let dir = std::env::temp_dir().join(format!("mima-nrbf-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("Auto_test.sav");
        std::fs::write(&target, &original).unwrap();
        crate::savefile::write_loaded_save_file(
            &target,
            &edited,
            &loaded.style,
            &loaded.format,
        )
        .unwrap();
        assert_eq!(std::fs::read(dir.join("Auto_test.sav.bak")).unwrap(), original);
        let back = crate::savefile::load_save_path(&target).unwrap();
        assert_eq!(back.root["gold"], 987654);
        assert_eq!(back.root["partyCharacters"][2]["level"], 77);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
