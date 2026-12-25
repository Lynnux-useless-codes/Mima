#[cfg(test)]
mod ui_fragment_tests {
    use super::*;

    #[test]
    fn normalizes_fixed_coordinate_tyrano_ui_fragments() {
        assert_eq!(
            normalize_tyrano_ui_fragment("金", "Sun", "English").as_deref(),
            Some("Fri")
        );
        assert_eq!(
            normalize_tyrano_ui_fragment("週", "Wed", "English").as_deref(),
            Some("week")
        );
        assert_eq!(
            normalize_tyrano_ui_fragment("あと", "Fri", "en").as_deref(),
            Some("left")
        );
        assert_eq!(
            normalize_tyrano_ui_fragment("万", "10,000", "English").as_deref(),
            Some("10k")
        );
        assert_eq!(
            normalize_tyrano_ui_fragment("円", "yen", "English"),
            None
        );
        assert_eq!(
            normalize_tyrano_ui_fragment("日", "Sun", "English"),
            None
        );
        assert_eq!(
            normalize_tyrano_ui_fragment("金", "Ven", "French"),
            None
        );
        assert_eq!(
            normalize_tyrano_ui_fragment("短い", "Short", "English"),
            None
        );
    }
}
