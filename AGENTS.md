# jqc — jq-compatible JSON processor with JSONC and multi-format support

## Project Overview

`jqc` is a Rust reimplementation of `jq` that behaves identically to `jq` for the same JSON inputs (command syntax, CLI flags, help output, error messages, exit codes, output formatting). Outputs may differ only where the names `jq` and `jqc` are referred (help text, error prefixes, version string).

In addition to strict JSON, `jqc` safely handles **JSONC** (JSON with `//` and `/* */` comments) and adds **multi-format** support (`--from`/`--to` for YAML, TOML, CBOR, XML), using [`01mf02/jaq`](https://github.com/01mf02/jaq) as the reference for those formats.

Project root: `/home/sysadmin/Projects/02-JSON/jq+`
Rust project: package `jqc` v0.2.0, edition 2024, single Cargo project at root.
Rust source: `jq+/src/`
jq reference binary: `/usr/bin/jq` (1.8.1). jaq reference binary: `jaq/` at project root (v3.2.0).

## Key Findings

- `jq -h` vs `jqc -h`: identical except `jq`→`jqc` naming ✅ (verified)
- JSON output for pure JSON inputs: byte-identical to `jq` ✅ (verified)
- Error messages / exit codes: identical except `jq:`→`jqc:` prefix ✅ (verified)
- Build: zero warnings ✅
- Tests: 324 tests (93 lib unit + 231 integration), all passing ✅
- Multi-personality binaries by `argv[0]`: `jqc`, `jqc-fmt`, `jqc-lsp` ✅

## Prioritized Requirements

### 1. Core JSONC Parsing ✅ COMPLETED
- Support `//` line comments ✅
- Support `/* */` block comments ✅
- Strip comments from JSON input while preserving filter behavior ✅
- String-aware comment stripping (comments inside strings are NOT stripped) ✅
- Option `--strip-comments` or `--jsonc` flag ✅

### 2. JSONC Variants ✅ COMPLETED
- `jsonc.default@1` - comments, no trailing commas (default, `--jsonc`) ✅
- `jsonc.trailing@1` - comments AND trailing commas (`--jsonc-trailing`) ✅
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
- `-n` (null input), `-s`/`--slurp` (slurp + multi-value input) ✅
- `-c` (compact), `-r`/`--raw-output`, `-j`/`--join-output`, `--raw-output0` ✅
- `-R`, `-a`, `-S`, `-V` flags parsed (`-V` prints version; `-R`/`-a`/`-S` inert for `.`) ✅
- `--jsonc`, `--strip-comments`, `--jsonc-trailing`, `--from`, `--to` flags ✅
- `--arg`, `--argjson`, `--slurpfile`, `--rawfile` (variables validated + stored; not yet referenced by the `.` filter) ✅
- `--stream` (streaming leaf-path output, byte-identical to `jq --stream`) ✅
- `--` separator ✅
- No filter provided → prints help (matches jq) ✅
- Filter syntax compatibility — field access, `.foo`, `.[0]` (incl. negative/float indices), `.[]`, slices `.[a:b]` (arrays + strings), dynamic bracket indices and slice bounds (`.[$k]`, `.[.x]`, `.[0:length-1]`), pipes, `$name`, arithmetic, comparisons, `and/or/not`, `//`, `if/elif/else/end`, `..` recursive descent, `?` optional, `expr as $var | body`, `reduce`, `try/catch`, `error`, string interpolation `"\(...)"`, user-defined functions `def name[(params)]: body; rest` (filter arguments, recursion, arity overloading, lexical variable scoping), type-selection builtins (`scalars`, `numbers`, `strings`, `booleans`, `nulls`, `arrays`, `objects`, `iterables`, `finites`, `normals`), path builtins (`paths/0`, `paths/1`, `path/1`, `getpath/1`, `setpath/2`, `del/1`, `delpaths/1`), plus `length`, `keys`, `type`, `map`, `select`, `add`, `sort`, `unique`, `reverse`, `tostring`, `tonumber`, `join`, `split`, `startswith`, `endswith`, `contains`, `has`, `to_entries`, `from_entries`, `with_entries`, `range`, `explode`, `implode`, `toarray`, `first`, `last`, `flatten`, `abs`, `floor`, `ceil`, `round`, `sqrt`, `ascii_downcase`, `ascii_upcase`, `not`, `empty`, `values` ✅
- Array/object construction collects ALL outputs (e.g. `[.[]]`, `{a: (1,2)}` cartesian product) ✅
- null indexing returns null (`null | .a` → null, `null | .[0]` → null) ✅
- Runtime error messages match jq: `jqc: error (at <stdin>:N): msg` with jq's per-value line number (`(at <unknown>)` for `-n`); errors do not abort processing and the exit code reflects the last value ✅
- Streaming parse: values before a parse error are still output, then the parse error is reported (exit 5) ✅
- Filter compile/validate before input read: undefined `$var`/function → exit 3 ✅
- `--arg`, `--argjson`, `--slurpfile`, `--rawfile` variables now referenceable via `$name` ✅
- CLI option-vs-filter rule matches jq: `-` followed by a letter (or `--`) is an option; `-5`, `-.foo`, `-$x` are filters ✅
- `-e`/`--exit-status` (0 truthy / 1 false-or-null / 4 no output), `-f`/`--from-file`, `-L`/`--library-path` (accepted), `-C`/`--color-output`, `-M`/`--monochrome-output` (-M wins regardless of order), `--tab`, `--indent n` (-1..=7), `--unbuffered`, `--args`, `--jsonargs` (→ `$ARGS.positional`/`$ARGS.named`), `--seq` (RFC 7464), `--stream-errors`, `--build-configuration` ✅
- `-R`/`--raw-input` (lines → strings; `-Rs` whole input; `-Rn` null), `-S`/`--sort-keys`, `-a`/`--ascii-output` (incl. surrogate pairs), `-C` ANSI colors match jq byte-for-byte ✅
- Short option clusters (`-nc`, `-rS`, `-cf file`, `-a5` → `Unknown option -5`) and jq's `Unknown option` message format ✅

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
- Per-format test suites (`json`, `jsonc`, `yaml`, `toml`, `cbor`, `xml`) on real documents ✅
- Empty input handling — matches `jq` ✅
- No-arguments behavior — prints help ✅

### 7. Multi-personality binaries ✅ IMPLEMENTED
A single executable whose behaviour is selected by its invocation name (`argv[0]`);
packaging/install creates symlinks or wrappers for the alternate names.

- `jqc` — drop-in `jq`-compatible processor (identity filter `.` supported) ✅
- `jqc-fmt` — JSON/JSONC formatter, **comment-preserving**; accepts multiple files (shell globs) and `-i`/`--in-place` with automatic `<file>.jqc-backup` backups, atomic writes and permission preservation ✅
- `jqc-lsp` — minimal JSON/JSONC language server over stdio ✅

The formatter (`jqc-fmt`, and `jqc-lsp`'s `textDocument/formatting`) preserves the
**text** of every comment and re-indents it to match the surrounding structure.
Unlike the strict `jqc` parser (which mirrors `jq` and rejects trailing commas),
the formatter accepts a trailing comma — the canonical JSONC formatter behaviour.

Formatter CLI (`jqc-fmt [options] [file...]`):
- Multiple files are accepted (e.g. shell-expanded globs); formatted outputs to stdout
  are separated by a blank line.
- `-i` / `--in-place`: rewrite each file in place. Before overwriting, the original is
  backed up once to `<file>.jqc-backup` (an existing backup is preserved). The write is
  atomic (temp file in the same directory + rename) and preserves file permissions.
  Already-formatted files are not rewritten and get no backup. Invalid/unreadable files
  are left untouched, errors are reported, and the remaining files are still processed
  (exit code = first error). `--in-place` requires at least one file.
- `--indent n` (0..=8, default 2), `--` (end of options), `-h`/`--help`/`help`.
- Covered by `tests/fmt_tests.rs` (15 tests).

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

**324 tests (93 lib unit + 231 integration), all passing; zero build warnings.**

| File | Role |
|------|------|
| `Cargo.toml` | package `jqc` v0.2.0, deps: `serde`, `serde_yaml`, `toml`, `ciborium`, `xmlparser`, `serde_json` |
| `src/main.rs` | thin dispatcher: selects personality from `argv[0]` |
| `src/app.rs` | `run_jq()`, `run_fmt()`, `run_lsp_entry()` + inline unit tests |
| `src/editor.rs` | editor integration manager: `install-editor` / `uninstall-editor` / `editor-status` for VS Code, Zed and Helix (JSONC/TOML surgical editing, validation, atomic writes, backups) |
| `src/cli.rs` | `Options`, `parse_args()`, `read_stdin_bytes()`, `JQ_HELP` (jq-compatible help text) |
| `src/parser.rs` | `CharReader`, `JsonValue`, `Parser` (jq's `jv_parse.c` port; `allow_trailing_commas()`) |
| `src/filter.rs` | jq filter lexer, parser, AST types (`BinOp`, `UnOp`, `Step`, `StrPart`, `InterpPart`, `Expr` incl. `Index`/`Slice`/`Interp`/`Def`/`As`/`Reduce`/`TryCatch`, `parse_filter`, `format_number`) |
| `src/filter_eval.rs` | Filter evaluator + builtins (`eval_filter`, `eval_expr`, all jq builtins) |
| `src/formatter.rs` | `format_json()`, `write_value()`, `write_string()`, plus `FormatOptions` / `format_json_with_options()` (compact, indent, tabs, sort keys, ASCII, color) and `write_string_ascii()` |
| `src/jsonc.rs` | `strip_jsonc_comments()` (string-aware) |
| `src/jsonc_fmt.rs` | comment-preserving JSONC tokeniser + pretty-printer (`format_jsonc`, `format_jsonc_with_indent`, `format_jsonc_with_options` for tabs) |
| `src/lsp.rs` | LSP server (JSON-RPC over stdio): diagnostics, formatting/rangeFormatting (FormattingOptions), hover, completion, documentSymbol, foldingRange, selectionRange, structure scanner |
| `src/error.rs` | exit codes (`JQ_OK=0`, `JQ_ERROR_SYSTEM=2`, `JQ_ERROR_COMPILE=3`, `JQ_ERROR_UNKNOWN=5`) |
| `src/format.rs` | `Format` enum, `--from`/`--to` conversions for YAML/TOML/CBOR/XML |
| `src/lib.rs` | lib crate root, re-exports |
| `tests/differential.rs` | integration tests shelling out to `jqc` + `jaq` binaries (skipped if `jaq` absent) |
| `tests/trailing_tests.rs` | `--jsonc-trailing` CLI integration tests |
| `tests/jsonc_cli_tests.rs` | `--jsonc` CLI differential tests vs `jq` |
| `tests/flags_tests.rs` | `-r`/`-j`/`--raw-output0`/`-s`/`--stream`/`--arg*` differential tests vs `jq` |
| `tests/cli_options_tests.rs` | `-R`/`-S`/`-a`/`-e`/`-f`/`--tab`/`--indent`/`--args`/`--jsonargs`/`$ARGS`/`-C`/`-M`/`--seq`/clusters + unicode escape differential tests vs `jq` (15 tests) |
| `tests/lsp_tests.rs` | end-to-end `jqc-lsp` tests (spawns bin as `jqc-lsp`, speaks LSP over stdio) |
| `tests/fmt_tests.rs` | `jqc-fmt` formatter tests: stdin/stdout, multiple files, `-i`/`--in-place`, `.jqc-backup` backups, invalid-file handling, permissions |
| `tests/help_tests.rs` | online help tests: `-h`/`--help`/`help` for `jqc`, `jqc-fmt`, `jqc-lsp` and all editor subcommands, all help topics |
| `tests/editor_install_tests.rs` | end-to-end `install-editor` / `uninstall-editor` / `editor-status` CLI tests (temp config dirs, all personalities, real `hx --health` check) |
| `tests/filter_tests.rs` | jq filter language differential tests vs `jq` (59 tests) |
| `tests/corpus_tests.rs` | web-corpus regression tests: real-world JSON/JSONC/JSON5 documents (`tests/corpus/`) |
| `tests/{json,jsonc,yaml,toml,cbor,xml}_tests.rs` | per-format test suites on real documents |
| `jaq/` | reference binary (v3.2.0) |
| `/usr/bin/jq` | reference binary (1.8.1) |

## Verified Differential Tests
- `jq -h` vs `jqc -h`: identical except `jq`→`jqc` naming ✅
- JSON: `null`, `true`, `false`, `42`, `"hello"`, `[]`, `[1,2,3]`, `{}`, `{"a":1}`, nested — ALL IDENTICAL to `jq` ✅
- Errors: `]`, `}`, `{1: 2}`, `[1,]` — IDENTICAL (msg + line + column, `jqc:` prefix) ✅
- `-c`, `-n`, empty input, no-args: IDENTICAL to `jq` ✅
- vs `jaq`: XML (`from`/`to`), CBOR round-trip, TOML (`from`/`to`), YAML scalar/float/map — match ✅

## Next Steps (in order)
1. **Implement the jq filter language** ✅ DONE (core language)
   - Field access (`.foo`, `.[0]`, `.[]`), pipes, comma, array/object construction (arrays/objects collect all outputs; objects build cartesian product)
   - Arithmetic (`+ - * / %`), comparisons (total order), `and/or/not`, `//` alt
   - `if/elif/else/end`, `$var` lookup via `--arg`/`--argjson`/`--slurpfile`/`--rawfile`
   - `..` recursive descent, `?` optional, `expr as $var | body`, `reduce src as $v (init; update)`, `try/catch`, `error`
   - Slices `.[a:b]` (arrays/strings; negative/float/null bounds; in `path()`/`del()`)
   - Path builtins: `paths/0`, `paths/1`, `path/1`, `getpath/1`, `setpath/2`, `del/1`, `delpaths/1`
   - Type-selection builtins: `scalars`, `numbers`, `strings`, `booleans`, `nulls`, `arrays`, `objects`, `iterables`, `finites`, `normals`
   - Builtins: `length`, `keys`, `type`, `map`, `select`, `add`, `sort`, `unique`, `reverse`, `tostring`, `tonumber`, `join`, `split`, `startswith`, `endswith`, `contains`, `has`, `to_entries`, `from_entries`, `with_entries`, `range`, `explode`, `implode`, `toarray`, `first`, `last`, `flatten`, `abs`, `floor`, `ceil`, `round`, `sqrt`, `ascii_downcase`, `ascii_upcase`, `not`, `empty`, `values`
   - Builtin edge semantics aligned with jq 1.8.1 (verified differentially): `length` (abs for numbers, error for booleans), `explode`/`implode` (Unicode code points), `tostring` (strings verbatim, others compact JSON), `tonumber` (strict numeric strings, jq error messages), string `*` repetition and string `/` split, `abs` (jq total order), `range/1..3`, `any`/`all` 0/1/2-arity, `first`/`last` 0/1-arity, `flatten(depth)`, `to_entries` on arrays, jq-compatible `from_entries` (`key`/`Key`/`name`/`Name`, `value`/`Value`), `with_entries(f)` applying `f` per entry, and jq-style type-error messages for arithmetic/negation/math functions
   - NOT YET: SQL-style module imports (`import`/`include`), assignment/update operators (`=`, `|=`, `+=`, ...), and the multi-line compile-error message format for undefined names / syntax errors (exit codes match)
2. **Extend the LSP server** ✅ DONE
   - `textDocument/hover` — type information on hover
   - `textDocument/completion` — context-aware completions
   - `textDocument/rangeFormatting` — range formatting
   - `textDocument/formatting` — whole-document formatting (existing)
   - `textDocument/documentSymbol` — outline of named keys with nested children
   - `textDocument/foldingRange` — objects/arrays (multi-line) and block comments
   - `textDocument/selectionRange` — nested range chain from token to whole document
   - `textDocument/didSave`, `didOpen`/`didChange`/`didClose` document sync
   - Diagnostics with accurate error ranges (structure scanner positions)
   - FormattingOptions honoured: `tabSize`, `insertSpaces` (tabs), `trimTrailingWhitespace`, `insertFinalNewline`, `endOfLine`
   - JSONC structure scanner (position-preserving; tolerates comments and trailing commas) used by symbols/folding/selection/diagnostics
   - NOT YET: JSON Schema validation/completion, color decorators, incremental (range-based) document sync, workspace configuration
3. **Packaging** ✅ DONE
   - Debian packaging: `debian/control`, `debian/changelog`, `debian/rules`, `debian/compat`, `debian/copyright` (split packages `jqc`, `jqc-fmt`, `jqc-lsp`)
   - cargo-deb metadata in `Cargo.toml` `[package.metadata.deb]` — builds a single `jqc_<version>-1_amd64.deb` containing `/usr/bin/jqc` plus `jqc-fmt`/`jqc-lsp` symlinks
   - GitHub Actions: `.github/workflows/release.yml` — builds and releases on annotated tags
   - Multi-personality binaries: `jqc`, `jqc-fmt`, `jqc-lsp` via symlinks in Debian packaging
   - Version output: `jqc --version` prints `jqc-<CARGO_PKG_VERSION>` (matching jq's `jq-1.8.1` format); `jqc-fmt --help` shows the version from `CARGO_PKG_VERSION`
   - **mise tasks** (`mise.toml`):
     - Packaging: `package` (both), `package-crate` (`cargo package --offline --allow-dirty` → `target/package/jqc-<version>.crate`), `package-deb` (`cargo deb --offline` → `target/debian/jqc_<version>-1_amd64.deb`), `package-dpkg` (`dpkg-buildpackage -us -uc -b` → split `jqc`, `jqc-fmt`, `jqc-lsp` packages)
     - Versioning/release: `version` (print version), `bump` (patch|minor|major|X.Y.Z → updates `Cargo.toml`, `Cargo.lock`, `debian/changelog`, `README.md`, `AGENTS.md`), `tag` (annotated `v<version>` tag), `release` (tests → optional bump+commit → tag → push → `gh run list` when `gh` is available)
     - Granular tests: `test-unit`, `test-integration`, `test-json`, `test-jsonc`, `test-jsonc-cli`, `test-trailing`, `test-yaml`, `test-toml`, `test-cbor`, `test-xml`, `test-flags`, `test-fmt`, `test-cli-options`, `test-filter`, `test-lsp`, `test-differential`, `test-corpus`, `test-editor-install`, `test-editors`, `test-tutorial`; `fetch-corpus` downloads the web corpus
     - Local install: `install-local` → `scripts/install-local.sh` (installs `jqc` + `jqc-fmt`/`jqc-lsp` symlinks into `~/.local/bin`)
     - Git helpers: `status`, `diff`, `log`, `commit`, `push`, `tags`
   - **Scripts** (`scripts/`): `version.sh`, `bump-version.sh`, `tag-release.sh`, `release.sh`, `install-local.sh`, `fetch-corpus.sh`, `test-editors.sh`, `test-tutorial.sh` (used by the mise tasks, can also be run directly)
   - `.gitignore` excludes `target/`, `.codegraph/`, `graphify-out/` and Debian build artifacts
4. **Web corpus** ✅ DONE
   - `tests/corpus/`: 20 real-world documents downloaded from public repositories (see `tests/corpus/README.md`)
     - `json/` (7 files): json5 & vscode `package.json`, laravel `composer.json`, GitHub API JSON, MDN BCD `AbortController.json`, vscode `.vscode/tasks.json`, svelte `tsconfig.json`
     - `jsonc/` (5 files): VS Code `.vscode/settings.json`, `.vscode/launch.json`, `.vscode/extensions.json`, `.devcontainer/devcontainer.json`, devcontainers ubuntu `devcontainer.json` (line/block comments, trailing commas, tabs)
     - `json5/` (8 files): json5 `package.json5`, json5-tests fixtures (`readme-example`, `valid-whitespace`, `npm-package`), json-server `db.json5`, webpack `data.json5`, adhocore `test.json5` + real-world Chromium `chromium.json5`
   - `tests/corpus_tests.rs` (12 tests):
     - JSON: strict parse, round-trip, differential vs `jq` on 7 filters (`.`, `keys`, `type`, `[paths]`, `.. | type`, `to_entries | length`, `keys_unsorted`), `--jsonc`/`--jsonc-trailing` acceptance, formatter content-preservation + idempotence, `jqc-fmt` CLI
     - JSONC: strict rejection, string-aware comment stripping, `--jsonc`/`--jsonc-trailing` differential vs `jq` on comment-stripped text, `format_jsonc` preserves every comment's text verbatim + idempotence + data preservation, `jqc-fmt` CLI
     - JSON5: clean rejection (exit 5, `jqc: parse error:` with line/column, no output) in strict/`--jsonc`/`--jsonc-trailing`, formatter rejection, `jq` also rejects
   - `scripts/fetch-corpus.sh` (mise task `fetch-corpus`) re-downloads the corpus byte-identically
5. **Editor integration** ✅ DONE (see `editors/README.md`)
   - **Built-in installer subcommands** (available from every personality: `jqc`, `jqc-fmt`, `jqc-lsp`; implemented in `src/editor.rs`):
     - `jqc install-editor [vscode|zed|helix|all]... [--dry-run] [--config-dir <dir>] [--extensions-dir <dir>]` — installs the LSP server (`jqc-lsp`) and formatter (`jqc-fmt`) integration
     - `jqc uninstall-editor [vscode|zed|helix|all]... [--dry-run]` — cleanly removes only what jqc installed and restores original files
     - `jqc editor-status [vscode|zed|helix|all]...` — shows installation status per editor
     - Helix: appends/replaces a marked block (`# >>> jqc: editor integration >>>` … `# <<< jqc: editor integration <<<`) in `<config-dir>/helix/languages.toml`; uninstall removes the block and restores the original file byte-identically
     - Zed: surgically merges `lsp.jqc-lsp` and `languages.JSON`/`languages.JSONC` into `<config-dir>/zed/settings.json` (JSONC; preserves comments, other keys, other LSPs, existing `language_servers` entries); uninstall removes only jqc entries (and `formatter` only if it is `jqc-fmt`), then drops empty containers
     - VS Code: writes the embedded extension (`package.json` + `extension.js` from `editors/vscode/` via `include_str!`) into `<extensions-dir>/jqc.jqc-vscode-<version>/`; uninstall removes it (and stale versions)
     - Safety: result is validated (TOML for Helix, JSONC structure via `crate::lsp::parse_structure` for Zed) before writing; atomic writes (temp file + rename); original file backed up to `<file>.jqc-backup`; idempotent install/uninstall; invalid settings are rejected without modifying files
     - Tests: 24 unit tests in `src/editor.rs` + 11 CLI integration tests in `tests/editor_install_tests.rs` (temp dirs, all 3 personalities via argv[0], dry-run, invalid config rejection, idempotency, exact restoration, real `hx --health`)
   - `scripts/install-local.sh` / `mise run install-local`: installs `jqc` binary + `jqc-fmt`/`jqc-lsp` symlinks into `~/.local/bin` (on PATH)
   - **Helix**: `editors/helix/languages.toml` — `[language-server.jqc-lsp]` + `[[language]]` entries for `json`/`jsonc` with `formatter = { command = "jqc-fmt" }` and `auto-format = true`
     - Verified: `hx --health json` and `hx --health jsonc` show `✓ jqc-lsp` and `✓ jqc-fmt`
     - Verified end-to-end in a real `hx` pty session on a JSONC file: `:format` + `:write` formatted the file via `jqc-fmt` (comments preserved), and the Helix log shows the full LSP handshake with `jqc-lsp` (`initialize` → capabilities, `initialized`, `didOpen` → `publishDiagnostics`, `didChange` → `publishDiagnostics`, `didSave`, `shutdown`/`exit`)
   - **Zed**: `editors/zed/settings.json` — `lsp.jqc-lsp.binary.path = "jqc-lsp"` plus `languages.JSON`/`JSONC` with `language_servers = ["jqc-lsp", "..."]` and external formatter `jqc-fmt`
     - Verified: `editors/zed/settings.json` parses as JSONC; the LSP protocol sequence Zed uses is covered by `tests/lsp_tests.rs` and `tests/cli_options_tests.rs`
     - NOT TESTED LIVE: Zed cannot be launched in the headless sandbox (no X/Wayland server, snap wrapper times out)
   - **VS Code**: `editors/vscode/` minimal extension (no npm dependencies): `package.json` manifest + `extension.js` implementing a small LSP client over stdio (`jqc-lsp`) and registering `jqc-fmt` as the formatting provider; diagnostics, formatting, range formatting, hover, completion, document symbols, folding ranges, selection ranges
     - Verified headlessly with a mocked `vscode` API (`node editors/vscode/test/mock-test.js`, `mise run test-editors`): activation spawns `jqc-lsp`, initialize completes, didOpen/didChange/didClose diagnostics, formatting via `jqc-fmt` (comment preservation), rangeFormatting, hover, completion, documentSymbol, foldingRange, selectionRange
     - NOT TESTED LIVE: VS Code cannot be launched in the headless sandbox (Electron needs a display)
   - Installed on this machine: binaries in `~/.local/bin/`, Helix config appended to `~/.config/helix/languages.toml` (backup: `languages.toml.bak-jqc-*`), Zed config inserted into `~/.config/zed/settings.json` (backup: `settings.json.bak-jqc-*`), VS Code extension at `~/.vscode/extensions/jqc.jqc-vscode-0.2.0/`
6. **Offline caveat**: adding new crates (e.g. `saphyr` for exact YAML parity, `clap`, `quick-xml`, `lsp-types`) requires network access to crates.io; the sandbox currently builds offline from the cached registry.

## Files (key)
- `AGENTS.md` — this file
- `USERGUIDE.md` — comprehensive user reference (CLI, filter language, JSONC, formats, formatter, LSP, editor install, packaging, testing, limitations)
- `TUTORIAL.md` — hands-on tutorial; every shell block is executed by `scripts/test-tutorial.sh` (mise task `test-tutorial`)
- `Cargo.toml` — package `jqc` v0.2.0
- `src/main.rs`, `src/app.rs`, `src/cli.rs`, `src/parser.rs`, `src/formatter.rs`, `src/jsonc.rs`, `src/jsonc_fmt.rs`, `src/lsp.rs`, `src/error.rs`, `src/format.rs`, `src/lib.rs`
- `tests/differential.rs`, `tests/trailing_tests.rs`, `tests/jsonc_cli_tests.rs`, `tests/flags_tests.rs`, `tests/lsp_tests.rs`, `tests/fmt_tests.rs`, `tests/corpus_tests.rs`, `tests/editor_install_tests.rs`, `tests/{json,jsonc,yaml,toml,cbor,xml}_tests.rs`
- `tests/corpus/` — web corpus of real JSON/JSONC/JSON5 documents (`README.md` documents provenance and licenses)
- `editors/README.md` — setup instructions for Helix, Zed and VS Code
- `editors/helix/languages.toml` — Helix language server + formatter config
- `editors/zed/settings.json` — Zed language server + external formatter config
- `editors/vscode/` — VS Code extension (`package.json`, `extension.js`) and headless test (`test/mock-test.js`)
- `mise.toml` — tool versions + convenience tasks
- `debian/control`, `debian/changelog`, `debian/rules`, `debian/compat`, `debian/copyright` — Debian packaging
- `scripts/version.sh` — print the version from `Cargo.toml`
- `scripts/fetch-corpus.sh` — download/refresh the web corpus in `tests/corpus/`
- `scripts/bump-version.sh` — bump version in `Cargo.toml`, `Cargo.lock`, `debian/changelog`, `README.md`, `AGENTS.md`
- `scripts/tag-release.sh` — create annotated tag `v<version>` (optional `--push`)
- `scripts/release.sh` — test, optional bump+commit, tag, push, `gh` status
- `.github/workflows/release.yml` — GitHub Actions release on annotated tags
- `mise.toml` — tool versions, build/test/packaging/version/release/git tasks
- `Docs/` — project documentation
