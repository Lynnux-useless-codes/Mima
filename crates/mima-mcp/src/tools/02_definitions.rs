pub fn definitions() -> Value {
    let mut defs = Vec::new();
    defs.extend(definitions_project_tools());
    defs.extend(definitions_translation_tools());
    defs.extend(definitions_encryption_tools());
    defs.extend(crate::saves::definitions());
    Value::Array(defs)
}

// ─── Dispatch ────────────────────────────────────────────────────────────

include!("definitions_parts/project_tools.rs");
include!("definitions_parts/translation_tools.rs");
include!("definitions_parts/encryption_tools.rs");
