#!/bin/sh
# CMake for the speech model's engine (crate captain-voice, feature `engine`), which few Macs have.
# The one on the PATH, or else Kitware's own build from PyPI, kept under rust/target: nothing is
# installed on the machine, and deleting rust/target takes it away.
#
#   sh scripts/cmake.sh                 prints its path; fails when there is none to be had
#   sh scripts/cmake.sh <command> …     runs the command with CMAKE set to it

set -eu

version=4.1.2
url=https://files.pythonhosted.org/packages/ca/f7/f28a1df8d35cb6e37ff087e9f995cc0253ab1ffc55b12cf276436db4d392/cmake-4.1.2-py3-none-macosx_10_10_universal2.whl
sum=415396a7320856c64bd27ca00950b2bbb161604bff60ae5ebf256e2ca08b81ab

tools="$(cd "$(dirname "$0")/.." && pwd)/rust/target/tools"
kept="$tools/cmake-$version/cmake/data/bin/cmake"

find_cmake() {
  command -v cmake && return
  if [ ! -x "$kept" ]; then
    [ "$(uname -s)" = Darwin ] || { echo "cmake.sh: install cmake" >&2; return 1; }
    echo "cmake.sh: getting CMake $version (47 MB) for the speech model's engine" >&2
    new="$tools/new.$$"
    rm -rf "$new"
    mkdir -p "$new"
    # A wheel is a zip file. Unpacked beside its place, so a run that is stopped leaves no half of it.
    if ! curl -fsSL --connect-timeout 15 --max-time 600 -o "$new/cmake.zip" "$url" ||
      ! echo "$sum  $new/cmake.zip" | shasum -a 256 -c - >/dev/null ||
      ! unzip -q "$new/cmake.zip" -d "$new/cmake-$version"; then
      rm -rf "$new"
      echo "cmake.sh: could not get CMake" >&2
      return 1
    fi
    chmod -R u+x "$new/cmake-$version/cmake/data"
    rm -rf "$tools/cmake-$version"
    mv "$new/cmake-$version" "$tools/"
    rm -rf "$new"
  fi
  echo "$kept"
}

cmake=$(find_cmake)
if [ $# -eq 0 ]; then
  echo "$cmake"
else
  CMAKE="$cmake" exec "$@"
fi
