# jqc User Guide

Comprehensive reference for **jqc** (version 0.2.0) — a Rust reimplementation of
[`jq`](https://jqlang.org/) with JSONC and multi-format support.

For a guided, hands-on walkthrough see [`TUTORIAL.md`](TUTORIAL.md).
For the developer/agent plan and implementation status see [`AGENTS.md`](AGENTS.md).

---

## Table of contents

1. [Overview](#1-overview)
2. [Installation](#2-installation)
3. [Personalities: jqc, jqc-fmt, jqc-lsp](#3-personalities-jqc-jqc-fmt-jqc-lsp)
4. [Command-line reference](#4-command-line-reference)
5. [The jq filter language](#5-the-jq-filter-language)
6. [JSONC (JSON with comments)](#6-jsonc-json-with-comments)
7. [Multi-format support (--from / --to)](#7-multi-format-support---from----to)
8. [The formatter: jqc-fmt](#8-the-formatter-jqc-fmt)
9. [The language server: jqc-lsp](#9-the-language-server-jqc-lsp)
10. [Editor integration (install/uninstall)](#10-editor-integration-installuninstall)
11. [Exit codes and error messages](#11-exit-codes-and-error-messages)
12. [Online help](#12-online-help)
13. [Packaging and release](#13-packaging-and-release)
14. [Testing](#14-testing)
15. [Known limitations and divergences](#15-known-limitations-and-divergences)
16. [Project layout and further reading](#16-project-layout-and-further-reading)

---

## 1. Overview

`jqc` behaves identically to `jq` (1.8.1) for JSON inputs: command syntax, CLI flags,
help output, error messages, exit codes and output formatting. Outputs differ only where
the names `jq` and `jqc` are referred to (help text, error prefixes, version string).

On top of the jq-compatible core, jqc adds:

- **JSONC** support: `//` line comments and `/* */` block comments (string-aware),
  plus an optional trailing-comma dialect.
- **Multi-format** conversion: `--from` / `--to` for YAML, TOML, CBOR and XML
  (reference implementation: [`01mf02/jaq`](https://github.com/01mf02/jaq)).
- **jqc-fmt**: a comment-preserving JSON/JSONC formatter.
- **jqc-lsp**: a Language Server Protocol server (diagnostics, formatting, hover,
  completion, document symbols, folding ranges, selection ranges).
- **Built-in editor installation**: `jqc install-editor` / `jqc uninstall-editor` /
  `jqc editor-status`.
- **Online help**: `jqc -h`, `jqc help`, `jqc help <topic>` (no separate manual needed).

---

## 2. Installation

### Requirements

Rust toolchain (rustc/cargo). The project builds offline from the cached crate registry.

### Build from source

```sh
cargo build --release
```

### Install locally (all three personalities)

```sh
scripts/install-local.sh            # into ~/.local/bin (on PATH)
scripts/install-local.sh --build    # force a release rebuild first
scripts/install-local.sh --dir /usr/local/bin
```

or with mise:

```sh
mise run install-local
mise run build-release
```

This installs:

```
~/.local/bin/jqc         the binary
~/.local/bin/jqc-fmt -> jqc    formatter personality
~/.local/bin/jqc-lsp -> jqc    language server personality
```

Verify:

```sh
jqc --version     # jqc-0.2.0
jqc-fmt --help    # jqc-fmt - JSON/JSONC formatter [version 0.2.0]
jqc-lsp --help    # jqc-lsp - JSON/JSONC language server [version 0.2.0]
```

### Packages

```sh
mise run package-crate   # → target/package/jqc-0.2.0.crate
mise run package-deb     # → target/debian/jqc_0.2.0-1_amd64.deb (single deb, with symlinks)
mise run package-dpkg    # split jqc, jqc-fmt, jqc-lsp debs via debian/ + dpkg-buildpackage
mise run package         # crate + deb
```

See [section 13](#13-packaging-and-release) for the release workflow.

---

## 3. Personalities: jqc, jqc-fmt, jqc-lsp

There is a single executable. Its behaviour is selected by the name it is invoked under
(`argv[0]`):

| Invocation name | Behaviour |
|------------------|-----------|
| `jqc` (or any other name) | jq-compatible JSON processor |
| `jqc-fmt` | JSON/JSONC formatter (comment-preserving) |
| `jqc-lsp` | Language server (LSP over stdio) |

Installers and packages create `jqc-fmt` and `jqc-lsp` as symlinks (or copies/wrappers)
to the same executable.

**Editor management subcommands** are available from every personality, regardless of
the invocation name:

```sh
jqc install-editor ...
jqc-fmt install-editor ...
jqc-lsp install-editor ...
```

The same is true for the aliases `--install-editor`, `--uninstall-editor`, and for
`editor-status`.

---

## 4. Command-line reference

### 4.1 Options

`jqc -h` prints the jq-compatible short help (byte-identical to `jq -h` except naming).

#### Input

| Option | Description |
|--------|-------------|
| `-n`, `--null-input` | Use `null` as the single input value (bypasses reading input; `--stream`/`-s`/`-R` do not apply) |
| `-R`, `--raw-input` | Read each line as a JSON string instead of JSON. With `-s`, the whole input becomes one string |
| `-s`, `--slurp` | Read all inputs into an array and use it as the single input value |
| `--stream` | Parse the input in streaming fashion (leaf events `[path, value]` + end markers `[last-path]`) |
| `--stream-errors` | Implies `--stream`; report a parse error as an array value |
| `--seq` | Parse input/output as `application/json-seq` (RFC 7464, RS = `0x1e`) |
| `--jsonc`, `--strip-comments` | Accept JSONC comments (`jsonc.default@1`) — jqc extension |
| `--jsonc-trailing` | Accept JSONC comments **and** trailing commas (`jsonc.trailing@1`) — jqc extension |
| `--from <fmt>` | Input format: `json` (default), `yaml`/`yml`, `toml`, `cbor`, `xml` — jqc extension |

#### Output

| Option | Description |
|--------|-------------|
| `-c`, `--compact-output` | Compact instead of pretty-printed output |
| `-r`, `--raw-output` | Output strings without quotes/escapes |
| `-j`, `--join-output` | Implies `-r`; no newline after each output |
| `--raw-output0` | Implies `-r`; output NUL (`0x00`) after each output |
| `-a`, `--ascii-output` | Output strings using only ASCII characters (`\uXXXX`, surrogate pairs for astral characters) |
| `-S`, `--sort-keys` | Sort object keys of each object on output |
| `-C`, `--color-output` | Colorize JSON output (ANSI codes matching jq) |
| `-M`, `--monochrome-output` | Disable colored output; takes precedence over `-C` regardless of order |
| `--tab` | Use tabs for indentation |
| `--indent n` | Use `n` spaces for indentation (`-1` = tabs; valid range `-1..=7`) |
| `--unbuffered` | Flush the output stream after each output |
| `--to <fmt>` | Output format: `json` (default), `yaml`, `toml`, `cbor`, `xml` — jqc extension |

#### Filters, variables and positional arguments

| Option | Description |
|--------|-------------|
| `-f`, `--from-file <file>` | Load the filter from a file (may be repeated; contents are concatenated) |
| `-L`, `--library-path <dir>` | Search modules from the directory (accepted; module imports are not implemented yet) |
| `--arg name value` | Set `$name` to the string `value` |
| `--argjson name json` | Set `$name` to the JSON value |
| `--slurpfile name file` | Set `$name` to an array of the JSON values read from `file` |
| `--rawfile name file` | Set `$name` to the raw string contents of `file` |
| `--args` | Consume remaining arguments as positional strings (`$ARGS.positional`) |
| `--jsonargs` | Consume remaining arguments as positional JSON values |
| `--` | Terminate argument processing |

`$ARGS` is an object `{"positional": [...], "named": {...}}`:

- `$ARGS.positional` — values from `--args` / `--jsonargs`
- `$ARGS.named` — variables defined with `--arg`, `--argjson`, `--slurpfile`, `--rawfile`

#### Status and help

| Option | Description |
|--------|-------------|
| `-e`, `--exit-status` | Set exit status based on the last output: `0` truthy, `1` false/null, `4` no output |
| `-V`, `--version` | Print `jqc-<version>` |
| `--build-configuration` | Print the build configuration and exit |
| `-h`, `--help` | Print the short usage |
| `help [topic]` | Print the full manual or one topic (see [section 12](#12-online-help)) |

#### Short option clusters

Short options can be combined: `-nc`, `-rS`, `-cf file`, `-Rs`. Unknown letters inside a
cluster are reported individually, matching jq (`-a5` → `jqc: Unknown option -5`).

#### Option vs filter rule

An argument is an option only if it is `-` followed by an ASCII letter, or starts with
`--`. Anything else is a filter: `-5`, `-.foo`, `-$x`, `-[0]` are filters.

#### Option handling for unknown options

```
jqc: Unknown option -x
Use jqc --help for help with command-line options,
or see the jqc manpage, or online docs  at https://jqlang.org
```

(exit code 2).

### 4.2 Basic examples

```sh
echo '{"foo": 0}' | jqc .
# {
#   "foo": 0
# }

echo '{"foo": 0}' | jqc -c .
# {"foo":0}

echo '{"a": 1, "b": 2}' | jqc -r '.a'
# 1
```

---

## 5. The jq filter language

### 5.1 Values and basic access

| Syntax | Example | Description |
|--------|---------|-------------|
| `.` | `.` | Identity |
| `.foo` | `.foo` | Object field |
| `.["foo"]` | `.["a"]` | Field with string key |
| `.foo.bar` | `.a.b` | Nested field (missing → `null`) |
| `.[0]` | `.[0]` | Array index (negative indices count from the end; float indices truncate) |
| `.[]` | `.[]` | Iterate array elements / object values |
| `.[a:b]` | `.[1:3]`, `.[1:]`, `.[:2]` | Slice arrays and strings |
| `.[$k]` | `.[$k]`, `.[.x]` | Dynamic index expression |
| `.[$a:$b]` | `.[0:length-1]` | Dynamic slice bounds |
| `.foo?` | `.foo?`, `.[]?` | Optional: suppress errors |
| `..` | `[..]` | Recursive descent |
| `\|` | `.a \| .b` | Pipe |
| `,` | `.a, .b` | Comma (emit both) |
| `(...)` | `(1 + 2) * 3` | Grouping |

Indexing `null` returns `null` (`null | .a` → `null`, `null | .[0]` → `null`).
Indexing a non-null scalar or an array with a string key is an error.
Iterating `null` is an error.

### 5.2 Construction

- **Arrays**: `[expr]` collects **all** outputs of the expression:
  `[1, 2, 3]`, `[.[]]`, `[range(3)]` → `[0,1,2]`.
- **Objects**: `{a: expr, b: expr}` and the shorthand `{a}` (same as `{a: .a}`).
  Objects build the cartesian product over multi-valued field values:
  `{a: (1,2)}` → `{"a":1}` and `{"a":2}`.
- **Strings with interpolation**: `"hello \(.name), count=\(.items | length)"`.
  Values are converted with `tostring` semantics (strings verbatim, others compact JSON).
  Multiple outputs produce multiple strings: `"\(1,2)"` → `"1"` and `"2"`.

### 5.3 Operators

| Operator | Semantics |
|----------|------------|
| `+` | numbers add; strings concatenate; arrays concatenate; objects merge (right wins); `null` is identity |
| `-` | numeric subtraction |
| `*` | numeric multiplication; `string * number` repeats the string (negative → `null`) |
| `/` | numeric division (division by zero is an error); `string / string` splits |
| `%` | numeric remainder (zero divisor is an error) |
| `==`, `!=`, `<`, `<=`, `>`, `>=` | Comparisons; total order is `null < false < true < numbers < strings < arrays < objects` |
| `and`, `or`, `not` | Boolean operators |
| `//` | Alternative: emit left if it produces a truthy value, otherwise right |
| `-expr` | Unary negation |

Note: assignment/update operators (`=`, `|=`, `+=`, …) are not implemented yet
(see [section 15](#15-known-limitations-and-divergences)).

### 5.4 Conditionals

```
if cond then a elif cond2 then b else c end
```

The `else` branch is optional (defaults to `null`).

### 5.5 Variables and bindings

- `$name` defined by `--arg`, `--argjson`, `--slurpfile`, `--rawfile`, `$ARGS`,
  `as`, or `reduce`.
- `expr as $x | body` binds each output of `expr` to `$x`; `body` runs with the
  original input.
- `reduce src as $x (init; update)` folds `src`'s outputs into an accumulator.
- Innermost bindings shadow outer ones (including command-line variables).

### 5.6 User-defined functions

```
def name: body;
def name(a; b): body;
name
```

- Parameters are **filters** (not values); they are evaluated at the point of use with
  the body's current input.
- Functions can be recursive and overloaded by arity.
- Variable references inside a function body are resolved at the definition point
  (lexical scoping).

Example:

```
def fact: if . <= 1 then 1 else . * ((. - 1) | fact) end;
5 | fact
```

### 5.7 Error handling

- `expr?` — suppress errors from `expr` (like `try expr`).
- `try expr` — suppress errors.
- `try expr catch handler` — `handler` receives the error message as a string.
- `error` — raise the input value as an error; `error(msg)` raises `msg`.

### 5.8 Builtins

| Category | Builtins |
|----------|----------|
| Types / predicates | `type`, `length`, `not`, `empty`, `values`, `scalars`, `numbers`, `strings`, `booleans`, `nulls`, `arrays`, `objects`, `iterables`, `finites`, `normals` |
| Objects | `keys`, `keys_unsorted`, `has(k)`, `to_entries`, `from_entries`, `with_entries(f)` |
| Arrays | `map(f)`, `map_values(f)`, `select(f)`, `add`, `sort`, `sort_by(f)`, `unique`, `reverse`, `flatten`, `flatten(n)`, `first`, `last`, `first(f)`, `last(f)`, `range(n)`, `range(a; b)`, `range(a; b; step)`, `any`, `any(f)`, `any(g; f)`, `all`, `all(f)`, `all(g; f)`, `toarray`, `to_entries` |
| Strings | `tostring`, `tonumber`, `join(sep)`, `split(sep)`, `startswith(s)`, `endswith(s)`, `contains(x)`, `ltrimstr(s)`, `rtrimstr(s)`, `explode`, `implode`, `ascii_downcase`, `ascii_upcase` |
| Math | `abs`, `floor`, `ceil`, `round`, `sqrt` |
| Paths | `paths`, `paths(f)`, `path(f)`, `getpath(p)`, `setpath(p; v)`, `del(f)`, `delpaths(ps)` |
| Errors | `error`, `error(msg)` |

Detailed notes:

- `length`: `null` → 0; string → number of characters; array/object → number of
  elements; number → absolute value; boolean → error (`boolean (true) has no length`).
- `explode` returns an array of Unicode code points; `implode` takes an array of code
  points (invalid code points become U+FFFD).
- `range(n)` = `0..n-1`, `range(a; b)` = `a..b-1`, `range(a; b; step)`.
- `paths` emits every path in the document (pre-order, excluding the root); `paths(f)`
  filters paths whose value satisfies `f`; `path(f)` returns paths selected by a path
  expression; `del(f)` deletes the paths selected by `f`.
- `delpaths([[..], [..]])` deletes multiple paths.
- `setpath(p; v)` creates intermediate objects/arrays and pads arrays with `null`.
- `join` converts strings verbatim and other values with their JSON text.
- `tostring`: strings are returned unchanged; other values are returned as compact JSON.

### 5.9 Not yet implemented

See [section 15](#15-known-limitations-and-divergences).

---

## 6. JSONC (JSON with comments)

JSONC input is **opt-in**; strict JSON remains the default.

| Flag | Dialect | Description |
|------|---------|-------------|
| *(none)* | strict JSON | Comments and trailing commas rejected |
| `--jsonc` / `--strip-comments` | `jsonc.default@1` | `//` line comments and `/* */` block comments |
| `--jsonc-trailing` | `jsonc.trailing@1` | Comments **and** trailing commas (`[1, 2,]`, `{"a": 1,}`) |

Rules:

- Comment stripping is **string-aware**: `"http://example.com"` and `"a/*b*/c"`
  are preserved verbatim.
- `#` line comments are **not** supported.
- A leading comma (`[,]`) is always invalid.
- `--jsonc` does not accept trailing commas; use `--jsonc-trailing` for that.
- `jqc-fmt` and `jqc-lsp` always accept comments and trailing commas.

Example:

```sh
echo '{"a": 1, // comment
  "b": [1, 2,],
}' | jqc --jsonc-trailing -c .
# {"a":1,"b":[1,2]}
```

---

## 7. Multi-format support (--from / --to)

`--from <format>` reads the input in the given format, `--to <format>` writes the output
in that format. The default for both is `json`.

| Format | Input | Output | Notes |
|--------|-------|--------|-------|
| `json` | ✅ | ✅ | Default |
| `yaml` (alias `yml`) | ✅ | ✅ | via `serde_yaml` |
| `toml` | ✅ | ✅ | via `toml` |
| `cbor` | ✅ | ✅ | binary via `ciborium` |
| `xml` | ✅ | ✅ | canonical "tac" representation |
| `raw`, `raw0`, `csv`, `tsv` | — | — | recognised, not yet implemented (exit 5) |

Unknown format name:

```
jqc: error: unknown format `bogus` (possible values: raw, raw0, json, cbor, yaml, toml, xml, csv, tsv)
```

(exit 2)

### XML "tac" representation

`--from xml` / `--to xml` use the canonical representation taken from `jaq`:

| Node | JSON |
|------|------|
| element | `{"t": tag, "a"?: attrs, "c"?: children}` |
| xmldecl | `{"xmldecl": {"version": ..., "encoding"?: ..., "standalone"?: ...}}` |
| comment | `{"comment": text}` |
| processing instruction | `{"pi": {"target": ..., "content"?: ...}}` |
| doctype | `{"doctype": {"name": ...}}` |
| cdata | `{"cdata": text}` |

Each top-level XML node is emitted as a separate JSON value (stream semantics).

```sh
echo '{"t":"a","c":["hi"]}' | jqc --to xml .
# <a>hi</a>
```

### Documented divergences from `jaq`

1. **YAML number normalization** — `serde_yaml` parses numbers to f64/i64, so `1.50`
   becomes `1.5` and `1e10` becomes `10000000000.0`, whereas `jaq`/`saphyr` preserves
   the raw scalar text.
2. **YAML output style** — `serde_yaml` emits block sequences at the parent indent
   (`- 1`) and single-quotes numeric-looking strings (`'123'`); `jaq`/`saphyr` indents
   (`  - 1`) and double-quotes (`"123"`). Both are valid YAML.
3. **XML escaping** — `jqc` escapes `&`, `<`, `>` in text/attributes for valid XML
   output; `jaq` emits them unescaped.

---

## 8. The formatter: jqc-fmt

`jqc-fmt` is a comment-preserving JSON/JSONC formatter. It selects its behaviour from
its invocation name (`argv[0]`), i.e. `jqc-fmt` is a symlink to the `jqc` binary.

```sh
jqc-fmt [options] [file...]
```

- Reads from the given files, or from standard input when no file is given.
- Preserves the **text** of every comment and re-indents it to match the surrounding
  structure.
- Accepts trailing commas (canonical JSONC formatter behaviour).
- Accepts multiple files (as expanded by a shell glob such as `*.jsonc`); their
  formatted outputs are separated by a blank line.
- Prints a final newline if the formatted output does not end with one.
- Errors are reported per file and do not stop processing of the remaining files;
  the exit code is the first error code.

Options:

| Option | Description |
|--------|-------------|
| `-i`, `--in-place` | Rewrite each file in place instead of printing to stdout |
| `--indent n` | Use `n` spaces per level (`0..=8`, default `2`) |
| `--` | Treat remaining arguments as file names (for names starting with `-`) |
| `-h`, `--help`, `help` | Show help |

### In-place formatting

With `-i` / `--in-place` each input file is rewritten in place:

- Before a file is overwritten, the original is backed up to `<file>.jqc-backup`
  (created once; an existing backup is **never** overwritten).
- The write is atomic: the formatted text is written to a temporary file in the same
  directory, the original permissions are copied, and the temporary file is renamed over
  the target — a failure can never leave a truncated file behind.
- Files that are already formatted are left untouched (no write, no backup).
- If a file cannot be read or formatted, it is left untouched, the error is printed, and
  the remaining files are still processed (exit code reflects the first error).
- `--in-place` requires at least one file (it does not read from stdin).

Examples:

```sh
printf '{"a":1,// keep me\n"b":[1,2]}' | jqc-fmt
# {
#   "a": 1, // keep me
#   "b": [
#     1,
#     2
#   ]
# }

printf '{"a":1}' | jqc-fmt --indent 4
# {
#     "a": 1
# }

jqc-fmt one.json two.json              # two files to stdout
jqc-fmt -i *.jsonc                     # reformat every .jsonc in place
jqc-fmt --in-place --indent 4 a.json b.json
```

Exit codes: `0` success, `2` usage/IO error, `5` formatting error (e.g.
invalid input).

---

## 9. The language server: jqc-lsp

`jqc-lsp` runs a Language Server Protocol server over stdin/stdout. It is normally
started by an editor.

### Capabilities advertised on `initialize`

```json
{
  "capabilities": {
    "textDocumentSync": { "openClose": true, "change": 1, "save": { "includeText": false } },
    "documentFormattingProvider": true,
    "documentRangeFormattingProvider": true,
    "hoverProvider": true,
    "documentSymbolProvider": true,
    "foldingRangeProvider": true,
    "selectionRangeProvider": true,
    "completionProvider": { "triggerCharacters": ["\"", ":", ".", "["], "resolveProvider": false }
  },
  "serverInfo": { "name": "jqc-lsp", "version": "0.2.0" }
}
```

### Supported methods

| Method | Behaviour |
|--------|-----------|
| `initialize`, `initialized`, `shutdown`, `exit` | Standard lifecycle |
| `textDocument/didOpen`, `didChange` (full sync), `didClose`, `didSave` | Document sync; `didOpen`/`didChange` trigger diagnostics |
| `textDocument/formatting` | Whole-document formatting (comment-preserving) |
| `textDocument/rangeFormatting` | Formats the selected range |
| `textDocument/hover` | Shows type information for the token at the cursor |
| `textDocument/completion` | Context-aware completions after `{`, `:`, `,`, `[` and inside strings |
| `textDocument/documentSymbol` | Outline of object keys, nested (object → children, arrays flattened) |
| `textDocument/foldingRange` | Multi-line objects/arrays (`kind: "object"`/`"array"`) and block comments (`kind: "comment"`) |
| `textDocument/selectionRange` | Nested range chain from the innermost token up to the whole document |

Notifications sent: `textDocument/publishDiagnostics`.

### Diagnostics

JSONC syntax errors are reported from the comment-preserving formatter, with the
highlight range located by the position-preserving JSONC structure scanner. Diagnostics
are published on `didOpen` and `didChange`.

### Formatting options

`textDocument/formatting` and `textDocument/rangeFormatting` honour the LSP
`FormattingOptions`:

| Option | Behaviour |
|--------|-----------|
| `tabSize` | Spaces per indent level (default 2) |
| `insertSpaces` | `false` → indent with tabs |
| `trimTrailingWhitespace` | Trim trailing whitespace from each line |
| `insertFinalNewline` | Append a final newline if missing |
| `endOfLine` | `"\r\n"` converts line endings to CRLF |

### Document symbols

- Object members become `DocumentSymbol`s named by their key.
- `kind`: `19` (Object) for objects, `18` (Array) for arrays, `7` (Property) for scalars.
- `range` spans from the key start to the value end; `selectionRange` is the key.

### Running manually

```sh
jqc-lsp --help   # usage and supported methods
```

The LSP speaks length-prefixed JSON-RPC over stdio (`Content-Length: N\r\n\r\n` + body),
as shown in [`TUTORIAL.md`](TUTORIAL.md#14-talking-to-jqc-lsp-directly).

---

## 10. Editor integration (install/uninstall)

The `jqc` binary can install and cleanly remove jqc as a plugin (language server and
formatter) in **VS Code**, **Zed** and **Helix**. The subcommands work from every
personality (`jqc`, `jqc-fmt`, `jqc-lsp`).

### Commands

```sh
jqc install-editor   [vscode|zed|helix|all]... [options]
jqc uninstall-editor [vscode|zed|helix|all]... [options]
jqc editor-status    [vscode|zed|helix|all]... [options]
```

With no editor arguments (or `all`), all three editors are handled.

| Option | Description |
|--------|-------------|
| `--dry-run` | Show what would change without writing files |
| `--config-dir <dir>` | Base config directory (default: `$XDG_CONFIG_HOME` or `~/.config`) |
| `--extensions-dir <dir>` | VS Code extensions directory (default: `~/.vscode/extensions`) |
| `-h`, `--help`, `help` | Show subcommand help |

### What is written

| Editor | File | Content |
|--------|------|---------|
| Helix | `<config-dir>/helix/languages.toml` | A marked block (`# >>> jqc: editor integration >>>` … `# <<< jqc: editor integration <<<`) with `[language-server.jqc-lsp] command = "jqc-lsp"` and `[[language]]` entries for `json` and `jsonc` with `language-servers = ["jqc-lsp"]`, `formatter = { command = "jqc-fmt" }`, `auto-format = true` |
| Zed | `<config-dir>/zed/settings.json` | `lsp.jqc-lsp.binary.path = "jqc-lsp"` and `languages.JSON` / `languages.JSONC` with `"language_servers": ["jqc-lsp", "..."]` and `"formatter": {"external": {"command": "jqc-fmt", "arguments": []}}` |
| VS Code | `<extensions-dir>/jqc.jqc-vscode-<version>/` | The extension files `package.json` and `extension.js` (embedded in the binary) |

### Safety guarantees

- Existing content is preserved:
  - Helix: the block is appended (or replaced when it already exists) and removed as a
    whole; the rest of the file is untouched.
  - Zed: settings are edited surgically — comments, unrelated keys, other language
    servers and existing `language_servers` entries are kept.
    On uninstall only jqc entries are removed (`formatter` only if it is `jqc-fmt`),
    and containers that become empty are dropped.
- Validation before writing:
  - Helix: the resulting TOML is parsed with the `toml` crate before writing.
  - Zed: the resulting document is parsed with the JSONC structure scanner.
  - If validation fails, the file is left untouched and an error is printed.
- Writes are atomic (temp file + rename).
- The original file is backed up once to `<file>.jqc-backup` before the first modification.
- Install and uninstall are idempotent.
- Uninstall removes only what jqc installed and restores the original file contents.

### Example

```sh
jqc install-editor all
jqc editor-status all
jqc uninstall-editor all
```

### Manual configuration

If you prefer to edit the editor configs by hand, ready-to-use snippets are in:

- `editors/helix/languages.toml`
- `editors/zed/settings.json`
- `editors/vscode/` (VS Code extension source + headless test)
- [`editors/README.md`](editors/README.md) for step-by-step instructions

See also `jqc help editors`.

---

## 11. Exit codes and error messages

| Code | Meaning |
|------|---------|
| `0` | Success |
| `1` | With `-e`: the last output value was `false` or `null` |
| `2` | System error (unknown option, bad argument, read/write failure, invalid `--indent`, …) |
| `3` | Compile error (invalid filter syntax, undefined `$variable` or function) |
| `4` | With `-e`: no output was produced |
| `5` | Processing error (input parse error, runtime filter error) |

### Message formats

- Parse error: `jqc: parse error: <message> at line <L>, column <C>`
- Runtime error: `jqc: error (at <stdin>:<line>): <message>` (for `-n`: `(at <unknown>)`)
- Compile error: `jqc: error: $name is not defined` / `jqc: error: name is not defined`
- Filter syntax error: `jqc: <message>` (exit 3)
- Unknown option:

```
jqc: Unknown option -x
Use jqc --help for help with command-line options,
or see the jqc manpage, or online docs  at https://jqlang.org
```

Note: runtime errors do not abort processing of remaining input values; the exit code
reflects the last value processed, matching jq. Values parsed before a parse error are
still output, then the parse error is reported (exit 5).

---

## 12. Online help

The help system is hierarchical and obviates a separate manual:

| Command | Output |
|---------|--------|
| `jqc -h`, `jqc --help` | Short usage (jq-compatible layout) |
| `jqc help` | Full manual / user guide |
| `jqc help <topic>` | One section of the manual |
| `jqc-fmt -h`, `jqc-fmt --help`, `jqc-fmt help` | Formatter help |
| `jqc-lsp -h`, `jqc-lsp --help`, `jqc-lsp help` | LSP server help |
| `jqc install-editor -h`, `uninstall-editor -h`, `editor-status -h` (or `help`) | Editor installer help |

Topics for `jqc help <topic>`:

- `synopsis`
- `description`
- `jsonc`
- `formats`
- `options`
- `exit-codes`
- `examples`
- `divergence`
- `editors`

`jqc help all` (or `help help` / `help manual`) prints the full manual. Unknown topics
exit with code 2.

---

## 13. Packaging and release

### mise tasks

| Task | Description |
|------|-------------|
| `mise run build` | Debug build |
| `mise run build-release` | Release build |
| `mise run test` | Run the complete Cargo test suite |
| `mise run test-unit` | Library unit tests only |
| `mise run test-integration` | All integration suites |
| `mise run test-json`, `test-jsonc`, `test-jsonc-cli`, `test-trailing`, `test-yaml`, `test-toml`, `test-cbor`, `test-xml`, `test-flags`, `test-cli-options`, `test-filter`, `test-lsp`, `test-editor-install`, `test-editors`, `test-differential`, `test-corpus` | Granular test suites |
| `mise run install-local` | Install `jqc` + `jqc-fmt`/`jqc-lsp` symlinks into `~/.local/bin` |
| `mise run package-crate` | `cargo package --offline --allow-dirty` → `target/package/jqc-<version>.crate` |
| `mise run package-deb` | `cargo deb --offline` → `target/debian/jqc_<version>-1_amd64.deb` |
| `mise run package-dpkg` | `dpkg-buildpackage -us -uc -b` → split `jqc`, `jqc-fmt`, `jqc-lsp` debs |
| `mise run package` | Where both packages: crate + deb |
| `mise run version` | Print current version (from `Cargo.toml`) |
| `mise run bump [patch\|minor\|major\|X.Y.Z]` | Bump version in `Cargo.toml`, `Cargo.lock`, `debian/changelog`, `README.md`, `AGENTS.md` |
| `mise run tag [--push]` | Create annotated tag `v<version>` |
| `mise run release [patch\|minor\|major\|X.Y.Z]` | Test → optional bump+commit → tag → push (triggers GitHub Actions); shows `gh run list` when `gh` is available |
| `mise run status`, `diff`, `log`, `commit`, `push`, `tags` | Git helpers |
| `mise run fetch-corpus` | Re-download the web corpus in `tests/corpus/` |
| `mise run clean` | Remove build and packaging artifacts |

### Scripts

- `scripts/install-local.sh` — install binaries + symlinks into a directory
- `scripts/version.sh` — print version from `Cargo.toml`
- `scripts/bump-version.sh` — bump version everywhere
- `scripts/tag-release.sh` — create the annotated tag
- `scripts/release.sh` — full release flow
- `scripts/fetch-corpus.sh` — re-download the web corpus
- `scripts/test-editors.sh` — run the editor integration checks

### Debian packaging

- `debian/control`, `debian/changelog`, `debian/rules`, `debian/compat`, `debian/copyright`
  (split packages `jqc`, `jqc-fmt`, `jqc-lsp`)
- `Cargo.toml` `[package.metadata.deb]` for `cargo-deb` (single deb with `jqc` binary
  plus `jqc-fmt`/`jqc-lsp` symlinks)

### GitHub Actions

`.github/workflows/release.yml` runs on pushed tags matching `v*`. It runs the test
suite in release mode, builds the release binary, and publishes a GitHub release with:

- `jqc-v<version>-x86_64-unknown-linux-gnu.tar.gz` — contains the `jqc` binary plus
the `jqc-fmt -> jqc` and `jqc-lsp -> jqc` symlinks
- `jqc_<version>-1_amd64.deb` — the Debian package (built with `cargo deb`)
- `jqc-<version>.crate` — the Cargo crate (built with `cargo package`)

Create and publish a release with:

```sh
mise run bump minor   # update all version references in Cargo.toml, Cargo.lock, debian/changelog, docs and the VS Code extension
mise run release       # test, commit the bump, tag v<version>, push (triggers CI)
```

---

## 14. Testing

```sh
cargo test --offline
```

The current suite has 324 tests: 93 library unit tests plus integration tests in
`tests/`:

| Suite | Covers |
|-------|--------|
| `tests/differential.rs` | jq/jaq differential tests, help output |
| `tests/json_tests.rs`, `tests/jsonc_tests.rs`, `tests/yaml_tests.rs`, `tests/toml_tests.rs`, `tests/cbor_tests.rs`, `tests/xml_tests.rs` | Per-format parsing/round-trips on real documents |
| `tests/trailing_tests.rs` | `--jsonc-trailing` CLI behaviour |
| `tests/jsonc_cli_tests.rs` | `--jsonc` CLI differential tests vs jq |
| `tests/flags_tests.rs` | `-r`/`-j`/`--raw-output0`/`-s`/`--stream`/`--arg*` |
| `tests/cli_options_tests.rs` | `-R`, `-S`, `-a`, `-e`, `-f`, `--tab`, `--indent`, `--args`, `--jsonargs`, `$ARGS`, `-C`, `-M`, `--seq`, clusters, unicode escapes |
| `tests/filter_tests.rs` | Filter language differential tests vs jq |
| `tests/lsp_tests.rs` | End-to-end `jqc-lsp` tests over stdio |
| `tests/corpus_tests.rs` | Web-corpus regression tests (`tests/corpus/`) |
| `tests/help_tests.rs` | Online help for every personality/subcommand |
| `tests/editor_install_tests.rs` | `install-editor`/`uninstall-editor`/`editor-status` CLI tests |
| `editors/vscode/test/mock-test.js` | VS Code extension headless test (run via `mise run test-editors`) |

Tests comparing against `/usr/bin/jq` are skipped automatically if jq is not present.

`scripts/test-tutorial.sh` (mise task `test-tutorial`) extracts every shell block from
[`TUTORIAL.md`](TUTORIAL.md) and executes them in order in a single shell session, so
the tutorial snippets are kept complete and verified.

The **web corpus** (`tests/corpus/`) contains 20 real-world documents from public
repositories: 7 strict JSON, 5 JSONC, 8 JSON5. Provenance and licenses are documented
in `tests/corpus/README.md`. `scripts/fetch-corpus.sh` re-downloads them byte-identically.

---

## 15. Known limitations and divergences

### Filter language not yet implemented

- SQL-style module imports: `import`, `include`, `module`, `modulemeta`, `$ORIGIN`
- Assignment and update operators: `=`, `|=`, `+=`, `-=`, `*=`, `/=`, `%=`, `//=`
- Destructuring patterns (`as [$a, $b]`, `as {a: $x}`) and destructuring alternatives `?//`
- `label` / `break`
- `input`, `inputs`, `input_filename`, `input_line_number`
- `$ENV`, `env`
- `debug`, `stderr`
- `recurse`, `walk`, `while`, `until`, `repeat`, `limit`, `bsearch`, `group_by`,
  `unique_by`, `min`, `max`, `min_by`, `max_by`, `indices`, `index`, `rindex`,
  `inside`, `transpose`, `combinations`
- `tojson`, `fromjson`, `toboolean`, `trim`, `ltrim`, `rtrim`, `trimstr`
- Regex builtins (`test`, `match`, `capture`, `scan`, `splits`, `sub`, `gsub`)
- Date/time builtins (`now`, `strftime`, `strptime`, `mktime`, `gmtime`, `localtime`,
  `todate`, `fromdate`, …)
- Math functions beyond `abs`, `floor`, `ceil`, `round`, `sqrt` (e.g. `sin`, `cos`,
  `pow`, `log`, `exp`, `fma`, …)
- Format strings `@text`, `@json`, `@csv`, `@tsv`, `@uri`, `@base64`, `@base64d`
- `$__loc__`

### Compile-error message format

Undefined variables/functions and filter syntax errors produce exit code 3 like jq, but
the message is a single line (e.g. `jqc: error: $x is not defined`) rather than jq's
multi-line location/caret display.

### Number formatting

Computed numbers use Rust's shortest round-trip formatting (`1000`), while jq 1.8 prints
some computed values with an explicit exponent (`1E+3`). Input number literals are
preserved verbatim (e.g. `1.50` stays `1.50`), matching jq's literal preservation.

### Multi-format limitations

- `raw`, `raw0`, `csv`, `tsv` are recognised but not implemented.
- YAML / XML output styling differs from jaq as documented in
  [section 7](#7-multi-format-support---from----to).

### LSP not yet implemented

- JSON Schema validation/completion
- Color decorators (`documentColor` / `colorPresentation`)
- Incremental (range-based) document sync (`textDocumentSync.change = 2`)
- Workspace configuration (`workspace/didChangeConfiguration`)
- Readable overall: workspace features beyond single-document editing

### JSON5

JSON5 is **not** supported. JSON5 documents are rejected cleanly (exit 5, parse error
with line/column). JSONC is supported as described in
[section 6](#6-jsonc-json-with-comments).

---

## 16. Project layout and further reading

| Path | Contents |
|------|----------|
| `src/main.rs` | Entry point; personality selection from `argv[0]`; editor subcommand dispatch |
| `src/app.rs` | `run_jq`, `run_fmt`, `run_lsp_entry` |
| `src/cli.rs` | `Options`, `parse_args()`, `JQ_HELP` |
| `src/parser.rs` | JSON parser (port of jq's `jv_parse.c`), `JsonValue`, `Parser` |
| `src/filter.rs` | jq filter lexer/parser/AST (`Expr`, `Step`, `BinOp`, `UnOp`, `parse_filter`) |
| `src/filter_eval.rs` | Filter evaluator + builtins (`eval_expr`, `validate_filter`) |
| `src/formatter.rs` | Output formatting (`FormatOptions`, `format_json_with_options`) |
| `src/jsonc.rs` | String-aware JSONC comment stripping |
| `src/jsonc_fmt.rs` | Comment-preserving JSONC formatter |
| `src/lsp.rs` | LSP server + JSONC structure scanner |
| `src/editor.rs` | Editor install/uninstall/status (`jqc install-editor`, …) |
| `src/help.rs` | Online manual (`jqc help`) |
| `src/format.rs` | `Format` enum and YAML/TOML/CBOR/XML conversions |
| `src/error.rs` | Exit-code constants |
| `tests/` | Integration test suites (see [section 14](#14-testing)) |
| `tests/corpus/` | Web corpus (JSON/JSONC/JSON5) — see `tests/corpus/README.md` |
| `editors/` | Helix/Zed config snippets, VS Code extension, `editors/README.md` |
| `debian/` | Debian packaging |
| `.github/workflows/release.yml` | GitHub Actions release workflow |
| `mise.toml`, `scripts/` | Build/test/package/version/release tasks and scripts |
| `AGENTS.md` | Prioritised requirements, implementation status and test inventory |
| `Docs/` | JSON/JSONC/JSON5 research, grammars and specification copies |

External references:

- jq manual: <https://jqlang.org/manual/>
- jq source: <https://github.com/jqlang/jq>
- jaq: <https://github.com/01mf02/jaq>
- JSON (RFC 8259): <https://www.rfc-editor.org/rfc/rfc8259>
- JSONC spec research: `Docs/01-grammar.md`, `Docs/03-specifications.md`
