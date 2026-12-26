//! jqc — a multi-personality commandline JSON processor.
//!
//! A single executable whose behaviour is selected by the name it is invoked
//! under (`argv[0]`):
//!
//! - `jqc` — a drop-in, byte-compatible reimplementation of `jq` for JSON,
//!   with JSONC and multi-format support;
//! - `jqc-fmt` — a JSON/JSONC formatter (comment-preserving);
//! - `jqc-lsp` — a JSON/JSONC language server over stdio.
//!
//! Installation/packaging creates `jqc-fmt` and `jqc-lsp` as symlinks or
//! wrappers that point at the same binary.
//!
//! Every personality also accepts the editor integration subcommands
//! `install-editor`, `uninstall-editor` and `editor-status` (see
//! `jqc::editor`).

use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().collect();

    // Editor integration management is available from every personality
    // (`jqc`, `jqc-fmt`, `jqc-lsp`) regardless of the invocation name.
    let sub_args = args.get(2..).unwrap_or(&[]);
    let editor_code = match args.get(1).map(|s| s.as_str()) {
        Some("install-editor") | Some("--install-editor") => {
            Some(jqc::editor::run_install(sub_args))
        }
        Some("uninstall-editor") | Some("--uninstall-editor") => {
            Some(jqc::editor::run_uninstall(sub_args))
        }
        Some("editor-status") => Some(jqc::editor::run_status(sub_args)),
        _ => None,
    };
    if let Some(code) = editor_code {
        std::process::exit(code);
    }

    // Determine the personality from the program invocation name.
    let invocation = args
        .first()
        .cloned()
        .unwrap_or_else(|| "jqc".to_string());
    let basename = Path::new(&invocation)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("jqc");

    let code = match basename {
        "jqc-fmt" => jqc::app::run_fmt(&args),
        "jqc-lsp" => jqc::app::run_lsp_entry(&args),
        _ => jqc::app::run_jq(&args),
    };

    std::process::exit(code);
}
