// LSB command parser. Commands are parsed only to locate stable string slots
// and TpWord blocks; the original bytes are patched by byte range on apply.

#[derive(Clone, Debug)]
pub(crate) enum LmParam {
    Int(i32),
    Float,
    Flag,
    Var,
    Str,
}

#[derive(Clone, Debug)]
pub(crate) struct LmOpe {
    pub(crate) op_type: u8,
    pub(crate) func: Option<u8>,
    pub(crate) operands: Vec<LmParam>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct LmLiveParser {
    pub(crate) entries: Vec<LmOpe>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LmLitKind {
    Other,
    PrText,
    CalcChoice,
    CalcCrlfList,
    SetPropText,
}

#[derive(Clone, Debug)]
pub(crate) struct LmLitSlot {
    pub(crate) cmd_index: usize,
    pub(crate) slot_index: usize,
    pub(crate) prefix_start: usize,
    pub(crate) byte_end: usize,
    pub(crate) text: String,
    pub(crate) kind: LmLitKind,
}

#[derive(Clone, Debug)]
pub(crate) struct LmTpWordEntry {
    pub(crate) textins_index: usize,
    pub(crate) cmd_index: usize,
    pub(crate) offset: usize,
    pub(crate) len: usize,
    pub(crate) tp: LmTpWord,
}

pub(crate) struct ParsedLsb {
    pub(crate) tp_words: Vec<LmTpWordEntry>,
    pub(crate) lit_slots: Vec<LmLitSlot>,
}

struct LsbReader<'a> {
    data: &'a [u8],
    pos: usize,
    command_params: Vec<Vec<bool>>,
    version: u32,
}

impl<'a> LsbReader<'a> {
    fn bytes(&mut self, len: usize) -> Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or_else(|| anyhow!("LSB offset overflow"))?;
        if end > self.data.len() {
            bail!("truncated LSB at offset {}", self.pos);
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.bytes(1)?[0])
    }
    fn u32(&mut self) -> Result<u32> {
        let b = self.bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn i32(&mut self) -> Result<i32> {
        Ok(self.u32()? as i32)
    }
    fn pstring_raw(&mut self) -> Result<&'a [u8]> {
        let len = self.u32()? as usize;
        if len > 64 * 1024 * 1024 {
            bail!("LSB string too long ({len})");
        }
        self.bytes(len)
    }
    fn pstring(&mut self) -> Result<String> {
        Ok(decode_cp932(self.pstring_raw()?))
    }
    fn live_parser(&mut self, ctx: &mut CmdCtx) -> Result<LmLiveParser> {
        let entry_count = self.u32()? as usize;
        if entry_count > 100_000 {
            bail!("LSB expression too long");
        }
        let mut entries = Vec::with_capacity(entry_count);
        for _ in 0..entry_count {
            let op_type = self.u8()?;
            let _name = self.pstring()?;
            let count = self.u32()? as usize;
            if count > 100_000 {
                bail!("LSB expression has too many operands");
            }
            let func = if op_type == 0x0b { Some(self.u8()?) } else { None };
            let mut operands = Vec::with_capacity(count);
            for _ in 0..count {
                let param_type = self.u8()?;
                let param = match param_type {
                    0 => {
                        self.pstring()?;
                        LmParam::Var
                    }
                    1 => LmParam::Int(self.i32()?),
                    2 => {
                        self.bytes(10)?;
                        LmParam::Float
                    }
                    3 => {
                        self.u8()?;
                        LmParam::Flag
                    }
                    4 => {
                        let len_start = self.pos;
                        let len = self.u32()? as usize;
                        if len > 64 * 1024 * 1024 {
                            bail!("LSB literal too long");
                        }
                        let raw = self.bytes(len)?;
                        let text = decode_cp932(raw);
                        let slot_index = ctx.slots.len();
                        ctx.slots.push(LmLitSlot {
                            cmd_index: ctx.cmd_index,
                            slot_index,
                            prefix_start: len_start,
                            byte_end: self.pos,
                            text: text.clone(),
                            kind: LmLitKind::Other,
                        });
                        LmParam::Str
                    }
                    other => bail!("unknown LSB param type {other}"),
                };
                operands.push(param);
            }
            entries.push(LmOpe {
                op_type,
                func,
                operands,
            });
        }
        Ok(LmLiveParser { entries })
    }
    fn live_parser_array(&mut self, ctx: &mut CmdCtx) -> Result<()> {
        let count = self.u32()? as usize;
        if count > 100_000 {
            bail!("LSB array too long");
        }
        for _ in 0..count {
            self.live_parser(ctx)?;
        }
        Ok(())
    }
}

struct CmdCtx {
    cmd_index: usize,
    slots: Vec<LmLitSlot>,
}

impl CmdCtx {
    fn new(cmd_index: usize) -> Self {
        Self {
            cmd_index,
            slots: Vec::new(),
        }
    }
    fn mark_from(&mut self, start: usize, kind: LmLitKind) {
        for s in &mut self.slots[start..] {
            s.kind = kind;
        }
    }
}

pub(crate) fn parse_lsb(data: &[u8]) -> Result<ParsedLsb> {
    let mut r = LsbReader {
        data,
        pos: 0,
        command_params: Vec::new(),
        version: 0,
    };
    r.version = r.u32()?;
    if !(103..=117).contains(&r.version) {
        bail!("unsupported LSB version {}", r.version);
    }
    let _flags = r.u8()?;
    let command_count = r.u32()? as usize;
    let param_stream_size = r.u32()? as usize;
    if command_count > 256 || param_stream_size > 1024 {
        bail!("invalid LSB parameter table");
    }
    for _ in 0..command_count {
        let bytes = r.bytes(param_stream_size)?;
        let mut flags = Vec::with_capacity(param_stream_size * 8);
        for &b in bytes {
            for shift in 0..8 {
                flags.push((b >> shift) & 1 != 0);
            }
        }
        r.command_params.push(flags);
    }
    let num_commands = r.u32()? as usize;
    if num_commands > 5_000_000 {
        bail!("LSB has too many commands");
    }
    let mut parsed = ParsedLsb {
        tp_words: Vec::new(),
        lit_slots: Vec::new(),
    };
    let mut textins_index = 0usize;
    for cmd_index in 0..num_commands {
        parse_command(&mut r, cmd_index, &mut textins_index, &mut parsed)?;
    }
    if r.pos != data.len() {
        bail!("LSB has {} trailing bytes", data.len() - r.pos);
    }
    Ok(parsed)
}

