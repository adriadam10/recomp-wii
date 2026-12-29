#!/usr/bin/env bash
# A version of recomp-wii: its number, its tag, and the ports moved to it.
# Why: it was twelve times by hand in a day, each step typed, and each port's Cargo.toml changed in another way.
# Usage: tools/release.sh VERSION [--apply] [PORT_FOLDER...]      without --apply, only what it would do
# The change is tried in a game before (tools/with-local.sh). The ports are checked and not committed: their tests come first.
# The code that goes in has been reviewed: the last line of scratchpad/revision/main.estado is the commit reviewed and how many important
# faults were found, 0. v0.4.1 was reviewed once it had its tag, and v0.4.2 had to follow within the hour. UNREVIEWED=1: without it.
# TRAILER: a last line for the commit's message.
# With a version that has its tag, only the ports: for those that did not compile with it at first.
set -euo pipefail
version=${1:-} apply="" ports=() me=$(realpath "$0")
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { sed -n '2,10p' "$me"; exit 2; }
shift
# (The ports' folders are from where it was called.)
for one in "$@"; do if [ "$one" = --apply ]; then apply=1; else ports+=("$(realpath "$one")"); fi; done
for port in "${ports[@]}"; do grep -q 'recomp-wii", tag = ' "$port/Cargo.toml" || { echo "$port takes no version of recomp-wii"; exit 1; }; done
cd "$(dirname "$me")/.."
move_ports() {
    local port failed=()
    for port in "${ports[@]}"; do
        sed -i "s#\(recomp-wii\", tag = \)\"v[0-9.]*\"#\1\"v$version\"#" "$port/Cargo.toml"
        (cd "$port" && cargo check -q --workspace && git diff --stat -- Cargo.toml Cargo.lock) || failed+=("$port")
    done
    [ ${#failed[@]} = 0 ] || { echo "v$version is out, and these do not compile with it: ${failed[*]}"; exit 1; }
}
before=$(grep -oPm1 '^version = "\K[^"]+' Cargo.toml)
git fetch -q --tags origin
if git rev-parse -q --verify "refs/tags/v$version" > /dev/null; then
    [ ${#ports[@]} != 0 ] || { echo "v$version is there already"; exit 1; }
    echo "v$version is there already: only ${ports[*]}"
    [ -n "$apply" ] || { echo "nothing done: --apply"; exit 0; }
    move_ports; exit
fi
[ "$(git symbolic-ref -q --short HEAD)" = main ] || { echo "main is not what is checked out"; exit 1; }
[ -z "$(git status --porcelain)" ] || { echo "there are changes not committed here:"; git status --short; exit 1; }
[ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] || { echo "main and origin/main are not the same"; exit 1; }
[ "$(printf '%s\n' "$before" "$version" | sort -V | tail -1)" = "$version" ] || { echo "v$version is older than v$before"; exit 1; }
echo "v$before -> v$version, with:"
git log --oneline "v$before..HEAD"
# What makes every player compile their game again (README.md)
again=$(git diff --name-only "v$before..HEAD" -- crates/dol crates/ppc crates/recomp crates/runtime crates/library/src/compile.rs ':!crates/runtime/src/clock.rs')
[ -z "$again" ] || printf 'EVERY PLAYER COMPILES THE GAME AGAIN, for:\n%s\n' "$again"
for port in "${ports[@]}"; do echo "$port, now at $(grep -oPm1 'recomp-wii", tag = "\K[^"]+' "$port/Cargo.toml")"; done
unreviewed=""
if ! git diff --quiet "v$before" HEAD -- crates; then
    read -r seen faults _ < <(tail -n 1 scratchpad/revision/main.estado 2> /dev/null) || seen=""
    if [ -z "$seen" ]; then unreviewed="the code since v$before has no review"
    elif [ "$faults" != 0 ]; then unreviewed="its last review, of ${seen:0:7}, found $faults important faults"
    elif ! git diff --quiet "$seen" HEAD -- crates; then unreviewed="the code has changed since its last review, of ${seen:0:7}"; fi
fi
[ -z "$unreviewed" ] || echo "$unreviewed${UNREVIEWED:+ (UNREVIEWED)}"
[ -n "$apply" ] || { echo "nothing done: --apply"; exit 0; }
[ -z "$unreviewed" ] || [ -n "${UNREVIEWED:-}" ] || exit 1
sed -i "0,/^version = \"$before\"/s//version = \"$version\"/" Cargo.toml
sed -i "s#recomp-wii\", tag = \"v[0-9.]*\"#recomp-wii\", tag = \"v$version\"#" README.md
cargo update -q --workspace
git commit -q -m "chore: v$version" ${TRAILER:+-m "$TRAILER"} -- Cargo.toml Cargo.lock README.md
git show --stat --oneline HEAD
git push -q origin main
git tag "v$version"
git push -q origin "refs/tags/v$version"
move_ports
