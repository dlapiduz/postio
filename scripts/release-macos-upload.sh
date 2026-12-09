#!/usr/bin/env bash
# Builds the macOS zip for a release on this Mac and uploads it, with its SBOM, to the release's
# draft. CI has no Mac agent: the release pipeline builds the Linux packages and opens the draft,
# its publish step stops until the zip is there, and a restart of that step publishes.
#
# Usage: scripts/release-macos-upload.sh vX.Y.Z    (run at the commit the draft targets)
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."
TAG=${1:?usage: scripts/release-macos-upload.sh vX.Y.Z}
VERSION=${TAG#v}
[ "$(uname -s)" = Darwin ] || { echo "release-macos-upload.sh: macOS only" >&2; exit 2; }

draft=$(gh release view "$TAG" --json isDraft --jq .isDraft 2>/dev/null || echo none)
[ "$draft" = true ] || { echo "$TAG has no draft release (state: $draft)" >&2; exit 1; }
# The draft names the commit the Linux packages were built from; the Mac's must match.
target=$(gh release view "$TAG" --json targetCommitish --jq .targetCommitish)
if [ "$(git rev-parse HEAD)" != "$(git rev-parse "$target^{commit}" 2>/dev/null || echo "$target")" ]; then
    echo "HEAD is $(git rev-parse --short HEAD); the draft targets $target. Check that out first." >&2
    exit 1
fi
[ -z "$(git status --porcelain --untracked-files=no)" ] || { echo "the tree has changes" >&2; exit 1; }

row=$(python3 scripts/release-variants.py matrix macos-app --version "$VERSION" | jq -c '.[0] // empty')
[ -n "$row" ] || { echo "the variants file ships no macOS app" >&2; exit 1; }
asset=$(jq -r .asset <<<"$row")
sbom=$(jq -r .sbom <<<"$row")
app=macos/build/$(jq -r .app <<<"$row")

scripts/macos-build.sh --release
scripts/macos-bundle.sh --release
mkdir -p target/release-assets
rm -f "target/release-assets/$asset"
# `ditto`, not `zip`: it keeps the extended attributes and the ad-hoc signature.
ditto -c -k --keepParent "$app" "target/release-assets/$asset"
# shellcheck source=scripts/lib/syft.sh
. scripts/lib/syft.sh
release_syft "target/release-assets/$sbom"
gh release upload "$TAG" "target/release-assets/$asset" "target/release-assets/$sbom" --clobber
echo "uploaded $asset and $sbom to $TAG; restart the release's publish step in Woodpecker."
