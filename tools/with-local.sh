#!/usr/bin/env bash
# Runs cargo in a port with a local copy of recomp-wii in place of the version it takes by tag, and leaves its Cargo.lock as it was.
# Why: a change here is tried in a real game before it has a tag. By hand that was a file of patches and copies of Cargo.lock, each time.
# Usage, from the port's folder: PATH/TO/recomp-wii/tools/with-local.sh build --release -p GAME      (whatever cargo takes)
# The copy is the one this script is in; another one, a worktree with something half done, by its own script.
set -euo pipefail
here=$(cd "$(dirname "$(realpath "$0")")/.." && pwd)
if [ $# = 0 ] || [ ! -f Cargo.lock ]; then sed -n '2,5p' "$0"; exit 2; fi
taken=$(grep -oP 'recomp-wii", tag = "v\K[^"]+' Cargo.toml | sort -u) local=$(grep -oPm1 '^version = "\K[^"]+' "$here/Cargo.toml")
# With another number cargo leaves the patch unused, and builds the published one with no more than a warning.
[ "$taken" = "$local" ] || { echo "the port takes v$taken and the copy in $here is v$local: put the same tag in Cargo.toml first" >&2; exit 1; }
work=$(mktemp -d)
cp Cargo.lock "$work/Cargo.lock"
trap 'cp "$work/Cargo.lock" Cargo.lock; rm -r "$work"' EXIT
{
    echo '[patch."https://github.com/adriadam10/recomp-wii"]'
    for crate in "$here"/crates/*/; do echo "$(grep -oPm1 '^name = "\K[^"]+' "$crate/Cargo.toml") = { path = \"${crate%/}\" }"; done
} > "$work/local.toml"
cargo --config "$work/local.toml" "$@"
