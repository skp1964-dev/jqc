# Using jqc with editors (Helix, Zed, VS Code)

`jqc` provides two editor-facing personalities selected by invocation name:

| Binary | Role |
|--------|------|
| `jqc-lsp` | Language Server Protocol server over stdio (diagnostics, hover, completion, formatting, range formatting, document symbols, folding ranges, selection ranges) |
| `jqc-fmt` | Comment-preserving JSON/JSONC formatter (reads stdin, writes stdout) |

## Install and remove from the editors

The `jqc` binary can install and cleanly remove itself in VS Code, Zed and Helix.
The subcommands work from every personality (`jqc`, `jqc-fmt`, `jqc-lsp`):

```sh
jqc install-editor all          # install for vscode, zed and helix
jqc install-editor helix zed    # install for specific editors
jqc editor-status all           # show what is installed
jqc uninstall-editor all        # cleanly remove from every editor
jqc install-editor --help       # full list of subcommand options
```

Options:

- `--dry-run` — show what would change without writing files
- `--config-dir <dir>` — base config directory (default: `$XDG_CONFIG_HOME` or `~/.config`)
- `--extensions-dir <dir>` — VS Code extensions directory (default: `~/.vscode/extensions`)

What the installer manages:

| Editor | Location | What is written |
|--------|----------|-------------------|
| Helix | `<config-dir>/helix/languages.toml` | a marked block with `[language-server.jqc-lsp]` and `[[language]]` entries for `json`/`jsonc` with `formatter = { command = "jqc-fmt" }` |
| Zed | `<config-dir>/zed/settings.json` | `lsp.jqc-lsp` and `languages.JSON` / `languages.JSONC` entries with `jqc-fmt` as external formatter |
| VS Code | `<extensions-dir>/jqc.jqc-vscode-<version>/` | the dependency-free extension (`package.json` + `extension.js`) |

Safety guarantees:

- Existing configuration is preserved: the Helix block is appended/removed as a whole; Zed settings are edited surgically (comments, other keys and other language servers stay intact).
- The resulting configuration is validated (TOML for Helix, JSONC structure for Zed) before anything is written; invalid input is rejected and the file is left untouched.
- Writes are atomic (temp file + rename) and the original file is backed up once to `<file>.jqc-backup`.
- Install and uninstall are idempotent; `uninstall-editor` removes only what jqc installed and restores the original contents.

Alternatively, install the three personalities on `PATH` and configure the editors manually as shown below.

First install all three personalities on `PATH`:

```sh
mise run install-local          # installs jqc + jqc-fmt/jqc-lsp symlinks into ~/.local/bin
# or
scripts/install-local.sh --dir ~/.local/bin
```

Verify:

```sh
jqc --version     # jqc-0.1.0
jqc-fmt --help    # jqc-fmt - JSON/JSONC formatter [version 0.1.0]
jqc-lsp </dev/null # starts LSP over stdio (exits 0 at EOF)
```

## Helix

Copy `editors/helix/languages.toml` into `~/.config/helix/languages.toml` (append to the
existing file), or add these sections:

```toml
[language-server.jqc-lsp]
command = "jqc-lsp"
args = []

[[language]]
name = "json"
language-servers = ["jqc-lsp"]
formatter = { command = "jqc-fmt" }
auto-format = true

[[language]]
name = "jsonc"
language-servers = ["jqc-lsp"]
formatter = { command = "jqc-fmt" }
auto-format = true
```

Verify with:

```sh
hx --health json
hx --health jsonc
```

Both should show `✓ jqc-lsp: /path/to/jqc-lsp` under "Configured language servers"
and `✓ /path/to/jqc-fmt` under "Configured formatter".

Testing performed in this repo:
- `hx --health json` / `hx --health jsonc`: both report `jqc-lsp` and `jqc-fmt` as ✓.
- A real `hx` session (pty) on a JSONC file: `:format` + `:write` formatted the file
  through `jqc-fmt` (comment text preserved), and the Helix log shows the full LSP
  handshake with `jqc-lsp` (`initialize` → capabilities, `initialized`,
  `didOpen` → `publishDiagnostics`, `didChange` → `publishDiagnostics`,
  `didSave`, `shutdown`/`exit`).

## Zed

Merge the contents of `editors/zed/settings.json` into `~/.config/zed/settings.json`:

```jsonc
{
  "lsp": {
    "jqc-lsp": {
      "binary": {
        "path": "jqc-lsp",
        "arguments": []
      }
    }
  },
  "languages": {
    "JSON": {
      "language_servers": ["jqc-lsp", "..."],
      "formatter": {
        "external": {
          "command": "jqc-fmt",
          "arguments": []
        }
      }
    },
    "JSONC": {
      "language_servers": ["jqc-lsp", "..."],
      "formatter": {
        "external": {
          "command": "jqc-fmt",
          "arguments": []
        }
      }
    }
  }
}
```

The `"..."` entry keeps Zed's default language servers for JSON/JSONC.
`"formatter": { "external": ... }` runs `jqc-fmt` with the buffer on stdin and
replaces the buffer with its stdout.

Testing performed in this repo: Zed cannot be launched in the headless build
sandbox (no X/Wayland server; the snap wrapper also times out waiting for snap
profiles), so `editors/zed/settings.json` is validated as JSONC with
`jqc --jsonc . editors/zed/settings.json`, and the LSP protocol sequence Zed
uses (initialize with client capabilities, initialized, didOpen, formatting with
`FormattingOptions`, hover, completion, documentSymbol, foldingRange,
selectionRange, shutdown/exit) is covered by `tests/lsp_tests.rs` and
`tests/cli_options_tests.rs`.

## VS Code

VS Code has no built-in generic LSP/formatter support, so a small extension is
provided in `editors/vscode/`:

- `editors/vscode/package.json` — extension manifest
- `editors/vscode/extension.js` — dependency-free LSP client that spawns
  `jqc-lsp` and registers `jqc-fmt` as the formatting provider

Install it by copying the folder into VS Code's extensions directory:

```sh
EXT_DIR="${VSCODE_EXTENSIONS:-$HOME/.vscode/extensions}/jqc.jqc-vscode-0.1.0"
mkdir -p "$EXT_DIR"
cp editors/vscode/package.json editors/vscode/extension.js "$EXT_DIR"/
```

Settings (optional):

- `jqc.lspPath` — path to `jqc-lsp` (default: `"jqc-lsp"`, resolved from `PATH`)
- `jqc.fmtPath` — path to `jqc-fmt` (default: `"jqc-fmt"`, resolved from `PATH`)

Features:

- Diagnostics from `jqc-lsp` (`textDocument/publishDiagnostics`)
- Document formatting (`Shift+Alt+F`) through `jqc-fmt`
- Range formatting, hover, completion, document symbols, folding ranges and
  selection ranges through `jqc-lsp`

Testing performed in this repo: VS Code cannot be launched in the headless
sandbox (Electron needs a display), so the extension is tested headlessly with a
mocked `vscode` API:

```sh
node editors/vscode/test/mock-test.js
# or
mise run test-editors
```

The test spawns the real `jqc-lsp` and `jqc-fmt` binaries and verifies
activation/initialize, didOpen/didChange diagnostics, formatting via `jqc-fmt`
(including comment preservation), range formatting, hover, completion, document
symbols, folding ranges, selection ranges, didClose and deactivate.
