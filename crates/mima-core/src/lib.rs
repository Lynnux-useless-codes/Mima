//! Mima core: engine-agnostic game translation pipeline.

pub mod adapter;
pub mod analytics;
pub mod apply;
pub mod artemis;
pub mod cache;
pub mod cheats;
pub mod demo;
pub mod es3_save;
pub mod extract;
mod font;
pub mod glossary;
pub mod guard;
pub mod image_apply;
pub mod images;
pub mod jsstr;
pub mod kirikiri;
pub mod ksd;
pub mod launcher;
pub mod livemaker;
pub mod lock;
pub mod lzstring;
pub mod model;
pub mod nrbf;
pub mod openbor_save;
pub mod paths;
pub mod provider;
pub mod renpy;
pub mod renpy_save;
pub mod savefile;
pub mod save_knowledge;
pub mod system_check;
pub mod textfiles;
pub mod ocr;
pub mod translate;
pub mod unreal_save;
pub mod tyrano;
pub mod wrap;

pub use adapter::{detect_engine, EngineId};
pub use analytics::{
    analytics_enabled, analytics_path, build_report, clear_analytics, load_analytics_events,
    now_ms, project_analytics, record_analytics_event, AnalyticsBucket, AnalyticsEvent,
    AnalyticsPeriod, AnalyticsReport, AnalyticsTotals, OperationAnalytics, ProjectAnalytics,
    ProviderModelAnalytics,
};
pub use demo::{
    cleanup_stale_demo_artifacts, create_demo_session, demo_pid_live, demo_session_info,
    is_demo_artifact_path, remove_demo_session,
};
pub use apply::{
    applied_files, apply_rpgm, apply_rpgm_opts, data_dir, is_applied, undo_file_rpgm,
    undo_rpgm, ApplyReport, UndoFileReport, UndoReport,
};
pub use cache::{
    cache_fresh, cache_fresh_artemis, cache_fresh_kirikiri, cache_fresh_livemaker,
    cache_fresh_renpy, cache_fresh_tyrano, cache_key, cleanup_table, keep_tokens_for,
    keep_tokens_for_key, load_cache, merge_previous, save_cache,
};
pub use artemis::{apply_artemis, extract_artemis};
pub use extract::{extract_rpgm, extract_rpgm_opts, group_by_file, ExtractOptions};
pub use renpy::{apply_renpy, extract_renpy};
pub use tyrano::{
    apply_tyrano, extract_tyrano, replace_archive_entries_batch, split_tyrano_path,
};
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
    apply_kirikiri, detect_kirikiri_encryption, extract_kirikiri, inspect_kirikiri_encryption,
    read_archive_entry_bytes, replace_archive_entry_bytes, scan_xp3_image_entries,
    split_xp3_path, verify_kirikiri_roundtrip, Xp3ArchiveEncryptionInfo,
    Xp3ArchiveRoundtrip, Xp3EncryptionInfo, Xp3RoundtripReport,
};
pub use glossary::{Glossary, GlossaryEntry};
pub use image_apply::{
    apply_images, apply_tyrano_and_images, replace_image_asset, ImageApplyReport,
};
pub use livemaker::{apply_livemaker, extract_livemaker};
pub use lock::{translation_lock_active, translation_lock_path, TranslationLock};
pub use model::{GameString, StringTable};
pub use paths::config_dir;
pub use provider::{
    discover_opencode_service, format_unix_ms_utc, AiProvider, GoUsage, ModelUsageSummary,
    OpenCodeService, ProviderConfig, ProviderModel, ProviderReply, ProviderUnreachable,
    ProviderUsage, UsageBudget, UsageMeter, UsageTokens,
};
pub use translate::{
    ollama_tags, ollama_version, translate_batch, BatchOutcome, TranslateControl, TranslateItem,
    TranslationResult,
};
pub use wrap::ApplyOptions;
