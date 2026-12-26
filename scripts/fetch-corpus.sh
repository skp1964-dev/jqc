#!/bin/sh
# Download (or refresh) the web corpus used by tests/corpus_tests.rs.
#
# The corpus consists of real-world JSON, JSONC and JSON5 documents from
# public repositories.  See tests/corpus/README.md for provenance and licenses.
#
# Usage: scripts/fetch-corpus.sh
set -eu

cd "$(dirname "$0")/.."
CORPUS="tests/corpus"
mkdir -p "$CORPUS/json" "$CORPUS/jsonc" "$CORPUS/json5"

fetch() {
    dest="$1"
    url="$2"
    echo "fetching $dest"
    curl -sS --fail -m 60 -o "$dest" "$url"
}

# ── json/ (strict JSON) ────────────────────────────────────────────────────
fetch "$CORPUS/json/json5-package.json" \
    "https://raw.githubusercontent.com/json5/json5/main/package.json"
fetch "$CORPUS/json/vscode-package.json" \
    "https://raw.githubusercontent.com/microsoft/vscode/main/package.json"
fetch "$CORPUS/json/laravel-composer.json" \
    "https://raw.githubusercontent.com/laravel/framework/master/composer.json"
fetch "$CORPUS/json/github-api-repo.json" \
    "https://api.github.com/repos/skp1964-dev/jqc"
fetch "$CORPUS/json/mdn-abortcontroller.json" \
    "https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/AbortController.json"
fetch "$CORPUS/json/vscode-tasks.json" \
    "https://raw.githubusercontent.com/microsoft/vscode/main/.vscode/tasks.json"
fetch "$CORPUS/json/svelte-tsconfig.json" \
    "https://raw.githubusercontent.com/sveltejs/svelte/main/packages/svelte/tsconfig.json"

# ── jsonc/ (JSONC: comments and/or trailing commas) ─────────────────────────
fetch "$CORPUS/jsonc/devcontainers-ubuntu-devcontainer.jsonc" \
    "https://raw.githubusercontent.com/devcontainers/templates/main/src/ubuntu/.devcontainer/devcontainer.json"
fetch "$CORPUS/jsonc/vscode-devcontainer.jsonc" \
    "https://raw.githubusercontent.com/microsoft/vscode/main/.devcontainer/devcontainer.json"
fetch "$CORPUS/jsonc/vscode-extensions.jsonc" \
    "https://raw.githubusercontent.com/microsoft/vscode/main/.vscode/extensions.json"
fetch "$CORPUS/jsonc/vscode-launch.jsonc" \
    "https://raw.githubusercontent.com/microsoft/vscode/main/.vscode/launch.json"
fetch "$CORPUS/jsonc/vscode-settings.jsonc" \
    "https://raw.githubusercontent.com/microsoft/vscode/main/.vscode/settings.json"

# ── json5/ (JSON5: not supported by jqc — clean rejection tests) ────────────
fetch "$CORPUS/json5/json5-package.json5" \
    "https://raw.githubusercontent.com/json5/json5/main/package.json5"
fetch "$CORPUS/json5/json5-readme-example.json5" \
    "https://raw.githubusercontent.com/json5/json5-tests/master/misc/readme-example.json5"
fetch "$CORPUS/json5/json5-valid-whitespace.json5" \
    "https://raw.githubusercontent.com/json5/json5-tests/master/misc/valid-whitespace.json5"
fetch "$CORPUS/json5/json5-npm-package.json5" \
    "https://raw.githubusercontent.com/json5/json5-tests/master/misc/npm-package.json5"
fetch "$CORPUS/json5/json-server-db.json5" \
    "https://raw.githubusercontent.com/typicode/json-server/6d38bc11/fixtures/db.json5"
fetch "$CORPUS/json5/webpack-data.json5" \
    "https://raw.githubusercontent.com/webpack/webpack/main/examples/custom-json-modules/data.json5"
fetch "$CORPUS/json5/adhocore-test.json5" \
    "https://raw.githubusercontent.com/adhocore/jsonc/master/examples/test.json5"
fetch "$CORPUS/json5/adhocore-chromium.json5" \
    "https://raw.githubusercontent.com/adhocore/jsonc/master/examples/chromium.json5"

echo "Corpus downloaded into $CORPUS/"
