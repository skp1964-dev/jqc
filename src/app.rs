//! Application entry points for each personality.
//!
//! The `jqc` binary dispatches on its invocation name (`argv[0]`) to one of
//! these functions:
//!
//!   * `run_jq`  — the `jq`-compatible processor (`jqc`);
//!   * `run_fmt` — the JSON/JSONC formatter (`jqc-fmt`);
//!   * `run_lsp` — the JSON/JSONC language server (`jqc-lsp`).

use std::io::Read;
use std::io::Write as _;

use crate::cli::{parse_args, read_stdin_bytes, JQ_HELP, Options};
use crate::filter::parse_filter as parse_jq_filter;
use crate::error::{JQ_ERROR_COMPILE, JQ_ERROR_SYSTEM, JQ_ERROR_UNKNOWN, JQ_OK};
use crate::filter_eval::{eval_expr, validate_filter};
use crate::format::{
    from_cbor, from_toml, from_xml, from_yaml, to_cbor, to_toml, to_xml, to_yaml, Format,
};
use crate::formatter::{format_json_with_options, FormatOptions};
use crate::help::{print_manual, print_topic};
use crate::jsonc::strip_jsonc_comments;
use crate::jsonc_fmt::format_jsonc_with_indent;
use crate::lsp::run_lsp;
use crate::parser::{JsonValue, Parser};

// ── jqc (jq-compatible processor) ──────────────────────────────────────────

pub fn run_jq(args: &[String]) -> i32 {
    let opts = match parse_args(args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}");
            return JQ_ERROR_SYSTEM;
        }
    };

    if opts.help {
        print!("{JQ_HELP}");
        return JQ_OK;
    }

    if opts.version {
        // Matches jq's `jq-<version>` format.
        println!("jqc-{}", env!("CARGO_PKG_VERSION"));
        return JQ_OK;
    }

    // Full manual / user guide via `jqc help [topic]`.
    if opts.help_cmd {
        if let Some(topic) = &opts.help_topic {
            if !print_topic(topic) {
                eprintln!("jqc: help: unknown topic '{topic}'");
                eprintln!("Run `jqc help` for the full manual, or `jqc -h` for short help.");
                return JQ_ERROR_SYSTEM;
            }
        } else {
            print_manual();
        }
        return JQ_OK;
    }

    // Determine input/output formats (default: JSON)
    let from = match &opts.from {
        Some(s) => match Format::parse(s) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("jqc: error: {e}");
                return JQ_ERROR_SYSTEM;
            }
        },
        None => Format::Json,
    };
    let to = match &opts.to {
        Some(s) => match Format::parse(s) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("jqc: error: {e}");
                return JQ_ERROR_SYSTEM;
            }
        },
        None => Format::Json,
    };

    if opts.build_configuration {
        println!(
            "jqc-{} ({}/{})",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH
        );
        return JQ_OK;
    }

    // Build the filter program: `-f` files (concatenated) or the positional
    // filter argument.
    let filter_program: Option<String> = if !opts.filter_files.is_empty() {
        let mut program = String::new();
        for f in &opts.filter_files {
            match std::fs::read_to_string(f) {
                Ok(content) => {
                    program.push_str(&content);
                    program.push('\n');
                }
                Err(e) => {
                    eprintln!("jqc: Could not open {f}: {}", io_error_message(&e));
                    return JQ_ERROR_SYSTEM;
                }
            }
        }
        Some(program)
    } else {
        opts.filter.clone()
    };

    // Variables: --arg/--argjson/--slurpfile/--rawfile plus $ARGS.
    let named = JsonValue::Object(
        opts.vars
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    );
    let args_value = JsonValue::Object(vec![
        (
            "positional".to_string(),
            JsonValue::Array(opts.positional.clone()),
        ),
        ("named".to_string(), named),
    ]);
    let mut vars = opts.vars.clone();
    vars.push(("ARGS".to_string(), args_value));

    // Compile the filter before reading input so filter syntax errors and
    // undefined variables are reported even when the input is empty
    // (matching jq's exit code 3).
    let filter_expr = match &filter_program {
        Some(filter) => match parse_jq_filter(filter) {
            Ok(e) => {
                if let Err(e) = validate_filter(&e, &vars) {
                    eprintln!("jqc: error: {e}");
                    return JQ_ERROR_COMPILE;
                }
                Some(e)
            }
            Err(e) => {
                eprintln!("jqc: {e}");
                return JQ_ERROR_COMPILE;
            }
        },
        None => None,
    };

    // ── Read and parse input values ────────────────────────────────────────
    // Each value is paired with the line number jq reports in runtime error
    // messages (`None` → `(at <unknown>)`, used for `-n`).
    let mut inputs: Vec<(JsonValue, Option<usize>)> = Vec::new();
    let mut parse_error: Option<String> = None;

    if opts.null_input {
        inputs.push((JsonValue::Null, None));
    } else {
        let input_bytes = read_stdin_bytes();
        match from {
            // -R / --raw-input: each line becomes a JSON string (without its
            // newline); with -s the whole input becomes one string.
            Format::Json if opts.raw_input => {
                let input = String::from_utf8_lossy(&input_bytes).into_owned();
                let input = if opts.seq {
                    input.replace('\u{1e}', "")
                } else {
                    input
                };
                if opts.slurp {
                    let line_no = input.matches('\n').count();
                    inputs.push((JsonValue::String(input), Some(line_no)));
                } else {
                    for (i, line) in input.split_inclusive('\n').enumerate() {
                        let line = line.strip_suffix('\n').unwrap_or(line);
                        inputs.push((JsonValue::String(line.to_string()), Some(i + 1)));
                    }
                }
            }
            Format::Json => {
                let input = String::from_utf8_lossy(&input_bytes).into_owned();
                if opts.seq {
                    // --seq (RFC 7464): records are prefixed with RS (0x1e).
                    // Text before the first RS is abandoned; invalid records are
                    // reported as warnings and skipped (exit status stays 0).
                    let (vals, warnings) =
                        parse_seq_input(&input, opts.jsonc, opts.jsonc_trailing);
                    inputs.extend(vals);
                    for w in warnings {
                        eprintln!("jqc: ignoring parse error: {w}");
                    }
                } else {
                    let effective_input = if opts.jsonc {
                        strip_jsonc_comments(&input)
                    } else {
                        input
                    };
                    let parser = Parser::new(&effective_input);
                    let parser = if opts.jsonc_trailing {
                        parser.allow_trailing_commas()
                    } else {
                        parser
                    };
                    // Partial parse: values before a parse error are still kept
                    // (jq is streaming and outputs them before reporting the error).
                    let parsed = parser.parse_sequence_partial();
                    for pv in parsed.values {
                        inputs.push((pv.value, Some(pv.line)));
                    }
                    parse_error = parsed.error;
                }
            }
            Format::Yaml => {
                let input = String::from_utf8_lossy(&input_bytes).into_owned();
                if !input.trim().is_empty() {
                    match from_yaml(&input) {
                        Ok(v) => inputs.push((v, None)),
                        Err(e) => parse_error = Some(e),
                    }
                }
            }
            Format::Toml => {
                let input = String::from_utf8_lossy(&input_bytes).into_owned();
                if !input.trim().is_empty() {
                    match from_toml(&input) {
                        Ok(v) => inputs.push((v, None)),
                        Err(e) => parse_error = Some(e),
                    }
                }
            }
            Format::Cbor => match from_cbor(&input_bytes) {
                Ok(v) => inputs.push((v, None)),
                Err(e) => parse_error = Some(e),
            },
            Format::Xml => {
                let input = String::from_utf8_lossy(&input_bytes).into_owned();
                if !input.trim().is_empty() {
                    match from_xml(&input) {
                        Ok(vals) => {
                            for v in vals {
                                inputs.push((v, None));
                            }
                        }
                        Err(e) => parse_error = Some(e),
                    }
                }
            }
            Format::Raw | Format::Raw0 | Format::Csv | Format::Tsv => {
                parse_error = Some(format!("input format `{from:?}` is not yet implemented"));
            }
        }
    }

    // ── Stream: transform each input value into leaf events ───────────────
    // `-n` bypasses streaming, like it bypasses slurp (`jq -n --stream .` → null).
    if opts.stream && !opts.null_input {
        let mut streamed = Vec::new();
        for (v, line) in inputs {
            for ev in stream_events(&v) {
                streamed.push((ev, line));
            }
        }
        inputs = streamed;
    }

    // ── Slurp: combine all values into a single array ──────────────────────
    // Ordering matches jq: parse → stream → slurp → filter.
    if opts.slurp && !opts.null_input && !opts.raw_input && parse_error.is_none() {
        let line = inputs.last().and_then(|(_, l)| *l);
        let values: Vec<JsonValue> = inputs.into_iter().map(|(v, _)| v).collect();
        inputs = vec![(JsonValue::Array(values), line)];
    }

    // ── Apply the filter to each value, emitting results as we go ─────────
    // jq prints results as they are produced (so values before a later parse
    // error are still output) and keeps going after a runtime error; the exit
    // status reflects the last input value processed.
    let mut last_status = JQ_OK;
    let mut last_output: Option<bool> = None;

    if parse_error.is_none() || !opts.slurp {
        for (value, line) in &inputs {
            let results: Vec<JsonValue> = match &filter_expr {
                Some(expr) => match eval_expr(expr, value, &vars) {
                    Ok(r) => r,
                    Err(e) => {
                        let loc = match line {
                            Some(n) => format!("<stdin>:{n}"),
                            None => "<unknown>".to_string(),
                        };
                        eprintln!("jqc: error (at {loc}): {e}");
                        last_status = JQ_ERROR_UNKNOWN;
                        continue;
                    }
                },
                None => vec![value.clone()],
            };

            for out_val in &results {
                if let Err(e) = emit_value(out_val, to, &opts) {
                    eprintln!("jqc: error: {e}");
                    return JQ_ERROR_UNKNOWN;
                }
                last_output = Some(!matches!(
                    out_val,
                    JsonValue::Null | JsonValue::Bool(false)
                ));
            }
            last_status = JQ_OK;
        }
    }

    // --stream-errors: report the parse error as a [message, path] value
    // (jq keeps exit status 0 when only parse errors were reported this way).
    if opts.stream_errors {
        if let Some(e) = parse_error.take() {
            let msg = if e.starts_with("Unmatched") {
                e.replace(" at line ", " at the top-level at line ")
            } else {
                e
            };
            let ev = JsonValue::Array(vec![
                JsonValue::String(msg),
                JsonValue::Array(vec![]),
            ]);
            if let Err(err) = emit_value(&ev, to, &opts) {
                eprintln!("jqc: error: {err}");
                return JQ_ERROR_UNKNOWN;
            }
            last_output = Some(true);
        }
    }

    if let Some(e) = parse_error {
        eprintln!("jqc: parse error: {e}");
        return JQ_ERROR_UNKNOWN;
    }

    if last_status != JQ_OK {
        return last_status;
    }

    // -e / --exit-status: 0 if the last output was truthy, 1 if it was
    // false or null, 4 if no output was produced.
    if opts.exit_status {
        return match last_output {
            None => 4,
            Some(true) => 0,
            Some(false) => 1,
        };
    }

    last_status
}

/// Strip Rust's ` (os error N)` suffix from an io error message so it matches
/// C's strerror output used by jq.
fn io_error_message(e: &std::io::Error) -> String {
    let s = e.to_string();
    match s.rfind(" (os error ") {
        Some(idx) => s[..idx].to_string(),
        None => s,
    }
}

/// Parse RFC 7464 ("JSON text sequences") input for `--seq`.
///
/// Records are prefixed with RS (0x1e).  Text before the first RS is
/// abandoned; each record is parsed as one JSON value.  Invalid records are
/// returned as warning strings (jq prints them as `ignoring parse error`) and
/// skipped, keeping exit status 0.
fn parse_seq_input(
    input: &str,
    jsonc: bool,
    allow_trailing: bool,
) -> (Vec<(JsonValue, Option<usize>)>, Vec<String>) {
    let mut values = Vec::new();
    let mut warnings = Vec::new();

    let rest = match input.find('\u{1e}') {
        Some(idx) => &input[idx + 1..],
        None => {
            if !input.trim().is_empty() {
                let line = input.lines().count() + 1;
                warnings.push(format!(
                    "Unfinished abandoned text at EOF at line {line}, column 0"
                ));
            }
            return (values, warnings);
        }
    };

    let mut record_no = 0usize;
    let mut remaining = rest;
    loop {
        let (record, next) = match remaining.find('\u{1e}') {
            Some(idx) => (&remaining[..idx], &remaining[idx + 1..]),
            None => (remaining, ""),
        };
        let had_newline = record.ends_with('\n');
        let record = record.strip_suffix('\n').unwrap_or(record);

        if !record.trim().is_empty() {
            record_no += 1;
            let text = if jsonc {
                strip_jsonc_comments(record)
            } else {
                record.to_string()
            };
            let parser = Parser::new(&text);
            let parser = if allow_trailing {
                parser.allow_trailing_commas()
            } else {
                parser
            };
            match parser.parse() {
                Ok(v) => values.push((v, Some(record_no))),
                Err(e) => {
                    // jq considers a number at EOF without a trailing newline
                    // to be potentially truncated.
                    let trimmed = record.trim_start();
                    let looks_numeric = trimmed
                        .chars()
                        .next()
                        .is_some_and(|c| c == '-' || c.is_ascii_digit());
                    if !had_newline && looks_numeric {
                        warnings.push(format!(
                            "Potentially truncated top-level numeric value at EOF at line 1, column {}",
                            record.chars().count() + 1
                        ));
                    } else {
                        warnings.push(e);
                    }
                }
            }
        }

        if next.is_empty() {
            break;
        }
        remaining = next;
    }

    (values, warnings)
}

/// Emit one value in the requested output format.
fn emit_value(value: &JsonValue, to: Format, opts: &Options) -> Result<(), String> {
    let result = match to {
        Format::Json => emit_json(value, opts),
        Format::Yaml => to_yaml(value).map(|s| print!("{s}")),
        Format::Toml => to_toml(value).map(|s| print!("{s}")),
        Format::Cbor => {
            let mut out = std::io::stdout();
            to_cbor(value).and_then(|bytes| {
                out.write_all(&bytes)
                    .map_err(|e| format!("failed to write output: {e}"))
            })
        }
        Format::Xml => to_xml(value).map(|s| println!("{s}")),
        Format::Raw | Format::Raw0 | Format::Csv | Format::Tsv => {
            Err(format!("output format `{to:?}` is not yet implemented"))
        }
    };
    if opts.unbuffered {
        let _ = std::io::stdout().flush();
    }
    result
}

/// Emit a single JSON value, honouring jq's output flags: `-r`/`-j`/
/// `--raw-output0` (raw string output), `-c` (compact), `--indent`/`--tab`,
/// `-S` (sort keys), `-a` (ASCII output), `-C`/`-M` (color) and `--seq`.
fn emit_json(value: &JsonValue, opts: &Options) -> Result<(), String> {
    // Raw output modes apply only to string results: emit the decoded string
    // content verbatim (no quotes, no escaping).
    if opts.raw_output || opts.join_output || opts.raw_output0 {
        if let JsonValue::String(s) = value {
            if opts.seq {
                print!("\u{1e}");
            }
            print!("{s}");
            if opts.raw_output0 {
                let mut out = std::io::stdout();
                out.write_all(&[0u8])
                    .map_err(|e| format!("failed to write output: {e}"))?;
            } else if !opts.join_output {
                println!();
            }
            return Ok(());
        }
    }

    let fmt_opts = FormatOptions {
        compact: opts.compact_output,
        indent_width: opts.indent,
        use_tabs: opts.use_tabs,
        sort_keys: opts.sort_keys,
        ascii_only: opts.ascii_output,
        color: opts.color && !opts.monochrome,
    };
    let out = format_json_with_options(value, &fmt_opts);
    if opts.seq {
        print!("\u{1e}");
    }
    println!("{out}");
    Ok(())
}

/// Produce the `--stream` leaf events for one value, matching `jq --stream`:
/// every leaf is a `[path, value]` array, and each non-empty container is
/// followed by a `[last-child-path]` end marker.
fn stream_events(value: &JsonValue) -> Vec<JsonValue> {
    let mut events = Vec::new();
    let mut path: Vec<JsonValue> = Vec::new();
    stream_into(value, &mut path, &mut events);
    events
}

fn stream_into(value: &JsonValue, path: &mut Vec<JsonValue>, events: &mut Vec<JsonValue>) {
    match value {
        JsonValue::Array(arr) if arr.is_empty() => {
            events.push(leaf_event(path, JsonValue::Array(vec![])));
        }
        JsonValue::Object(pairs) if pairs.is_empty() => {
            events.push(leaf_event(path, JsonValue::Object(vec![])));
        }
        JsonValue::Array(arr) => {
            for (i, v) in arr.iter().enumerate() {
                path.push(JsonValue::Number(i.to_string()));
                stream_into(v, path, events);
                path.pop();
            }
            let mut end = path.clone();
            end.push(JsonValue::Number((arr.len() - 1).to_string()));
            events.push(JsonValue::Array(vec![JsonValue::Array(end)]));
        }
        JsonValue::Object(pairs) => {
            for (k, v) in pairs.iter() {
                path.push(JsonValue::String(k.clone()));
                stream_into(v, path, events);
                path.pop();
            }
            let mut end = path.clone();
            end.push(JsonValue::String(pairs.last().unwrap().0.clone()));
            events.push(JsonValue::Array(vec![JsonValue::Array(end)]));
        }
        scalar => {
            events.push(leaf_event(path, scalar.clone()));
        }
    }
}

fn leaf_event(path: &[JsonValue], value: JsonValue) -> JsonValue {
    JsonValue::Array(vec![JsonValue::Array(path.to_vec()), value])
}

// ── jqc-fmt (JSON/JSONC formatter) ─────────────────────────────────────────

pub const FMT_HELP: &str = concat!(
    "jqc-fmt - JSON/JSONC formatter [version ",
    env!("CARGO_PKG_VERSION"),
    "]\n",
    "\n",
    "Usage:\tjqc-fmt [options] [file...]\n",
    "\n",
    "Formats JSON or JSONC (JSON with // and /* */ comments) from the given\n",
    "files, or from standard input when no file is given.  Comment text is\n",
    "preserved and re-indented to match the surrounding structure.\n",
    "\n",
    "Multiple files can be given (e.g. from a shell glob such as *.json).\n",
    "With --in-place each file is rewritten in place; the original file is\n",
    "backed up to <file>.jqc-backup before it is overwritten.\n",
    "\n",
    "Options:\n",
    "  -i, --in-place            rewrite each file in place (backup: <file>.jqc-backup)\n",
    "      --indent n            use n spaces per level (default: 2)\n",
    "  -h, --help                show this help\n",
    "      --                     treat remaining arguments as file names\n",
    "\n",
    "Examples:\n",
    "  jqc-fmt settings.jsonc\n",
    "  jqc-fmt *.jsonc                    # multiple files to stdout\n",
    "  jqc-fmt --in-place *.jsonc         # reformat files in place\n",
    "  jqc-fmt -i --indent 4 settings.json\n",
    "  echo '{\"a\":1}' | jqc-fmt\n",
);

pub fn run_fmt(args: &[String]) -> i32 {
    let mut files: Vec<String> = Vec::new();
    let mut indent = 2usize;
    let mut in_place = false;
    let mut end_of_options = false;

    let mut i = 1;
    while i < args.len() {
        let a = &args[i];
        if end_of_options {
            files.push(a.clone());
            i += 1;
            continue;
        }
        if a == "-h" || a == "--help" || (a == "help" && files.is_empty()) {
            print!("{FMT_HELP}");
            return JQ_OK;
        } else if a == "-i" || a == "--in-place" {
            in_place = true;
            i += 1;
        } else if a == "--" {
            end_of_options = true;
            i += 1;
        } else if a == "--indent" {
            if i + 1 >= args.len() {
                eprintln!("jqc-fmt: --indent requires a number");
                return JQ_ERROR_SYSTEM;
            }
            match args[i + 1].parse::<usize>() {
                Ok(n) if n <= 8 => indent = n,
                _ => {
                    eprintln!("jqc-fmt: invalid indent (expected 0..=8)");
                    return JQ_ERROR_SYSTEM;
                }
            }
            i += 2;
        } else if a.starts_with('-') && a.len() > 1 {
            eprintln!("jqc-fmt: unknown option {a}");
            return JQ_ERROR_SYSTEM;
        } else {
            files.push(a.clone());
            i += 1;
        }
    }

    if files.is_empty() {
        if in_place {
            eprintln!("jqc-fmt: --in-place requires at least one file");
            return JQ_ERROR_SYSTEM;
        }
        let input = read_all(std::io::stdin());
        return format_one(&input, indent);
    }

    if in_place {
        // Process every file; report errors and continue with the rest.
        let mut exit_code = JQ_OK;
        for file in &files {
            if let Err((code, msg)) = format_file_in_place(file, indent) {
                eprintln!("{msg}");
                if exit_code == JQ_OK {
                    exit_code = code;
                }
            }
        }
        return exit_code;
    }

    // Non-in-place: print each formatted file to stdout, separated by a blank line.
    let mut exit_code = JQ_OK;
    let mut wrote_any = false;
    for file in &files {
        match std::fs::read_to_string(file) {
            Ok(input) => match format_jsonc_with_indent(&input, indent) {
                Ok(out) => {
                    if wrote_any {
                        println!();
                    }
                    print!("{}", with_trailing_newline(out));
                    wrote_any = true;
                }
                Err(e) => {
                    eprintln!("jqc-fmt: error: {file}: {e}");
                    if exit_code == JQ_OK {
                        exit_code = JQ_ERROR_UNKNOWN;
                    }
                }
            },
            Err(e) => {
                eprintln!("jqc-fmt: cannot read '{file}': {e}");
                if exit_code == JQ_OK {
                    exit_code = JQ_ERROR_SYSTEM;
                }
            }
        }
    }
    exit_code
}

/// Backup path for in-place formatting: `<file>.jqc-backup`.
fn fmt_backup_path(path: &std::path::Path) -> std::path::PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".jqc-backup");
    std::path::PathBuf::from(os)
}

/// Ensure the formatted text ends with a newline (unless it is empty),
/// matching the stdout output of `jqc-fmt`.
fn with_trailing_newline(mut s: String) -> String {
    if !s.is_empty() && !s.ends_with('\n') {
        s.push('\n');
    }
    s
}

/// Format one file in place.
///
/// The original file is backed up to `<file>.jqc-backup` before being
/// overwritten (an existing backup is preserved).  The write is atomic (temp
/// file + rename) and preserves the file's permissions, so a failure never
/// leaves a truncated or partially-written file behind.
fn format_file_in_place(file: &str, indent: usize) -> Result<(), (i32, String)> {
    let path = std::path::Path::new(file);
    let input = std::fs::read_to_string(path)
        .map_err(|e| (JQ_ERROR_SYSTEM, format!("jqc-fmt: cannot read '{file}': {e}")))?;

    let formatted = format_jsonc_with_indent(&input, indent)
        .map_err(|e| (JQ_ERROR_UNKNOWN, format!("jqc-fmt: error: {file}: {e}")))?;
    let formatted = with_trailing_newline(formatted);

    if formatted == input {
        // Already formatted: do not rewrite the file or create a backup.
        return Ok(());
    }

    let backup = fmt_backup_path(path);
    if !backup.exists() {
        std::fs::copy(path, &backup).map_err(|e| {
            (
                JQ_ERROR_SYSTEM,
                format!(
                    "jqc-fmt: cannot back up '{file}' to '{}': {e}",
                    backup.display()
                ),
            )
        })?;
        eprintln!("jqc-fmt: backed up '{file}' to '{}'", backup.display());
    }

    write_file_atomic(path, &formatted)
        .map_err(|e| (JQ_ERROR_SYSTEM, format!("jqc-fmt: {e}")))
}

/// Atomically replace `path` with `content`, preserving the original
/// permissions.  Writes a temporary file in the same directory and renames it
/// over the target.
fn write_file_atomic(path: &std::path::Path, content: &str) -> Result<(), String> {
    let mut tmp_os = path.as_os_str().to_os_string();
    tmp_os.push(".jqc-tmp");
    let tmp = std::path::PathBuf::from(tmp_os);

    {
        let mut f = std::fs::File::create(&tmp)
            .map_err(|e| format!("cannot write '{}': {e}", tmp.display()))?;
        if let Err(e) = f.write_all(content.as_bytes()) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("cannot write '{}': {e}", tmp.display()));
        }
        let _ = f.sync_all();
    }

    if let Ok(meta) = std::fs::metadata(path) {
        let _ = std::fs::set_permissions(&tmp, meta.permissions());
    }

    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("cannot replace '{}': {e}", path.display())
    })
}

fn format_one(input: &str, indent: usize) -> i32 {
    match format_jsonc_with_indent(input, indent) {
        Ok(out) => {
            print!("{out}");
            if !out.is_empty() && !out.ends_with('\n') {
                println!();
            }
            JQ_OK
        }
        Err(e) => {
            eprintln!("jqc-fmt: error: {e}");
            JQ_ERROR_UNKNOWN
        }
    }
}

fn read_all(mut r: impl Read) -> String {
    let mut buf = String::new();
    let _ = r.read_to_string(&mut buf);
    buf
}

// ── jqc-lsp (language server) ─────────────────────────────────────────────

pub const LSP_HELP: &str = concat!(
    "jqc-lsp - JSON/JSONC language server [version ",
    env!("CARGO_PKG_VERSION"),
    "]\n",
    "\n",
    "Usage:\tjqc-lsp\n",
    "\n",
    "Runs a Language Server Protocol (LSP) server for JSON and JSONC documents\n",
    "over stdin/stdout.  It is normally started by an editor (VS Code, Zed,\n",
    "Helix).\n",
    "\n",
    "Supported LSP methods:\n",
    "  initialize / initialized / shutdown / exit\n",
    "  textDocument/didOpen, didChange, didClose, didSave\n",
    "  textDocument/formatting          (honours tabSize, insertSpaces,\n",
    "                                    trimTrailingWhitespace,\n",
    "                                    insertFinalNewline, endOfLine)\n",
    "  textDocument/rangeFormatting\n",
    "  textDocument/hover\n",
    "  textDocument/completion\n",
    "  textDocument/documentSymbol\n",
    "  textDocument/foldingRange\n",
    "  textDocument/selectionRange\n",
    "\n",
    "Notifications emitted:\n",
    "  textDocument/publishDiagnostics\n",
    "\n",
    "Options:\n",
    "  -h, --help   show this help\n",
    "  help          show this help\n",
    "\n",
    "Examples:\n",
    "  jqc install-editor all     # configure VS Code, Zed and Helix\n",
);

pub fn run_lsp_entry(args: &[String]) -> i32 {
    if let Some(arg) = args.get(1) {
        if arg == "-h" || arg == "--help" || arg == "help" {
            print!("{LSP_HELP}");
            return JQ_OK;
        }
    }
    run_lsp()
}
