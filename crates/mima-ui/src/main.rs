//! Mima — local game translation, possessed.
//! Light theme per UI.md. Two views: Projects dashboard (cards) when no
//! game is open, Translation editor (sidebar + table) when one is loaded.

use gpui::{
    AnimationExt as _, App, AppContext as _, Application, Bounds, InteractiveElement as _,
    IntoElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, WindowOptions, px, rgb, size,
};
use mima_core::glossary::{load_glossary, relevant_entries, save_glossary, Glossary, GlossaryEntry};
use mima_core::images::{ImageAsset, ImageMaskRegion, ImagePreviewInfo, ImageRecord};
use mima_core::ocr::{region_covered_by_mask, ImageTextAlign, ImageTextRegion};
use mima_core::{
    cache_fresh, cache_fresh_artemis, cache_fresh_kirikiri, cache_fresh_livemaker,
    cache_fresh_renpy, cache_fresh_tyrano, cache_key, detect_engine, extract_artemis,
    extract_kirikiri, extract_livemaker, extract_renpy, extract_tyrano, extract_rpgm_opts,
    group_by_file, load_cache, merge_previous, save_cache, translate_batch, ExtractOptions,
    TranslateItem, EngineId,
};
use mima_core::analytics::{AnalyticsEvent, AnalyticsPeriod};
use mima_core::provider::{
    AiProvider, ProviderConfig, ProviderModel, ProviderUnreachable, ProviderUsage,
};
use mima_core::system_check::{CheckItem, CheckStatus};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use serde_json::{Map, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

// ─── Light Theme ──────────────────────────────────────────────────────────

include!("ui/01_theme.rs");
include!("ui/02_lang_code.rs");
include!("ui/03_savekindfilter.rs");
include!("ui/04_json_object_identifier.rs");
include!("ui/05_infer_value_from_values.rs");
include!("ui/06_save_file_format_label.rs");
include!("ui/07_line_edit_key.rs");
include!("ui/08_paint_fitted_line.rs");
include!("ui/09_save_filter_input.rs");
include!("ui/10_cheat_search_input.rs");
include!("ui/11_settings_text_input.rs");
include!("ui/12_editor_index_for_pos.rs");
include!("ui/12_compact_paths.rs");
include!("ui/12_image_tree.rs");
include!("ui/13_image_text_regions_match.rs");
include!("ui/14_appstate.rs");
include!("ui/15_new.rs");
include!("ui/16_load_save_async.rs");
include!("ui/17_open_save_file.rs");
include!("ui/18_render_save_browser_modal.rs");
include!("ui/19_persist_save_knowledge.rs");
include!("ui/20_add_object_field_value.rs");
include!("ui/21_finish_save_explain_job.rs");
include!("ui/22_render_save_field_modal.rs");
include!("ui/23_render_save_fields_modal.rs");
include!("ui/24_render_save_add_modal.rs");
include!("ui/25_render_save_note_modal.rs");
include!("ui/26_render_save_switch_modal.rs");
include!("ui/27_render_save_tree.rs");
include!("ui/28_save_tree_rows.rs");
include!("ui/29_remove_cheat_game.rs");
include!("ui/30_launch_cheat_game.rs");
include!("ui/31_render_analytics_page.rs");
include!("ui/32_render_cheats_page.rs");
include!("ui/33_render_save_editor.rs");
include!("ui/34_create_new_project.rs");
include!("ui/35_start_ollama_watch.rs");
include!("ui/36_record_image_analytics.rs");
include!("ui/37_discard_range.rs");
include!("ui/38_retranslate_file.rs");
include!("ui/39_apply_translations.rs");
include!("ui/40_undo_applied_file.rs");
include!("ui/41_apply_batch.rs");
include!("ui/42_zoom_image_at.rs");
include!("ui/43_finish_image_box_drag.rs");
include!("ui/44_open_image_text_edit.rs");
include!("ui/45_apply_selected_image.rs");
include!("ui/46_translate_image_text_indices.rs");
include!("ui/47_translate_image_mask_area.rs");
include!("ui/48_render_area_rename_modal.rs");
include!("ui/49_render_image_text_edit_modal.rs");
include!("ui/50_render_text_style_modal.rs");
include!("ui/51_render_rotation_drag_layer.rs");
include!("ui/52_render_new_project_modal.rs");
include!("ui/53_render_project_settings_modal.rs");
include!("ui/54_start_ui_tick.rs");
include!("ui/55_cheattooltip.rs");
include!("ui/56_load_projects.rs");
include!("ui/57_menu_item_inner.rs");
include!("ui/58_load_path.rs");
include!("ui/59_render_images_sidebar.rs");
include!("ui/60_render_images_panel.rs");
include!("ui/61_render.rs");
include!("ui/64_textfiles.rs");
include!("ui/65_render_textfiles_sidebar.rs");
include!("ui/66_glossary_edit.rs");
include!("ui/67_pronoun_review.rs");
include!("ui/68_glossary_characters.rs");
include!("ui/65_render_textfiles_panel.rs");
include!("ui/62_mimaassets.rs");
include!("ui/63_save_browser_tests.rs");
