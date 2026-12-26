//! jqc: A Rust port of jq's JSON parser with JSONC (JSON + Comments) support.
//!
//! This library provides the core parsing, formatting, and JSONC comment
//! stripping functionality used by the jqc, jqc-fmt, and jqc-lsp binaries.

pub mod app;
pub mod cli;
pub mod editor;
pub mod error;
pub mod filter;
pub mod filter_eval;
pub mod format;
pub mod formatter;
pub mod help;
pub mod jsonc;
pub mod jsonc_fmt;
pub mod lsp;
pub mod parser;

// Re-export commonly used types
pub use parser::{
    CharReader, JsonValue, LastSeen, Parser,
};
pub use formatter::{format_json, write_value, write_string};
pub use jsonc::strip_jsonc_comments;
pub use format::Format;
pub use error::{JQ_OK, JQ_ERROR_SYSTEM, JQ_ERROR_UNKNOWN, MAX_DEPTH};
