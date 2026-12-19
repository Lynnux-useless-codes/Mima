//! Mima core: engine-agnostic game translation pipeline.

pub mod adapter;
pub mod apply;
pub mod cache;
pub mod cheats;
pub mod es3_save;
pub mod extract;
pub mod glossary;
pub mod guard;
pub mod image_apply;
pub mod images;
pub mod jsstr;
pub mod kirikiri;
pub mod ksd;
pub mod launcher;
pub mod lock;
pub mod lzstring;
pub mod model;
pub mod nrbf;
pub mod openbor_save;
pub mod paths;
pub mod renpy;
pub mod renpy_save;
pub mod savefile;
pub mod save_knowledge;
pub mod ocr;
pub mod translate;
pub mod wrap;

pub use adapter::{detect_engine, EngineId};
pub use apply::{
    applied_files, apply_rpgm, apply_rpgm_opts, data_dir, is_applied, undo_file_rpgm,
    undo_rpgm, ApplyReport, UndoFileReport, UndoReport,
};
pub use cache::{
    cache_fresh, cache_fresh_kirikiri, cache_fresh_renpy, cache_key, keep_tokens_for, load_cache, merge_previous,
    save_cache,
};
pub use extract::{extract_rpgm, extract_rpgm_opts, group_by_file, ExtractOptions};
pub use renpy::{apply_renpy, extract_renpy};
pub use ksd::{KiriKiriStyle, KSD_HEADER};
pub use savefile::{
    apply_save_edits, flatten_save, flatten_save_for_format, insert_save_value, load_save_bytes,
    load_save_path, load_save_text, parse_save_edit, save_entry_bool, save_entry_text,
    save_value_at, serialize_loaded_save, serialize_save, write_loaded_save_file,
    write_save_file, LoadedSave, SaveEdit, SaveEntry, SaveFormat, SaveKey, SaveKind, SaveStyle,
};
pub use save_knowledge::{
    all_save_field_facts, explain_fields, load_save_knowledge, save_entry_template,
    save_field_facts, save_save_knowledge, template_path, ExplainBatchOutcome, ExplainOptions,
    SaveFieldFacts, SaveFieldKnowledge, SaveMeaning,
};
pub use kirikiri::{
    apply_kirikiri, extract_kirikiri, read_archive_entry_bytes, replace_archive_entry_bytes,
    scan_xp3_image_entries, split_xp3_path,
};
pub use glossary::{Glossary, GlossaryEntry};
pub use image_apply::{apply_images, ImageApplyReport};
pub use lock::{translation_lock_active, translation_lock_path, TranslationLock};
pub use model::{GameString, StringTable};
pub use paths::config_dir;
pub use translate::{
    ollama_tags, translate_batch, BatchOutcome, TranslateControl, TranslateItem,
    TranslationResult,
};
pub use wrap::ApplyOptions;
