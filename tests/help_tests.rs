//! Tests for the online help system: `-h`/`--help` and the `help`
//! subcommand for every personality and subcommand.
//!
//! Covers `jqc`, `jqc-fmt`, `jqc-lsp` (selected via argv[0]) and the
//! `install-editor` / `uninstall-editor` / `editor-status` subcommands.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn jqc_bin() -> PathBuf {
    env::var("CARGO_BIN_EXE_jqc")
        .ok()
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap_or(".".to_string()))
                .join("target/debug/jqc")
        })
}

#[cfg(unix)]
fn run_as(personality: &str, args: &[&str]) -> (String, String, i32) {
    use std::os::unix::process::CommandExt;
    let out = Command::new(jqc_bin())
        .arg0(personality)
        .args(args)
        .output()
        .expect("run jqc");
    (
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
        out.status.code().unwrap_or(-1),
    )
}

#[cfg(not(unix))]
fn run_as(_personality: &str, args: &[&str]) -> (String, String, i32) {
    let out = Command::new(jqc_bin()).args(args).output().expect("run jqc");
    (
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
        out.status.code().unwrap_or(-1),
    )
}

#[test]
fn jqc_short_help() {
    let (out_h, _, code_h) = run_as("jqc", &["-h"]);
    let (out_long, _, code_long) = run_as("jqc", &["--help"]);
    assert_eq!(code_h, 0);
    assert_eq!(code_long, 0);
    assert_eq!(out_h, out_long, "-h and --help must print the same text");
    assert!(out_h.contains("jqc - commandline JSON processor"));
    assert!(out_h.contains("Usage:"));
    assert!(out_h.contains("-n, --null-input"));
}

#[test]
fn jqc_full_manual_and_aliases() {
    let (manual, _, code) = run_as("jqc", &["help"]);
    assert_eq!(code, 0);
    assert!(manual.contains("General Commands Manual"));
    assert!(manual.contains("SYNOPSIS"));
    assert!(manual.contains("DESCRIPTION"));

    for alias in ["help", "all", "manual"] {
        let (out, _, code) = run_as("jqc", &["help", alias]);
        assert_eq!(code, 0, "jqc help {alias} should exit 0");
        assert_eq!(out, manual, "jqc help {alias} should print the full manual");
    }
}

#[test]
fn jqc_help_topics() {
    let topics = [
        "synopsis",
        "description",
        "jsonc",
        "formats",
        "options",
        "exit-codes",
        "examples",
        "divergence",
        "editors",
    ];
    for topic in topics {
        let (out, err, code) = run_as("jqc", &["help", topic]);
        assert_eq!(code, 0, "jqc help {topic} failed: {err}");
        assert!(!out.trim().is_empty(), "jqc help {topic} printed nothing");
        eprintln!("topic {topic}: {} bytes", out.len());
    }

    // Unknown topic → exit 2 with an error message
    let (_, err, code) = run_as("jqc", &["help", "bogus"]);
    assert_eq!(code, 2);
    assert!(err.contains("unknown topic"), "stderr: {err}");
}

#[test]
fn jqc_help_topic_contents() {
    let (jsonc, _, _) = run_as("jqc", &["help", "jsonc"]);
    assert!(jsonc.contains("jsonc.trailing@1") || jsonc.contains("--jsonc-trailing"));
    let (formats, _, _) = run_as("jqc", &["help", "formats"]);
    assert!(formats.contains("yaml"));
    assert!(formats.contains("cbor"));
    let (options, _, _) = run_as("jqc", &["help", "options"]);
    assert!(options.contains("--jsonc"));
    let (editors, _, _) = run_as("jqc", &["help", "editors"]);
    assert!(editors.contains("install-editor"));
    assert!(editors.contains("uninstall-editor"));
    let (exit_codes, _, _) = run_as("jqc", &["help", "exit-codes"]);
    assert!(exit_codes.contains("0"));
    assert!(exit_codes.contains("5"));
}

#[test]
fn jqc_fmt_help() {
    let (h, _, code_h) = run_as("jqc-fmt", &["-h"]);
    let (long, _, code_long) = run_as("jqc-fmt", &["--help"]);
    let (help_cmd, _, code_help) = run_as("jqc-fmt", &["help"]);

    assert_eq!(code_h, 0);
    assert_eq!(code_long, 0);
    assert_eq!(code_help, 0);
    assert_eq!(h, long, "-h and --help must print the same text");
    assert_eq!(h, help_cmd, "help subcommand must print the same text");
    assert!(h.contains("jqc-fmt - JSON/JSONC formatter"));
    assert!(h.contains("--indent"));
    assert!(h.contains("Usage:"));
}

#[test]
fn jqc_lsp_help() {
    let (h, _, code_h) = run_as("jqc-lsp", &["-h"]);
    let (long, _, code_long) = run_as("jqc-lsp", &["--help"]);
    let (help_cmd, _, code_help) = run_as("jqc-lsp", &["help"]);

    assert_eq!(code_h, 0);
    assert_eq!(code_long, 0);
    assert_eq!(code_help, 0);
    assert_eq!(h, long, "-h and --help must print the same text");
    assert_eq!(h, help_cmd, "help subcommand must print the same text");
    assert!(h.contains("jqc-lsp - JSON/JSONC language server"));
    assert!(h.contains("textDocument/formatting"));
    assert!(h.contains("textDocument/documentSymbol"));
    assert!(h.contains("Usage:"));
}

#[test]
fn editor_subcommands_help() {
    for sub in ["install-editor", "uninstall-editor", "editor-status"] {
        let (out_flag, _, code_flag) = run_as("jqc", &[sub, "--help"]);
        let (out_cmd, _, code_cmd) = run_as("jqc", &[sub, "help"]);
        assert_eq!(code_flag, 0, "{sub} --help");
        assert_eq!(code_cmd, 0, "{sub} help");
        assert_eq!(out_flag, out_cmd, "{sub}: --help and help must match");
        assert!(out_flag.contains("Usage: jqc"), "{sub}: {out_flag}");
    }
}
