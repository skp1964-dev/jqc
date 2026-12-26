//! Differential tests for jq CLI flags that affect input reading (`-s`/slurp)
//! and output writing (`-r`/`-j`/`--raw-output0`), verified byte-for-byte
//! against the reference `/usr/bin/jq`.
//!
//! Skipped automatically when the `jq` reference binary is not present.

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

/// Assert `jqc args` == `jq args` on `input` (stdout compared as raw bytes).
fn check(name: &str, input: &str, args: &[&str]) {
    let Some(jq) = jq_bin() else {
        eprintln!("skip {name}: jq reference binary not found");
        return;
    };
    let jqc = jqc_bin();
    let (jo, je, jc) = run(&jqc, args, input);
    let (qo, qe, qc) = run(&jq, args, input);
    assert_eq!(
        (jo, je, jc),
        (qo, qe, qc),
        "differential mismatch for {name} args={args:?} input={input:?}"
    );
}

#[test]
fn raw_output_string() {
    check("r-string", "\"foo\"", &["-r", "."]);
    check("r-escaped", "\"a\\nb\"", &["-r", "."]);
    check("r-empty-string", "\"\"", &["-r", "."]);
    check("r-unicode", "\"café\"", &["-r", "."]);
}

#[test]
fn raw_output_non_string_unchanged() {
    check("r-object", "{\"a\":1}", &["-r", "."]);
    check("r-array", "[1,2]", &["-r", "."]);
    check("r-number", "123", &["-r", "."]);
    check("r-bool", "true", &["-r", "."]);
    check("r-null", "null", &["-r", "."]);
}

#[test]
fn raw_output_with_compact() {
    check("r-c-string", "\"foo\"", &["-c", "-r", "."]);
    check("r-c-object", "{\"a\":1}", &["-c", "-r", "."]);
}

#[test]
fn join_output() {
    // -j implies -r and suppresses the trailing newline.
    check("j-string", "\"foo\"", &["-j", "."]);
}

#[test]
fn raw_output0() {
    // --raw-output0 implies -r and writes NUL after each output.
    check("r0-string", "\"foo\"", &["--raw-output0", "."]);
}

#[test]
fn multiple_inputs() {
    // jq reads multiple JSON texts from the input by default.
    check("multi-int", "1 2 3", &["-c", "."]);
    check("multi-obj", "{\"a\":1}{\"b\":2}", &["-c", "."]);
    check("multi-mixed", "1 true null \"s\"", &["-c", "."]);
}

#[test]
fn slurp() {
    check("slurp", "1 2 3", &["-s", "."]);
    check("slurp-compact", "1 2 3", &["-s", "-c", "."]);
    check("slurp-objects", "{\"a\":1}{\"b\":2}", &["-s", "-c", "."]);
    check("slurp-empty", "", &["-s", "."]);
    check("slurp-single", "42", &["-s", "-c", "."]);
}

#[test]
fn null_input_with_slurp() {
    // `-n` wins over `-s` for the `.` filter: the single input is `null`.
    check("n-s", "", &["-n", "-s", "."]);
    check("n", "", &["-n", "."]);
}

#[test]
fn slurp_multiple_strings_raw() {
    // Slurp wraps strings in an array, so -r (which only affects strings)
    // still serialises the array as JSON.
    check("slurp-r", "\"a\" \"b\"", &["-s", "-c", "."]);
}

#[test]
fn stream_mode() {
    check("stream-scalar", "\"a\"", &["--stream", "."]);
    check("stream-num", "42", &["--stream", "."]);
    check("stream-array", "[1,2]", &["--stream", "."]);
    check("stream-obj", "{\"a\":1,\"b\":[2,3]}", &["--stream", "."]);
    check(
        "stream-nested-empty",
        "{\"a\":{},\"b\":[],\"c\":[[1]]}",
        &["--stream", "."],
    );
    check("stream-empty-array", "[]", &["--stream", "."]);
    check("stream-empty-obj", "{}", &["--stream", "."]);
    check("stream-compact", "{\"a\":1,\"b\":[2,3]}", &["-c", "--stream", "."]);
    check("stream-multi", "1 2", &["--stream", "."]);
    check("stream-slurp", "1 2", &["-s", "--stream", "."]);
}

#[test]
fn arg_and_argjson() {
    // Variables are defined but unused by the identity filter, so output is
    // unchanged (byte-identical to jq).
    check("arg", "1", &["--arg", "foo", "bar", "."]);
    check("arg-obj", "1", &["--argjson", "foo", "{\"a\":1}", "."]);
    check("arg-num", "1", &["--argjson", "foo", "42", "."]);
    check("arg-null", "1", &["--argjson", "foo", "null", "."]);
    check("arg-multi", "1 2", &["--arg", "a", "1", "--argjson", "b", "2", "."]);
}

#[test]
fn slurpfile_and_rawfile() {
    let dir = env::temp_dir();
    let json_file = dir.join(format!("jqc_slurpfile_{}.json", std::process::id()));
    let raw_file = dir.join(format!("jqc_rawfile_{}.txt", std::process::id()));
    std::fs::write(&json_file, "[1,2]").unwrap();
    std::fs::write(&raw_file, "hello\nworld").unwrap();

    let json_path = json_file.to_str().unwrap();
    let raw_path = raw_file.to_str().unwrap();
    check("slurpfile", "1", &["--slurpfile", "foo", json_path, "."]);
    check("slurpfile-multi", "1 2", &["--slurpfile", "foo", json_path, "."]);
    check("rawfile", "1", &["--rawfile", "foo", raw_path, "."]);

    let _ = std::fs::remove_file(&json_file);
    let _ = std::fs::remove_file(&raw_file);
}

#[test]
fn arg_error_exit_codes() {
    // Error cases: exit codes match jq (2 for bad option/JSON, etc.).
    let Some(jq) = jq_bin() else {
        eprintln!("skip: jq reference binary not found");
        return;
    };
    let jqc = jqc_bin();

    for (name, args, input) in [
        ("argjson-invalid", vec!["--argjson", "foo", "x", "."], "1"),
        ("argjson-missing", vec!["--argjson", "foo", "."], "1"),
        ("arg-missing", vec!["--arg", "foo"], "1"),
        ("slurpfile-missing", vec!["--slurpfile", "foo", "/nonexistent/jqc", "."], "1"),
        ("rawfile-missing", vec!["--rawfile", "foo", "/nonexistent/jqc", "."], "1"),
    ] {
        let (_, _, qc) = run(&jq, &args, input);
        let (_, _, cc) = run(&jqc, &args, input);
        assert_eq!(qc, cc, "exit code mismatch for {name}");
        assert_ne!(cc, 0, "expected non-zero exit for {name}");
    }
}
