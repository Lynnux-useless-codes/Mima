impl SaveKindFilter {
    fn matches(self, kind: mima_core::SaveKind) -> bool {
        match self {
            Self::All => true,
            Self::Bool => kind == mima_core::SaveKind::Bool,
            Self::Int => kind == mima_core::SaveKind::Int,
            Self::Float => kind == mima_core::SaveKind::Float,
            Self::Str => kind == mima_core::SaveKind::Str,
        }
    }
}

fn save_row_matches(
    row: &SaveRowState,
    kind_filter: SaveKindFilter,
    name_lc: &str,
    value_lc: &str,
) -> bool {
    if !kind_filter.matches(row.entry.kind) {
        return false;
    }
    if !name_lc.is_empty() && !row.entry.display.to_lowercase().contains(name_lc) {
        return false;
    }
    if !value_lc.is_empty() {
        let value: String = match row.entry.kind {
            mima_core::SaveKind::Bool => {
                if row.bool_value { "true" } else { "false" }.to_string()
            }
            _ => row.text.clone(),
        };
        if !value.to_lowercase().contains(value_lc) {
            return false;
        }
    }
    true
}

/// Which Save Editor filter string a search field edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SaveFilterField {
    Name,
    Value,
    Browser,
    Path,
    Note,
    AddKey,
}

/// One JSON save file discovered when browsing a folder.
#[derive(Clone, Debug)]
struct SaveFileEntry {
    path: String,
    file_name: String,
    rel_path: String,
    size: u64,
    modified: Option<std::time::SystemTime>,
    /// Human-readable format label computed while scanning.
    format_label: &'static str,
}

/// Folder + file list shown in the Save Editor's save chooser modal.
#[derive(Clone)]
struct SaveBrowserState {
    root: Option<String>,
    entries: Vec<SaveFileEntry>,
    filter: String,
    filter_edit: LineEditState,
    filter_focus: gpui::FocusHandle,
    /// Raw file or folder path typed/pasted by the user.
    path_input: String,
    path_edit: LineEditState,
    path_focus: gpui::FocusHandle,
    scanning: bool,
    error: Option<String>,
    scan_seq: u64,
}

/// A folder pinned in the Save Editor sidebar for quickly swapping between
/// its save files.
#[derive(Clone)]
struct SaveTreeState {
    root: String,
    entries: Vec<SaveFileEntry>,
    collapsed: HashSet<String>,
    scanning: bool,
    error: Option<String>,
    scan_seq: u64,
}

/// Nested directory tree built from the flattened folder scan.
#[derive(Default)]
struct SaveTreeDir {
    dirs: BTreeMap<String, SaveTreeDir>,
    files: Vec<SaveFileEntry>,
}

impl SaveTreeDir {
    fn file_count(&self) -> usize {
        self.files.len()
            + self
                .dirs
                .values()
                .map(|d| d.file_count())
                .sum::<usize>()
    }
}

fn save_tree_message(text: &str, color: u32) -> gpui::Div {
    gpui::div()
        .px_2()
        .py_2()
        .text_xs()
        .text_color(rgb(color))
        .cjk_font_for(text)
        .child(text.to_string())
}

fn build_save_tree(entries: &[SaveFileEntry]) -> SaveTreeDir {
    let mut root = SaveTreeDir::default();
    for entry in entries {
        let parts: Vec<&str> = entry.rel_path.split('/').collect();
        if parts.len() <= 1 {
            root.files.push(entry.clone());
            continue;
        }
        let mut node = &mut root;
        for part in &parts[..parts.len() - 1] {
            node = node.dirs.entry((*part).to_string()).or_default();
        }
        node.files.push(entry.clone());
    }
    fn sort_files(dir: &mut SaveTreeDir) {
        dir.files.sort_by(|a, b| {
            a.file_name
                .to_lowercase()
                .cmp(&b.file_name.to_lowercase())
                .then_with(|| a.file_name.cmp(&b.file_name))
        });
        for child in dir.dirs.values_mut() {
            sort_files(child);
        }
    }
    sort_files(&mut root);
    root
}

/// Field info modal state (deterministic facts + note + AI guesses).
struct SaveFieldModalState {
    key: String,
    facts: Option<mima_core::SaveFieldFacts>,
    loading: bool,
    error: Option<String>,
}

#[derive(Clone)]
struct SaveFieldsModalRow {
    key: String,
    type_label: String,
    count: usize,
}

/// Whole-save field explanations list modal.
struct SaveFieldsModalState {
    rows: Vec<SaveFieldsModalRow>,
    scroll: gpui::UniformListScrollHandle,
}

/// Inline note editor modal state for one field template.
struct SaveNoteEditState {
    key: String,
    text: String,
    edit: LineEditState,
    focus: gpui::FocusHandle,
}

/// One object/array container shown in the nested Save Editor browser.
#[derive(Clone)]
struct SaveScopeContainer {
    path: Vec<mima_core::SaveKey>,
    title: String,
    subline: String,
    kind_label: &'static str,
    count_text: String,
}

/// One row of the Save Editor list: either a navigable nested container or an
/// editable scalar leaf.
#[derive(Clone)]
enum SaveListRow {
    Container(SaveScopeContainer),
    Leaf { idx: usize, label: String },
}

struct SaveScopeView {
    rows: Vec<SaveListRow>,
    leaf_count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SaveAddType {
    Text,
    Int,
    Float,
    Bool,
    Object,
    Array,
}

impl SaveAddType {
    const ALL: [SaveAddType; 6] = [
        Self::Text,
        Self::Int,
        Self::Float,
        Self::Bool,
        Self::Object,
        Self::Array,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Text => "string",
            Self::Int => "int",
            Self::Float => "float",
            Self::Bool => "bool",
            Self::Object => "object",
            Self::Array => "array",
        }
    }

    fn _short_label(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Int => "Int",
            Self::Float => "Float",
            Self::Bool => "Bool",
            Self::Object => "Object",
            Self::Array => "Array",
        }
    }

    fn default_value(self) -> Value {
        match self {
            Self::Text => Value::String(String::new()),
            Self::Int => Value::Number(0.into()),
            Self::Float => serde_json::Number::from_f64(0.0)
                .map(Value::Number)
                .unwrap_or(Value::Null),
            Self::Bool => Value::Bool(false),
            Self::Object => Value::Object(Map::new()),
            Self::Array => Value::Array(Vec::new()),
        }
    }
}

#[derive(Clone)]
struct InferredField {
    key: String,
    value: Value,
    summary: String,
    unique: bool,
    occurrences: usize,
    total: usize,
}

#[derive(Clone)]
struct InferredTemplate {
    value: Value,
    fields: Vec<InferredField>,
    summary: String,
    source_count: usize,
}

struct SaveAddModalState {
    scope: Vec<mima_core::SaveKey>,
    is_array: bool,
    template: Option<InferredTemplate>,
    suggestions: Vec<InferredField>,
    field_key: String,
    field_key_edit: LineEditState,
    field_key_focus: gpui::FocusHandle,
    selected_kind: SaveAddType,
    error: Option<String>,
}

fn scope_segment_label(seg: &mima_core::SaveKey) -> String {
    match seg {
        mima_core::SaveKey::Key(k) => k.clone(),
        mima_core::SaveKey::Index(i) => format!("[{i}]"),
    }
}

fn scope_segment_id(seg: &mima_core::SaveKey) -> String {
    match seg {
        mima_core::SaveKey::Key(k) => format!("k:{k}"),
        mima_core::SaveKey::Index(i) => format!("i:{i}"),
    }
}

fn save_path_display(path: &[mima_core::SaveKey]) -> String {
    let mut out = String::new();
    for seg in path {
        match seg {
            mima_core::SaveKey::Key(k) => {
                if !out.is_empty() {
                    out.push('.');
                }
                out.push_str(k);
            }
            mima_core::SaveKey::Index(i) => out.push_str(&format!("[{i}]")),
        }
    }
    out
}

fn clip_ui_text(s: &str, max: usize) -> String {
    let count = s.chars().count();
    if count <= max {
        s.to_string()
    } else if max == 0 {
        String::new()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn json_scalar_text(v: &Value) -> Option<String> {
    let raw = match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => return None,
    };
    let cleaned: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

