//! CLI integration tests for the `--jsonc` dialect.
//!
//! For each JSONC document we assert that `jqc --jsonc .` produces output
//! identical to `jq .` run on the equivalent comment-stripped JSON — i.e.
//! comment stripping does not change jq's observable behaviour.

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

fn jq_bin() -> Option<PathBuf> {
    let p = PathBuf::from("/usr/bin/jq");
    if p.is_file() {
        Some(p)
    } else {
        None
    }
}

fn run(bin: &Path, args: &[&str], input: &str) -> (String, String, i32) {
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
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
        out.status.code().unwrap_or(-1),
    )
}

/// Assert `jqc --jsonc <args...>` on `jsonc` equals `jq <args...>` on `plain`.
fn check(jsonc: &str, plain: &str, args: &[&str]) {
    let Some(jq) = jq_bin() else {
        eprintln!("skip: jq reference binary not found");
        return;
    };
    let jqc = jqc_bin();

    let mut jqc_args = vec!["--jsonc"];
    jqc_args.extend_from_slice(args);
    let (jo, je, jc) = run(&jqc, &jqc_args, jsonc);
    let (qo, qe, qc) = run(&jq, args, plain);

    assert_eq!(
        (jo, je, jc),
        (qo, qe, qc),
        "jqc --jsonc {args:?} on {jsonc:?} should equal jq {args:?} on {plain:?}"
    );
}

#[test]
fn jsonc_line_comment() {
    check("{// c\n\"a\":1}", "{\"a\":1}", &["-c", "."]);
}

#[test]
fn jsonc_block_comment() {
    check("{\"a\":/* c */1}", "{\"a\":1}", &["-c", "."]);
}

#[test]
fn jsonc_array_comments() {
    check(
        "[\n  1, // one\n  2, /* two */\n  3\n]",
        "[\n  1,\n  2,\n  3\n]",
        &["."],
    );
}

#[test]
fn jsonc_comment_between_tokens() {
    check("{\"a\"/*k*/:/*v*/1}", "{\"a\":1}", &["-c", "."]);
}

#[test]
fn jsonc_string_slashes_preserved() {
    check(
        "{\"url\":\"http://example.com\",\"re\":\"a/*b*/c//d\"}",
        "{\"url\":\"http://example.com\",\"re\":\"a/*b*/c//d\"}",
        &["-c", "."],
    );
}

#[test]
fn jsonc_nested_comments() {
    check(
        "{\n  /* outer */\n  \"a\": {\n    // inner\n    \"b\": 2\n  }\n}",
        "{\n  \"a\": {\n    \"b\": 2\n  }\n}",
        &["."],
    );
}

#[test]
fn jsonc_pretty_matches_jq() {
    // Default (non-compact) formatting must also match jq exactly.
    check("{\"b\":2,// c\n\"a\":1}", "{\"b\":2,\"a\":1}", &["."]);
}

#[test]
fn jsonc_compact_matches_jq() {
    check("[1,// c\n2]", "[1,2]", &["-c", "."]);
}
