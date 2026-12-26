#!/bin/sh
# Verify the editor integrations for jqc-lsp (LSP) and jqc-fmt (formatter).
#
#   1. VS Code extension logic (headless, mocked vscode API, real jqc-lsp/jqc-fmt)
#   2. Editor config snippets are valid JSONC / TOML
#   3. Helix detection of jqc-lsp and jqc-fmt (when `hx` is available)
#
# Requires jqc, jqc-fmt and jqc-lsp on PATH (see scripts/install-local.sh).
set -eu

cd "$(dirname "$0")/.."

echo "==> VS Code extension (mocked vscode API, real jqc-lsp + jqc-fmt)"
node editors/vscode/test/mock-test.js

echo "==> Validating editor config snippets"
./target/debug/jqc --jsonc . < editors/zed/settings.json > /dev/null
echo "ok  editors/zed/settings.json is valid JSONC"
./target/debug/jqc --from toml . < editors/helix/languages.toml > /dev/null
echo "ok  editors/helix/languages.toml is valid TOML"

if command -v hx >/dev/null 2>&1; then
    echo "==> Helix health check (json, jsonc)"
    TMP=$(mktemp -d)
    mkdir -p "$TMP/helix"
    cp editors/helix/languages.toml "$TMP/helix/languages.toml"

    for lang in json jsonc; do
        health=$(XDG_CONFIG_HOME="$TMP" hx --health "$lang")
        echo "$health" | grep -q "jqc-lsp" || {
            echo "FAIL: helix did not detect jqc-lsp for $lang" >&2
            echo "$health" >&2
            rm -rf "$TMP"
            exit 1
        }
        echo "$health" | grep -q "jqc-fmt" || {
            echo "FAIL: helix did not detect jqc-fmt for $lang" >&2
            echo "$health" >&2
            rm -rf "$TMP"
            exit 1
        }
        echo "ok  hx --health $lang: jqc-lsp and jqc-fmt detected"
    done
    rm -rf "$TMP"
else
    echo "skip Helix checks: hx not installed"
fi

echo "Editor integration checks passed"
