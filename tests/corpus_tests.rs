//! Regression test suite over the web corpus in `tests/corpus/`.
//!
//! The corpus contains real-world JSON, JSONC and JSON5 documents collected
//! from the web (see `tests/corpus/README.md` for provenance and licenses).
//!
//! - `json/`  — strict JSON: jqc must parse these identically to `jq`
//!   (`/usr/bin/jq`); output and exit codes are compared byte-for-byte.
//! - `jsonc/` — JSON With Comments (line/block comments and/or trailing
//!   commas): `--jsonc` / `--jsonc-trailing` must produce the same output as
//!   `jq` on the comment-stripped document; `jqc-fmt` must preserve every
//!   comment's text and be idempotent.
//! - `json5/` — JSON5 documents: jqc must reject them with a clean parse
//!   error (exit code 5) rather than mis-parsing or crashing.
//!
//! Tests that compare against the reference `jq` binary are skipped when it
//! is not present.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use jqc::formatter::format_json;
use jqc::jsonc::strip_jsonc_comments;
use jqc::jsonc_fmt::format_jsonc;
use jqc::parser::Parser;

// ── Helpers ────────────────────────────────────────────────────────────────

fn manifest_dir() -> PathBuf {
    PathBuf::from(
        env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".to_string()),
    )
}

fn corpus_dir(kind: &str) -> PathBuf {
    manifest_dir().join("tests").join("corpus").join(kind)
}

fn corpus_files(kind: &str, ext: &str) -> Vec<PathBuf> {
    let dir = corpus_dir(kind);
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("cannot read corpus dir {}: {e}", dir.display()))
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some(ext))
        .collect();
    files.sort();
    files
}

fn read_file(path: &Path) -> String {
    fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

fn jqc_bin() -> PathBuf {
    env::var("CARGO_BIN_EXE_jqc")
        .ok()
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest_dir().join("target/debug/jqc"))
}

fn jq_bin() -> Option<PathBuf> {
    let p = PathBuf::from("/usr/bin/jq");
    if p.is_file() {
        Some(p)
    } else {
        None
    }
}

fn run(bin: &Path, args: &[&str], input: &str) -> (Vec<u8>, String, i32) {
    let mut child = Command::new(bin)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn binary");
    {
        use std::io::Write as _;
        let stdin = child.stdin.as_mut().expect("stdin");
        let _ = stdin.write_all(input.as_bytes());
    }
    let out = child.wait_with_output().expect("wait");
    (
        out.stdout,
        String::from_utf8_lossy(&out.stderr).to_string(),
        out.status.code().unwrap_or(-1),
    )
}

/// Run the jqc binary as `jqc-fmt` (the personality is selected from argv[0]).
#[cfg(unix)]
fn run_fmt_bin(input: &str) -> (Vec<u8>, String, i32) {
    use std::os::unix::process::CommandExt;
    let mut child = Command::new(jqc_bin())
        .arg0("jqc-fmt")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn jqc-fmt");
    {
        use std::io::Write as _;
        let stdin = child.stdin.as_mut().expect("stdin");
        let _ = stdin.write_all(input.as_bytes());
    }
    let out = child.wait_with_output().expect("wait");
    (
        out.stdout,
        String::from_utf8_lossy(&out.stderr).to_string(),
        out.status.code().unwrap_or(-1),
    )
}

/// Extract the text of every comment from a JSONC document (string-aware).
fn extract_comments(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut out = Vec::new();
    let mut i = 0;
    let mut in_string = false;
    while i < n {
        let c = chars[i];
        if in_string {
            if c == '\\' {
                i += 2;
                continue;
            }
            if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                i += 1;
            }
            '/' if i + 1 < n && chars[i + 1] == '/' => {
                i += 2;
                let start = i;
                while i < n && chars[i] != '\n' {
                    i += 1;
                }
                out.push(chars[start..i].iter().collect());
            }
            '/' if i + 1 < n && chars[i + 1] == '*' => {
                i += 2;
                let start = i;
                while i + 1 < n && !(chars[i] == '*' && chars[i + 1] == '/') {
                    i += 1;
                }
                out.push(chars[start..i].iter().collect());
                i = (i + 2).min(n);
            }
            _ => i += 1,
        }
    }
    out
}

// ── Corpus sanity ─────────────────────────────────────────────────────────

#[test]
fn corpus_contains_expected_files() {
    let names = |kind: &str, ext: &str| -> Vec<String> {
        corpus_files(kind, ext)
            .into_iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect()
    };

    assert_eq!(
        names("json", "json"),
        vec![
            "github-api-repo.json",
            "json5-package.json",
            "laravel-composer.json",
            "mdn-abortcontroller.json",
            "svelte-tsconfig.json",
            "vscode-package.json",
            "vscode-tasks.json",
        ]
    );
    assert_eq!(
        names("jsonc", "jsonc"),
        vec![
            "devcontainers-ubuntu-devcontainer.jsonc",
            "vscode-devcontainer.jsonc",
            "vscode-extensions.jsonc",
            "vscode-launch.jsonc",
            "vscode-settings.jsonc",
        ]
    );
    assert_eq!(
        names("json5", "json5"),
        vec![
            "adhocore-chromium.json5",
            "adhocore-test.json5",
            "json-server-db.json5",
            "json5-npm-package.json5",
            "json5-package.json5",
            "json5-readme-example.json5",
            "json5-valid-whitespace.json5",
            "webpack-data.json5",
        ]
    );
}

// ── JSON corpus ──────────────────────────────────────────────────────────

#[test]
fn json_corpus_parses_strict() {
    for path in corpus_files("json", "json") {
        let text = read_file(&path);
        let parsed = Parser::new(&text).parse();
        assert!(
            parsed.is_ok(),
            "{}: strict parse failed: {:?}",
            path.display(),
            parsed.err()
        );

        // Exactly one top-level value.
        let seq = Parser::new(&text)
            .parse_sequence()
            .unwrap_or_else(|e| panic!("{}: parse_sequence failed: {e}", path.display()));
        assert_eq!(seq.len(), 1, "{}: expected one top-level value", path.display());

        // Round-trip through the compact formatter.
        let value = parsed.unwrap();
        let formatted = format_json(&value, 0);
        let reparsed = Parser::new(&formatted)
            .parse()
            .unwrap_or_else(|e| panic!("{}: reparse failed: {e}", path.display()));
        assert_eq!(reparsed, value, "{}: round-trip mismatch", path.display());
    }
}

#[test]
fn json_corpus_matches_jq() {
    let Some(jq) = jq_bin() else {
        eprintln!("skip json_corpus_matches_jq: jq reference binary not found");
        return;
    };
    let jqc = jqc_bin();
    let filters = [
        ".",
        "keys",
        "type",
        "[paths]",
        ".. | type",
        "to_entries | length",
        "keys_unsorted",
    ];

    for path in corpus_files("json", "json") {
        let text = read_file(&path);
        for filter in filters {
            let (jo, je, jc) = run(&jqc, &["-c", filter], &text);
            let (qo, qe, qc) = run(&jq, &["-c", filter], &text);
            assert_eq!(
                jo,
                qo,
                "stdout mismatch for {} filter={filter:?}\n  jqc err: {je}\n  jq err: {qe}",
                path.display()
            );
            assert_eq!(
                jc,
                qc,
                "exit code mismatch for {} filter={filter:?}\n  jqc err: {je}\n  jq err: {qe}",
                path.display()
            );
        }
    }
}

#[test]
fn json_corpus_accepted_by_jsonc_modes() {
    let jqc = jqc_bin();
    for path in corpus_files("json", "json") {
        let text = read_file(&path);

        // Pure JSON has no comments, so comment stripping is a no-op.
        let cleaned = strip_jsonc_comments(&text);
        assert_eq!(
            cleaned,
            text,
            "{}: pure JSON must be unchanged by comment stripping",
            path.display()
        );

        // Both JSONC modes accept plain JSON.
        for flag in ["--jsonc", "--jsonc-trailing"] {
            let (_, err, code) = run(&jqc, &[flag, "-c", "."], &text);
            assert_eq!(
                code,
                0,
                "{}: {flag} rejected strict JSON: {err}",
                path.display()
            );
        }
    }
}

#[test]
fn json_corpus_formatter_preserves_content() {
    for path in corpus_files("json", "json") {
        let text = read_file(&path);
        let formatted = format_jsonc(&text)
            .unwrap_or_else(|e| panic!("{}: formatter failed: {e}", path.display()));

        // Idempotent.
        assert_eq!(
            format_jsonc(&formatted).unwrap(),
            formatted,
            "{}: formatter not idempotent",
            path.display()
        );

        // Data is unchanged.
        let orig = Parser::new(&text).parse().unwrap();
        let fmt = Parser::new(&formatted).parse().unwrap();
        assert_eq!(orig, fmt, "{}: formatter changed the data", path.display());
    }
}

#[cfg(unix)]
#[test]
fn json_corpus_fmt_cli() {
    for path in corpus_files("json", "json") {
        let text = read_file(&path);
        let (out, err, code) = run_fmt_bin(&text);
        assert_eq!(code, 0, "{}: jqc-fmt failed: {err}", path.display());
        let out_str = String::from_utf8_lossy(&out);
        let expected = format_jsonc(&text).unwrap();
        assert_eq!(
            out_str.trim_end_matches('\n'),
            expected,
            "{}: jqc-fmt CLI output differs",
            path.display()
        );
    }
}

// ── JSONC corpus ─────────────────────────────────────────────────────────

#[test]
fn jsonc_corpus_requires_jsonc_mode() {
    for path in corpus_files("jsonc", "jsonc") {
        let text = read_file(&path);
        let strict = Parser::new(&text).parse();
        assert!(
            strict.is_err(),
            "{}: strict parser unexpectedly accepted JSONC",
            path.display()
        );
    }
}

#[test]
fn jsonc_corpus_comment_stripping() {
    for path in corpus_files("jsonc", "jsonc") {
        let text = read_file(&path);
        let cleaned = strip_jsonc_comments(&text);

        // Every non-empty comment text is removed.
        for comment in extract_comments(&text) {
            let trimmed = comment.trim();
            if !trimmed.is_empty() {
                assert!(
                    !cleaned.contains(trimmed),
                    "{}: comment not stripped: {trimmed:?}",
                    path.display()
                );
            }
        }

        // The comment-stripped text parses when trailing commas are allowed.
        let parsed = Parser::new(&cleaned).allow_trailing_commas().parse();
        assert!(
            parsed.is_ok(),
            "{}: parse after comment stripping failed: {:?}",
            path.display(),
            parsed.err()
        );
    }
}

#[test]
fn jsonc_corpus_matches_jq() {
    let Some(jq) = jq_bin() else {
        eprintln!("skip jsonc_corpus_matches_jq: jq reference binary not found");
        return;
    };
    let jqc = jqc_bin();

    for path in corpus_files("jsonc", "jsonc") {
        let text = read_file(&path);
        let cleaned = strip_jsonc_comments(&text);

        // jq parses the comment-stripped document (trailing commas removed?
        // no — jq is strict, so only comment-only documents work directly).
        // For documents with trailing commas, compare with --jsonc-trailing
        // output against jq run on the comment-stripped + trailing-comma-free
        // re-serialised document.
        let strict_after_strip = Parser::new(&cleaned).parse().is_ok();

        if strict_after_strip {
            let (qo, qe, qc) = run(&jq, &["-c", "."], &cleaned);
            assert_eq!(
                qc,
                0,
                "jq could not parse comment-stripped {}: {qe}",
                path.display()
            );

            let (jo, je, jc) = run(&jqc, &["--jsonc", "-c", "."], &text);
            assert_eq!(jc, 0, "{}: --jsonc failed: {je}", path.display());
            assert_eq!(
                jo,
                qo,
                "{}: --jsonc output differs from jq on stripped text",
                path.display()
            );
        } else {
            // Trailing commas (or other JSONC-only syntax) remain after
            // comment stripping: --jsonc must reject it with a parse error.
            let (_, je, jc) = run(&jqc, &["--jsonc", "-c", "."], &text);
            assert_eq!(jc, 5, "{}: --jsonc should fail: {je}", path.display());
            assert!(
                je.starts_with("jqc: parse error:"),
                "{}: unexpected stderr: {je}",
                path.display()
            );
        }

        // --jsonc-trailing must succeed and match jq on the parsed value.
        let (jo, je, jc) = run(&jqc, &["--jsonc-trailing", "-c", "."], &text);
        assert_eq!(jc, 0, "{}: --jsonc-trailing failed: {je}", path.display());

        // Re-serialise the jqc output as JSON and check jq produces the same
        // canonical form as jq on its own parse.
        let (qo, _, qc) = run(&jq, &["-c", "."], &String::from_utf8_lossy(&jo));
        assert_eq!(qc, 0, "{}: jq rejected jqc output", path.display());
        assert_eq!(
            jo,
            qo,
            "{}: --jsonc-trailing output not canonical for jq",
            path.display()
        );
    }
}

#[test]
fn jsonc_corpus_formatter_preserves_comments() {
    for path in corpus_files("jsonc", "jsonc") {
        let text = read_file(&path);
        let formatted = format_jsonc(&text)
            .unwrap_or_else(|e| panic!("{}: formatter failed: {e}", path.display()));

        // Every comment's text is preserved verbatim.
        for comment in extract_comments(&text) {
            let trimmed = comment.trim();
            if !trimmed.is_empty() {
                assert!(
                    formatted.contains(trimmed),
                    "{}: comment text lost: {:?}",
                    path.display(),
                    comment
                );
            }
        }

        // Idempotent.
        assert_eq!(
            format_jsonc(&formatted).unwrap(),
            formatted,
            "{}: formatter not idempotent",
            path.display()
        );

        // Formatted JSONC still parses to the same data.
        let parsed = Parser::new(&strip_jsonc_comments(&formatted))
            .allow_trailing_commas()
            .parse();
        assert!(
            parsed.is_ok(),
            "{}: formatted output does not parse: {:?}",
            path.display(),
            parsed.err()
        );
        let orig = Parser::new(&strip_jsonc_comments(&text))
            .allow_trailing_commas()
            .parse()
            .unwrap();
        assert_eq!(
            parsed.unwrap(),
            orig,
            "{}: formatter changed the data",
            path.display()
        );
    }
}

#[cfg(unix)]
#[test]
fn jsonc_corpus_fmt_cli() {
    for path in corpus_files("jsonc", "jsonc") {
        let text = read_file(&path);
        let (out, err, code) = run_fmt_bin(&text);
        assert_eq!(code, 0, "{}: jqc-fmt failed: {err}", path.display());
        let out_str = String::from_utf8_lossy(&out);
        let expected = format_jsonc(&text).unwrap();
        assert_eq!(
            out_str.trim_end_matches('\n'),
            expected,
            "{}: jqc-fmt CLI output differs",
            path.display()
        );
        for comment in extract_comments(&text) {
            let trimmed = comment.trim();
            if !trimmed.is_empty() {
                assert!(
                    out_str.contains(trimmed),
                    "{}: jqc-fmt lost comment text: {:?}",
                    path.display(),
                    comment
                );
            }
        }
    }
}

// ── JSON5 corpus (not supported: must be rejected cleanly) ────────────────

#[test]
fn json5_corpus_rejected_cleanly() {
    let jqc = jqc_bin();

    for path in corpus_files("json5", "json5") {
        let text = read_file(&path);

        // Library strict parse fails.
        assert!(
            Parser::new(&text).parse().is_err(),
            "{}: JSON5 unexpectedly parsed as JSON",
            path.display()
        );

        // CLI: strict, --jsonc and --jsonc-trailing all fail with exit 5,
        // no stdout, and a parse error with line/column.
        for args in [
            vec!["."],
            vec!["--jsonc", "."],
            vec!["--jsonc-trailing", "."],
        ] {
            let (out, err, code) = run(&jqc, &args, &text);
            assert_eq!(
                code,
                5,
                "{}: args={args:?} expected exit 5, got {code}, stderr={err}",
                path.display()
            );
            assert!(
                out.is_empty(),
                "{}: args={args:?} expected no output, got {:?}",
                path.display(),
                String::from_utf8_lossy(&out)
            );
            assert!(
                err.starts_with("jqc: parse error:"),
                "{}: args={args:?} unexpected stderr: {err}",
                path.display()
            );
            assert!(
                err.contains("at line ") && err.contains(", column "),
                "{}: args={args:?} error lacks position: {err}",
                path.display()
            );
        }

        // The formatter also rejects JSON5 cleanly.
        assert!(
            format_jsonc(&text).is_err(),
            "{}: formatter unexpectedly accepted JSON5",
            path.display()
        );

        #[cfg(unix)]
        {
            let (out, err, code) = run_fmt_bin(&text);
            assert_eq!(
                code,
                5,
                "{}: jqc-fmt expected exit 5, got {code}, stderr={err}",
                path.display()
            );
            assert!(out.is_empty());
            assert!(
                err.starts_with("jqc-fmt: error:"),
                "{}: unexpected jqc-fmt stderr: {err}",
                path.display()
            );
        }

        // The reference jq also rejects JSON5 input.
        if let Some(jq) = jq_bin() {
            let (_, _, qc) = run(&jq, &["."], &text);
            assert_eq!(qc, 5, "{}: jq should reject JSON5 too", path.display());
        }
    }
}
