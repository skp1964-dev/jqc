# jqc

A Rust reimplementation of [`jq`](https://jqlang.org/) that behaves identically to `jq`
for the same JSON inputs (command syntax, CLI flags, help output, error messages, exit
codes, output formatting). Outputs may differ only where the names `jq` and `jqc` are
referred (help text, error prefixes, version string).

In addition to strict JSON, `jqc` safely handles **JSONC** (JSON with `//` and `/* */`
comments) and adds **multi-format** support (`--from`/`--to` for YAML, TOML, CBOR, XML),
using [`01mf02/jaq`](https://github.com/01mf02/jaq) as the reference for those formats.

Documentation:

- [`USERGUIDE.md`](USERGUIDE.md) — complete reference (CLI options, filter language, JSONC,
  multi-format, formatter, language server, editor install, packaging, testing, limitations)
- [`TUTORIAL.md`](TUTORIAL.md) — hands-on, step-by-step tutorial (every code block is
  executed by `scripts/test-tutorial.sh`)
- [`editors/README.md`](editors/README.md) — Helix, Zed and VS Code setup
- [`AGENTS.md`](AGENTS.md) — implementation plan and status

## Features

- **JSON**: byte-identical output to `jq` for pure JSON inputs.
- **JSONC**: `//` line comments and `/* */` block comments via `--jsonc` / `--strip-comments`,
  string-aware (comments inside strings like `"http://..."` are preserved).
- **Multi-format**: `--from <fmt>` / `--to <fmt>` for `yaml`, `toml`, `cbor`, `xml`
  (plus `json`). XML uses the canonical `{"t": tag, "a"?: attrs, "c"?: children}`
  ("tac") representation, matching jaq.
- **jq-compatible CLI**: `-h/--help`, `-n`, `-R`, `-s`, `-c`, `-r`, `-a`, `-S`, `-V`,
  `--from`, `--to`, `--`, etc. `jqc -h` matches `jq -h` except for `jq`/`jqc` naming.
- **Literal-preserving numbers**: `1e10` stays `1e10` (not `10000000000`).

## Quick start

```bash
# Build
cargo build

# Run tests
cargo test

# Pretty-print JSON (like jq .)
echo '{"foo": 0}' | cargo run --quiet -- .

# JSONC with comments
echo '{"a": 1 // comment
}' | cargo run --quiet -- --jsonc .

# Convert YAML -> JSON
echo 'foo: bar' | cargo run --quiet -- --from yaml .

# Convert JSON -> TOML
echo '{"a": 1}' | cargo run --quiet -- --to toml .

# Convert JSON -> XML (tac representation)
echo '{"t":"a","c":["hi"]}' | cargo run --quiet -- --to xml .
```

## Verification

`jqc` is validated differentially against `jq` (JSON) and `jaq` (formats):

- `jq -h` vs `jqc -h`: identical except `jq`/`jqc` naming.
- JSON output: byte-identical to `jq`.
- Error messages / exit codes: identical except `jq:`/`jqc:` prefix.
- XML/CBOR/TOML/YAML vs `jaq`: match where the reference crates agree.

Run `cargo test` (309 tests: 93 unit tests + 216 integration tests; the integration
suites that compare against `jq`/`jaq` are skipped when those reference binaries are absent).

### Web corpus regression suite

`tests/corpus/` holds real-world documents collected from the web (7 strict JSON,
5 JSONC, 8 JSON5), and `tests/corpus_tests.rs` runs them through the parser,
formatter, CLI and the `jqc-fmt` personality:

- **JSON**: byte-identical output to `jq` on several filters, round-trip, formatter
  content preservation and idempotence.
- **JSONC**: `--jsonc` / `--jsonc-trailing` output matches `jq` on the
  comment-stripped document; `jqc-fmt` preserves every comment's text verbatim and
  is idempotent.
- **JSON5**: clean rejection (exit 5, parse error with line/column), never a panic.

Re-download the corpus with `mise run fetch-corpus` (or `scripts/fetch-corpus.sh`).
Provenance and licenses are listed in `tests/corpus/README.md`.

## Project layout

- `Cargo.toml` — package `jqc` v0.2.0, edition 2024
- `src/main.rs` — entry point; selects the personality (`jqc`, `jqc-fmt`, `jqc-lsp`) from `argv[0]`
- `src/app.rs` — `run_jq()`, `run_fmt()`, `run_lsp_entry()`
- `src/cli.rs` — `Options`, `parse_args()`, `JQ_HELP`
- `src/parser.rs` — `CharReader`, `JsonValue`, `Parser` (port of jq's `jv_parse.c`)
- `src/filter.rs` — jq filter lexer/parser/AST
- `src/filter_eval.rs` — filter evaluator and builtins
- `src/formatter.rs` — jq-compatible pretty printing
- `src/jsonc.rs` — string-aware JSONC comment stripping
- `src/jsonc_fmt.rs` — comment-preserving JSONC formatter
- `src/lsp.rs` — JSON/JSONC language server (hover, completion, formatting, symbols, folding, selection)
- `src/help.rs` — online manual / user guide
- `src/error.rs` — exit codes
- `src/format.rs` — `Format` enum and YAML/TOML/CBOR/XML conversions
- `src/lib.rs` — lib crate root
- `tests/` — integration test suites (differential, filters, flags, LSP, formats, corpus)
- `tests/corpus/` — real-world JSON/JSONC/JSON5 web corpus (see its `README.md`)
- `mise.toml`, `scripts/` — build/test/package/version/release convenience tasks
- `debian/`, `.github/workflows/release.yml` — Debian packaging and GitHub release workflow
- `AGENTS.md` — prioritised requirements and implementation plan

## Requirements

- Rust toolchain (rustc/cargo). Builds offline from the cached crate registry.
