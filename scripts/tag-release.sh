#!/bin/sh
# Create an annotated git tag `v<version>` for the current Cargo.toml version.
#
# Usage: scripts/tag-release.sh [--push]
#   --push   also push the tag to origin (triggers the GitHub Actions release)
set -eu

cd "$(dirname "$0")/.."

PUSH=0
for arg in "$@"; do
    case "$arg" in
        --push) PUSH=1 ;;
        -h|--help)
            sed -n '2,6p' "$0"
            exit 0
            ;;
        *)
            echo "Unknown argument: $arg" >&2
            exit 2
            ;;
    esac
done

VERSION=$(./scripts/version.sh)
TAG="v$VERSION"

if git rev-parse -q --verify "refs/tags/$TAG" >/dev/null; then
    echo "Tag $TAG already exists" >&2
    exit 1
fi

git tag -a "$TAG" -m "Release $TAG"
echo "Created annotated tag $TAG"

if [ "$PUSH" = "1" ]; then
    git push origin "$TAG"
    echo "Pushed tag $TAG to origin"
fi
