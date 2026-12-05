#!/bin/sh
# Checks that a release tag names what the checkout is: the tag is
# Cargo.toml's version, and CHANGELOG.md has that version's section. CI
# runs it on every tag push (the `release` job); run it before pushing a
# tag. Tag 0.3.0 was pushed at a commit whose manifest said 0.2.0, which
# every consumer's lock then recorded, and which hid a [patch] from
# check-consumers.sh for a week; this is the check that would have said so.
#
#   scripts/check-release.sh [TAG]
#
# Without TAG, the tag at HEAD ($GITHUB_REF_NAME in CI, else git describe).
set -u

here=$(cd "$(dirname "$0")/.." && pwd)
tag=${1:-${GITHUB_REF_NAME:-$(git -C "$here" describe --tags --exact-match 2>/dev/null)}}
if [ -z "$tag" ]; then
    echo "no tag at HEAD; name one: $0 TAG" >&2
    exit 2
fi

manifest=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/Cargo.toml" | head -n 1)
failed=0
if [ "$tag" = "$manifest" ]; then
    echo "ok: tag $tag is Cargo.toml's version"
else
    echo "FAILED: tag $tag, but Cargo.toml says $manifest" >&2
    failed=1
fi
if grep -qF "## [$tag] - " "$here/CHANGELOG.md"; then
    echo "ok: CHANGELOG.md has a [$tag] section"
else
    echo "FAILED: CHANGELOG.md has no '## [$tag] - <date>' section" >&2
    failed=1
fi
exit $failed
