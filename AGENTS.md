# jqc — jq-compatible JSON processor with JSONC and multi-format support

## Project Overview

`jqc` is a Rust reimplementation of `jq` that behaves identically to `jq` for the same JSON inputs (command syntax, CLI flags, help output, error messages, exit codes, output formatting). Outputs may differ only where the names `jq` and `jqc` are referred (help text, error prefixes, version string).

In addition to strict JSON, `jqc` safely handles **JSONC** (JSON with `//` and `/* */` comments) and adds **multi-format** support (`--from`/`--to` for YAML, TOML, CBOR, XML), using [`01mf02/jaq`](https://github.com/01mf02/jaq) as the reference for those formats.

Project root: `/home/sysadmin/Projects/02-JSON/jq+`
Rust project: package `jqc` v0.1.0, edition 2024, single Cargo project at root.
Rust source: `jq+/src/`
jq reference binary: `/usr/bin/jq` (1.8.1). jaq reference binary: `jaq/` at project root (v3.2.0).

## Key Findings

- `jq -h` vs `jqc -h`: identical except `jq`→`jqc` naming ✅ (verified)
- JSON output for pure JSON inputs: byte-identical to `jq` ✅ (verified)
- Error messages / exit codes: identical except `jq:`→`jqc:` prefix ✅ (verified)
- Build: zero warnings ✅
- Tests: 25 unit tests + 8 differential integration tests, all passing ✅

## Prioritized Requirements

### 1. Core JSONC Parsing ✅ COMPLETED
- Support `//` line comments ✅
- Support `/* */` block comments ✅
- Strip comments from JSON input while preserving filter behavior ✅
- String-aware comment stripping (comments inside strings are NOT stripped) ✅
- Option `--strip-comments` or `--jsonc` flag ✅

### 2. JSONC Variants ⚠️ PARTIAL
- `jsonc.default@1` - comments, no trailing commas (default) ✅
- `jsonc.trailing@1` - comments AND trailing commas — NOT YET IMPLEMENTED
- Strict JSON parsing remains the default ✅

### 3. Multi-format support (`--from`/`--to`) ✅ IMPLEMENTED
Reference: `jaq` (v3.2.0). Formats: `raw, raw0, json, cbor, yaml, toml, xml, csv, tsv`.
Implemented conversions: **yaml, toml, cbor, xml**. (`csv`, `tsv`, `raw`, `raw0` recognised but not yet implemented.)

- XML uses the canonical "tac" representation: element → `{"t": tag, "a"?: attrs, "c"?: children}`, plus `xmldecl`, `comment`, `pi`, `doctype`, `cdata` as stream items/children — matches `jaq --from xml` / `--to xml` ✅
- CBOR via `ciborium` — matches `jaq --from cbor` / `--to cbor` round-trip exactly ✅
- TOML via `toml` crate — matches `jaq --from toml` / `--to toml` ✅
- YAML via `serde_yaml` — structure/types/key order preserved ✅

### 4. Rust Implementation ✅ COMPLETED
- Port of jq's `jv_parse.c` state machine to Rust ✅
- Literal-preserving number handling (`JsonValue::Number(String)`) ✅
- Exact jq error strings incl. line/column ✅ (with `jqc:` prefix)
- CLI matching jq's help output (with `jqc` naming) ✅

### 5. Command Syntax Preservation ✅ COMPLETED
- `-h`/`--help` output matches jq format (with `jqc` naming) ✅
- `-n`, `-R`, `-s`, `-c`, `-r`, `-a`, `-S`, `-V`, `-C`, `-M`, `-f`, `-L`, `-e` flags ✅
- `--jsonc`, `--strip-comments`, `--from`, `--to` flags ✅
- `--` separator ✅
- No filter provided → prints help (matches jq) ✅
- Filter syntax compatibility — BASIC (identity filter `.`) ✅
- `--argjson`, `--slurpfile`, `fromjson` with JSONC — NOT YET IMPLEMENTED

### 5. Online help ✅ IMPLEMENTED
- `-h` / `--help` → short usage (jq-compatible, byte-identical to `jq -h` except naming) ✅
- `jqc help` → full manpage / user guide (replaces a standalone manual) ✅
- `jqc help <topic>` → single section of the manual (topics: synopsis, description, jsonc, formats, options, exit-codes, examples, divergence) ✅
- Unknown topic → exit code 2 with a clear error ✅
- Help system is hierarchical and ready for subcommands (e.g. `jqc fmt help`, `jqc lsp help`) ✅

### 6. Testing & Validation ✅ COMPLETED
- Differential: `jq -h` vs `jqc -h` — matches with `jqc` naming ✅
- Differential: JSON parsing — IDENTICAL to `jq` ✅
- Differential: error messages — IDENTICAL to `jq` (with `jqc:` prefix) ✅
- Differential (vs `jaq`): XML/CBOR/TOML/YAML conversions — match where reference crates agree ✅
- JSONC tests: comment stripping, string-aware preservation ✅
- Empty input handling — matches `jq` ✅
- No-arguments behavior — prints help ✅

## Documented Divergences from `jaq` (formats only — not JSON)

These are intentional or inherent to the chosen reference crates, not JSON regressions:

1. **YAML number normalization** — `serde_yaml` parses numbers to f64/i64, so `1.50` → `1.5` and `1e10` → `10000000000.0`, whereas `jaq`/`saphyr` preserves raw scalar text (`1.50`, `1e10`). To match `jaq` exactly, adopt `saphyr` (not currently cached/offline).
2. **YAML output style** — `serde_yaml` emits block sequences at the parent indent (`- 1`) and single-quotes numeric-looking strings (`'123'`); `jaq`/`saphyr` indents (`  - 1`) and double-quotes (`"123"`). Both are valid YAML.
3. **XML escaping** — `jqc` escapes `&`, `<`, `>` in text/attributes for valid XML output; `jaq` emits them unescaped (a known limitation). This is a deliberate, sensible improvement.

## What MUST be Identical to `jq` ✅
- JSON output for pure JSON inputs
- `-h`/`--help` layout and text (with `jqc` naming)
- Error messages and exit codes (with `jqc:` prefix)
- Number formatting (exact decimal)
- String escaping
- No-filter behavior (prints help, doesn't wait for stdin)

## What CAN Differ
- Comment stripping behavior (controlled by `--jsonc`/`--strip-comments`)
- Help text / error prefix use `jqc` instead of `jq`
- Format output styling per the documented divergences above

## What MUST NOT Change ✅
- Strict JSON parsing default
- `#` line comments NOT supported

## Current State of Code

**25 unit tests + 8 differential integration tests, all passing; zero build warnings.**

| File | Role |
|------|------|
| `Cargo.toml` | package `jqc` v0.1.0, deps: `serde`, `serde_yaml`, `toml`, `ciborium`, `xmlparser` |
| `src/main.rs` | entry point, `run()`/`main()`, inline unit tests |
| `src/cli.rs` | `Options`, `parse_args()`, `read_stdin_bytes()`, `JQ_HELP` (jq-compatible help text) |
| `src/parser.rs` | `CharReader`, `JsonValue`, `Parser` (jq's `jv_parse.c` port) |
| `src/formatter.rs` | `format_json()`, `write_value()`, `write_string()` |
| `src/jsonc.rs` | `strip_jsonc_comments()` (string-aware) |
| `src/error.rs` | exit codes (`JQ_OK=0`, `JQ_ERROR_SYSTEM=2`, `JQ_ERROR_UNKNOWN=5`) |
| `src/format.rs` | `Format` enum, `--from`/`--to` conversions for YAML/TOML/CBOR/XML |
| `src/lib.rs` | lib crate root, re-exports |
| `tests/differential.rs` | integration tests shelling out to `jqc` + `jaq` binaries (skipped if `jaq` absent) |
| `jaq/` | reference binary (v3.2.0) |
| `/usr/bin/jq` | reference binary (1.8.1) |

## Verified Differential Tests
- `jq -h` vs `jqc -h`: identical except `jq`→`jqc` naming ✅
- JSON: `null`, `true`, `false`, `42`, `"hello"`, `[]`, `[1,2,3]`, `{}`, `{"a":1}`, nested — ALL IDENTICAL to `jq` ✅
- Errors: `]`, `}`, `{1: 2}`, `[1,]` — IDENTICAL (msg + line + column, `jqc:` prefix) ✅
- `-c`, `-n`, empty input, no-args: IDENTICAL to `jq` ✅
- vs `jaq`: XML (`from`/`to`), CBOR round-trip, TOML (`from`/`to`), YAML scalar/float/map — match ✅

## Next Steps (in order)
1. **Implement trailing comma dialect**: `jsonc.trailing@1` variant.
2. **Add more differential tests**: `--stream`, `--slurp`, `--arg`/`--argjson`, `-r` flag.
3. **Test JSONC documents more thoroughly**: nested comments, comments in arrays/objects.
4. **Offline caveat**: adding new crates (e.g. `saphyr` for exact YAML parity, `clap`, `quick-xml`) requires network access to crates.io; the sandbox currently builds offline from the cached registry.

## Files (key)
- `AGENTS.md` — this file
- `Cargo.toml` — package `jqc` v0.1.0
- `src/main.rs`, `src/cli.rs`, `src/parser.rs`, `src/formatter.rs`, `src/jsonc.rs`, `src/error.rs`, `src/format.rs`, `src/lib.rs`
- `tests/differential.rs`
- `mise.toml` — tool versions + convenience tasks
- `Docs/` — project documentation
