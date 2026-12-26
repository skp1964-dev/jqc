#!/bin/sh
# Install the jqc binary plus the jqc-fmt and jqc-lsp personality symlinks
# into a directory on PATH (default: ~/.local/bin).
#
# Usage: scripts/install-local.sh [--dir <dir>] [--build]
#   --dir <dir>   install into <dir> instead of ~/.local/bin
#   --build        force a release rebuild before installing
set -eu

cd "$(dirname "$0")/.."

DEST="${JQC_INSTALL_DIR:-$HOME/.local/bin}"
BUILD=0

while [ $# -gt 0 ]; do
    case "$1" in
        --dir)
            DEST="$2"
            shift 2
            ;;
        --build)
            BUILD=1
            shift
            ;;
        -h|--help)
            sed -n '2,7p' "$0"
            exit 0
            ;;
        *)
            echo "Unknown argument: $1" >&2
            exit 2
            ;;
    esac
done

if [ "$BUILD" = "1" ] || [ ! -x target/release/jqc ]; then
    cargo build --release --offline
fi

mkdir -p "$DEST"
install -m 755 target/release/jqc "$DEST/jqc"
ln -sf jqc "$DEST/jqc-fmt"
ln -sf jqc "$DEST/jqc-lsp"

echo "Installed jqc, jqc-fmt, jqc-lsp into $DEST"
ls -l "$DEST/jqc" "$DEST/jqc-fmt" "$DEST/jqc-lsp"
