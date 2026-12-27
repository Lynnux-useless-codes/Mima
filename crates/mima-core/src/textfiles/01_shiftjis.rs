/// Outcome of writing a translated plain-text document.
#[derive(Clone, Debug, Default)]
pub struct TextFileWriteResult {
    pub bytes: usize,
    /// Characters that had no Shift_JIS representation and were written as `?`.
    pub replaced_chars: Vec<char>,
}

/// True when `c` can be encoded directly as Shift_JIS.
fn shift_jis_char_supported(c: char) -> bool {
    let mut buf = [0u8; 4];
    let s = c.encode_utf8(&mut buf);
    !encoding_rs::SHIFT_JIS.encode(s).2
}

/// Best-effort plain-text replacement for punctuation and Latin letters that
/// Shift_JIS cannot represent. Used only when a direct encode fails, so valid
/// Japanese characters are always kept untouched.
fn shift_jis_fallback(c: char) -> Option<&'static str> {
    Some(match c {
        // Whitespace and invisible formatting.
        '\u{00A0}' | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' => " ",
        '\u{00AD}'
        | '\u{200B}'..='\u{200D}'
        | '\u{2060}'
        | '\u{FE0E}'
        | '\u{FE0F}'
        | '\u{FEFF}' => "",
        // Dashes, primes and quotation marks.
        '\u{2010}'..='\u{2014}' | '\u{2212}' => "-",
        '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' | '\u{2032}' => "'",
        '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}' | '\u{2033}' => "\"",
        '\u{2026}' => "...",
        // Bullets and decorative marks.
        '\u{2022}' | '\u{2023}' | '\u{2027}' | '\u{2043}' | '\u{00B7}' | '\u{22C5}' => "・",
        '\u{25AA}' | '\u{25AB}' => "・",
        '\u{2713}' | '\u{2714}' | '\u{2705}' => "√",
        '\u{2717}' | '\u{2718}' | '\u{274C}' | '\u{274E}' => "×",
        // Legal symbols and ligatures.
        '\u{00A9}' => "(C)",
        '\u{00AE}' => "(R)",
        '\u{2122}' => "(TM)",
        '\u{FB00}' => "ff",
        '\u{FB01}' => "fi",
        '\u{FB02}' => "fl",
        '\u{FB03}' => "ffi",
        '\u{FB04}' => "ffl",
        // Arrows.
        '\u{2794}' | '\u{279C}' | '\u{279E}' | '\u{27A1}' | '\u{2B95}' => "→",
        // Latin accented letters (names and loanwords often use these).
        'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' | 'Ā' | 'Ă' | 'Ą' => "A",
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'Æ' => "AE",
        'æ' => "ae",
        'Ç' | 'Ć' | 'Ĉ' | 'Ċ' | 'Č' => "C",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
        'Ð' | 'Ď' | 'Đ' => "D",
        'ð' | 'ď' | 'đ' => "d",
        'È' | 'É' | 'Ê' | 'Ë' | 'Ē' | 'Ĕ' | 'Ė' | 'Ę' | 'Ě' => "E",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
        'Ĝ' | 'Ğ' | 'Ġ' | 'Ģ' => "G",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
        'Ĥ' | 'Ħ' => "H",
        'ĥ' | 'ħ' => "h",
        'Ì' | 'Í' | 'Î' | 'Ï' | 'Ĩ' | 'Ī' | 'Ĭ' | 'Į' | 'İ' => "I",
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
        'Ĵ' => "J",
        'ĵ' => "j",
        'Ķ' => "K",
        'ķ' => "k",
        'Ĺ' | 'Ļ' | 'Ľ' | 'Ł' => "L",
        'ĺ' | 'ļ' | 'ľ' | 'ł' => "l",
        'Ñ' | 'Ń' | 'Ņ' | 'Ň' => "N",
        'ñ' | 'ń' | 'ņ' | 'ň' => "n",
        'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' | 'Ō' | 'Ŏ' | 'Ő' => "O",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
        'Œ' => "OE",
        'œ' => "oe",
        'Ŕ' | 'Ŗ' | 'Ř' => "R",
        'ŕ' | 'ŗ' | 'ř' => "r",
        'Ś' | 'Ŝ' | 'Ş' | 'Š' => "S",
        'ś' | 'ŝ' | 'ş' | 'š' => "s",
        'Ţ' | 'Ť' | 'Ŧ' => "T",
        'ţ' | 'ť' | 'ŧ' => "t",
        'Ù' | 'Ú' | 'Û' | 'Ü' | 'Ũ' | 'Ū' | 'Ŭ' | 'Ů' | 'Ű' | 'Ų' => "U",
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
        'Ý' | 'Ŷ' | 'Ÿ' => "Y",
        'ý' | 'ÿ' | 'ŷ' => "y",
        'Ź' | 'Ż' | 'Ž' => "Z",
        'ź' | 'ż' | 'ž' => "z",
        'Þ' => "TH",
        'þ' => "th",
        'ß' => "ss",
        _ => return None,
    })
}

/// Encode text as Shift_JIS, converting typographic punctuation and accents
/// that have no Shift_JIS form. Anything still unmappable becomes `?` and is
/// reported in the returned replacement list.
fn encode_shift_jis(text: &str) -> (Vec<u8>, Vec<char>) {
    let (encoded, _, had_errors) = encoding_rs::SHIFT_JIS.encode(text);
    if !had_errors {
        return (encoded.into_owned(), Vec::new());
    }

    let mut sanitized = String::with_capacity(text.len());
    let mut replaced = Vec::new();
    for c in text.chars() {
        if c.is_ascii() || shift_jis_char_supported(c) {
            sanitized.push(c);
        } else if let Some(rep) = shift_jis_fallback(c) {
            sanitized.push_str(rep);
        } else if ('\u{FF01}'..='\u{FF5E}').contains(&c) {
            sanitized.push(char::from_u32(c as u32 - 0xFEE0).unwrap_or('?'));
        } else {
            sanitized.push('?');
            replaced.push(c);
        }
    }

    let (encoded, _, still_bad) = encoding_rs::SHIFT_JIS.encode(&sanitized);
    debug_assert!(!still_bad, "fallback sanitizer left unencodable Shift_JIS");
    (encoded.into_owned(), replaced)
}
