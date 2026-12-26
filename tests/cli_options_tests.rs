//! Differential tests for jq CLI options added on top of the core flags:
//! `-R`/`--raw-input`, `-S`/`--sort-keys`, `-a`/`--ascii-output`,
//! `-e`/`--exit-status`, `-f`/`--from-file`, `--tab`, `--indent`,
//! `--unbuffered`, `--args`, `--jsonargs`, `$ARGS`, `-C`/`-M` color output,
//! `--seq`, `--build-configuration` and short-option clusters.
//!
//! Every case is compared against the reference `/usr/bin/jq` (stdout bytes and
//! exit code).  Skipped automatically when `jq` is not present.
//! jq's error messages/alphanumeric escapes are matched exactly, only the
//! program name prefix (`jq` vs `jqc`) is normalised.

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
    if p.is_file() { Some(p) } else { None }
}

fn run(bin: &Path, args: &[&str], input: &[u8]) -> (Vec<u8>, String, i32) {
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
        let _ = stdin.write_all(input);
    }
    let out = child.wait_with_output().expect("wait");
    (
        out.stdout,
        String::from_utf8_lossy(&out.stderr).to_string(),
        out.status.code().unwrap_or(-1),
    )
}

/// Assert `jqc args` == `jq args` on `input` (stdout bytes + exit code).
fn check(name: &str, input: &[u8], args: &[&str]) {
    let Some(jq) = jq_bin() else {
        eprintln!("skip {name}: jq reference binary not found");
        return;
    };
    let jqc = jqc_bin();
    let (jo, je, jc) = run(&jqc, args, input);
    let (qo, qe, qc) = run(&jq, args, input);
    assert_eq!(
        (jo.clone(), jc),
        (qo.clone(), qc),
        "differential mismatch for {name} args={args:?} input={input:?}\n  jqc err: {je}\n  jq err: {qe}"
    );
}

// ── -R / --raw-input ─────────────────────────────────────────────────────


#[test]
fn raw_input_lines() {
    check("r-lines", b"a\nb\n", &["-R", "."]);
    check("r-no-trailing-newline", b"a\nb", &["-R", "."]);
    check("r-empty", b"", &["-R", "."]);
    check("r-single-newline", b"\n", &["-R", "."]);
    check("r-crlf", b"a\r\nb\r\n", &["-R", "."]);
    check("r-compact", b"a\nb\n", &["-R", "-c", "."]);
    check("r-raw-output", b"a\nb\n", &["-R", "-r", "."]);
    check("r-with-filter", b"a\nb\n", &["-R", ".foo"]);
}

#[test]
fn raw_input_slurp_and_null() {
    check("rs", b"a\nb\n", &["-Rs", "."]);
    check("rs-empty", b"", &["-Rs", "."]);
    check("rs-raw", b"a\nb\n", &["-R", "-s", "-r", "."]);
    check("rn", b"a\nb\n", &["-Rn", "."]);
    check("rn-s", b"a\nb\n", &["-Rn", "-s", "."]);
    check("rs-compact", b"a\nb\n", &["-Rs", "-c", "."]);
}

// ── -S / --sort-keys ────────────────────────────────────────────────────


#[test]
fn sort_keys() {
    check("s-compact", b"{\"b\":1,\"a\":{\"z\":1,\"y\":2}}", &["-S", "-c", "."]);
    check("s-pretty", b"{\"b\":1,\"a\":{\"z\":1,\"y\":2}}", &["-S", "."]);
    check("s-filter", b"{\"b\":1,\"a\":2}", &["-S", "-c", "{b: .b, a: .a}"]);
    check("s-array", b"[{\"b\":1,\"a\":2}]", &["-S", "-c", "."]);
}

// ── -a / --ascii-output ─────────────────────────────────────────────────


#[test]
fn ascii_output() {
    check("a-accented", "café".as_bytes(), &["-a", "."]);
    check("a-emoji", "😀".as_bytes(), &["-a", "."]);
    check("a-escaped-input", b"\"caf\\u00e9\"", &["-a", "-c", "."]);
    check("a-del", b"\"\\u007f\"", &["-a", "."]);
    check("a-plain", b"{\"a\":1}", &["-a", "."]);
}

// ── --tab / --indent ────────────────────────────────────────────────────


#[test]
fn indentation_options() {
    check("tab", b"{\"a\":[1]}", &["--tab", "."]);
    check("indent-4", b"{\"a\":[1]}", &["--indent", "4", "."]);
    check("indent-0", b"{\"a\":[1]}", &["--indent", "0", "."]);
    check("indent-minus1", b"{\"a\":[1]}", &["--indent", "-1", "."]);
    check("indent-invalid-high", b"{\"a\":[1]}", &["--indent", "8", "."]);
    check("indent-invalid-word", b"{\"a\":[1]}", &["--indent", "x", "."]);
    check("indent-missing", b"{\"a\":[1]}", &["--indent"]);
    // --indent does not affect compact output
    check("indent-4-compact", b"{\"a\":[1]}", &["--indent", "4", "-c", "."]);
}

// ── -e / --exit-status ──────────────────────────────────────────────────


#[test]
fn exit_status() {
    check("e-false", b"false", &["-e", "."]);
    check("e-null", b"null", &["-e", "."]);
    check("e-true", b"true", &["-e", "."]);
    check("e-number", b"1", &["-e", "."]);
    check("e-string", b"\"x\"", &["-e", "."]);
    check("e-empty-array", b"[]", &["-e", "."]);
    check("e-no-output", b"[]", &["-e", ".[]"]);
    check("e-empty-filter", b"false", &["-e", "empty"]);
    check("e-runtime-error", b"1", &["-e", ".foo"]);
    check("e-multi-last-true", b"false\ntrue\n", &["-e", "."]);
    check("e-multi-last-false", b"true\nfalse\n", &["-e", "."]);
}

// ── -f / --from-file ────────────────────────────────────────────────────


#[test]
fn from_file() {
    let dir = env::temp_dir();
    let pid = std::process::id();
    let f1 = dir.join(format!("jqc_filter_{pid}.jq"));
    let f2 = dir.join(format!("jqc_filter2_{pid}.jq"));
    std::fs::write(&f1, ".a").unwrap();
    std::fs::write(&f2, "$ARGS").unwrap();
    let f1s = f1.to_str().unwrap();
    let f2s = f2.to_str().unwrap();

    check("f-basic", b"{\"a\":7}", &["-f", f1s]);
    check("f-compact", b"{\"a\":7}", &["-f", f1s, "-c"]);
    check("f-with-args", b"null", &["-c", "--args", "-f", f2s, "x", "y"]);
    check("f-missing-file", b"{}", &["-f", "/nonexistent/jqc-filter.jq"]);
    // Short option cluster with -f
    check("rf-cluster", b"{\"a\":7}", &["-cf", f1s]);

    let _ = std::fs::remove_file(&f1);
    let _ = std::fs::remove_file(&f2);
}

// ── --args / --jsonargs / $ARGS ─────────────────────────────────────────


#[test]
fn args_and_args_variable() {
    check("args-empty", b"null", &["-c", "$ARGS"]);
    check("args-positional", b"null", &["-c", "--args", "$ARGS", "x", "y"]);
    check(
        "args-positional-field",
        b"null",
        &["-c", "--args", "$ARGS.positional", "x", "y"],
    );
    check(
        "jsonargs",
        b"null",
        &["-c", "--jsonargs", "$ARGS", "1", "{\"a\":2}", "true"],
    );
    check(
        "args-named",
        b"null",
        &["-c", "--args", "--arg", "k", "v", "$ARGS", "p1"],
    );
    check(
        "args-named-field",
        b"null",
        &["-c", "--arg", "b", "1", "--arg", "a", "2", "$ARGS.named"],
    );
    check(
        "args-mixed-order",
        b"null",
        &["-c", "$ARGS", "--args", "p1", "p2"],
    );
}

// ── -C / -M color output ───────────────────────────────────────────────


#[test]
fn color_output() {
    check(
        "c-mixed",
        b"{\"a\":1,\"b\":\"x\",\"c\":true,\"d\":null,\"e\":[1],\"f\":false}",
        &["-C", "."],
    );
    check("c-compact", b"{\"a\":1,\"b\":\"x\"}", &["-C", "-c", "."]);
    check("c-raw", b"\"abc\"", &["-C", "-r", "."]);
    check("c-sorted", b"{\"b\":1,\"a\":2}", &["-C", "-S", "."]);
    check("c-empty-array", b"{\"a\":[]}", &["-C", "."]);
    check("c-empty-array-root", b"[]", &["-C", "."]);
    check("c-empty-object-root", b"{}", &["-C", "."]);
    check("c-mono", b"{\"a\":1}", &["-M", "."]);
    check("c-mono-after-color", b"{\"a\":1}", &["-C", "-M", "."]);
    check("c-color-after-mono", b"{\"a\":1}", &["-M", "-C", "."]);
    check("c-array", b"[1,\"a\",true,null]", &["-C", "."]);
}

// ── --seq ────────────────────────────────────────────────────────────────


#[test]
fn seq_output() {
    check("seq-num", b"\x1e1\n\x1e2\n", &["--seq", "."]);
    check("seq-compact", b"\x1e1\n\x1e2\n", &["--seq", "-c", "."]);
    check("seq-object", b"\x1e{\"a\":1}\n", &["--seq", "."]);
    check("seq-array", b"\x1e[1,2]\n", &["--seq", "-c", "."]);
}

#[test]
fn seq_input() {
    check("seq-no-rs", b"1\n2\n", &["--seq", "."]);
    check("seq-junk-before-rs", b"junk\x1e1\n", &["--seq", "-c", "."]);
    check("seq-no-newline-object", b"\x1e{\"a\":1}", &["--seq", "-c", "."]);
    check("seq-no-newline-string", b"\x1e\"x\"", &["--seq", "-c", "."]);
    check("seq-trailing-rs", b"\x1e1\n\x1e", &["--seq", "-c", "."]);
}

// ── --build-configuration / --unbuffered ────────────────────────────────


#[test]
fn build_configuration() {
    // Output text is jqc-specific (not comparable to jq's C build flags);
    // just check exit status and a sensible version string.
    // The output of jq for --build-configuration is not checked.
    let jqc = jqc_bin();
    let (out, _err, code) = run(&jqc, &["--build-configuration"], b"");
    assert_eq!(code, 0, "expected exit 0 for --build-configuration");
    let text = String::from_utf8_lossy(&out);
    assert!(text.starts_with("jqc-"), "unexpected build configuration: {text}");
}

#[test]
fn unbuffered() {
    check("unbuffered", b"{\"a\":1}", &["--unbuffered", "."]);
    check("unbuffered-multi", b"1\n2\n", &["--unbuffered", "-c", "."]);
}

// ── Short option clusters ───────────────────────────────────────────────


#[test]
fn short_option_clusters() {
    let Some(jq) = jq_bin() else {
        eprintln!("skip short_option_clusters: jq reference binary not found");
        return;
    };
    let jqc = jqc_bin();

    // Known clusters produce identical output.
    check("cluster-nc", b"{\"a\":1}", &["-nc", "."]);
    check("cluster-nr", b"\"x\"", &["-nr", "."]);
    check("cluster-rS", b"{\"b\":1,\"a\":2}", &["-rSc", "."]);
    check("cluster-Rs", b"a\nb\n", &["-Rsc", "."]);

    // Unknown option inside a cluster: message names the offending character.
    for cluster in ["-x", "-ax", "-a5", "-n5", "--nope"] {
        let (jo, je, jc) = run(&jqc, &[cluster, "."], b"1");
        let (qo, qe, qc) = run(&jq, &[cluster, "."], b"1");
        let je_norm = je.replace("jqc", "jq");
        assert_eq!((jo, je_norm, jc), (qo, qe, qc), "mismatch for {cluster}");
        assert_eq!(jc, 2, "expected exit 2 for unknown option {cluster}");
    }
}

// ── -R / -a / -S / escapes unit behaviour via CLI ───────────────────────


#[test]
fn unicode_escapes_decode_correctly() {
    // Regression: `\u00e9` must decode to U+00E9 (é), not its UTF-8 bytes.
    check("escape-bmp", b"\"\\u00e9\"", &["."]);
    check("escape-surrogate-pair", b"\"\\ud83d\\ude00\"", &["."]);
    check("escape-lone-low-surrogate", b"\"\\ude00\"", &["."]);
    check("escape-astral", "\"😀\"".as_bytes(), &["."]);

    // Lone high surrogate is a parse error in jq.
    let Some(jq) = jq_bin() else { return };
    let jqc = jqc_bin();
    let (_, je, jc) = run(&jqc, &["."], b"\"\\ud83d\"");
    let (_, qe, qc) = run(&jq, &["."], b"\"\\ud83d\"");
    let je_norm = je.replace("jqc:", "jq:");
    assert_eq!((je_norm, jc), (qe, qc));
    assert_eq!(jc, 5);
}
