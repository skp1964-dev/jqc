//! Integration tests for the `jqc-fmt` personality:
//!
//! - stdin → stdout formatting (existing behaviour)
//! - multiple file inputs (as produced by a shell glob)
//! - `-i` / `--in-place` formatting with automatic `.jqc-backup` backups
//! - fault tolerance: invalid input is rejected without modifying the file,
//!   other files are still processed, backups are never lost, and file
//!   permissions are preserved.
//!
//! The `jqc-fmt` personality is selected via `argv[0]` (unix).

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

fn jqc_bin() -> PathBuf {
    env::var("CARGO_BIN_EXE_jqc")
        .ok()
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap_or(".".to_string()))
                .join("target/debug/jqc")
        })
}

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(name: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = env::temp_dir().join(format!(
        "jqc-fmt-test-{}-{}-{}",
        std::process::id(),
        name,
        n
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[cfg(unix)]
fn run_fmt(args: &[&str], input: &[u8]) -> (Vec<u8>, String, i32) {
    use std::io::Write as _;
    use std::os::unix::process::CommandExt;

    let mut child = Command::new(jqc_bin())
        .arg0("jqc-fmt")
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn jqc-fmt");
    {
        let stdin = child.stdin.as_mut().expect("stdin");
        let _ = stdin.write_all(input);
    }
    let out = child.wait_with_output().expect("wait");
    (
        out.stdout,
        String::from_utf8_lossy(&out.stderr).to_string(),
        out.status.code().unwrap_or(-1),
    )
}

#[cfg(not(unix))]
fn run_fmt(_args: &[&str], _input: &[u8]) -> (Vec<u8>, String, i32) {
    unimplemented!()
}

#[cfg(unix)]
#[test]
fn fmt_stdin_to_stdout() {
    let (out, err, code) = run_fmt(&[], b"{\"a\":1,\"b\":[1,2]}");
    assert_eq!(code, 0, "stderr: {err}");
    assert_eq!(
        String::from_utf8_lossy(&out),
        "{\n  \"a\": 1,\n  \"b\": [\n    1,\n    2\n  ]\n}\n"
    );

    // Comments preserved verbatim.
    let (out, err, code) = run_fmt(&[], b"{\"a\":1,// keep me\n\"b\":2}");
    assert_eq!(code, 0, "stderr: {err}");
    let text = String::from_utf8_lossy(&out);
    assert!(text.contains("// keep me"), "comment lost: {text}");
    assert!(text.contains("\"a\": 1"), "not formatted: {text}");
}

#[cfg(unix)]
#[test]
fn fmt_multiple_files_to_stdout() {
    let dir = temp_dir("multi-stdout");
    let f1 = dir.join("one.json");
    let f2 = dir.join("two.json");
    fs::write(&f1, "{\"a\":1}").unwrap();
    fs::write(&f2, "{\"b\":2}").unwrap();

    let (out, err, code) = run_fmt(
        &[f1.to_str().unwrap(), f2.to_str().unwrap()],
        b"",
    );
    assert_eq!(code, 0, "stderr: {err}");
    let text = String::from_utf8_lossy(&out);
    assert_eq!(
        text,
        "{\n  \"a\": 1\n}\n\n{\n  \"b\": 2\n}\n",
        "expected both files separated by a blank line"
    );

    // Inputs were not modified.
    assert_eq!(fs::read_to_string(&f1).unwrap(), "{\"a\":1}");
    assert_eq!(fs::read_to_string(&f2).unwrap(), "{\"b\":2}");
    // No backups were created without --in-place.
    assert!(!dir.join("one.json.jqc-backup").exists());

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn fmt_in_place_single_file_creates_backup() {
    let dir = temp_dir("inplace-single");
    let file = dir.join("settings.jsonc");
    let original = "{\"a\":1,// keep me\n\"b\":[1,2]}";
    fs::write(&file, original).unwrap();

    let (out, err, code) = run_fmt(&["--in-place", file.to_str().unwrap()], b"");
    assert_eq!(code, 0, "stderr: {err}");
    assert!(out.is_empty(), "in-place mode must not print formatted output");

    let formatted = fs::read_to_string(&file).unwrap();
    assert_eq!(
        formatted,
        "{\n  \"a\": 1, // keep me\n  \"b\": [\n    1,\n    2\n  ]\n}\n"
    );
    assert!(formatted.contains("// keep me"), "comment lost");

    let backup = dir.join("settings.jsonc.jqc-backup");
    assert!(backup.is_file(), "backup file was not created");
    assert_eq!(
        fs::read_to_string(&backup).unwrap(),
        original,
        "backup must contain the original content"
    );
    assert!(
        err.contains("backed up"),
        "expected backup notice on stderr, got: {err}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn fmt_in_place_short_flag_and_multiple_files() {
    let dir = temp_dir("inplace-multi");
    let f1 = dir.join("one.json");
    let f2 = dir.join("two.json");
    let f3 = dir.join("three.json");
    fs::write(&f1, "{\"a\":1}").unwrap();
    fs::write(&f2, "{\"b\":[1,2]}").unwrap();
    fs::write(&f3, "{\"c\":3}").unwrap();

    let (out, err, code) = run_fmt(
        &[
            "-i",
            f1.to_str().unwrap(),
            f2.to_str().unwrap(),
            f3.to_str().unwrap(),
        ],
        b"",
    );
    assert_eq!(code, 0, "stderr: {err}");
    assert!(out.is_empty());

    assert_eq!(fs::read_to_string(&f1).unwrap(), "{\n  \"a\": 1\n}\n");
    assert_eq!(
        fs::read_to_string(&f2).unwrap(),
        "{\n  \"b\": [\n    1,\n    2\n  ]\n}\n"
    );
    assert_eq!(fs::read_to_string(&f3).unwrap(), "{\n  \"c\": 3\n}\n");

    assert_eq!(fs::read_to_string(dir.join("one.json.jqc-backup")).unwrap(), "{\"a\":1}");
    assert_eq!(fs::read_to_string(dir.join("two.json.jqc-backup")).unwrap(), "{\"b\":[1,2]}");
    assert_eq!(fs::read_to_string(dir.join("three.json.jqc-backup")).unwrap(), "{\"c\":3}");

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn fmt_in_place_with_indent() {
    let dir = temp_dir("inplace-indent");
    let file = dir.join("data.json");
    fs::write(&file, "{\"a\":{\"b\":1}}").unwrap();

    let (_, err, code) = run_fmt(&["--in-place", "--indent", "4", file.to_str().unwrap()], b"");
    assert_eq!(code, 0, "stderr: {err}");
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "{\n    \"a\": {\n        \"b\": 1\n    }\n}\n"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn fmt_in_place_matches_stdout_output() {
    let dir = temp_dir("inplace-invariant");
    let file = dir.join("data.jsonc");
    let original = "{\"a\":1,// keep me\n\"b\":[1,2]}";
    fs::write(&file, original).unwrap();

    let (stdout, err, code) = run_fmt(&[file.to_str().unwrap()], b"");
    assert_eq!(code, 0, "stderr: {err}");

    let (_, err, code) = run_fmt(&["-i", file.to_str().unwrap()], b"");
    assert_eq!(code, 0, "stderr: {err}");

    assert_eq!(
        fs::read(&file).unwrap(),
        stdout,
        "in-place content must equal stdout output"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn fmt_in_place_already_formatted_is_noop() {
    let dir = temp_dir("inplace-noop");
    let file = dir.join("data.json");
    let formatted = "{\n  \"a\": 1\n}\n";
    fs::write(&file, formatted).unwrap();

    let (out, err, code) = run_fmt(&["--in-place", file.to_str().unwrap()], b"");
    assert_eq!(code, 0, "stderr: {err}");
    assert!(out.is_empty());
    assert_eq!(fs::read_to_string(&file).unwrap(), formatted);
    // Nothing changed: no backup is created for a no-op format.
    assert!(!dir.join("data.json.jqc-backup").exists());
    assert!(err.is_empty(), "expected no output for a no-op format: {err}");

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn fmt_in_place_preserves_first_backup() {
    let dir = temp_dir("inplace-backup-keep");
    let file = dir.join("data.json");
    let original = "{\"a\":1}";
    fs::write(&file, original).unwrap();

    // First run formats and creates the backup with the original content.
    let (_, _, code) = run_fmt(&["-i", file.to_str().unwrap()], b"");
    assert_eq!(code, 0);
    assert_eq!(fs::read_to_string(&file).unwrap(), "{\n  \"a\": 1\n}\n");
    assert_eq!(fs::read_to_string(dir.join("data.json.jqc-backup")).unwrap(), original);

    // Edit the file and format again: the existing backup is preserved.
    fs::write(&file, "{\"a\":2}").unwrap();
    let (_, _, code) = run_fmt(&["-i", file.to_str().unwrap()], b"");
    assert_eq!(code, 0);
    assert_eq!(fs::read_to_string(&file).unwrap(), "{\n  \"a\": 2\n}\n");
    assert_eq!(
        fs::read_to_string(dir.join("data.json.jqc-backup")).unwrap(),
        original,
        "existing backup must be preserved"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn fmt_in_place_invalid_file_untouched_and_others_continue() {
    let dir = temp_dir("inplace-invalid");
    let bad = dir.join("bad.json");
    let good = dir.join("good.json");
    fs::write(&bad, "{\"bad\": ").unwrap();
    fs::write(&good, "{\"good\":1}").unwrap();

    let (out, err, code) = run_fmt(
        &["-i", bad.to_str().unwrap(), good.to_str().unwrap()],
        b"",
    );
    assert_eq!(code, 5, "expected format error exit 5, got {code}; stderr: {err}");
    assert!(out.is_empty());
    assert!(err.contains("jqc-fmt: error:"), "stderr: {err}");
    assert!(err.contains("bad.json"), "stderr should name the bad file: {err}");

    // The invalid file is untouched and has no backup.
    assert_eq!(fs::read_to_string(&bad).unwrap(), "{\"bad\": ");
    assert!(!dir.join("bad.json.jqc-backup").exists());

    // The valid file was still formatted.
    assert_eq!(fs::read_to_string(&good).unwrap(), "{\n  \"good\": 1\n}\n");
    assert_eq!(fs::read_to_string(dir.join("good.json.jqc-backup")).unwrap(), "{\"good\":1}");

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn fmt_in_place_missing_file_continues() {
    let dir = temp_dir("inplace-missing");
    let good = dir.join("good.json");
    let missing = dir.join("missing.json");
    fs::write(&good, "{\"good\":1}").unwrap();

    let (_, err, code) = run_fmt(
        &["-i", missing.to_str().unwrap(), good.to_str().unwrap()],
        b"",
    );
    assert_eq!(code, 2, "expected IO error exit 2, got {code}; stderr: {err}");
    assert!(err.contains("cannot read"), "stderr: {err}");
    assert_eq!(fs::read_to_string(&good).unwrap(), "{\n  \"good\": 1\n}\n");

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn fmt_in_place_requires_files() {
    let (out, err, code) = run_fmt(&["--in-place"], b"{\"a\":1}");
    assert_eq!(code, 2);
    assert!(out.is_empty(), "must not fall back to stdin formatting");
    assert!(
        err.contains("--in-place requires at least one file"),
        "stderr: {err}"
    );
}

#[cfg(unix)]
#[test]
fn fmt_in_place_preserves_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp_dir("inplace-perms");
    let file = dir.join("secret.json");
    fs::write(&file, "{\"a\":1}").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();

    let (_, err, code) = run_fmt(&["-i", file.to_str().unwrap()], b"");
    assert_eq!(code, 0, "stderr: {err}");

    let mode = fs::metadata(&file).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "permissions changed: {mode:o}");
    assert_eq!(fs::read_to_string(&file).unwrap(), "{\n  \"a\": 1\n}\n");

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn fmt_in_place_with_dash_prefixed_file_after_double_dash() {
    let dir = temp_dir("inplace-dash");
    let file = dir.join("-weird.json");
    fs::write(&file, "{\"a\":1}").unwrap();

    // `--` makes the remaining arguments file names even if they start with `-`.
    let (_, err, code) = run_fmt(&["-i", "--", file.to_str().unwrap()], b"");
    assert_eq!(code, 0, "stderr: {err}");
    assert_eq!(fs::read_to_string(&file).unwrap(), "{\n  \"a\": 1\n}\n");
    assert_eq!(
        fs::read_to_string(dir.join("-weird.json.jqc-backup")).unwrap(),
        "{\"a\":1}"
    );

    // A relative dash-prefixed name after `--` is treated as a file name
    // (read error, exit 2), not as an unknown option.
    let (_, err, code) = run_fmt(&["-i", "--", "-does-not-exist.json"], b"");
    assert_eq!(code, 2);
    assert!(err.contains("cannot read"), "stderr: {err}");
    assert!(!err.contains("unknown option"), "stderr: {err}");

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn fmt_help_mentions_in_place() {
    let (out_h, _, code) = run_fmt(&["-h"], b"");
    let (out_help, _, code_help) = run_fmt(&["--help"], b"");
    assert_eq!(code, 0);
    assert_eq!(code_help, 0);
    assert_eq!(out_h, out_help);
    let text = String::from_utf8_lossy(&out_h);
    assert!(text.contains("-i, --in-place"), "help: {text}");
    assert!(text.contains("--indent"), "help: {text}");
    assert!(text.contains("file..."), "help: {text}");
}

#[cfg(unix)]
#[test]
fn fmt_unknown_option_is_usage_error() {
    let (_, err, code) = run_fmt(&["--bogus"], b"{}");
    assert_eq!(code, 2);
    assert!(err.contains("unknown option --bogus"), "stderr: {err}");
}
