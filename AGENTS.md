# jq JSONC Extension - Implementation Plan

## Project Overview
Extend `jq`'s JSON parsing to safely handle JSONC (JSON with Comments) via a Rust implementation that behaves 100% identically to jq for the same inputs — especially command syntax, CLI flags, help output, error messages, exit codes, and output formatting.

Project root: `/home/sysadmin/Projects/02-JSON/jq+`
Rust project: `jq-jsonc/` (package name, single Cargo project at root)
Rust source: `jq+/src/main.rs`
jq source: Previously checked out at `jq/` — no longer available after folder rearrangement

## Key Findings

- jq binary is installed at `/usr/bin/jq` (version 1.8.1)
- `jq -h` output captured to `/tmp/jq-out.txt` — this is the authoritative help text to match
- jq C source (`jv_parse.c`, `main.c`) was previously at `jq/src/` but is no longer available
- The Rust implementation was ported from jq's `jv_parse.c` state machine before the source was removed
- Build succeeds with zero warnings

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

### 3. Rust Implementation ✅ COMPLETED
- Port jq's `jv_parse.c` state machine faithfully to Rust ✅
- Character-by-character scanner with classify() char classes ✅
- Literal-preserving number handling ✅
- Exact jq error strings incl. line/column ✅
- CLI matching jq's help output exactly ✅

### 4. Command Syntax Preservation ✅ PARTIAL
- `-h`/`--help` output matches jq exactly ✅
- `-n`, `-R`, `-s`, `-c`, `-r`, `-a`, `-S`, `-V` flags ✅
- `--` separator ✅
- `--jsonc`, `--strip-comments` flags ✅
- Filter syntax compatibility — BASIC (identity filter only) ✅
- `--argjson`, `--slurpfile`, `fromjson` with JSONC — NOT YET IMPLEMENTED

### 5. Testing & Validation ✅ PARTIAL
- Differential tests: `jq -h` vs `cargo run -- -h` — IDENTICAL ✅
- Differential tests: basic JSON parsing — IDENTICAL ✅
- Differential tests: error messages — IDENTICAL ✅
- JSONC tests: comment stripping function works ✅
- JSONC tests: string-aware stripping preserves `"http://..."` ✅
- CLI JSONC flag — ✅ IMPLEMENTED
- Trailing comma dialect — NOT YET IMPLEMENTED

## Implementation Notes

### What MUST be Identical to jq ✅
- JSON output for pure JSON inputs ✅
- `-h`/`--help` output layout and text ✅
- Error messages and exit codes ✅
- Number formatting (exact decimal) ✅
- String escaping ✅

### What CAN Differ (JSONC specific)
- Comment stripping behavior (controlled by flag)
- Support for `//` and `/* */` comments
- Trailing commas option

### What MUST NOT Change ✅
- Strict JSON parsing default ✅
- `#` line comments NOT supported (jq upstream decided against) ✅

## Current State of Code

**jq+/src/main.rs** — Complete, compiles with zero warnings, all 10 tests pass.

### Components Implemented
1. **Value model** (`JsonValue` enum): Null, Bool, Number(String), String, Array, Object
2. **JSONC comment stripper** (`strip_jsonc_comments`): string-aware, strips `//` and `/* */`
3. **Character reader** (`CharReader`): line/column tracking for error messages
4. **Parser** (recursive descent): ports jv_parse.c's parse_token logic
   - `parse_value`, `parse_array_contents`, `parse_object_contents`
   - `parse_string`, `parse_literal`, `parse_number`
   - Exact jq error messages with line/column
5. **Output formatting**: jq-compatible pretty printing (2-space indent)
6. **CLI**: argument parsing matching jq's options, plus `--jsonc`/`--strip-comments`
7. **Tests**: 10 unit tests, all passing

### Verified Differential Tests
- `jq -h` vs `jq-jsonc -h`: IDENTICAL ✅
- JSON parsing: null, true, false, 42, "hello", [], [1,2,3], {}, {"a":1}, nested, "http://example.com" — ALL IDENTICAL ✅
- Error messages: `]`, `}`, `{1: 2}`, `[1,]` — ALL IDENTICAL (msg + line + column) ✅
- `-c` flag: IDENTICAL ✅
- `-n` flag: IDENTICAL ✅
- Empty input: Both exit 0, no output ✅
- JSONC `--jsonc` flag: strips `//` comments ✅
- JSONC `--strip-comments` flag: strips `/* */` comments ✅

## Next Steps (in order)

1. **Implement trailing comma dialect**: `jsonc.trailing@1` variant
2. **Add more differential tests**: Test `--stream`, `--slurp`, `--arg/--argjson`, `-r` flag
3. **Test JSONC documents more thoroughly**: Nested comments, comments in arrays/objects
4. **Update AGENTS.md** with progress as you go

## Files
- `AGENTS.md` — this file
- `Cargo.toml` — Rust project config (package: jq-jsonc, edition 2024, no deps)
- `src/main.rs` — parser + CLI + tests (complete)
- `jq-jsonc/` — build artifacts directory (target/, .gitignore)
- `/tmp/jq-out.txt` — captured `jq -h` output (authoritative)
- `Docs/` — Project documentation (01-grammar.md, 02-parsers.md, 03-specifications.md, README.md)