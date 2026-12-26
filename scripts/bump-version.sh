#!/bin/sh
# Bump the project version consistently in every file that embeds it:
#
#   Cargo.toml        [package] version
#   Cargo.lock        jqc package entry
#   debian/changelog  new top entry (jqc (X.Y.Z-1) stable; urgency=medium)
#   README.md, AGENTS.md, USERGUIDE.md, TUTORIAL.md, editors/README.md
#                      documentation references to the version
#   editors/vscode/package.json, editors/vscode/extension.js
#                      VS Code extension manifest and client version
#
# Usage: scripts/bump-version.sh [patch|minor|major|X.Y.Z]
#        (default: patch)
set -eu

cd "$(dirname "$0")/.."

usage() {
    echo "Usage: $0 [patch|minor|major|X.Y.Z]" >&2
    echo "  Bump the project version (default: patch)." >&2
    exit 2
}

CURRENT=$(./scripts/version.sh)
if [ -z "$CURRENT" ]; then
    echo "Could not read the current version from Cargo.toml" >&2
    exit 1
fi

ARG="${1:-patch}"
case "$ARG" in
    patch)
        NEW=$(printf '%s\n' "$CURRENT" | awk -F. '{printf "%d.%d.%d", $1, $2, $3 + 1}')
        ;;
    minor)
        NEW=$(printf '%s\n' "$CURRENT" | awk -F. '{printf "%d.%d.0", $1, $2 + 1}')
        ;;
    major)
        NEW=$(printf '%s\n' "$CURRENT" | awk -F. '{printf "%d.0.0", $1 + 1}')
        ;;
    *)
        NEW="$ARG"
        ;;
esac

# Validate the new version is X.Y.Z (digits and dots only)
if ! printf '%s\n' "$NEW" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$'; then
    echo "Invalid version: $NEW" >&2
    usage
fi

if [ "$NEW" = "$CURRENT" ]; then
    echo "Version is already $CURRENT" >&2
    exit 1
fi

echo "Bumping version: $CURRENT -> $NEW"

# 1. Cargo.toml — only the version line inside the [package] section
awk -v old="$CURRENT" -v new="$NEW" '
    /^\[package\]/ { in_pkg = 1; print; next }
    /^\[/ { in_pkg = 0 }
    in_pkg && $0 == "version = \"" old "\"" { print "version = \"" new "\""; next }
    { print }
' Cargo.toml > Cargo.toml.tmp && mv Cargo.toml.tmp Cargo.toml

# 2. Cargo.lock — only the version line of the `name = "jqc"` entry
awk -v old="$CURRENT" -v new="$NEW" '
    /^\[\[package\]\]/ { is_jqc = 0 }
    /^name = "jqc"$/ { is_jqc = 1; print; next }
    is_jqc && $0 == "version = \"" old "\"" { print "version = \"" new "\""; is_jqc = 0; next }
    { print }
' Cargo.lock > Cargo.lock.tmp && mv Cargo.lock.tmp Cargo.lock

# 3. debian/changelog — prepend a new entry
DATE=$(LC_ALL=C date -R)
{
    printf 'jqc (%s-1) stable; urgency=medium\n\n' "$NEW"
    printf '  * Release %s\n\n' "$NEW"
    printf ' -- jqc Maintainer <jqc-maintainer@example.com>  %s\n\n' "$DATE"
    cat debian/changelog
} > debian/changelog.tmp && mv debian/changelog.tmp debian/changelog

# 4. Documentation and VS Code extension references
OLD_RE=$(printf '%s' "$CURRENT" | sed 's/\./\\./g')
for doc in README.md AGENTS.md USERGUIDE.md TUTORIAL.md editors/README.md; do
    if [ -f "$doc" ]; then
        sed -i "s/$OLD_RE/$NEW/g" "$doc"
    fi
done
for f in editors/vscode/package.json editors/vscode/extension.js; do
    if [ -f "$f" ]; then
        sed -i "s/$OLD_RE/$NEW/g" "$f"
    fi
done

echo "Updated Cargo.toml, Cargo.lock, debian/changelog, docs and VS Code extension to $NEW"
