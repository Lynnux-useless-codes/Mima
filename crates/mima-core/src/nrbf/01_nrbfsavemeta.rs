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

