#!/bin/sh
# Make a release of jqc:
#
#   1. run the test suite (unless --no-test)
#   2. optionally bump the version (patch|minor|major|X.Y.Z) and commit it
#   3. create the annotated tag v<version>
#   4. push the commit and the tag to origin (unless --no-push), which
#      triggers the GitHub Actions "Release" workflow (see
#      .github/workflows/release.yml) that builds and publishes the GitHub
#      release.  When `gh` is available, the workflow run is shown.
#
# Usage: scripts/release.sh [patch|minor|major|X.Y.Z] [--allow-dirty] [--no-push] [--no-test]
set -eu

cd "$(dirname "$0")/.."

BUMP=""
ALLOW_DIRTY=0
PUSH=1
RUN_TESTS=1

usage() {
    sed -n '2,16p' "$0"
}

for arg in "$@"; do
    case "$arg" in
        --allow-dirty) ALLOW_DIRTY=1 ;;
        --no-push) PUSH=0 ;;
        --no-test) RUN_TESTS=0 ;;
        patch|minor|major) BUMP="$arg" ;;
        *.*.*) BUMP="$arg" ;;
        -h|--help) usage; exit 0 ;;
        *) echo "Unknown argument: $arg" >&2; usage >&2; exit 2 ;;
    esac
done

if [ "$ALLOW_DIRTY" = "0" ] && [ -n "$(git status --porcelain)" ]; then
    echo "Working tree is dirty. Commit/stash your changes or pass --allow-dirty." >&2
    git status --short >&2
    exit 1
fi

if [ "$RUN_TESTS" = "1" ]; then
    echo "==> Running the test suite"
    cargo test
fi

if [ -n "$BUMP" ]; then
    echo "==> Bumping version ($BUMP)"
    ./scripts/bump-version.sh "$BUMP"
    VERSION=$(./scripts/version.sh)
    echo "==> Committing version bump"
    git add Cargo.toml Cargo.lock debian/changelog
    for doc in README.md AGENTS.md; do
        [ -f "$doc" ] && git add "$doc"
    done
    git commit -m "Release v$VERSION"
else
    VERSION=$(./scripts/version.sh)
fi

TAG="v$VERSION"

echo "==> Creating annotated tag $TAG"
./scripts/tag-release.sh

if [ "$PUSH" = "1" ]; then
    echo "==> Pushing HEAD and tag $TAG to origin"
    git push origin HEAD
    git push origin "$TAG"

    if command -v gh >/dev/null 2>&1; then
        echo "==> GitHub Actions release workflow triggered by $TAG"
        gh run list --limit 5 2>/dev/null || true
    fi
else
    echo "Tag $TAG created locally (--no-push). Push with: git push origin HEAD && git push origin $TAG"
fi

echo "Release $TAG ready"
