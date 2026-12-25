// TyranoBuilder UIs sometimes split a label into fixed-coordinate single
// characters (weekdays, 週, 曜, あと). Small models occasionally turn those
// fragments into a shifted weekday sequence. For English projects, normalize
// the exact compact fragments deterministically after the model answers.

pub fn normalize_tyrano_ui_fragment(
    source: &str,
    translation: &str,
    target_lang: &str,
) -> Option<String> {
    let lower = target_lang.to_ascii_lowercase();
    if !lower.contains("english") && lower != "en" {
        return None;
    }
    let expected = match source {
        "月" => "Mon",
        "火" => "Tue",
        "水" => "Wed",
        "木" => "Thu",
        "金" => "Fri",
        "土" => "Sat",
        "日" => "Sun",
        "週" => "week",
        "曜" => "day",
        "あと" => "left",
        "万" => "10k",
        "円" => "yen",
        "所持金" => "Money",
        _ => return None,
    };
    (translation.trim() != expected).then(|| expected.to_string())
}
