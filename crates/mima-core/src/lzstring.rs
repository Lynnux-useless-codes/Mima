//! Minimal LZString port compatible with `lz-string.js`'s
//! `compressToBase64` / `decompressFromBase64`.
//!
//! RPG Maker MV uses those two functions to store save data
//! (`file1.rpgsave`, `global.rpgsave`, `config.rpgsave`). The format works on
//! JavaScript UTF-16 code units, so we operate on `u16` units rather than Rust
//! `char`s (important for non-BMP characters / surrogate pairs).

use std::collections::{HashMap, HashSet};

const KEY_STR: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/=";
const KEY_CHARS: &[u16] = &[
    b'A' as u16,
    b'B' as u16,
    b'C' as u16,
    b'D' as u16,
    b'E' as u16,
    b'F' as u16,
    b'G' as u16,
    b'H' as u16,
    b'I' as u16,
    b'J' as u16,
    b'K' as u16,
    b'L' as u16,
    b'M' as u16,
    b'N' as u16,
    b'O' as u16,
    b'P' as u16,
    b'Q' as u16,
    b'R' as u16,
    b'S' as u16,
    b'T' as u16,
    b'U' as u16,
    b'V' as u16,
    b'W' as u16,
    b'X' as u16,
    b'Y' as u16,
    b'Z' as u16,
    b'a' as u16,
    b'b' as u16,
    b'c' as u16,
    b'd' as u16,
    b'e' as u16,
    b'f' as u16,
    b'g' as u16,
    b'h' as u16,
    b'i' as u16,
    b'j' as u16,
    b'k' as u16,
    b'l' as u16,
    b'm' as u16,
    b'n' as u16,
    b'o' as u16,
    b'p' as u16,
    b'q' as u16,
    b'r' as u16,
    b's' as u16,
    b't' as u16,
    b'u' as u16,
    b'v' as u16,
    b'w' as u16,
    b'x' as u16,
    b'y' as u16,
    b'z' as u16,
    b'0' as u16,
    b'1' as u16,
    b'2' as u16,
    b'3' as u16,
    b'4' as u16,
    b'5' as u16,
    b'6' as u16,
    b'7' as u16,
    b'8' as u16,
    b'9' as u16,
    b'+' as u16,
    b'/' as u16,
    b'=' as u16,
];

struct BitWriter {
    output: Vec<u16>,
    h: u32,
    p: u32,
}

impl BitWriter {
    fn new() -> Self {
        Self {
            output: Vec::new(),
            h: 0,
            p: 0,
        }
    }

    fn push_bit(&mut self, bit: u32) {
        self.h = (self.h << 1) | (bit & 1);
        if self.p == 15 {
            self.p = 0;
            self.output.push(self.h as u16);
            self.h = 0;
        } else {
            self.p += 1;
        }
    }

    fn write_bits(&mut self, value: u32, num_bits: u32) {
        let mut n = value;
        for _ in 0..num_bits {
            self.push_bit(n & 1);
            n >>= 1;
        }
    }

    fn finish(mut self) -> Vec<u16> {
        loop {
            self.h <<= 1;
            if self.p == 15 {
                self.output.push(self.h as u16);
                break;
            } else {
                self.p += 1;
            }
        }
        self.output
    }
}

fn compress_units(input: &[u16]) -> Vec<u16> {
    let mut dictionary: HashMap<Vec<u16>, u32> = HashMap::new();
    let mut pending: HashSet<u16> = HashSet::new();
    let mut enlarge_in: u32 = 2;
    let mut dict_size: u32 = 3;
    let mut num_bits: u32 = 2;
    let mut writer = BitWriter::new();
    let mut w: Vec<u16> = Vec::new();

    for &c in input {
        let single = [c];
        if !dictionary.contains_key(&single[..]) {
            dictionary.insert(single.to_vec(), dict_size);
            dict_size += 1;
            pending.insert(c);
        }
        let mut wc = w.clone();
        wc.push(c);
        if dictionary.contains_key(wc.as_slice()) {
            w = wc;
        } else {
            if !w.is_empty() {
                if w.len() == 1 && pending.remove(&w[0]) {
                    let code = w[0] as u32;
                    if code < 256 {
                        writer.write_bits(0, num_bits);
                        writer.write_bits(code, 8);
                    } else {
                        writer.write_bits(1, num_bits);
                        writer.write_bits(code, 16);
                    }
                    enlarge_in -= 1;
                    if enlarge_in == 0 {
                        enlarge_in = 1 << num_bits;
                        num_bits += 1;
                    }
                } else if let Some(&code) = dictionary.get(w.as_slice()) {
                    writer.write_bits(code, num_bits);
                }
                enlarge_in -= 1;
                if enlarge_in == 0 {
                    enlarge_in = 1 << num_bits;
                    num_bits += 1;
                }
                dictionary.insert(wc, dict_size);
                dict_size += 1;
            }
            w = vec![c];
        }
    }
    if !w.is_empty() {
        if w.len() == 1 && pending.remove(&w[0]) {
            let code = w[0] as u32;
            if code < 256 {
                writer.write_bits(0, num_bits);
                writer.write_bits(code, 8);
            } else {
                writer.write_bits(1, num_bits);
                writer.write_bits(code, 16);
            }
            enlarge_in -= 1;
            if enlarge_in == 0 {
                enlarge_in = 1 << num_bits;
                num_bits += 1;
            }
        } else if let Some(&code) = dictionary.get(w.as_slice()) {
            writer.write_bits(code, num_bits);
        }
        enlarge_in -= 1;
        if enlarge_in == 0 {
            num_bits += 1;
        }
    }
    // The reference implementation writes the end marker (2) in numBits and
    // then flushes the current partial 15-bit chunk.
    writer.write_bits(2, num_bits);
    writer.finish()
}

fn encode_base64_units(units: &[u16]) -> String {
    let mut out = String::new();
    let mut f = 0usize;
    while f < units.len() * 2 {
        let n: u32;
        let r: Option<u32>;
        let i: Option<u32>;
        if f % 2 == 0 {
            let u = units[f / 2] as u32;
            n = u >> 8;
            r = Some(u & 255);
            i = units.get(f / 2 + 1).map(|x| (*x as u32) >> 8);
        } else {
            let u = units[(f - 1) / 2] as u32;
            n = u & 255;
            let next = units.get((f + 1) / 2).map(|x| *x as u32);
            r = next.map(|x| x >> 8);
            i = next.map(|x| x & 255);
        }
        f += 3;
        let s = n >> 2;
        let o = ((n & 3) << 4) | (r.unwrap_or(0) >> 4);
        let u = if r.is_none() {
            64
        } else {
            ((r.unwrap_or(0) & 15) << 2) | (i.unwrap_or(0) >> 6)
        };
        let a = if r.is_none() || i.is_none() {
            64
        } else {
            i.unwrap_or(0) & 63
        };
        out.push(KEY_CHARS[s as usize] as u8 as char);
        out.push(KEY_CHARS[o as usize] as u8 as char);
        out.push(KEY_CHARS[u as usize] as u8 as char);
        out.push(KEY_CHARS[a as usize] as u8 as char);
    }
    out
}

fn base64_index(b: u8) -> i32 {
    match b {
        b'A'..=b'Z' => (b - b'A') as i32,
        b'a'..=b'z' => 26 + (b - b'a') as i32,
        b'0'..=b'9' => 52 + (b - b'0') as i32,
        b'+' => 62,
        b'/' => 63,
        b'=' => 64,
        _ => -1,
    }
}

fn decode_base64_units(input: &str) -> Result<Vec<u16>, String> {
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
        .collect();
    if clean.len() % 4 != 0 {
        return Err("invalid LZString base64 length".into());
    }
    let mut output: Vec<u16> = Vec::with_capacity(clean.len() * 3 / 4);
    let mut n = 0usize;
    let mut r: i32 = 0;
    let mut c = 0usize;
    while c < clean.len() {
        let u = base64_index(clean[c]);
        let a = base64_index(clean[c + 1]);
        let f = base64_index(clean[c + 2]);
        let l = base64_index(clean[c + 3]);
        c += 4;
        let i = (u << 2) | (a >> 4);
        let s = ((a & 15) << 4) | (f >> 2);
        let o = ((f & 3) << 6) | l;
        if n % 2 == 0 {
            r = i << 8;
            if f != 64 {
                output.push((r | s) as u16);
            }
            if l != 64 {
                r = o << 8;
            }
        } else {
            output.push((r | i) as u16);
            if f != 64 {
                r = s << 8;
            }
            if l != 64 {
                output.push((r | o) as u16);
            }
        }
        n += 3;
    }
    Ok(output)
}

struct BitReader<'a> {
    data: &'a [u16],
    val: u32,
    position: u32,
    index: usize,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u16]) -> Result<Self, String> {
        let first = *data.first().ok_or_else(|| "empty LZString data".to_string())?;
        Ok(Self {
            data,
            val: first as u32,
            position: 32768,
            index: 1,
        })
    }

    fn read_bits(&mut self, num_bits: u32) -> u32 {
        let mut result = 0u32;
        let mut power = 1u32;
        let max = 1u32 << num_bits;
        while power != max {
            let bit = if self.val & self.position != 0 { 1 } else { 0 };
            self.position >>= 1;
            if self.position == 0 {
                self.position = 32768;
                self.val = self.data.get(self.index).copied().unwrap_or(0) as u32;
                self.index += 1;
            }
            result |= bit * power;
            power <<= 1;
        }
        result
    }
}

fn decompress_units(input: &[u16]) -> Result<Vec<u16>, String> {
    if input.is_empty() {
        return Ok(Vec::new());
    }
    let mut state = BitReader::new(input)?;
    let initial = state.read_bits(2);
    let first: Vec<u16> = match initial {
        0 => vec![state.read_bits(8) as u16],
        1 => vec![state.read_bits(16) as u16],
        2 => return Ok(Vec::new()),
        _ => return Err("invalid LZString header".into()),
    };
    let mut dictionary: Vec<Vec<u16>> = vec![vec![0], vec![1], vec![2], first.clone()];
    let mut next_index: u32 = 4;
    let mut enlarge_in: u32 = 4;
    let mut num_bits: u32 = 3;
    let mut result: Vec<u16> = first.clone();
    let mut old = first.clone();

    loop {
        if state.index > state.data.len() + 1 {
            return Err("truncated LZString data".into());
        }
        let mut code = state.read_bits(num_bits);
        match code {
            0 => {
                let lit = state.read_bits(8) as u16;
                if dictionary.len() != next_index as usize {
                    return Err("LZString dictionary mismatch".into());
                }
                dictionary.push(vec![lit]);
                code = next_index;
                next_index += 1;
                enlarge_in -= 1;
            }
            1 => {
                let lit = state.read_bits(16) as u16;
                if dictionary.len() != next_index as usize {
                    return Err("LZString dictionary mismatch".into());
                }
                dictionary.push(vec![lit]);
                code = next_index;
                next_index += 1;
                enlarge_in -= 1;
            }
            2 => return Ok(result),
            _ => {}
        }
        if enlarge_in == 0 {
            enlarge_in = 1 << num_bits;
            num_bits += 1;
        }
        let entry: Vec<u16> = if let Some(found) = dictionary.get(code as usize) {
            found.clone()
        } else if code == next_index {
            let mut v = old.clone();
            v.push(old[0]);
            v
        } else {
            return Err("invalid LZString code".into());
        };
        result.extend_from_slice(&entry);
        let mut added = old.clone();
        added.push(entry[0]);
        if dictionary.len() == next_index as usize {
            dictionary.push(added);
        } else {
            return Err("LZString dictionary mismatch".into());
        }
        next_index += 1;
        enlarge_in -= 1;
        old = entry;
        if enlarge_in == 0 {
            enlarge_in = 1 << num_bits;
            num_bits += 1;
        }
    }
}

/// `LZString.compressToBase64` for UTF-16 strings.
pub fn compress_to_base64(input: &str) -> String {
    let units: Vec<u16> = input.encode_utf16().collect();
    encode_base64_units(&compress_units(&units))
}

/// `LZString.decompressFromBase64` for UTF-16 strings.
pub fn decompress_from_base64(input: &str) -> Result<String, String> {
    if input.trim().is_empty() {
        return Err("empty RPG Maker save data".into());
    }
    let units = decode_base64_units(input)?;
    let out = decompress_units(&units)?;
    String::from_utf16(&out).map_err(|_| "LZString output is not valid UTF-16".to_string())
}

/// Exposed for tests: key table as ASCII.
pub fn key_table() -> &'static [u8] {
    KEY_STR
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lzstring_roundtrip_ascii_and_unicode() {
        for text in [
            "hello hello hello world",
            r#"{"gold":123,"name":"Claire","list":[1,2,3]}"#,
            "日本語のセーブデータ 🗡️ test ✓",
            "",
        ] {
            let compressed = compress_to_base64(text);
            let back = decompress_from_base64(&compressed).unwrap();
            assert_eq!(back, text);
        }
    }
}
