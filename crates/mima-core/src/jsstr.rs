//! Minimal JavaScript string-literal scanner for plugin scripts.
//!
//! Quoted strings (`'…'` / `"…"`) and template literals (`` `…` ``) are
//! considered. Template expressions such as `${this._tab.name}` are kept
//! literally inside the extracted value so they survive translation. Comments
//! and regex literals are skipped so their contents are never mistaken for
//! translatable text.

include!("jsstr/01_literal.rs");
include!("jsstr/02_tests.rs");
