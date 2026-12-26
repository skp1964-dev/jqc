#!/bin/sh
# Print the current project version (the `version` field of `[package]`
# in Cargo.toml).
#
# Usage: scripts/version.sh
set -eu

cd "$(dirname "$0")/.."

awk -F'"' '
    /^\[package\]/ { in_pkg = 1; next }
    /^\[/ { in_pkg = 0 }
    in_pkg && /^version[[:space:]]*=/ { print $2; exit }
' Cargo.toml
