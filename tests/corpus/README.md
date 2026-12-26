# Web corpus for jqc regression tests

This directory contains real-world JSON, JSONC and JSON5 documents collected
from the web. They are used by `tests/corpus_tests.rs`.

The files are stored verbatim as downloaded from the upstream sources (only
the file names were changed). Re-download them with:

```sh
scripts/fetch-corpus.sh
```

## Layout

| Directory | Contents |
|-----------|----------|
| `json/`  | Strict JSON documents (parse identically to `jq`) |
| `jsonc/` | JSON With Comments documents (comments and/or trailing commas) |
| `json5/` | JSON5 documents (not supported by jqc — used to verify clean rejection) |

## Sources

### `json/` (strict JSON)

| File | Source URL | Upstream / license |
|------|------------|--------------------|
| `json5-package.json` | https://raw.githubusercontent.com/json5/json5/main/package.json | json5/json5 — MIT |
| `vscode-package.json` | https://raw.githubusercontent.com/microsoft/vscode/main/package.json | microsoft/vscode — MIT |
| `laravel-composer.json` | https://raw.githubusercontent.com/laravel/framework/master/composer.json | laravel/framework — MIT |
| `github-api-repo.json` | https://api.github.com/repos/skp1964-dev/jqc | GitHub REST API response for this repository |
| `mdn-abortcontroller.json` | https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/AbortController.json | mdn/browser-compat-data — CC0-1.0 |
| `vscode-tasks.json` | https://raw.githubusercontent.com/microsoft/vscode/main/.vscode/tasks.json | microsoft/vscode — MIT |
| `svelte-tsconfig.json` | https://raw.githubusercontent.com/sveltejs/svelte/main/packages/svelte/tsconfig.json | sveltejs/svelte — MIT |

### `jsonc/` (JSONC: comments and/or trailing commas)

| File | Source URL | Notes |
|------|------------|-------|
| `devcontainers-ubuntu-devcontainer.jsonc` | https://raw.githubusercontent.com/devcontainers/templates/main/src/ubuntu/.devcontainer/devcontainer.json | devcontainers/templates — MIT; line comments, tab indentation |
| `vscode-devcontainer.jsonc` | https://raw.githubusercontent.com/microsoft/vscode/main/.devcontainer/devcontainer.json | microsoft/vscode — MIT; line comment |
| `vscode-extensions.jsonc` | https://raw.githubusercontent.com/microsoft/vscode/main/.vscode/extensions.json | microsoft/vscode — MIT; line comments |
| `vscode-launch.jsonc` | https://raw.githubusercontent.com/microsoft/vscode/main/.vscode/launch.json | microsoft/vscode — MIT; `//` and `/* */` comments, trailing commas |
| `vscode-settings.jsonc` | https://raw.githubusercontent.com/microsoft/vscode/main/.vscode/settings.json | microsoft/vscode — MIT; `//` and `/* */` comments, trailing commas |

### `json5/` (JSON5 — not supported by jqc)

| File | Source URL | Upstream / license |
|------|------------|--------------------|
| `json5-package.json5` | https://raw.githubusercontent.com/json5/json5/main/package.json5 | json5/json5 — MIT |
| `json5-readme-example.json5` | https://raw.githubusercontent.com/json5/json5-tests/master/misc/readme-example.json5 | json5/json5-tests — MIT |
| `json5-valid-whitespace.json5` | https://raw.githubusercontent.com/json5/json5-tests/master/misc/valid-whitespace.json5 | json5/json5-tests — MIT |
| `json5-npm-package.json5` | https://raw.githubusercontent.com/json5/json5-tests/master/misc/npm-package.json5 | json5/json5-tests — MIT |
| `json-server-db.json5` | https://raw.githubusercontent.com/typicode/json-server/6d38bc11/fixtures/db.json5 | typicode/json-server — MIT |
| `webpack-data.json5` | https://raw.githubusercontent.com/webpack/webpack/main/examples/custom-json-modules/data.json5 | webpack/webpack — MIT |
| `adhocore-test.json5` | https://raw.githubusercontent.com/adhocore/jsonc/master/examples/test.json5 | adhocore/jsonc — MIT |
| `adhocore-chromium.json5` | https://raw.githubusercontent.com/adhocore/jsonc/master/examples/chromium.json5 | adhocore/jsonc — MIT (real-world Chromium Blink config sample) |
