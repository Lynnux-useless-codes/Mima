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
