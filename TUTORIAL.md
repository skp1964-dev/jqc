# jqc Tutorial

A hands-on, step-by-step tour of `jqc`, `jqc-fmt` and `jqc-lsp`.
Every shell block in this document is complete and can be run as-is; in fact
`scripts/test-tutorial.sh` extracts and executes every `sh` block from this file to keep
it tested.

For a complete reference see [`USERGUIDE.md`](USERGUIDE.md).

Run the blocks from the project root (where `Cargo.toml` lives).
The first step builds and installs the three personalities (`jqc`, `jqc-fmt`,
`jqc-lsp`) into `~/.local/bin` (on `PATH`), and the remaining steps work in a temporary
scratch directory that is removed at the end.

---

## 0.
Setup and installation

Build the release binary and install the three personalities (`jqc`, `jqc-fmt`,
`jqc-lsp`):

```sh
# Build the release binary
cargo build --release

# Install jqc plus the jqc-fmt and jqc-lsp symlinks into ~/.local/bin (on PATH)
scripts/install-local.sh
```

Verify that all three commands work:

```sh
jqc --version
jqc-fmt --help | head -1
jqc-lsp --help | head -1
```

Expected output:

```
jqc-0.2.0
jqc-fmt - JSON/JSONC formatter [version 0.2.0]
jqc-lsp - JSON/JSONC language server [version 0.2.0]
```

Now create a scratch directory for the tutorial and remember the project root:

```sh
PROJECT_DIR=$(pwd)
TUTORIAL_DIR=$(mktemp -d)
cd "$TUTORIAL_DIR"
echo "Tutorial scratch directory: $TUTORIAL_DIR"
```

---

## 1.
Your first JSON filters

The simplest filter is `.`, which prints the input pretty-printed:

```sh
echo '{"foo": 0, "bar": [1, 2, 3]}' | jqc .
```

Compact output with `-c`:

```sh
echo '{"foo": 0, "bar": [1, 2, 3]}' | jqc -c .
```

Field access, iteration, `length` and slicing:

```sh
echo '{"foo": 0, "bar": [1, 2, 3]}' | jqc '.foo'
echo '{"foo": 0, "bar": [1, 2, 3]}' | jqc '.bar[]'
echo '{"foo": 0, "bar": [1, 2, 3]}' | jqc '.bar | length'
echo '{"foo": 0, "bar": [1, 2, 3]}' | jqc -c '.bar[1:]'
```

Missing fields are `null`, and indexing `null` is also `null`:

```sh
echo '{}' | jqc '.missing'
echo 'null' | jqc '.a.b'
```

---

## 2.
Multiple inputs, slurp and null input

jqc reads a sequence of JSON values from its input:

```sh
printf '1\n2\n3\n' | jqc -c .
```

With `-s` (`--slurp`) all inputs are collected into one array:

```sh
printf '1\n2\n3\n' | jqc -c -s .
```

With `-n` (`--null-input`) the single input value is `null` and nothing is read:

```sh
jqc -nc '[1, 2, 3] | add'
```

Multiple concatenated values work too:

```sh
echo '{"a":1}{"b":2}' | jqc -c .
```

---

## 3.
Output formatting options

Sort keys (`-S`), indentation (`--indent`, `--tab`), ASCII-only output (`-a`) and
colors (`-C`):

```sh
echo '{"b":1,"a":2}' | jqc -S -c .
echo '{"a":1}' | jqc --indent 4 .
echo '{"a":1}' | jqc --tab .
echo '"café"' | jqc -a .
```

Colors (`-C`); `od -c` shows the ANSI escapes:

```sh
echo '{"a":1}' | jqc -C -c . | od -c
```

Raw output (`-r`), join output (`-j`) and NUL-terminated output (`--raw-output0`):

```sh
echo '"hello"' | jqc -r .
echo '"hello"' | jqc -j .; echo
printf '"a"' | jqc --raw-output0 | od -c
```

---

## 4.
Working with JSONC

Create a JSONC document with both `//` and `/* */` comments and a trailing comma:

```sh
cat > settings.jsonc <<'EOF'
{
  // Editor settings
  "editor.fontSize": 14,
  /* Block comments work too */
  "files.autoSave": "afterDelay",
}
EOF
```

Strict mode rejects it, and `--jsonc` rejects it too because of the trailing comma:

```sh
if jqc -c . < settings.jsonc 2> strict.err; then
  echo "unexpected success"
else
  echo "strict rejected: $(cat strict.err)"
fi

if jqc --jsonc -c . < settings.jsonc 2> default.err; then
  echo "unexpected success"
else
  echo "--jsonc rejected: $(cat default.err)"
fi
```

`--jsonc-trailing` accepts comments **and** trailing commas:

```sh
jqc --jsonc-trailing -c . < settings.jsonc
```

Comment stripping is string-aware — `//` inside a string is not a comment:

```sh
echo '{"url": "http://example.com"}' | jqc --jsonc -c .
```

---

## 5.
The filter language

### 5.1 Indexing and slicing

```sh
echo '[10, 20, 30, 40]' | jqc '.[0]'
echo '[10, 20, 30, 40]' | jqc '.[-1]'
echo '[10, 20, 30, 40]' | jqc -c '.[1:3]'
echo '[10, 20, 30, 40]' | jqc -c '.[:2]'
echo '[10, 20, 30, 40]' | jqc -c '.[-2:]'
echo '"hello world"' | jqc '.[0:5]'
```

### 5.2 Pipes, comma, construction

```sh
echo '{"a": 1, "b": 2}' | jqc '.a, .b'
echo '{"a": 1, "b": 2}' | jqc -c '[.a, .b]'
echo '{"a": 1, "b": 2}' | jqc -c '{x: .a, y: .b}'
echo '{"a": 1, "b": 2}' | jqc -c '{a}'
echo '{"a": 1, "b": 2}' | jqc -c '{sum: (.a + .b)}'
```

Arrays and objects collect **all** outputs of an expression; objects build the cartesian
product over multi-valued expressions:

```sh
echo '[1, 2, 3]' | jqc -c '[.[]]'
jqc -nc '{a: (1, 2)}'
jqc -nc '[range(3)]'
```

### 5.3 Operators

```sh
echo '5' | jqc '1 + 1'
echo '5' | jqc '10 / 4'
echo '5' | jqc '7 % 3'
echo '5' | jqc '5 - 3'
echo '5' | jqc -5
echo '5' | jqc '. > 2'
echo '5' | jqc '. > 2 and . < 10'
echo '["a", "b"]' | jqc -c '.[0] + .[1]'
echo '{"a": 1}' | jqc -c '. + {"b": 2}'
echo 'null' | jqc 'null // 42'
echo '5' | jqc 'if . > 2 then "big" elif . == 2 then "two" else "small" end'
```

### 5.4 String interpolation

```sh
echo '{"name": "jqc", "n": 3}' | jqc '"hello \(.name), n=\(.n), n+1=\(.n + 1)"'
jqc -nc '"\(1, 2)"'
```

### 5.5 Variables and bindings

`--arg` (string), `--argjson` (JSON)
:

```sh
echo '{"a": 1}' | jqc --arg key a '.[$key]'
jqc -nc --arg name jqc --argjson count 3 '{name: $name, count: $count}'
jqc -nc --arg name jqc --argjson count 3 '$ARGS'
```

`--slurpfile` (array of JSON values) and `--rawfile` (raw string):

```sh
printf '[1,2]\n[3]\n' > nums.json
printf 'hello\nworld' > note.txt
jqc -nc --slurpfile nums nums.json --rawfile note note.txt '{nums: $nums, note: $note}'
```

`as` binds a value to a variable; `reduce` folds an array:

```sh
echo '5' | jqc '. as $x | $x + 1'
echo '[1,2,3,4]' | jqc 'reduce .[] as $x (0; . + $x)'
```

`$ARGS` with `--args` (positional strings) and `--jsonargs` (positional JSON):

```sh
jqc -nc --args '$ARGS' one two
jqc -nc --jsonargs '$ARGS' 1 '"two"' '{"three":3}'
```

### 5.6 User-defined functions (`def`)

```sh
echo '5' | jqc 'def inc: . + 1; inc'
echo '5' | jqc 'def fact: if . <= 1 then 1 else . * ((. - 1) | fact) end; fact'
echo '[1, 2, 3]' | jqc -c 'def double: map(. * 2); double'
echo '[1, 2, 3]' | jqc -c 'def mymap(f): [.[] | f]; mymap(. + 1)'
echo '{"a": 1}' | jqc 'def get(k): .[k]; get("a")'
jqc -nc 'def f: 1; def f(x): x + 1; [f, f(2)]'
```

Functions use lexical scoping: variables are captured at definition time:

```sh
echo '5' | jqc --argjson x 1 'def f: $x; . as $x | f'
```

(`$x` inside `f` is the command-line `$x` = 1, not the later `. as $x` binding.)

### 5.7 Error handling: `try`, `catch`, `?`, `error`

```sh
echo '1' | jqc 'try .foo'
echo '1' | jqc 'try .foo catch "failed: \\(.)"'
echo '1' | jqc '.foo?'
jqc -n 'try error("boom") catch .'
```

### 5.8 Dynamic indices and slice bounds

```sh
echo '{"a": 1, "b": 2}' | jqc --arg k a '.[$k]'
echo '[1, 2, 3, 4]' | jqc '.[0:length-1]'
echo '{"arr": [1, 2, 3], "n": 2}' | jqc -c '.arr[0:.n]'
echo '{"a": [1, 2, 3]}' | jqc --argjson i 1 '.a[$i]'
```

---

## 6.
Builtins tour

### 6.1 Arrays and objects

```sh
echo '[1, 2, 3]' | jqc -c 'map(. * 2)'
echo '[1, 2, 3, 4]' | jqc -c 'map(select(. > 2))'
echo '[3, 1, 2]' | jqc -c 'sort'
echo '[1, 2, 2, 3]' | jqc -c 'unique'
echo '[1, 2, 3]' | jqc 'add'
echo '["a", "b", "c"]' | jqc 'join("-")'
echo '{"b": 2, "a": 1}' | jqc -c 'keys'
echo '{"a": 1, "b": 2}' | jqc -c 'to_entries'
echo '[{"key":"a","value":1}]' | jqc -c 'from_entries'
echo '{"a": 1, "b": 2}' | jqc -c 'with_entries(select(.key == "a"))'
echo '{"a": 1}' | jqc 'has("a")'
echo '{"a": 1}' | jqc 'keys | length'
```

### 6.2 Strings

```sh
echo '"a,b,c"' | jqc -c 'split(",")'
echo '"hello"' | jqc 'startswith("he")'
echo '"hello"' | jqc 'endswith("lo")'
echo '"hello"' | jqc 'contains("ell")'
echo '"foobar"' | jqc 'ltrimstr("foo")'
echo '"foobar"' | jqc 'rtrimstr("bar")'
echo '"Hello"' | jqc 'ascii_downcase'
echo '"hello"' | jqc 'ascii_upcase'
echo '"abc"' | jqc -c 'explode'
echo '[97,98,99]' | jqc 'implode'
```

### 6.3 Numbers and types

```sh
echo '-5' | jqc 'abs'
echo '1.9' | jqc 'floor'
echo '1.1' | jqc 'ceil'
echo '1.5' | jqc 'round'
echo '9' | jqc 'sqrt'
echo '{"a":1,"b":"x","c":true,"d":null,"e":[]}' | jqc -c 'to_entries | map({key, type: (.value | type)})'
```

### 6.4 Type-selector builtins and other helpers

```sh
echo '[1, "x", true, null, [], {}]' | jqc -c 'map(type)'
echo '[3, 1, 2]' | jqc 'first'
echo '[3, 1, 2]' | jqc 'last'
jqc -nc 'first(1, 2, 3)'
jqc -nc 'last(1, 2, 3)'
echo '[[1],[2,3]]' | jqc -c 'flatten'
echo '[[[1]]]' | jqc -c 'flatten(1)'
echo '[true, false]' | jqc 'any'
echo '[true, true]' | jqc 'all'
echo '[1, 2, 3]' | jqc 'any(. > 2)'
echo '[1, 2, 3]' | jqc 'all(. > 0)'
jqc -nc '[range(1; 4)]'
jqc -nc '[range(0; 10; 3)]'
echo '42' | jqc 'tostring | length'
echo '"42"' | jqc 'tonumber + 1'
```

---

## 7.
Paths and updates

`paths` lists every path in a document; `path(f)` gets the path selected by a filter;
`getpath`, `setpath` and `del` read/update/delete at a path:

```sh
echo '{"a": {"b": 1, "c": 2}}' | jqc -c 'paths'
echo '{"a": {"b": 1, "c": 2}}' | jqc -c '[paths(scalars)]'
echo '{"a": {"b": 1}}' | jqc -c 'path(.a.b)'
echo '{"a": {"b": 1}}' | jqc 'getpath(["a", "b"])'
echo '{}' | jqc -c 'setpath(["a", "b"]; 1)'
echo '{"a": 1, "b": 2}' | jqc -c 'del(.a)'
echo '[1, 2, 3, 4]' | jqc -c 'del(.[0:2])'
echo '{"a": [1, 2, 3], "b": 4}' | jqc -c 'delpaths([["a", 0], ["b"]])'
```

Recursive descent with `..`:

```sh
echo '{"a": 1, "b": {"c": 2}}' | jqc -c '[..]'
```

---

## 8.
Raw input, filter files and exit status

`-R` reads each line as a JSON string; `-Rs` reads the whole input as one string;
`-Rn` yields `null`:

```sh
printf 'alpha\nbeta\ngamma\n' | jqc -R .
printf 'alpha\nbeta\n' | jqc -Rs .
printf 'alpha\nbeta\n' | jqc -Rn .
printf 'alpha\nbeta\n' | jqc -R 'ascii_upcase'
```

Load a filter from a file with `-f`:

```sh
printf '.a + .b' > add.jq
echo '{"a": 1, "b": 2}' | jqc -f add.jq
echo '{"a": 1, "b": 2}' | jqc --from-file add.jq -c
```

`-e` sets the exit status from the last output: `0` truthy, `1` false/null, `4` no output:

```sh
set +e
 echo 'true'  | jqc -e . ; echo "true  -> exit $?"
echo 'false' | jqc -e . ; echo "false -> exit $?"
echo 'null'  | jqc -e . ; echo "null  -> exit $?"
echo '[]'    | jqc -e '.[]' ; echo "no output -> exit $?"
set -e
```

---

## 9.
Error handling and exit codes

Invalid JSON → parse error, exit 5:

```sh
if echo '{"a": ' | jqc . 2> parse.err; then
  echo "unexpected success"
else
  code=$?; echo "exit=$code message=$(cat parse.err)"
fi
```

Runtime errors report the input line and exit 5:

```sh
if echo '1' | jqc '.foo' 2> runtime.err; then
  echo "unexpected success"
else
  code=$?; echo "exit=$code message=$(cat runtime.err)"
fi
```

Undefined variables are compile errors (exit 3):

```sh
if echo 'null' | jqc '$nope' 2> compile.err; then
  echo "unexpected success"
else
  code=$?; echo "exit=$code message=$(cat compile.err)"
fi
```

Unknown options → exit 2:

```sh
if jqc --bogus . < /dev/null 2> option.err; then
  echo "unexpected success"
else
  code=$?; echo "exit=$code message=$(head -1 option.err)"
fi
```

---

## 10.
Multi-format conversion

Convert between JSON and YAML / TOML / XML / CBOR:

```sh
printf 'name: jqc\nversion: 1\n' | jqc --from yaml -c .
printf 'name = "jqc"\nversion = 1\n' | jqc --from toml -c .
echo '{"name": "jqc", "version": 1}' | jqc --to toml .
echo '{"t":"a","c":["hi"]}' | jqc --to xml .
echo '<a>hi</a>' | jqc --from xml -c .
```

CBOR is binary; round-trip through a file:

```sh
echo '{"a": 1, "b": [true, null]}' | jqc --to cbor . > data.cbor
jqc --from cbor -c . < data.cbor
```

Unknown formats are reported with exit 2:

```sh
if echo '{}' | jqc --from bogus . 2> format.err; then
  echo "unexpected success"
else
  code=$?; echo "exit=$code message=$(cat format.err)"
fi
```

---

## 11.
The formatter (`jqc-fmt`)

Format JSON/JSONC from stdin, preserving every comment's text:

```sh
printf '{"a":1,// keep me\n"b":[1,2]}' | jqc-fmt
```

Choose an indent width with `--indent`:

```sh
printf '{"a":1,"b":{"c":2}}' | jqc-fmt --indent 4
```

Format a file (comments and trailing commas allowed):

```sh
cat > sample.jsonc <<'EOF'
{
  // example
  "a": 1,
  "b": [1, 2],
}
EOF
jqc-fmt sample.jsonc
```

Multiple files can be formatted at once (for example from a shell glob):

```sh
printf '{"x":1}' > one.json
printf '{"y":2}' > two.json
jqc-fmt one.json two.json
```

Reformat files in place with `-i` / `--in-place`.
The original file is backed up to
`<file>.jqc-backup` before it is overwritten:

```sh
printf '{"a":1,"b":[1,2]}' > inplace.json
jqc-fmt --in-place inplace.json
echo "--- inplace.json (formatted) ---"
sed -n '1,20p' inplace.json
echo "--- inplace.json.jqc-backup (original) ---"
sed -n '1,20p' inplace.json.jqc-backup
```

Multiple files can be reformatted in place in one command:

```sh
printf '{"m":1}' > multi1.json
printf '{"m":2}' > multi2.json
jqc-fmt -i multi1.json multi2.json
sed -n '1,20p' multi1.json
sed -n '1,20p' multi2.json
ls multi1.json.jqc-backup multi2.json.jqc-backup
```

An invalid file is left untouched (it is not modified and not backed up), while
the other files are still processed:

```sh
printf '{"broken": ' > broken.json
if jqc-fmt -i broken.json one.json 2> broken.err; then
  echo "unexpected success"
else
  code=$?; echo "exit=$code message=$(cat broken.err)"
fi
echo "broken.json is still: $(cat broken.json)"
```

A failure (invalid JSONC) exits with code 5:

```sh
if printf '{"a": ' | jqc-fmt 2> fmt.err; then
  echo "unexpected success"
else
  code=$?; echo "exit=$code message=$(cat fmt.err)"
fi
```

---

## 12.
Talking to `jqc-lsp` directly

The language server speaks LSP over stdio with `Content-Length` framing.
This complete
Python script starts `jqc-lsp`, initializes it, opens a JSONC document, checks
diagnostics, formats it, hovers a number, asks for document symbols, and shuts the
server down cleanly:

```sh
python3 - <<'PY'
import json, subprocess

proc = subprocess.Popen(["jqc-lsp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE)

def send(msg):
    body = json.dumps(msg).encode()
    proc.stdin.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
    proc.stdin.flush()

def read_message():
    headers = {}
    while True:
        line = proc.stdout.readline()
        if not line:
            return None
        line = line.decode().strip()
        if not line:
            break
        key, _, value = line.partition(":")
        headers[key.strip().lower()] = value.strip()
    length = int(headers["content-length"])
    return json.loads(proc.stdout.read(length))

next_id = 0
def request(method, params):
    global next_id
    next_id += 1
    send({"jsonrpc": "2.0", "id": next_id, "method": method, "params": params})
    while True:
        msg = read_message()
        if msg is None:
            raise SystemExit("no response")
        if msg.get("id") == next_id:
            return msg.get("result")

def notify(method, params):
    send({"jsonrpc": "2.0", "method": method, "params": params})

caps = request("initialize", {"processId": None, "rootUri": None, "capabilities": {}})
print("server:", caps["serverInfo"]["name"], caps["serverInfo"]["version"])
print("documentFormattingProvider:", caps["capabilities"]["documentFormattingProvider"])
print("hoverProvider:", caps["capabilities"]["hoverProvider"])
notify("initialized", {})

uri = "file:///example.jsonc"
text = '{"a":1, // comment\n"b":[1,2]}'
notify("textDocument/didOpen", {
    "textDocument": {"uri": uri, "languageId": "jsonc", "version": 1, "text": text}
})
diag = read_message()
print("diagnostics:", diag["params"]["diagnostics"])

edits = request("textDocument/formatting", {
    "textDocument": {"uri": uri},
    "options": {"tabSize": 2, "insertSpaces": True},
})
print("formatted:", repr(edits[0]["newText"]))

hover = request("textDocument/hover", {
    "textDocument": {"uri": uri},
    "position": {"line": 0, "character": 5},
})
print("hover:", hover["contents"]["value"])

symbols = request("textDocument/documentSymbol", {"textDocument": {"uri": uri}})
print("symbols:", [s["name"] for s in symbols])

request("shutdown", None)
notify("exit", None)
proc.wait(timeout=5)
print("exit code:", proc.returncode)
PY
```

Expected output:

```
server: jqc-lsp 0.2.0
documentFormattingProvider: True
hoverProvider: True
diagnostics: []
formatted: '{\n  "a": 1, // comment\n  "b": [\n    1,\n    2\n  ]\n}'
hover: Number: 1
symbols: ['a', 'b']
exit code: 0
```

---

## 13.
Editor integration

`jqc` can install itself (language server + formatter) into VS Code, Zed and Helix and
cleanly remove itself again, using dedicated config directories here so nothing outside
the scratch directory is modified:

```sh
DEMO_CFG="$TUTORIAL_DIR/config"
DEMO_EXT="$TUTORIAL_DIR/extensions"
mkdir -p "$DEMO_CFG/helix" "$DEMO_CFG/zed"
printf '[editor]\nline-number = "relative"\n' > "$DEMO_CFG/helix/languages.toml"
printf '{\n  // my settings\n  "theme": "One Dark"\n}\n' > "$DEMO_CFG/zed/settings.json"

# Install into all three editors
jqc install-editor all --config-dir "$DEMO_CFG" --extensions-dir "$DEMO_EXT"

# Show status
jqc editor-status all --config-dir "$DEMO_CFG" --extensions-dir "$DEMO_EXT"
```

The Helix config now has a marked block; the Zed settings were surgically merged; the
VS Code extension files were written:

```sh
sed -n '1,200p' "$DEMO_CFG/helix/languages.toml"
echo "--- zed settings ---"
sed -n '1,200p' "$DEMO_CFG/zed/settings.json"
echo "--- vscode extension ---"
ls "$DEMO_EXT"/jqc.jqc-vscode-*
```

If Helix (`hx`) is installed, verify it detects the server and formatter:

```sh
if command -v hx >/dev/null 2>&1; then
  XDG_CONFIG_HOME="$DEMO_CFG" hx --health json | grep -E "jqc-lsp|jqc-fmt"
  XDG_CONFIG_HOME="$DEMO_CFG" hx --health jsonc | grep -E "jqc-lsp|jqc-fmt"
else
  echo "hx not installed; skipping Helix health check"
fi
```

The VS Code extension's logic is tested headlessly with a mocked `vscode` API (it spawns
the real `jqc-lsp` and `jqc-fmt`):

```sh
(cd "$PROJECT_DIR" && node editors/vscode/test/mock-test.js)
```

Uninstall cleanly restores the original files and removes the extension:

```sh
jqc uninstall-editor all --config-dir "$DEMO_CFG" --extensions-dir "$DEMO_EXT"

# Helix config is back to its original content
sed -n '1,200p' "$DEMO_CFG/helix/languages.toml"

# Zed settings are restored (comments preserved)
sed -n '1,200p' "$DEMO_CFG/zed/settings.json"

# VS Code extension directory is gone
if [ -e "$DEMO_EXT"/jqc.jqc-vscode-* ]; then
  echo "unexpected: extension still present"
else
  echo "VS Code extension removed"
fi
```

The status now reports nothing installed:

```sh
jqc editor-status all --config-dir "$DEMO_CFG" --extensions-dir "$DEMO_EXT"
```

---

## 14.
Packaging (crate and Debian package)

Build the Cargo crate and inspect it:

```sh
(cd "$PROJECT_DIR" && cargo package --offline --allow-dirty)
CRATE=$(ls "$PROJECT_DIR"/target/package/jqc-*.crate | head -1)
tar -tzf "$CRATE" | head -5
```

Build the Debian `.deb` (contains `/usr/bin/jqc` plus the `jqc-fmt` and `jqc-lsp`
symlinks) and inspect it:

```sh
(cd "$PROJECT_DIR" && cargo deb --offline)
DEB=$(ls "$PROJECT_DIR"/target/debian/jqc_*.deb | head -1)
dpkg-deb -I "$DEB" | head -12
dpkg-deb -c "$DEB" | grep -E 'usr/bin/'
```

The same is available via mise (`mise run package`, `mise run package-crate`,
`mise run package-deb`, `mise run package-dpkg`).

---

## 15.
Running the test suite and corpus

Run the full test suite:

```sh
(cd "$PROJECT_DIR" && cargo test --offline --quiet)
```

Run just the web-corpus regression tests and list the corpus:

```sh
(cd "$PROJECT_DIR" && cargo test --offline --quiet --test corpus_tests)
ls "$PROJECT_DIR/tests/corpus/json"
ls "$PROJECT_DIR/tests/corpus/jsonc"
ls "$PROJECT_DIR/tests/corpus/json5"
```

The corpus contains real-world JSON, JSONC and JSON5 documents from public repositories
(see `tests/corpus/README.md`).
Re-download them with `scripts/fetch-corpus.sh` (or
`mise run fetch-corpus`) when network is available.

---

## 16.
Online help

Short help, the full manual, and a topic:

```sh
jqc -h | head -5
jqc help | head -12
jqc help editors | head -8
jqc help jsonc
```

Personality and subcommand help:

```sh
jqc-fmt --help | head -3
jqc-lsp --help | head -3
jqc install-editor --help | head -3
```

---

## 17.
Cleanup

Return to the project root and remove the tutorial scratch directory:

```sh
cd "$PROJECT_DIR"
rm -rf "$TUTORIAL_DIR"
echo "Tutorial finished"
```
