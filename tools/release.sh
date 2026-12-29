#!/usr/bin/env bash
# A version of recomp-wii: its number, its tag, and the ports moved to it.
# Why: it was twelve times by hand in a day, each step typed, and each port's Cargo.toml changed in another way.
# Usage: tools/release.sh VERSION [--apply] [PORT_FOLDER...]      without --apply, only what it would do
# The change is tried in a game before (tools/with-local.sh). The ports are checked and not committed: their tests come first.
# TRAILER: a last line for the commit's message.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")/.."
version=${1:-} apply="" ports=()
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { sed -n '2,6p' "$0"; exit 2; }
shift
for one in "$@"; do if [ "$one" = --apply ]; then apply=1; else ports+=("$(realpath "$one")"); fi; done
before=$(grep -oPm1 '^version = "\K[^"]+' Cargo.toml)
git fetch -q --tags origin
[ -z "$(git status --porcelain)" ] || { echo "there are changes not committed here:"; git status --short; exit 1; }
[ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] || { echo "main and origin/main are not the same"; exit 1; }
! git rev-parse -q --verify "refs/tags/v$version" > /dev/null || { echo "v$version is there already"; exit 1; }
[ "$(printf '%s\n' "$before" "$version" | sort -V | tail -1)" = "$version" ] || { echo "v$version is older than v$before"; exit 1; }
echo "v$before -> v$version, with:"
git log --oneline "v$before..HEAD"
# What makes every player compile their game again (README.md)
again=$(git diff --name-only "v$before..HEAD" -- crates/dol crates/ppc crates/recomp crates/runtime crates/library/src/compile.rs ':!crates/runtime/src/clock.rs')
[ -z "$again" ] || printf 'EVERY PLAYER COMPILES THE GAME AGAIN, for:\n%s\n' "$again"
for port in "${ports[@]}"; do echo "$port, now at $(grep -oPm1 'recomp-wii", tag = "\K[^"]+' "$port/Cargo.toml")"; done
[ -n "$apply" ] || { echo "nothing done: --apply"; exit 0; }
sed -i "0,/^version = \"$before\"/s//version = \"$version\"/" Cargo.toml
sed -i "s#recomp-wii\", tag = \"v[0-9.]*\"#recomp-wii\", tag = \"v$version\"#" README.md
cargo update -q --workspace
git commit -q -m "chore: v$version" ${TRAILER:+-m "$TRAILER"} -- Cargo.toml Cargo.lock README.md
git show --stat --oneline HEAD
git push -q origin main
git tag "v$version"
git push -q origin "refs/tags/v$version"
for port in "${ports[@]}"; do
    sed -i "s#\(recomp-wii\", tag = \)\"v[0-9.]*\"#\1\"v$version\"#" "$port/Cargo.toml"
    (cd "$port" && cargo check -q --workspace && git diff --stat -- Cargo.toml Cargo.lock)
done
