fn parse_command(
    r: &mut LsbReader<'_>,
    cmd_index: usize,
    textins_index: &mut usize,
    parsed: &mut ParsedLsb,
) -> Result<()> {
    let cmd_type = r.u8()?;
    if cmd_type as usize >= r.command_params.len() {
        bail!("unknown LSB command type {cmd_type}");
    }
    let _indent = r.u32()?;
    let _mute = r.u8()?;
    let _not_update = r.u8()?;
    let _line_no = r.u32()?;
    let mut ctx = CmdCtx::new(cmd_index);
    let version = r.version;

    if is_component_command(cmd_type) {
        let flags = r.command_params[cmd_type as usize].clone();
        for (type_index, enabled) in flags.iter().enumerate() {
            if !enabled {
                continue;
            }
            let start = ctx.slots.len();
            r.live_parser(&mut ctx)?;
            if type_index + 1 == 51 {
                ctx.mark_from(start, LmLitKind::PrText);
            }
        }
        if cmd_type == 59 || cmd_type == 60 {
            r.live_parser(&mut ctx)?;
            r.live_parser_array(&mut ctx)?;
        }
    } else {
        match cmd_type {
            0 | 1 | 6 | 19 | 26 | 28 | 32 | 55 | 39 => {
                r.live_parser(&mut ctx)?;
            }
            14 => {
                let start = ctx.slots.len();
                let lp = r.live_parser(&mut ctx)?;
                mark_calc_slots(&lp, &mut ctx, start);
            }
            2 | 22 | 45 | 46 | 47 | 61 | 62 | 63 => {}
            3 | 27 => {
                r.pstring()?;
            }
            4 => {
                r.pstring()?;
                r.u32()?;
                r.live_parser(&mut ctx)?;
            }
            5 => {
                r.pstring()?;
                r.u32()?;
                r.pstring()?;
                r.live_parser(&mut ctx)?;
                r.live_parser_array(&mut ctx)?;
            }
            7 => {
                r.live_parser(&mut ctx)?;
                r.live_parser(&mut ctx)?;
                if version > 0x6a {
                    r.live_parser(&mut ctx)?;
                }
            }
            8..=12 | 23..=25 | 30 | 36 | 37 | 42..=44 | 48..=54 | 56 | 59 | 60 => unreachable!(),
            13 => {
                for _ in 0..4 {
                    r.live_parser(&mut ctx)?;
                }
                r.live_parser_array(&mut ctx)?;
                r.live_parser(&mut ctx)?;
                for _ in 0..2 {
                    r.live_parser(&mut ctx)?;
                }
                if version > 0x64 {
                    r.live_parser(&mut ctx)?;
                }
                if version > 0x6a {
                    r.live_parser(&mut ctx)?;
                }
                if version > 0x74 {
                    r.live_parser(&mut ctx)?;
                }
            }
            15 => {
                r.pstring()?;
                r.u8()?;
                r.live_parser(&mut ctx)?;
                r.u8()?;
            }
            16 => {
                r.pstring()?;
            }
            17 => {
                r.live_parser(&mut ctx)?;
                r.live_parser(&mut ctx)?;
                r.pstring()?;
            }
            18 => {
                r.live_parser(&mut ctx)?;
                let objprop = r.live_parser(&mut ctx)?;
                let start = ctx.slots.len();
                r.live_parser(&mut ctx)?;
                if matches!(const_int(&objprop), Some(50) | Some(51)) {
                    ctx.mark_from(start, LmLitKind::SetPropText);
                }
            }
            20 => {
                let len = r.u32()? as usize;
                if len > 128 * 1024 * 1024 {
                    bail!("TpWord block too large");
                }
                let offset = r.pos;
                let raw = r.bytes(len)?;
                let tp = parse_tpword(raw)?;
                let idx = *textins_index;
                *textins_index += 1;
                parsed.tp_words.push(LmTpWordEntry {
                    textins_index: idx,
                    cmd_index,
                    offset,
                    len,
                    tp,
                });
                r.live_parser(&mut ctx)?;
                r.live_parser(&mut ctx)?;
                r.live_parser(&mut ctx)?;
                if version > 0x6a {
                    r.live_parser(&mut ctx)?;
                }
            }
            21 => {
                r.live_parser(&mut ctx)?;
                r.live_parser(&mut ctx)?;
                r.live_parser(&mut ctx)?;
                if version > 0x6a {
                    r.live_parser(&mut ctx)?;
                }
            }
            29 => {
                for _ in 0..4 {
                    r.live_parser(&mut ctx)?;
                }
                if version > 0x6e {
                    r.live_parser(&mut ctx)?;
                }
            }
            31 => {
                r.live_parser(&mut ctx)?;
                r.u32()?;
            }
            33 => {
                r.live_parser(&mut ctx)?;
                r.u32()?;
            }
            34 | 35 => {
                r.live_parser(&mut ctx)?;
                r.u32()?;
            }
            38 => {
                r.live_parser(&mut ctx)?;
                r.pstring()?;
                if version > 0x68 {
                    r.u32()?;
                }
                r.live_parser(&mut ctx)?;
            }
            40 | 41 => {
                r.pstring()?;
                r.u32()?;
                r.u8()?;
            }
            57 => {
                for _ in 0..6 {
                    r.live_parser(&mut ctx)?;
                }
                if version > 0x6b {
                    r.live_parser(&mut ctx)?;
                }
            }
            58 => {
                r.live_parser(&mut ctx)?;
                if version > 0x6e {
                    r.live_parser(&mut ctx)?;
                }
            }
            other => bail!("unsupported LSB command type {other}"),
        }
    }

    for slot in ctx.slots {
        if slot.kind != LmLitKind::Other {
            parsed.lit_slots.push(slot);
        }
    }
    Ok(())
}

fn is_component_command(t: u8) -> bool {
    matches!(
        t,
        8..=12
            | 23..=25
            | 30
            | 36
            | 37
            | 42..=44
            | 48..=54
            | 56
            | 59
            | 60
    )
}

fn const_int(lp: &LmLiveParser) -> Option<i32> {
    let last = lp.entries.last()?;
    if last.op_type != 0x01 {
        return None;
    }
    match last.operands.first()? {
        LmParam::Int(v) => Some(*v),
        _ => None,
    }
}

fn mark_calc_slots(lp: &LmLiveParser, ctx: &mut CmdCtx, start: usize) {
    let add_array = lp
        .entries
        .iter()
        .any(|e| e.op_type == 0x0b && e.func == Some(66));
    if add_array {
        ctx.mark_from(start, LmLitKind::CalcChoice);
    }
}
