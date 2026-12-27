//! Unreal Engine SaveGame support (EasyMultiSave-style compressed `.sav`
//! files with a sibling HMAC `.hash`).

include!("unreal_save/01_meta.rs");
include!("unreal_save/02_container.rs");
include!("unreal_save/03_parse.rs");
include!("unreal_save/04_parse_values.rs");
include!("unreal_save/05_encode.rs");
include!("unreal_save/06_encode_value.rs");
include!("unreal_save/07_encode_tail.rs");
include!("unreal_save/08_tests.rs");
