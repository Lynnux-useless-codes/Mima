// Older TyranoScript parsers (`KeepSpaceInParameterValue` absent) deleted
// ASCII spaces inside every quoted tag parameter. Translated UI labels such
// as `text="Use the drugstore"` therefore rendered as `Usethedrugstore`.
// Detect that parser behavior and use no-break spaces for translated display
// attributes so the engine keeps the spaces without changing dialogue text.

pub(crate) fn tyrano_parser_strips_spaces(root: &Path) -> bool {
    let Some(parser) = read_tyrano_config_text(root, "tyrano/plugins/kag/kag.parser.js")
    else {
        return false;
    };
    if !parser.contains("KeepSpaceInParameterValue") {
        // Pre-V514 parsers always strip spaces inside quoted parameters.
        return parser.contains("makeTag");
    }
    let config =
        read_tyrano_config_text(root, "data/system/Config.tjs").unwrap_or_default();
    let value = config_value(&config, "KeepSpaceInParameterValue").unwrap_or_default();
    let value = value.trim_end_matches(';').trim().trim_matches('"');
    value == "1"
}

fn legacy_space_translation_key(key: &str) -> bool {
    let Some((_, rest)) = key.split_once('#') else {
        return false;
    };
    if rest.starts_with("lang:") {
        return false;
    }
    match parse_tyrano_slot(rest) {
        Some((_, TyranoSlot::Attr(name, _))) => {
            matches!(name.as_str(), "text" | "jname" | "val")
        }
        Some((_, TyranoSlot::Expr(..))) => true,
        // Whole dialogue lines are not tag attributes, and `[iscript]` JS
        // literals are stored raw by the engine.
        Some((_, TyranoSlot::Whole)) | Some((_, TyranoSlot::Js(_))) | None => {
            false
        }
    }
}

/// Convert ASCII spaces in translated UI/display strings to NBSP when the
/// game's tag parser would otherwise strip them.
pub(crate) fn protect_tyrano_legacy_spaces(
    root: &Path,
    translations: &[(String, String)],
) -> Vec<(String, String)> {
    if !tyrano_parser_strips_spaces(root) {
        return translations.to_vec();
    }
    translations
        .iter()
        .map(|(key, text)| {
            if legacy_space_translation_key(key) {
                (key.clone(), text.replace(' ', "\u{00A0}"))
            } else {
                (key.clone(), text.clone())
            }
        })
        .collect()
}
