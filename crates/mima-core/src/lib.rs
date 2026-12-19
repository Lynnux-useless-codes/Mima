//! Mima core: engine-agnostic game translation pipeline.

pub mod adapter;
pub mod apply;
pub mod cache;
pub mod extract;
pub mod glossary;
pub mod guard;
pub mod image_apply;
pub mod images;
pub mod jsstr;
pub mod kirikiri;
pub mod lock;
pub mod model;
pub mod renpy;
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
pub use kirikiri::{
    apply_kirikiri, extract_kirikiri, read_archive_entry_bytes, replace_archive_entry_bytes,
    scan_xp3_image_entries, split_xp3_path,
};
pub use glossary::{Glossary, GlossaryEntry};
pub use image_apply::{apply_images, ImageApplyReport};
pub use lock::{translation_lock_active, translation_lock_path, TranslationLock};
pub use model::{GameString, StringTable};
pub use translate::{
    ollama_tags, translate_batch, BatchOutcome, TranslateControl, TranslateItem,
    TranslationResult,
};
pub use wrap::ApplyOptions;
