#!/bin/sh
# Quoll puts this before macOS's own mktemp for its agents: that one ignores $TMPDIR unless it is told
# where, and makes the file in the folder that all programs of the user share.
real=/usr/bin/mktemp
flags=
prefix=tmp
while getopts :dqut: o; do
  case $o in
    d | q | u) flags="$flags -$o" ;;
    t) prefix=$OPTARG ;;
    *) exec "$real" "$@" ;;
  esac
done
case $prefix in */*) exec "$real" "$@" ;; esac
if [ "$#" -ge "$OPTIND" ] || [ ! -d "$TMPDIR" ]; then
  exec "$real" "$@"
fi
# shellcheck disable=SC2086 # several flags
exec "$real" $flags "${TMPDIR%/}/$prefix.XXXXXXXXXX"
