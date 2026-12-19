#!/usr/bin/env bash
# Is libm the ONLY difference between the two Workload A engines?
# Runs the unmodified geo_bench binary on Rattle's sin, cos, asin and pow (see
# table_libm.c) and compares every frame with rattle_bench. Usage: libm_only.sh [frames]
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"; B="$HERE/.."
G="$B/geo_bench/target/release/geo_bench"
R="$B/rattle_bench/bazel-bin/rattle_bench"; [[ -x "$R" ]] || R="${R}_unproved"
N="${1:-10000}"; T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cp "$R" "$T/rattle"; R="$T/rattle"
gcc -O2 -fno-builtin -shared -fPIC -o "$T/table.so" "$HERE/table_libm.c" -ldl
for f in character boots leaves; do
  geo="$B/fixtures/$f.geo"
  "$G" a-verify "$geo" "$N" "$T/glibc" "$T/d" >/dev/null
  "$R" a-verify "$geo" "$N" "$T/rat" "$T/d" >/dev/null
  echo "$f: on glibc, $(diff "$T/glibc" "$T/rat" | grep -c '^<' || true) of $N frames differ"
  TABLE_OUT="$T/calls" LD_PRELOAD="$T/table.so" "$G" a-verify "$geo" "$N" "$T/h" "$T/d" >/dev/null 2>&1
  cmp "$T/h" "$T/glibc"      # recording must change nothing
  for round in 1 2 3 4 5 6; do
    "$R" libm "$T/calls" "$T/table" | sed "s/^/  /"
    TABLE_IN="$T/table" TABLE_OUT="$T/calls" LD_PRELOAD="$T/table.so" "$G" a-verify "$geo" "$N" "$T/h" "$T/d" 2>"$T/log" >/dev/null
    echo "  round $round: $(cat "$T/log")"
    grep -q ', 0 were missing' "$T/log" && break
  done
  grep -q ', 0 were missing' "$T/log" || { echo "$f: did not settle"; exit 1; }
  echo "$f: on Rattle's libm, $(diff "$T/h" "$T/rat" | grep -c '^<' || true) of $N frames differ"
done
