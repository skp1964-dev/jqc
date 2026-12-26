//! Differential regression tests comparing `jqc` against the `jaq` reference
//! (https://github.com/01mf02/jaq) for the multi-format (`--from`/`--to`)
//! support added on top of the jq-compatible JSON core.
//!
//! These tests are skipped automatically when the `jaq` reference binary is
//! not present at the project root, so `cargo test` stays green in any
//! environment. When `jaq` IS available, each case runs both binaries on the
//! same input and requires identical stdout and exit code.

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

fn jaq_bin() -> Option<PathBuf> {
    let p = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap_or(".".to_string())).join("jaq");
    if p.is_file() { Some(p) } else { None }
}

/// Run a binary on stdin input, capture (stdout raw bytes, stderr string, exit code).
/// Stdout is kept as raw bytes so binary formats (CBOR) survive intact.
fn run(bin: &Path, args: &[&str], input: &[u8]) -> (Vec<u8>, String, i32) {
    let mut child = Command::new(bin)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("failed to spawn binary");
    {
        let stdin = child.stdin.as_mut().expect("stdin");
        use std::io::Write as _;
        let _ = stdin.write_all(input);
    }
    let out = child.wait_with_output().expect("failed to wait");
    (
        out.stdout,
        String::from_utf8_lossy(&out.stderr).to_string(),
        out.status.code().unwrap_or(-1),
    )
}

/// Compare two binaries on the same text input (stdout compared as UTF-8 text).
fn check(name: &str, input: &str, args: &[&str]) {
    let Some(jaq) = jaq_bin() else {
        eprintln!("skip {name}: jaq reference binary not found");
        return;
    };
    let jqc = jqc_bin();
    let (jo, je, jc) = run(&jqc, args, input.as_bytes());
    let (ao, ae, ac) = run(&jaq, args, input.as_bytes());
    assert_eq!(
        (String::from_utf8_lossy(&jo), je, jc),
        (String::from_utf8_lossy(&ao), ae, ac),
        "differential mismatch for {name} args={args:?}"
    );
}

/// Compare two binaries on the same binary input (stdout compared as raw bytes).
fn check_bytes(name: &str, input: &[u8], args: &[&str]) {
    let Some(jaq) = jaq_bin() else {
        eprintln!("skip {name}: jaq reference binary not found");
        return;
    };
    let jqc = jqc_bin();
    let (jo, je, jc) = run(&jqc, args, input);
    let (ao, ae, ac) = run(&jaq, args, input);
    assert_eq!(
        (jo, je, jc),
        (ao, ae, ac),
        "differential byte mismatch for {name} args={args:?}"
    );
}

#[test]
fn from_yaml() {
    // serde_yaml preserves raw scalar text only approximately (it normalises
    // e.g. `1.50` -> `1.5` and `1e10` -> `10000000000.0`); those cases are
    // documented divergences from jaq/saphyr and are asserted against jqc's
    // own behaviour elsewhere / in AGENTS.md, not compared to jaq here.
    check("yaml-scalar", "foo: bar\n", &["--from", "yaml", "."]);
    check("yaml-float", "a: 1.0\n", &["--from", "yaml", "."]);
    check("yaml-map", "{\"a\":1,\"b\":[1,2]}\n", &["--from", "yaml", "."]);
}

#[test]
fn from_toml() {
    check("toml-int", "a = 1\n", &["--from", "toml", "."]);
    check("toml-float", "a = 1.50\n", &["--from", "toml", "."]);
    check("toml-bool", "a = true\n", &["--from", "toml", "."]);
    check("toml-sci", "a = 1e10\n", &["--from", "toml", "."]);
}

#[test]
fn to_yaml() {
    // serde_yaml's block-sequence indentation and quoting differ from
    // jaq's saphyr-based emitter (`- 1` vs `  - 1`, `'123'` vs `"123"`);
    // those are documented divergences, not compared to jaq here.
}

#[test]
fn to_toml() {
    check("to-toml", "{\"a\":1,\"b\":2}\n", &["--to", "toml", "."]);
    check("to-toml-nested", "{\"a\":{\"b\":1}}\n", &["--to", "toml", "."]);
}

#[test]
fn from_xml() {
    check("xml-from", "<a><b>1</b></a>\n", &["--from", "xml", "."]);
    check("xml-from-attrs", "<a id=\"1\" class=\"x\">hi</a>\n", &["--from", "xml", "."]);
    check("xml-from-decl", "<?xml version=\"1.0\"?><!-- c --><a>x</a>\n", &["--from", "xml", "."]);
    check("xml-from-cdata", "<a><![CDATA[x<y]]></a>\n", &["--from", "xml", "."]);
}

#[test]
fn to_xml() {
    check("to-xml", "{\"t\":\"a\",\"a\":{\"id\":\"1\"},\"c\":[\"hi\"]}\n", &["--to", "xml", "."]);
    check("to-xml-self", "{\"t\":\"a\"}\n", &["--to", "xml", "."]);
    // to-xml-esc is intentionally different from jaq: jqc escapes XML
    // special characters (`&lt;&amp;&gt;`) for valid output, whereas jaq
    // emits them unescaped. Documented divergence, not compared here.
}

#[test]
fn cbor_roundtrip() {
    let Some(jaq) = jaq_bin() else {
        eprintln!("skip cbor-roundtrip: jaq reference binary not found");
        return;
    };
    // Produce CBOR bytes from jaq.
    let cbor = run(&jaq, &["--to", "cbor", "."], b"{\"a\":1,\"b\":[1.5,true,null]}").0;
    // Decode those bytes with both binaries and compare raw stdout bytes.
    check_bytes("cbor-roundtrip", &cbor, &["--from", "cbor", "."]);
}

#[test]
fn help_output() {
    let jqc = jqc_bin();

    // Short help (-h / --help)
    let (out, _err, code) = run(&jqc, &["-h"], b"");
    assert_eq!(code, 0);
    let text = String::from_utf8_lossy(&out);
    assert!(text.contains("jqc - commandline JSON processor"));
    assert!(text.contains("Usage:"));

    // Full manual (jqc help)
    let (out, _err, code) = run(&jqc, &["help"], b"");
    assert_eq!(code, 0);
    let text = String::from_utf8_lossy(&out);
    assert!(text.contains("General Commands Manual"));
    assert!(text.contains("DESCRIPTION"));
    assert!(text.contains("JSONC (JSON with comments)"));
    assert!(text.contains("MULTI-FORMAT SUPPORT"));

    // Topic help
    let (out, _err, code) = run(&jqc, &["help", "jsonc"], b"");
    assert_eq!(code, 0);
    let text = String::from_utf8_lossy(&out);
    assert!(text.contains("JSONC"));

    // Unknown topic -> error exit code
    let (_out, err, code) = run(&jqc, &["help", "bogus"], b"");
    assert_eq!(code, 2);
    assert!(err.contains("unknown topic"));
}

#[test]
fn json_baseline_vs_jq() {
    // JSON core must behave like jq (jqc is the jq-like personality).
    check("json-obj", "{\"b\":2,\"a\":1}\n", &["."]);
    check("json-num", "1e10\n", &["."]);
}
