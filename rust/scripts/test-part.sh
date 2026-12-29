#!/usr/bin/env bash
# One part of the Rust tests, for CI's `rust` job (.github/workflows/ci.yml).
#
# The daemon's own unit tests took 11 of that job's 14 minutes (12/29), and every merge waits for
# them. So they run in N parts beside the rest: part 0 is everything else, 1 to N are theirs.
#
# Usage: scripts/test-part.sh <part> <N> <cargo's package arguments>   (from rust/)
set -euo pipefail
part=$1 of=$2
shift 2

rest=() daemon=false
while [ $# -gt 0 ]; do
  case "$1" in
    --workspace) rest+=(--workspace --exclude captain-daemon) daemon=true ;;
    -p) if [ "$2" = captain-daemon ]; then daemon=true; else rest+=(-p "$2"); fi; shift ;;
    *) echo "test-part.sh: what is '$1'?" >&2; exit 2 ;;
  esac
  shift
done

if [ "$part" = 0 ]; then
  if [ ${#rest[@]} -gt 0 ]; then cargo test "${rest[@]}" --locked; fi
  if $daemon; then
    cargo test -p captain-daemon --test '*' --locked
    cargo test -p captain-daemon --doc --locked
  fi
  exit 0
fi

$daemon || { echo "the daemon is not affected"; exit 0; }
# Every Nth test, so that the slow ones, which stand together, are spread. By name and not by
# module: a new module cannot be forgotten.
names=$(cargo test -p captain-daemon --lib --locked -- --list --format terse \
  | sed -n 's/: test$//p' | awk -v p="$part" -v n="$of" 'NR % n == p - 1')
[ -n "$names" ] || { echo "no tests in part $part of $of" >&2; exit 1; }
# shellcheck disable=SC2086 # one word per test
cargo test -p captain-daemon --lib --locked -- --exact $names
