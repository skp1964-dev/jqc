#!/bin/sh
# Extract every ```sh block from TUTORIAL.md and execute them in order in a
# single bash shell with `set -e`, verifying that each snippet is complete
# and works as-is.
#
# Usage: scripts/test-tutorial.sh [TUTORIAL.md]
set -eu

cd "$(dirname "$0")/.."
DOC="${1:-TUTORIAL.md}"

python3 - "$DOC" <<'PY'
import os
import re
import subprocess
import sys
import tempfile

doc = sys.argv[1]
with open(doc, encoding="utf-8") as f:
    lines = f.read().splitlines()

# Extract fenced code blocks whose info string is exactly `sh`.
blocks = []
i = 0
while i < len(lines):
    m = re.match(r"^```(\S*)\s*$", lines[i])
    if m and m.group(1) == "sh":
        j = i + 1
        buf = []
        while j < len(lines) and lines[j].strip() != "```":
            buf.append(lines[j])
            j += 1
        blocks.append("\n".join(buf))
        i = j + 1
    else:
        i += 1

print(f"Found {len(blocks)} shell blocks in {doc}")
if not blocks:
    print("No shell blocks found", file=sys.stderr)
    sys.exit(1)

script = []
for idx, block in enumerate(blocks, 1):
    script.append(f"echo '### BLOCK {idx}/{len(blocks)} ###'")
    script.append(block)
script_text = "\n".join(script) + "\n"

script_path = os.path.join(tempfile.gettempdir(), f"jqc-tutorial-{os.getpid()}.sh")
with open(script_path, "w", encoding="utf-8") as f:
    f.write(script_text)

try:
    proc = subprocess.run(["bash", "-e", script_path])
finally:
    try:
        os.unlink(script_path)
    except OSError:
        pass

if proc.returncode != 0:
    print(f"FAILED: tutorial script exited with {proc.returncode}", file=sys.stderr)
sys.exit(proc.returncode)
PY
