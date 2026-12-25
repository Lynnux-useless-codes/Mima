// Compiled LiveNovel TpWord text bodies (styled glyphs and embedded events).

#[derive(Clone, Debug)]
pub(crate) struct LmDecorate {
    pub(crate) count: u32,
    pub(crate) unk2: u32,
    pub(crate) unk3: u32,
    pub(crate) unk4: u32,
    pub(crate) unk5: u8,
    pub(crate) unk6: u8,
    pub(crate) unk7: u32,
    pub(crate) unk8: Vec<u8>,
    pub(crate) ruby: Vec<u8>,
    pub(crate) unk10: u32,
    pub(crate) unk11: u32,
}

#[derive(Clone, Debug)]
pub(crate) struct LmCondition {
    pub(crate) count: u32,
    pub(crate) target: Vec<u8>,
}

#[derive(Clone, Debug)]
pub(crate) struct LmLink {
    pub(crate) count: u32,
    pub(crate) event: Vec<u8>,
    pub(crate) unk3: Vec<u8>,
}

#[derive(Clone, Debug)]
pub(crate) enum LmGlyphKind {
    Char {
        link_name: Option<Vec<u8>>,
        text_speed: u32,
        ch: u16,
        decorator: i32,
        link: Option<i32>,
    },
    Div {
        align: u8,
        padleft: Option<i32>,
        padright: Option<i32>,
        noheight: Option<u8>,
    },
    Return {
        break_type: u8,
    },
    Indent,
    Undent,
    Event {
        event: Vec<u8>,
    },
    Var {
        hist: bool,
        decorator: i32,
        unk3: u32,
        link_name: Option<Vec<u8>>,
        link: Option<i32>,
        var_name: Vec<u8>,
    },
    Img {
        link_name: Option<Vec<u8>>,
        text_speed: u32,
        src: Vec<u8>,
        align: u8,
        hoversrc: Option<Vec<u8>>,
        margins: Option<[i32; 4]>,
        downsrc: Option<Vec<u8>>,
        link: Option<i32>,
    },
}

#[derive(Clone, Debug)]
pub(crate) struct LmGlyph {
    pub(crate) condition: Option<i32>,
    pub(crate) kind: LmGlyphKind,
}

#[derive(Clone, Debug)]
pub(crate) struct LmTpWord {
    pub(crate) version: u32,
    pub(crate) decorators: Vec<LmDecorate>,
    pub(crate) conditions: Vec<LmCondition>,
    pub(crate) links: Vec<LmLink>,
    pub(crate) body: Vec<LmGlyph>,
}

struct TwReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> TwReader<'a> {
    fn bytes(&mut self, len: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(len).ok_or_else(|| anyhow!("TpWord overflow"))?;
        if end > self.data.len() {
            bail!("truncated TpWord at offset {}", self.pos);
        }
        let s = &self.data[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.bytes(1)?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        let b = self.bytes(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Result<u32> {
        let b = self.bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn i32(&mut self) -> Result<i32> {
        Ok(self.u32()? as i32)
    }
    fn pstring(&mut self) -> Result<Vec<u8>> {
        let len = self.u32()? as usize;
        if len > 64 * 1024 * 1024 {
            bail!("TpWord string too long");
        }
        Ok(self.bytes(len)?.to_vec())
    }
}

pub(crate) fn parse_tpword(data: &[u8]) -> Result<LmTpWord> {
    let mut r = TwReader { data, pos: 0 };
    if r.bytes(6)? != b"TpWord" {
        bail!("missing TpWord signature");
    }
    let ver_bytes = r.bytes(3)?;
    let ver_str = std::str::from_utf8(ver_bytes).context("bad TpWord version")?;
    let version: u32 = ver_str.parse().context("bad TpWord version")?;
    if version < 102 {
        bail!("unsupported TpWord version {version}");
    }
    let decorator_count = r.u32()? as usize;
    if decorator_count > 100_000 {
        bail!("too many TpWord decorators");
    }
    let mut decorators = Vec::with_capacity(decorator_count);
    for _ in 0..decorator_count {
        decorators.push(LmDecorate {
            count: r.u32()?,
            unk2: r.u32()?,
            unk3: r.u32()?,
            unk4: r.u32()?,
            unk5: r.u8()?,
            unk6: r.u8()?,
            unk7: if version < 100 { r.u8()? as u32 } else { r.u32()? },
            unk8: r.pstring()?,
            ruby: r.pstring()?,
            unk10: if version >= 100 { r.u32()? } else { 0 },
            unk11: if version >= 100 { r.u32()? } else { 0 },
        });
    }
    let mut conditions = Vec::new();
    if version >= 104 {
        let n = r.u32()? as usize;
        if n > 100_000 {
            bail!("too many TpWord conditions");
        }
        for _ in 0..n {
            conditions.push(LmCondition {
                count: r.u32()?,
                target: r.pstring()?,
            });
        }
    }
    let mut links = Vec::new();
    if version >= 105 {
        let n = r.u32()? as usize;
        if n > 100_000 {
            bail!("too many TpWord links");
        }
        for _ in 0..n {
            links.push(LmLink {
                count: r.u32()?,
                event: r.pstring()?,
                unk3: r.pstring()?,
            });
        }
    }
    let body_count = r.u32()? as usize;
    if body_count > 5_000_000 {
        bail!("too many TpWord glyphs");
    }
    let mut body = Vec::with_capacity(body_count);
    for _ in 0..body_count {
        let gtype = r.u8()?;
        let condition = if version >= 104 { Some(r.i32()?) } else { None };
        let kind = match gtype {
            1 => {
                let link_name = if version < 105 { Some(r.pstring()?) } else { None };
                let link = if version >= 105 { Some(r.i32()?) } else { None };
                let text_speed = r.u32()?;
                let ch = r.u16()?;
                let decorator = r.i32()?;
                LmGlyphKind::Char {
                    link_name,
                    text_speed,
                    ch,
                    decorator,
                    link,
                }
            }
            2 => {
                let align = r.u8()?;
                let (padleft, padright, noheight) = if version >= 105 {
                    (Some(r.i32()?), Some(r.i32()?), Some(r.u8()?))
                } else {
                    (None, None, None)
                };
                LmGlyphKind::Div {
                    align,
                    padleft,
                    padright,
                    noheight,
                }
            }
            3 => LmGlyphKind::Return {
                break_type: r.u8()?,
            },
            4 => LmGlyphKind::Indent,
            5 => LmGlyphKind::Undent,
            6 => LmGlyphKind::Event { event: r.pstring()? },
            7 | 10 => {
                let decorator = r.i32()?;
                let unk3 = if version > 100 { r.u32()? } else { 0 };
                let link_name = if version > 100 && version < 105 {
                    Some(r.pstring()?)
                } else {
                    None
                };
                let link = if version >= 105 { Some(r.i32()?) } else { None };
                let var_name = r.pstring()?;
                LmGlyphKind::Var {
                    hist: gtype == 10,
                    decorator,
                    unk3,
                    link_name,
                    link,
                    var_name,
                }
            }
            9 => {
                let link_name = if version < 105 { Some(r.pstring()?) } else { None };
                let link = if version >= 105 { Some(r.i32()?) } else { None };
                let text_speed = r.u32()?;
                let src = r.pstring()?;
                let align = r.u8()?;
                let hoversrc = if version >= 103 { Some(r.pstring()?) } else { None };
                let margins = if version >= 105 {
                    Some([r.i32()?, r.i32()?, r.i32()?, r.i32()?])
                } else {
                    None
                };
                let downsrc = if version >= 105 { Some(r.pstring()?) } else { None };
                LmGlyphKind::Img {
                    link_name,
                    text_speed,
                    src,
                    align,
                    hoversrc,
                    margins,
                    downsrc,
                    link,
                }
            }
            other => bail!("unsupported TpWord glyph type {other}"),
        };
        body.push(LmGlyph { condition, kind });
    }
    if r.pos != data.len() {
        bail!("TpWord has {} trailing bytes", data.len() - r.pos);
    }
    Ok(LmTpWord {
        version,
        decorators,
        conditions,
        links,
        body,
    })
}

