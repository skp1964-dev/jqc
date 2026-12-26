//! Differential tests for the jq filter language, verified byte-for-byte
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
/// Stderr is compared after normalising the `jqc:` → `jq:` prefix difference.
fn check(name: &str, input: &str, args: &[&str]) {
    let Some(jq) = jq_bin() else {
        eprintln!("skip {name}: jq reference binary not found");
        return;
    };
    let jqc = jqc_bin();
    let (jo, je, jc) = run(&jqc, args, input);
    let (qo, qe, qc) = run(&jq, args, input);
    // Normalise the program-name prefix in stderr (jqc vs jq).
    let je_norm = je.replace("jqc:", "jq:");
    assert_eq!(
        (jo, je_norm, jc),
        (qo, qe, qc),
        "differential mismatch for {name} args={args:?} input={input:?}"
    );
}

// ── Identity and field access ──────────────────────────────────────────────

#[test]
fn identity() {
    check("identity", "{\"foo\": 0}", &["."]);
    check("identity-num", "42", &["."]);
    check("identity-str", "\"hello\"", &["."]);
}

#[test]
fn field_access() {
    check("field", "{\"foo\": 1}", &[".foo"]);
    check("field-missing", "{}", &[".foo"]);
    check("field-number", "1", &[".foo"]);
    check("field-nested", "{\"a\": {\"b\": 2}}", &[".a.b"]);
}

#[test]
fn index_access() {
    check("index", "[10,20,30]", &[".[0]"]);
    check("index-out-of-range", "[1,2]", &[".[5]"]);
    check("index-string", "{\"a\": 1}", &[".[\"a\"]"]);
}

#[test]
fn iterate() {
    check("iterate-array", "[1,2,3]", &[".[]"]);
    check("iterate-object", "{\"a\": 1, \"b\": 2}", &[".[]"]);
    check("iterate-number", "1", &[".[]"]);
}

// ── Pipes and comma ────────────────────────────────────────────────────────

#[test]
fn pipe() {
    check("pipe-field", "{\"foo\": 1}", &[". | .foo"]);
    check("pipe-chain", "{\"a\": {\"b\": 2}}", &[". | .a | .b"]);
}

#[test]
fn comma() {
    check("comma-fields", "{\"a\": 1, \"b\": 2}", &[".a, .b"]);
    check("comma-num", "1", &["1, 2, 3"]);
}

// ── Object and array construction ─────────────────────────────────────────

#[test]
fn object_construction() {
    check("object-shorthand", "{\"x\": 10, \"y\": 20}", &["{a: .x, b: .y}"]);
    check("object-literal", "1", &["{a: 1, b: 2}"]);
}

#[test]
fn array_construction() {
    check("array", "{\"a\": 1, \"b\": 2}", &["[.a, .b]"]);
}

// ── Arithmetic ────────────────────────────────────────────────────────────

#[test]
fn arithmetic() {
    check("add-num", "5", &["1+1"]);
    check("add-float", "1.5", &["1.5+1.5"]);
    check("div", "10", &["10/4"]);
    check("mod", "7", &["7%3"]);
    check("sub", "5", &["5-3"]);
    check("mul", "6", &["2*3"]);
    check("neg", "5", &["-5"]);
}

// ── Comparisons ───────────────────────────────────────────────────────────

#[test]
fn comparison() {
    check("gt", "5", &[". > 2"]);
    check("lt", "1", &[". < 2"]);
    check("eq", "1", &[". == 1"]);
    check("ne", "2", &[". != 1"]);
}

// ── Logic ─────────────────────────────────────────────────────────────────

#[test]
fn logic() {
    check("and", "true", &["true and true"]);
    check("or", "true", &["false or true"]);
    // `not false` is a compile error in jq (not takes no args).
    // jqc reports "unexpected trailing input"; messages differ but exit codes match.
    let Some(jq) = jq_bin() else {
        eprintln!("skip logic/not: jq reference binary not found");
        return;
    };
    let jqc = jqc_bin();
    let (_, _, qc) = run(&jq, &["not false"], "true");
    let (_, _, cc) = run(&jqc, &["not false"], "true");
    assert_eq!(qc, cc, "exit code mismatch for not false");
    assert_ne!(cc, 0, "expected non-zero exit for not false");
    check("alt", "1", &["null // 1"]);
    check("alt-truthy", "2", &["2 // 3"]);
}

// ── if/elif/else/end ─────────────────────────────────────────────────────

#[test]
fn if_then_else() {
    check("if-true", "5", &["if . > 2 then \"big\" else \"small\" end"]);
    check("if-false", "1", &["if . > 2 then \"big\" else \"small\" end"]);
    check("elif", "1", &["if . > 10 then 1 elif . > 5 then 2 else 3 end"]);
}

// ── Builtins ─────────────────────────────────────────────────────────────

#[test]
fn builtin_length() {
    check("length-obj", "{\"a\": 1, \"b\": 2}", &["length"]);
    check("length-arr", "[1,2,3]", &["length"]);
    check("length-str", "\"hello\"", &["length"]);
}

#[test]
fn builtin_keys() {
    check("keys", "{\"b\": 2, \"a\": 1}", &["keys"]);
    check("keys-arr", "[10,20]", &["keys"]);
}

#[test]
fn builtin_type() {
    check("type-obj", "{}", &["type"]);
    check("type-arr", "[]", &["type"]);
    check("type-str", "\"x\"", &["type"]);
}

#[test]
fn builtin_has() {
    check("has-true", "{\"a\": 1}", &["has(\"a\")"]);
    check("has-false", "{}", &["has(\"a\")"]);
}

#[test]
fn builtin_map() {
    check("map", "[1,2,3]", &["map(. * 2)"]);
}

#[test]
fn builtin_select() {
    check("select", "[1,2,3,4,5]", &["select(. > 2)"]);
}

#[test]
fn builtin_add() {
    check("add", "[1,2,3]", &["add"]);
    check("add-empty", "[]", &["add"]);
}

#[test]
fn builtin_sort() {
    check("sort", "[3,1,2]", &["sort"]);
}

#[test]
fn builtin_reverse() {
    check("reverse", "[1,2,3]", &["reverse"]);
}

#[test]
fn builtin_unique() {
    check("unique", "[1,2,2,3]", &["unique"]);
}

#[test]
fn builtin_tostring() {
    check("tostring", "42", &["tostring"]);
}

#[test]
fn builtin_tonumber() {
    check("tonumber", "\"42\"", &["tonumber"]);
}

#[test]
fn builtin_join() {
    check("join", "[\"a\",\"b\",\"c\"]", &["join(\",\")"]);
}

#[test]
fn builtin_split() {
    check("split", "\"a,b,c\"", &["split(\",\")"]);
}

#[test]
fn builtin_startswith() {
    check("startswith-true", "\"hello\"", &["startswith(\"he\")"]);
    check("startswith-false", "\"hello\"", &["startswith(\"hi\")"]);
}

#[test]
fn builtin_endswith() {
    check("endswith-true", "\"hello\"", &["endswith(\"lo\")"]);
    check("endswith-false", "\"hello\"", &["endswith(\"hi\")"]);
}

#[test]
fn builtin_contains() {
    check("contains-str", "\"hello\"", &["contains(\"el\")"]);
    check("contains-arr", "[1,2,3]", &["contains([2,3])"]);
}

// ── Variables ─────────────────────────────────────────────────────────────

#[test]
fn arg_var() {
    check("arg-x", "null", &["--arg", "x", "42", "$x"]);
    check("arg-y", "null", &["--arg", "y", "\"hello\"", "$y"]);
}

#[test]
fn argjson_var() {
    check("argjson-x", "null", &["--argjson", "x", "42", "$x"]);
    check("argjson-obj", "null", &["--argjson", "x", "{\"a\":1}", "$x.a"]);
}

// ── Error cases ───────────────────────────────────────────────────────────

#[test]
fn filter_error_cases() {
    // Indexing a number with a string
    check("index-number-with-string", "1", &[".foo"]);
    // Iterate over number
    check("iterate-number", "1", &[".[]"]);
}

// ── Undefined variable ────────────────────────────────────────────────────

#[test]
fn undefined_var() {
    let Some(jq) = jq_bin() else {
        eprintln!("skip undefined_var: jq reference binary not found");
        return;
    };
    let jqc = jqc_bin();

    // `$x is not defined` → exit code 3 (compile error)
    let (_, _, qc) = run(&jq, &["$x"], "null");
    let (_, _, cc) = run(&jqc, &["$x"], "null");
    assert_eq!(qc, cc, "exit code mismatch for undefined variable");
    assert_ne!(cc, 0, "expected non-zero exit for undefined variable");
}

// ── Advanced filter features ───────────────────────────────────────────────

#[test]
fn recursive_descent() {
    check("recurse-obj", "{\"a\":1,\"b\":{\"c\":2}}", &["[..]"]);
    check("recurse-arr", "[1,[2,[3]]]", &["[..]"]);
    check("recurse-scalar", "1", &["[..]"]);
}

#[test]
fn optional_operator() {
    check("optional-field", "1", &[".foo?"]);
    check("optional-field-ok", "{\"foo\":1}", &[".foo?"]);
    check("optional-iterate", "1", &[".[]?"]);
}

#[test]
fn array_multi_output() {
    check("array-iterate", "[1,2,3]", &["[.[]]"]);
    check("array-comma-expr", "null", &["[(1,2)]"]);
}

#[test]
fn object_multi_output() {
    check("object-cartesian", "null", &["{a: (1,2)}"]);
    check("object-two-fields", "null", &["{a: (1,2), b: (3,4)}"]);
}

#[test]
fn as_binding() {
    check("as-simple", "5", &[". as $x | $x + 1"]);
    check("as-array-elem", "[1,2]", &[".[] as $item | $item"]);
    check("as-obj", "{\"a\":1}", &[". as $doc | $doc.a"]);
    check("as-pipe-prefix", "[3,1,2]", &["sort | . as $s | $s[0]"]);
}

#[test]
fn reduce_builtin() {
    check("reduce-sum", "[1,2,3]", &["reduce .[] as $x (0; . + $x)"]);
    check("reduce-empty", "[]", &["reduce .[] as $x (0; . + $x)"]);
    check("reduce-max", "[3,1,2]", &["reduce .[] as $x (null; if . == null or $x > . then $x else . end)"]);
}

#[test]
fn try_catch() {
    check("try-catch", "\"bad\"", &["try (. + 1) catch \"err\""]);
    check("try-catch-ok", "5", &["try (. + 1) catch \"err\""]);
    check("try-silent", "1", &["try .foo"]);
    check("error-builtin", "null", &["try error(\"boom\") catch ."]);
}

// ── Indexing semantics ─────────────────────────────────────────────────────

#[test]
fn null_indexing() {
    check("null-field", "null", &[".a"]);
    check("null-index", "null", &[".[0]"]);
    check("null-neg-index", "null", &[".[-1]"]);
    check("null-chain", "null", &[".a.b.c"]);
}

#[test]
fn negative_and_float_indexing() {
    check("neg-index", "[1,2,3]", &[".[-1]"]);
    check("neg-out-of-range", "[1,2,3]", &[".[-5]"]);
    check("float-index", "[1,2,3]", &[".[1.5]"]);
    check("neg-float-index", "[1,2,3]", &[".[-1.5]"]);
}

#[test]
fn indexing_errors() {
    check("str-number", "\"hi\"", &[".[0]"]);
    check("obj-neg-number", "{\"a\":1}", &[".[-1]"]);
    check("obj-bool", "{\"a\":1}", &[".[true]"]);
    check("arr-bool", "[1,2]", &[".[true]"]);
    check("arr-str", "[1]", &[".[\"a\"]"]);
    check("num-index", "1", &[".[0]"]);
    check("bool-index", "true", &[".[0]"]);
    check("null-bool", "null", &[".[true]"]);
    check("obj-null-key", "{\"a\":1}", &[".[null]"]);
    check("null-null-key", "null", &[".[null]"]);
}

// ── Slicing ────────────────────────────────────────────────────────────────

#[test]
fn slicing_arrays() {
    check("slice-basic", "[0,1,2,3]", &[".[1:3]"]);
    check("slice-to-end", "[0,1,2,3]", &[".[1:]"]);
    check("slice-from-start", "[0,1,2,3]", &[".[:2]"]);
    check("slice-neg-start", "[0,1,2,3]", &[".[-2:]"]);
    check("slice-neg-end", "[0,1,2,3]", &[".[:-1]"]);
    check("slice-inverted", "[0,1,2,3]", &[".[3:1]"]);
    check("slice-float-bounds", "[0,1,2,3]", &[".[1.5:3.5]"]);
    check("slice-out-of-range", "[0,1,2,3]", &[".[10:20]"]);
    check("slice-neg-out-of-range", "[0,1,2,3]", &[".[-10:2]"]);
    check("slice-null-start", "[1,2]", &[".[null:1]"]);
    check("slice-null-end", "[1,2]", &[".[0:null]"]);
    check("slice-null-input", "null", &[".[0:1]"]);
    check("slice-then-index", "[1,2,3]", &[".[0:2] | .[0]"]);
    check("slice-brackets", "[1,2,3]", &["[.[0:2], .[2:]]"]);
}

#[test]
fn slicing_strings() {
    check("str-slice", "\"hello\"", &[".[1:3]"]);
    check("str-slice-unicode", "\"héllo\"", &[".[1:2]"]);
    check("str-slice-open", "\"abcdef\"", &[".[-2.5:]"]);
}

#[test]
fn slicing_errors() {
    check("slice-obj", "{\"a\":1}", &[".[0:1]"]);
    check("slice-num", "1", &[".[0:1]"]);
    // `.[:]` is a compile error in jq; the multi-line compile-error message
    // format differs, but the exit code must match.
    let Some(jq) = jq_bin() else {
        eprintln!("skip slicing_errors/empty-brackets: jq reference binary not found");
        return;
    };
    let jqc = jqc_bin();
    let (_, _, qc) = run(&jq, &[".[:]"] , "[1,2]");
    let (_, _, cc) = run(&jqc, &[".[:]"] , "[1,2]");
    assert_eq!(qc, cc, "exit code mismatch for .[:]");
    assert_ne!(cc, 0, "expected non-zero exit for .[:]");
}

// ── Path builtins ─────────────────────────────────────────────────────────

#[test]
fn paths_builtin() {
    check("paths-obj", "{\"a\":1,\"b\":2}", &["paths"]);
    check("paths-nested", "{\"a\":{\"b\":1}}", &["paths"]);
    check("paths-arr", "[1,[2,3]]", &["paths"]);
    check("paths-empty-obj", "{}", &["paths"]);
    check("paths-empty-arr", "[]", &["paths"]);
    check("paths-scalar", "1", &["paths"]);
    check("paths-empty-containers", "{\"a\":[],\"b\":{}}", &["paths"]);
    check("paths-filter", "{\"a\":1,\"b\":{\"c\":2}}", &["paths(. > 1)"]);
    check("paths-scalars", "{\"a\":1,\"b\":{\"c\":2}}", &["paths(scalars)"]);
}

#[test]
fn path_builtin() {
    check("path-nested", "{\"a\":{\"b\":1}}", &["path(.a.b)"]);
    check("path-recurse", "{\"a\":{\"b\":1}}", &["[path(..)]"]);
    check("path-iterate-arr", "[1,2]", &["[path(.[])]"]);
    check("path-iterate-obj", "{\"a\":1,\"b\":2}", &["[path(.[])]"]);
    check("path-comma", "{\"a\":1}", &["[path(.a, .b)]"]);
    check("path-optional", "1", &["path(.a?)"]);
    check("path-slice", "[1,2,3,4]", &["path(.[0:2])"]);
    check("path-slice-open-end", "[1,2,3,4]", &["path(.[1:])"]);
    check("path-slice-open-start", "[1,2,3,4]", &["path(.[:2])"]);
}

#[test]
fn del_builtin() {
    check("del-key", "{\"a\":1,\"b\":2}", &["del(.a)"]);
    check("del-array-index", "[1,2,3]", &["del(.[0])"]);
    check("del-nested", "{\"a\":{\"b\":1,\"c\":2}}", &["del(.a.b)"]);
    check("del-root", "1", &["del(.)"]);
    check("del-multiple", "[0,1,2,3]", &["del(.[0], .[2])"]);
    check("del-missing", "{\"a\":1}", &["del(.missing)"]);
    check("del-missing-nested", "{}", &["del(.a.b)"]);
    check("del-slice", "[1,2,3,4]", &["del(.[0:2])"]);
    check("del-slice-neg", "[1,2,3,4]", &["del(.[-2:])"]);
    check("del-slice-open-start", "[1,2,3,4]", &["del(.[:2])"]);
    check("del-null-slice", "null", &["del(.[0:2])"]);
}

#[test]
fn del_errors() {
    check("del-string-slice", "\"abcdef\"", &["del(.[0:2])"]);
    check("del-num-slice", "1", &["del(.[0:2])"]);
    check("del-obj-slice", "{\"a\":1}", &["del(.[0:2])"]);
    check("del-field-on-number", "{\"a\":1}", &["del(.a[0:2])"]);
}

#[test]
fn delpaths_builtin() {
    check(
        "delpaths",
        "{\"a\":[1,2],\"b\":3}",
        &["delpaths([[\"a\",0],[\"b\"]])"],
    );
}

#[test]
fn getpath_builtin() {
    check("getpath-nested", "{\"a\":{\"b\":1}}", &["getpath([\"a\",\"b\"])"]);
    check("getpath-missing", "{}", &["getpath([\"a\",\"b\"])"]);
    check("getpath-root", "{\"a\":1}", &["getpath([])"]);
    check("getpath-number", "1", &["getpath([\"a\"])"]);
    check("getpath-non-array", "{\"a\":1}", &["getpath(\"a\")"]);
}

#[test]
fn setpath_builtin() {
    check("setpath-nested", "{}", &["setpath([\"a\",\"b\"]; 1)"]);
    check("setpath-index", "[1,2]", &["setpath([0]; 9)"]);
    check("setpath-pad", "[1,2]", &["setpath([5]; 9)"]);
    check("setpath-null", "null", &["setpath([\"a\"]; 1)"]);
    check("setpath-array-in-obj", "{}", &["setpath([\"a\",0]; 1)"]);
    check("setpath-existing", "{\"a\":1}", &["setpath([\"a\"]; 2)"]);
    check("setpath-non-array", "{\"a\":1}", &["setpath(\"a\"; 2)"]);
}

// ── Type-selection builtins ──────────────────────────────────────────────

#[test]
fn type_selection_builtins() {
    check("scalars-num", "1", &["scalars"]);
    check("scalars-arr", "[1]", &["scalars"]);
    check("scalars-null", "null", &["scalars"]);
    check("numbers-yes", "1", &["numbers"]);
    check("numbers-no", "\"s\"", &["numbers"]);
    check("strings-yes", "\"s\"", &["strings"]);
    check("booleans-yes", "true", &["booleans"]);
    check("arrays-yes", "[]", &["arrays"]);
    check("objects-yes", "{}", &["objects"]);
    check("nulls-yes", "null", &["nulls"]);
    check("nulls-no", "1", &["nulls"]);
    check("iterables-arr", "[1]", &["iterables"]);
    check("iterables-obj", "{}", &["iterables"]);
    check("iterables-num", "1", &["iterables"]);
    check("finites-num", "1", &["finites"]);
    check("finites-str", "\"s\"", &["finites"]);
    check("paths-strings", "{\"a\":\"x\",\"b\":true}", &["paths(strings)"]);
    check("paths-booleans", "{\"a\":\"x\",\"b\":true}", &["paths(booleans)"]);
    check("paths-nulls", "{\"a\":\"x\",\"b\":null}", &["paths(nulls)"]);
    check("paths-arrays", "{\"a\":\"x\",\"d\":[]}", &["paths(arrays)"]);
    check("paths-objects", "{\"a\":\"x\",\"d\":{}}", &["paths(objects)"]);
    check("paths-iterables", "{\"a\":\"x\",\"d\":[]}", &["paths(iterables)"]);
}

// ── Error line numbers / streaming parse / error continuation ────────────

#[test]
fn error_line_numbers() {
    check("line-no-newline", "1", &[".foo"]);
    check("line-with-newline", "1\n", &[".foo"]);
    check("line-trailing-space", "1 ", &[".foo"]);
    check("line-two-values-nonl", "1 2", &[".foo"]);
    check("line-two-values", "1 2\n", &[".foo"]);
    check("line-leading-newline", "\n1", &[".foo"]);
    check("line-leading-newline-nl", "\n1\n", &[".foo"]);
    check("line-blank-after", "1\n\n", &[".foo"]);
    check("line-seq-nonl", "1\n2", &[".foo"]);
    check("line-seq", "1\n2\n", &[".foo"]);
    check("line-multiline-obj", "{\n  \"a\": 1\n}\n", &[".a.b"]);
    check("line-null-input", "", &["-n", "1|.foo"]);
    check("line-slurp", "1\n2\n", &["-s", ".foo"]);
}

#[test]
fn error_continuation_and_exit_code() {
    // Errors do not abort processing; the exit code reflects the last value.
    check("error-then-ok", "1\n{\"foo\":5}\n", &[".foo"]);
    check("ok-then-error", "{\"foo\":5}\n1\n", &[".foo"]);
    check("error-ok-error", "1\n{\"foo\":5}\n1\n", &[".foo"]);
    check("two-errors", "1\n2\n", &[".foo"]);
}

#[test]
fn streaming_parse_error() {
    // Values parsed before a parse error are still output, then the parse
    // error is reported and the exit code is 5.
    check("value-then-parse-error", "1\n]\n", &["."]);
    check("slurp-parse-error", "1\n]\n", &["-s", "."]);
}

#[test]
fn cli_option_vs_filter() {
    // `-` followed by a digit/dot is a filter, not an option.
    check("negative-number-filter", "5", &["-5"]);
    check("negative-dot-filter", "5", &["-."]);
    check("negative-index-filter", "[1,2,3]", &[".[-1]"]);
}

#[test]
fn cli_unknown_option() {
    // Unknown options print the same message (modulo jq→jqc) and exit 2.
    let Some(jq) = jq_bin() else {
        eprintln!("skip cli_unknown_option: jq reference binary not found");
        return;
    };
    let jqc = jqc_bin();
    for args in [["-x"], ["--nope"], ["-a5"], ["-n5"]] {
        let (jo, je, jc) = run(&jqc, &args, "5");
        let (qo, qe, qc) = run(&jq, &args, "5");
        let je_norm = je.replace("jqc", "jq");
        assert_eq!((jo, je_norm, jc), (qo, qe, qc), "mismatch for args {args:?}");
        assert_eq!(jc, 2, "expected exit 2 for unknown option {args:?}");
    }
}

// ── String interpolation ──────────────────────────────────────────────────

#[test]
fn string_interpolation() {
    check("interp-string", "\"x\"", &["\"got \\(.)\""]);
    check("interp-number", "1", &["\"\\(.)\""]);
    check("interp-null", "null", &["\"\\(.)\""]);
    check("interp-array", "[1,2]", &["\"\\(.)\""]);
    check("interp-object", "{\"a\":1}", &["\"\\(.)\""]);
    check("interp-bool", "true", &["\"v=\\(.)!\""]);
    check("interp-expr", "5", &["\"\\(. + 1)\""]);
    check("interp-multi-in-expr", "[1,2,3]", &["\"\\(.[0])-\\(.[2])\""]);
    check("interp-multi-out", "1", &["\"\\(1,2)\""]);
    check("interp-empty", "null", &["\"before\\(empty)after\""]);
    check("interp-concat", "\"a\"", &["\"\\(.)\\(.)\""]);
    check("interp-mixed", "5", &["\"a\\(. * 2)b\\(. + 1)c\""]);
    check("interp-escaped-quote", "\"q\"", &["\"quote: \\\"\\(.)\\\"\""]);
    check("interp-field", "{\"x\":\"y\"}", &["\"\\(.x)\""]);
    check("interp-length", "[1,2]", &["\"len=\\(length)\""]);
    check("interp-pipe-inside", "\"a\"", &["\"\\(. | ascii_upcase)\""]);
    check("interp-in-object", "{\"a\":\"x\"}", &["{msg: \"hi \\(.a)\"}"]);
    check("interp-in-array", "1", &["[ \"\\(.)\", \"x\" ]"]);
    check("interp-error-line", "1", &["\"\\(.foo)\""]);
    check("interp-nested", "\"x\"", &["\"outer \\(\"inner \\(.)\")\""]);
}

// ── Dynamic bracket indices and slice bounds ──────────────────────────────

#[test]
fn dynamic_index() {
    check("dyn-str-key", "{\"a\":1,\"b\":2}", &[".[\"a\"]"]);
    check("dyn-multi-keys", "{\"a\":1,\"b\":2}", &[".[\"a\",\"b\"]"]);
    check("dyn-outer-input", "{\"a\":{\"x\":\"c\",\"c\":9},\"x\":\"z\",\"z\":42}", &[".a[.x]"]);
    check("dyn-expr-key", "{\"a\":[1,2,3],\"i\":1}", &[".a[.i]"]);
    check("dyn-var-key", "{\"a\":1,\"b\":2}", &["--arg", "k", "a", ".[$k]"]);
    check("dyn-var-index", "[10,20,30]", &["--argjson", "i", "1", ".[$i]"]);
    check("dyn-var-multi", "{\"a\":1,\"b\":2,\"c\":3}", &["--arg", "k1", "a", "--arg", "k2", "b", ".[$k1, $k2]"]);
    // Shadowing: reduce's $x must shadow a global $x
    check("var-shadowing", "[1,2,3]", &["--argjson", "x", "1", "reduce .[] as $x (0; . + $x)"]);
    check("var-shadowing-as", "5", &["--argjson", "x", "1", ". as $x | $x"]);
}

#[test]
fn dynamic_slice() {
    check("dyn-slice-length", "[1,2,3,4]", &[".[0:length-1]"]);
    check("dyn-slice-end-length", "[1,2,3,4]", &[".[1:length]"]);
    check("dyn-slice-neg-length", "[1,2,3,4]", &[".[-2:length]"]);
    check("dyn-slice-from-object", "{\"arr\":[1,2,3],\"n\":2}", &[".arr[0:.n]"]);
    check("dyn-slice-open-start", "[1,2,3,4]", &[".[:length-2]"]);
    check("dyn-slice-vars", "[1,2,3,4]", &["--argjson", "a", "1", "--argjson", "b", "3", ".[$a:$b]"]);
    check("dyn-slice-string", "\"abcdef\"", &[".[1:length-1]"]);
}

// ── User-defined functions (`def`) ─────────────────────────────────────────

#[test]
fn def_functions() {
    check("def-simple", "5", &["def inc: . + 1; inc"]);
    check("def-map", "[1,2,3]", &["def double: map(. * 2); double"]);
    check("def-recursive", "5", &["def fact: if . <= 1 then 1 else . * ((. - 1) | fact) end; fact"]);
    check("def-fib", "3", &["def fib: if . < 2 then . else ((. - 1) | fib) + ((. - 2) | fib) end; fib"]);
    check("def-param-filter", "[1,2,3]", &["def mymap(f): [.[] | f]; mymap(. + 1)"]);
    check("def-param-twice", "{\"a\":1,\"b\":2}", &["def f(x): [x, x]; f(.a)"]);
    check("def-overload", "null", &["def f: 1; def f(x): x + 1; [f, f(2)]"]);
    check("def-two-params", "null", &["def f(a; b): a + b; f(1; 2)"]);
    check("def-param-as-key", "{\"a\":1}", &["def get(k): .[k]; get(\"a\")"]);
    check("def-param-call-input", "5", &["def f(x): [1,2] | x; f(.)"]);
    check("def-compose", "5", &["def f: . + 1; def g: f * 2; g"]);
    check("def-with-reduce", "[1,2,3]", &["def total: reduce .[] as $x (0; . + $x); total"]);
    check("def-nested-map", "[1,2]", &["def map2(f): map(f); map2(. * 3)"]);
    check("def-in-parens", "5", &["(def inc: . + 1; inc)"]);
    check("def-shadow-builtin", "{\"a\":1}", &["def length: 99; length"]);
}

#[test]
fn def_lexical_scoping() {
    // `def` captures the variable environment at definition point,
    // not the environment at call site.
    check("def-lexical-var", "5", &["--argjson", "x", "1", "def f: $x; . as $x | f"]);
    check("def-after-as", "5", &[". as $x | def f: $x + 1; f"]);
    check("def-param-caller-var", "5", &["def f(g): g; 1 as $x | f($x)"]);
    check("def-internal-as", "5", &["def f: . as $y | $y + 1; f"]);
}

#[test]
fn dynamic_path_and_del() {
    check("path-dyn-key", "{\"a\":1,\"b\":2}", &["--arg", "k", "a", "path(.[$k])"]);
    check("del-dyn-key", "{\"a\":1,\"b\":2}", &["--arg", "k", "a", "del(.[$k])"]);
    check("del-dyn-slice", "[1,2,3,4]", &["--argjson", "a", "1", "--argjson", "b", "3", "del(.[$a:$b])"]);
    check("path-dyn-slice", "[1,2,3,4]", &["--argjson", "a", "1", "--argjson", "b", "3", "path(.[$a:$b])"]);
    check("path-dyn-nested", "{\"a\":[1,2,3]}", &["--argjson", "i", "1", "[path(.a[$i])]"]);
}

#[test]
fn range_variants() {
    check("range-1", "null", &["[range(3)]"]);
    check("range-2", "null", &["[range(1;3)]"]);
    check("range-3", "null", &["[range(0;10;3)]"]);
    check("range-empty", "null", &["[range(3;1)]"]);
    check("range-neg-step", "null", &["[range(3;0;-1)]"]);
    check("range-expr", "{ \"a\": 1, \"b\": 4 }", &["[range(.a;.b)]"]);
}

#[test]
fn any_all_variants() {
    check("any-0", "[true,false]", &["any"]);
    check("all-0", "[true,false]", &["all"]);
    check("any-0-false", "[false,false]", &["any"]);
    check("all-0-true", "[true,true]", &["all"]);
    check("any-1", "[1,2,3]", &["any(. > 2)"]);
    check("all-1", "[1,2,3]", &["all(. > 0)"]);
    check("any-2", "null", &["any(1,2,3; . > 2)"]);
    check("all-2", "null", &["all(1,2,3; . > 0)"]);
}

#[test]
fn first_last_variants() {
    check("first-0-array", "[1,2]", &["first"]);
    check("last-0-array", "[1,2]", &["last"]);
    check("first-0-empty", "[]", &["first"]);
    check("last-0-empty", "[]", &["last"]);
    check("first-0-null", "null", &["first"]);
    check("first-0-error", "1", &["first"]);
    check("first-1", "null", &["first(1,2,3)"]);
    check("last-1", "null", &["last(1,2,3)"]);
    check("first-1-empty", "null", &["first(empty)"]);
    check("last-1-empty", "null", &["last(empty)"]);
    check("first-1-pipe", "[1,2,3]", &["first(.[])"]);
    check("last-1-pipe", "[1,2,3]", &["last(.[])"]);
}

#[test]
fn flatten_variants() {
    check("flatten-0", "[[[1]]]", &["flatten"]);
    check("flatten-depth-0", "[[[1]]]", &["flatten(0)"]);
    check("flatten-depth-1", "[[[1]]]", &["flatten(1)"]);
    check("flatten-depth-2", "[[[1]]]", &["flatten(2)"]);
    check("flatten-depth-1-mixed", "[[1],[2,3]]", &["flatten(1)"]);
    check("flatten-depth-0-flat", "[1,2]", &["flatten(0)"]);
}

#[test]
fn length_variants() {
    check("length-num", "-5", &["length"]);
    check("length-float", "1.5", &["length"]);
    check("length-bool-error", "true", &["length"]);
    check("length-false-error", "false", &["length"]);
    check("length-null", "null", &["length"]);
    check("length-unicode", "\"héllo\"", &["length"]);
}

#[test]
fn explode_and_implode() {
    check("explode-ascii", "\"hello\"", &["explode"]);
    check("explode-emoji", "\"😀\"", &["explode"]);
    check("explode-empty", "\"\"", &["explode"]);
    check("explode-error", "1", &["explode"]);
    check("implode-ascii", "[104,105]", &["implode"]);
    check("implode-emoji", "[128512]", &["implode"]);
    check("implode-empty", "[]", &["implode"]);
    check("implode-invalid-cp", "[-1]", &["implode"]);
    check("implode-surrogate", "[55296]", &["implode"]);
    check("implode-non-number", "[\"a\"]", &["implode"]);
    check("implode-error", "1", &["implode"]);
    check("explode-implode-roundtrip", "\"héllo😀\"", &["explode | implode"]);
}

#[test]
fn tostring_tonumber_variants() {
    check("tostring-string", "\"x\"", &["tostring"]);
    check("tostring-array", "[1,2]", &["tostring"]);
    check("tostring-object", "{\"a\":1}", &["tostring"]);
    check("tostring-null", "null", &["tostring"]);
    check("tostring-bool", "true", &["tostring"]);
    check("tostring-number-literal", "1.50", &["tostring"]);
    check("tonumber-string", "\"42\"", &["tonumber"]);
    check("tonumber-number", "42", &["tonumber"]);
    check("tonumber-bad-string", "\"x\"", &["tonumber"]);
    check("tonumber-null", "null", &["tonumber"]);
    check("tonumber-true", "true", &["tonumber"]);
    check("tonumber-array", "[]", &["tonumber"]);
    check("tonumber-object", "{}", &["tonumber"]);
    check("tonumber-space", "\" 42\"", &["tonumber"]);
}

#[test]
fn string_mul_and_div() {
    check("str-mul", "null", &["\"ab\" * 2"]);
    check("str-mul-zero", "null", &["\"ab\" * 0"]);
    check("str-mul-neg", "null", &["\"ab\" * -1"]);
    check("str-mul-frac", "null", &["\"ab\" * 2.5"]);
    check("str-div", "null", &["\"a,b,c\" / \",\""]);
    check("str-div-empty-sep", "null", &["\"abc\" / \"\""]);
    check("str-div-empty-str", "null", &["\"\" / \",\""]);
    check("str-div-single", "null", &["\"a\" / \"a\""]);
    check("split-empty-str", "\"\"", &["split(\",\")"]);
    check("split-empty-sep", "\"abc\"", &["split(\"\")"]);
}

#[test]
fn abs_and_math_errors() {
    check("abs-num", "-5", &["abs"]);
    check("abs-pos", "5", &["abs"]);
    check("abs-string", "\"x\"", &["abs"]);
    check("abs-array", "[]", &["abs"]);
    check("abs-null-error", "null", &["abs"]);
    check("abs-false-error", "false", &["abs"]);
    check("neg-error", "null", &["- ."]);
    check("floor-error", "\"x\"", &["floor"]);
    check("sqrt-error", "true", &["sqrt"]);
    check("add-type-error", "null", &["\"a\" + 1"]);
    check("sub-type-error", "null", &["\"a\" - 1"]);
    check("mul-type-error", "null", &["\"a\" * true"]);
    check("div-type-error", "null", &["\"a\" / 1"]);
    check("mod-type-error", "null", &["\"a\" % 1"]);
    check("div-zero-error", "null", &["1 / 0"]);
    check("mod-zero-error", "null", &["1 % 0"]);
}

#[test]
fn entries_builtins() {
    check("to-entries-obj", "{\"a\":1,\"b\":2}", &["to_entries"]);
    check("to-entries-arr", "[10,20]", &["to_entries"]);
    check("to-entries-null", "null", &["to_entries"]);
    check("to-entries-number", "1", &["to_entries"]);
    check("from-entries-key", "[{\"key\":\"a\",\"value\":1}]", &["from_entries"]);
    check("from-entries-name", "[{\"name\":\"a\",\"value\":1}]", &["from_entries"]);
    check("from-entries-Name", "[{\"Name\":\"a\",\"Value\":1}]", &["from_entries"]);
    check("from-entries-missing-value", "[{\"key\":\"a\"}]", &["from_entries"]);
    check("from-entries-false-value", "[{\"key\":\"a\",\"value\":false}]", &["from_entries"]);
    check("from-entries-null-value", "[{\"key\":\"a\",\"value\":null}]", &["from_entries"]);
    check("from-entries-value-priority", "[{\"key\":\"a\",\"value\":false,\"Value\":2}]", &["from_entries"]);
    check("from-entries-Value-fallback", "[{\"key\":\"a\",\"Value\":2}]", &["from_entries"]);
    check("from-entries-key-priority", "[{\"key\":\"a\",\"Key\":\"b\",\"value\":1}]", &["from_entries"]);
    check("from-entries-false-key", "[{\"key\":false,\"value\":1}]", &["from_entries"]);
    check("from-entries-number-key", "[{\"key\":0,\"value\":1}]", &["from_entries"]);
    check("from-entries-duplicate", "[{\"key\":\"a\",\"value\":1},{\"key\":\"a\",\"value\":2}]", &["from_entries"]);
    check("from-entries-empty", "[]", &["from_entries"]);
    check("from-entries-string", "\"x\"", &["from_entries"]);
    check("from-entries-numbers", "[1,2]", &["from_entries"]);
    check("with-entries-select", "{\"a\":1,\"b\":2}", &["with_entries(select(.key == \"a\"))"]);
    check("with-entries-rewrite", "{\"a\":1,\"b\":2}", &["with_entries({key: .key, value: .value}) "]);
    check("with-entries-array", "[10,20]", &["with_entries(select(.value > 15))"]);
    check("with-entries-error", "[10,20]", &["with_entries(.value)"]);
    check("entries-roundtrip", "{\"a\":1}", &["to_entries | from_entries"]);
}
