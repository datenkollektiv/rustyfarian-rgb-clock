#!/usr/bin/env bash
set -euo pipefail
# release.sh — the tagging steps of release-plan.md, one subcommand each (`just release-*`).
#
# Usage: scripts/release.sh notes|tag|verify|rollback <version>
#   notes     write tmp/release-notes-<version>.md: `## v<version>`, then the CHANGELOG entry
#             (its Wave line and ### sections) for the GitHub release page
#   tag       check origin/main, then create the signed annotated tag v<version> on it and push it
#   verify    check that v<version> on origin is signed and points at origin/main
#   rollback  delete the tag v<version> on origin and locally; the release page goes by hand
#
# The release is cut from origin/main, never from the local checkout: `tag` refuses unless
# origin/main's Cargo.toml says <version> and its CHANGELOG has `## [<version>] - <date>`,
# and unless the tag exists neither locally nor on origin.
# DRY_RUN=1 makes `tag` and `rollback` print the git commands that change anything.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$ROOT_DIR"

sub="${1:-}"
version="${2:-}"
if [ -z "$sub" ] || [ -z "$version" ]; then
    printf 'Usage: %s notes|tag|verify|rollback <version>\n' "$0" >&2
    exit 2
fi
if ! [[ "$version" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]]; then
    printf 'Error: version must be MAJOR.MINOR.PATCH without a v or leading zeros, got "%s".\n' "$version" >&2
    exit 2
fi
tag="v$version"

fail() {
    printf 'Error: %s\n' "$1" >&2
    exit 1
}

run() {
    if [ "${DRY_RUN:-}" = "1" ]; then
        printf 'DRY_RUN: %s\n' "$*"
    else
        "$@"
    fi
}

# changelog_entry <CHANGELOG text>: the lines of the `## [<version>] - ` entry, heading
# excluded, up to the next `## [` heading, with leading and trailing blank lines dropped.
changelog_entry() {
    printf '%s\n' "$1" | awk -v h="## [$version] - " '
        index($0, h) == 1 { found = 1; next }
        found && /^## \[/ { exit }
        found { lines[++n] = $0 }
        END {
            first = 1; while (first <= n && lines[first] == "") first++
            last = n; while (last >= first && lines[last] == "") last--
            for (i = first; i <= last; i++) print lines[i]
        }'
}

# package_version <Cargo.toml text>: the version of the root [package].
package_version() {
    printf '%s\n' "$1" | awk '
        /^\[/ { in_pkg = ($0 == "[package]"); next }
        in_pkg && /^version[[:space:]]*=/ { gsub(/^version[[:space:]]*=[[:space:]]*"|".*$/, ""); print; exit }'
}

case "$sub" in
    notes)
        entry="$(changelog_entry "$(cat CHANGELOG.md)")"
        [ -n "$entry" ] || fail "CHANGELOG.md has no \`## [$version] - <date>\` entry."
        mkdir -p tmp
        out="tmp/release-notes-$version.md"
        printf '## %s\n\n%s\n' "$tag" "$entry" > "$out"
        printf 'release-notes: %s (%s lines), paste it as the release description\n' "$out" "$(wc -l < "$out" | tr -d ' ')"
        ;;
    tag)
        git fetch --quiet origin main
        sha="$(git rev-parse --verify origin/main^{commit})"
        short="$(git rev-parse --short "$sha")"
        cargo_version="$(package_version "$(git show "$sha:Cargo.toml")")"
        [ "$cargo_version" = "$version" ] \
            || fail "origin/main ($short) Cargo.toml says version \"$cargo_version\", not \"$version\"."
        [ -n "$(changelog_entry "$(git show "$sha:CHANGELOG.md")")" ] \
            || fail "origin/main ($short) CHANGELOG.md has no \`## [$version] - <date>\` entry."
        if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then
            fail "the tag $tag already exists locally; \`just release-rollback $version\` removes it."
        fi
        if git ls-remote --exit-code --tags origin "refs/tags/$tag" >/dev/null; then
            fail "the tag $tag already exists on origin."
        fi
        run git tag -s "$tag" -m "Release $tag" "$sha"
        run git push origin "refs/tags/$tag"
        if [ "${DRY_RUN:-}" = "1" ]; then
            printf 'release-tag: dry run, %s would go on %s (origin/main)\n' "$tag" "$short"
        else
            printf 'release-tag: %s pushed (%s, origin/main)\n' "$tag" "$short"
        fi
        ;;
    verify)
        git fetch --quiet origin main
        main_sha="$(git rev-parse --verify origin/main^{commit})"
        remote="$(git ls-remote --tags origin "refs/tags/$tag^{}" | awk '{ print $1 }')"
        [ -n "$remote" ] || fail "origin has no tag $tag."
        [ "$remote" = "$main_sha" ] \
            || fail "origin's $tag points at $(git rev-parse --short "$remote" 2>/dev/null || printf '%s' "$remote"), origin/main at $(git rev-parse --short "$main_sha")."
        git fetch --quiet origin "refs/tags/$tag:refs/tags/$tag"
        git cat-file -p "refs/tags/$tag" | grep -q -- '-----BEGIN SSH SIGNATURE-----' \
            || fail "the tag $tag is not SSH-signed."
        printf 'release-verify: %s on origin is signed and points at origin/main (%s)\n' "$tag" "$(git rev-parse --short "$main_sha")"
        ;;
    rollback)
        if git ls-remote --exit-code --tags origin "refs/tags/$tag" >/dev/null; then
            run git push --delete origin "refs/tags/$tag"
        fi
        if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then
            run git tag -d "$tag"
        fi
        printf 'release-rollback: %s removed from origin and locally; delete its GitHub release page by hand\n' "$tag"
        ;;
    *)
        printf 'Error: unknown subcommand "%s" (expected notes, tag, verify or rollback).\n' "$sub" >&2
        exit 2
        ;;
esac
