#!/usr/bin/env bash
# ═══════════════════════════════════════════════════════════════════════════
# run_bench.sh — .geo vs Rattle, head to head, on x86-64 Linux.
#
# Three engines: geo_v3 (.geo compiled for x86-64-v3, the target Rattle always
# compiles for: the fair comparison), geo (.geo with rustc's default baseline
# target) and rattle (the PROVED executable).
#
# Instructions, branches and caches come from the PMU where there is one, and
# always from cachegrind: exact instruction counts, SIMULATED branches and caches.
#
#   ./run_bench.sh                 everything: build, parity gate, measure, summarize
#   SKIP_BUILD=1 ./run_bench.sh    reuse existing binaries (no compile timings)
#   COLD_RATTLE=1 ./run_bench.sh   cold Rattle build = `bazel clean --expunge` first
#                                  (rebuilds and re-proves std: ~5 min on 12 cores)
#   ALLOW_ULP=1 ./run_bench.sh     time Workload A even if parity is not byte-exact
#                                  (the max ULP is still reported)
#
# Knobs: CORE (pinned CPU, default 2), REPEAT (runs per measurement, default 5),
#        A_FRAMES (10000), A_ITERS (10000), A_WARMUP (1000),
#        B_ITERS (10000), B_WARMUP (100).
#
# Order matters: OUTPUTS MUST MATCH BEFORE ANYTHING IS TIMED. A failed gate
# stops the run for that workload.
# ═══════════════════════════════════════════════════════════════════════════
set -euo pipefail
[[ -d "$HOME/.cargo/bin" ]] && PATH="$HOME/.cargo/bin:$PATH"

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RATTLE_ROOT="$HERE/rattle-checkout/rattle"          # the rattle/ folder of the Rattle checkout
OUT="$HERE/out"
RAW="$OUT/raw"
mkdir -p "$RAW"

CORE="${CORE:-2}"
REPEAT="${REPEAT:-5}"
A_FRAMES="${A_FRAMES:-10000}"
A_ITERS="${A_ITERS:-10000}"
A_WARMUP="${A_WARMUP:-1000}"
B_ITERS="${B_ITERS:-10000}"
B_WARMUP="${B_WARMUP:-100}"

GEO="$HERE/geo_bench/target/release/geo_bench"
GEO3="$HERE/geo_bench/target-v3/release/geo_bench"
RAT="$HERE/rattle_bench/bazel-bin/rattle_bench"
RAT_UNPROVED="$HERE/rattle_bench/bazel-bin/rattle_bench_unproved"
A_FIXTURES=(character boots leaves)
ENGINES=(geo_v3 geo rattle)
VG_A_ITERS="${VG_A_ITERS:-10000}"   # cachegrind frames and passes; its counts do not vary
VG_B_ITERS="${VG_B_ITERS:-100}"
VG_JOBS="${VG_JOBS:-6}"
B_FIXTURE="$HERE/fixtures/stream.geoq"

say()  { printf '\n\033[1m▸ %s\033[0m\n' "$*"; }
warn() { printf '\033[33m⚠ %s\033[0m\n' "$*" >&2; }
die()  { printf '\033[31m✗ %s\033[0m\n' "$*" >&2; exit 1; }
kv()   { printf '%s\t%s\t%s\n' "$1" "$2" "$3" >> "$OUT/summary.tsv"; }   # engine key value
now_ns() { date +%s%N; }
bin_of() { case "$1" in geo) echo "$GEO";; geo_v3) echo "$GEO3";; *) echo "$RAT";; esac; }

# ── 0. the machine ─────────────────────────────────────────────────────────
say "machine"
[[ "$(uname -s)" == Linux && "$(uname -m)" == x86_64 ]] || die "needs x86-64 Linux (Rattle's only target)"
command -v perf >/dev/null || die "needs perf (linux-tools)"
command -v valgrind >/dev/null || die "needs valgrind"
command -v taskset >/dev/null || die "needs taskset (util-linux)"
[[ -x /usr/bin/time ]] || die "needs GNU time at /usr/bin/time"
[[ -x "$RATTLE_ROOT/build/rattle" ]] || die "no built Rattle in rattle-checkout: run ./setup_rattle.sh first"
: > "$OUT/summary.tsv"
{
  echo "date: $(date -Is)"
  echo "kernel: $(uname -r)"
  echo "cpu: $(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2- | sed 's/^ //')"
  echo "pinned core: $CORE"
  echo "governor: $(cat /sys/devices/system/cpu/cpu$CORE/cpufreq/scaling_governor 2>/dev/null || echo unknown)"
  echo "no_turbo: $(cat /sys/devices/system/cpu/intel_pstate/no_turbo 2>/dev/null || echo n/a)"
  echo "perf_event_paranoid: $(cat /proc/sys/kernel/perf_event_paranoid)"
  echo "rustc: $(rustc --version)"
  echo "rattle commit: $(git -C "$RATTLE_ROOT" rev-parse --short HEAD 2>/dev/null || echo unknown)"
  echo "fixtures:"; (cd "$HERE/fixtures" && sha256sum character.geo boots.geo leaves.geo stream.geoq)
} | tee "$OUT/machine.txt"
gov="$(cat /sys/devices/system/cpu/cpu$CORE/cpufreq/scaling_governor 2>/dev/null || echo unknown)"
[[ "$gov" == performance ]] || warn "governor is '$gov'; for stable numbers: sudo cpupower frequency-set -g performance"
(cd "$HERE/fixtures" && sha256sum -c --quiet SHA256SUMS 2>/dev/null) || warn "fixtures differ from fixtures/SHA256SUMS"
PMU=1
# perf exits 0 even when it prints "<not supported>", so read the count itself.
if ! perf stat -x, -e instructions true 2>&1 | grep -qE '^[0-9]+,'; then
  # WSL2 and most VMs expose no hardware counters. Fall back to software
  # events so time, memory and parity still get measured; the instruction,
  # branch and cache rows come out as "no PMU" instead of a number.
  [[ "${ALLOW_NO_PMU:-0}" == 1 ]] || die "perf cannot count instructions here (VM without PMU?). Rerun with ALLOW_NO_PMU=1 to measure time and memory only"
  PMU=0; warn "no hardware counters: instruction, branch and cache rows will be empty"
fi

# ── 1. build, with compile timings ─────────────────────────────────────────
if [[ -z "${SKIP_BUILD:-}" ]]; then
  say "build geo_bench (cargo, release)"
  (cd "$HERE/geo_bench"
   rm -rf target
   t0=$(now_ns); cargo build --release --quiet; t1=$(now_ns)
   kv geo compile_cold_ms $(( (t1 - t0) / 1000000 ))
   # a real edit (Bazel compares contents, so `touch` would time nothing)
   sed -i 's/Err(-3)/Err(-33)/' src/geoq.rs
   t0=$(now_ns); cargo build --release --quiet; t1=$(now_ns)
   kv geo compile_incremental_ms $(( (t1 - t0) / 1000000 ))
   sed -i 's/Err(-33)/Err(-3)/' src/geoq.rs; cargo build --release --quiet
   rm -rf target-v3; export RUSTFLAGS="-C target-cpu=x86-64-v3" CARGO_TARGET_DIR=target-v3
   t0=$(now_ns); cargo build --release --quiet; t1=$(now_ns)
   kv geo_v3 compile_cold_ms $(( (t1 - t0) / 1000000 )))

  say "build rattle_bench (bazel, proved, O3, whole program)"
  (cd "$HERE/rattle_bench"
   if [[ -n "${COLD_RATTLE:-}" ]]; then bazel clean --expunge; else bazel clean; fi
   t0=$(now_ns); bazel build //:rattle_bench 2>&1 | tee "$RAW/rattle_build.log"; t1=$(now_ns)
   kv rattle compile_cold_ms $(( (t1 - t0) / 1000000 ))
   kv rattle compile_cold_scope "$([[ -n "${COLD_RATTLE:-}" ]] && echo 'expunged: std rebuilt and re-proved' || echo 'bazel clean: outputs rebuilt')"
   bazel build //:rattle_bench_unproved
   # the same edit, then each target alone: compile + prove, and compile only
   sed -i 's/Err(-3)/Err(-33)/' src/geoq.rt
   t0=$(now_ns); bazel build //:rattle_bench_unproved; t1=$(now_ns)
   kv rattle compile_incremental_unproved_ms $(( (t1 - t0) / 1000000 ))
   t0=$(now_ns); bazel build //:rattle_bench; t1=$(now_ns)
   kv rattle compile_incremental_ms $(( (t1 - t0) / 1000000 ))
   sed -i 's/Err(-33)/Err(-3)/' src/geoq.rt
   bazel build //:rattle_bench //:rattle_bench_unproved)
fi
[[ -x "$GEO" && -x "$GEO3" ]] || die "missing $GEO or $GEO3"
[[ -x "$RAT" ]] || die "missing $RAT (did the proofs check? see $RAW/rattle_build.log)"
if [[ -x "$RAT_UNPROVED" ]]; then
  if cmp -s "$RAT" "$RAT_UNPROVED"; then kv rattle proved_equals_unproved_binary yes
  else kv rattle proved_equals_unproved_binary no; fi
fi
kv geo binary_bytes "$(stat -c %s "$GEO")"
kv geo_v3 binary_bytes "$(stat -c %s "$GEO3")"
kv rattle binary_bytes "$(stat -c %s "$RAT")"

# ── 2. THE GATE: byte-for-byte output parity, before any timing ────────────
say "parity gate"
A_OK=1
for fx in "${A_FIXTURES[@]}"; do
  f="$HERE/fixtures/$fx.geo"
  "$GEO" a-verify "$f" "$A_FRAMES" "$RAW/geo_a_$fx.txt" "$RAW/geo_a_$fx.dump" >/dev/null
  "$RAT" a-verify "$f" "$A_FRAMES" "$RAW/rattle_a_$fx.txt" "$RAW/rattle_a_$fx.dump" >/dev/null
  if cmp -s "$RAW/geo_a_$fx.txt" "$RAW/rattle_a_$fx.txt"; then
    echo "A/$fx: all $A_FRAMES frames byte-identical (vertices, indices, groups)"
    kv both "parity_A_$fx" "byte-identical over $A_FRAMES frames"
  else
    frames=$(diff <(cut -d' ' -f1,5 "$RAW/geo_a_$fx.txt") <(cut -d' ' -f1,5 "$RAW/rattle_a_$fx.txt") | awk '/^</{print $2}' | paste -sd, || true)
    bad=$(tr ',' '\n' <<< "$frames" | grep -c .)
    # measure the difference on the frames that DO differ
    "$GEO" a-verify "$f" "$A_FRAMES" "$RAW/h" "$RAW/geo_a_$fx.diff" "$frames" >/dev/null
    "$RAT" a-verify "$f" "$A_FRAMES" "$RAW/h" "$RAW/rattle_a_$fx.diff" "$frames" >/dev/null
    ulp=$("$GEO" ulp "$RAW/geo_a_$fx.diff" "$RAW/rattle_a_$fx.diff")
    echo "A/$fx: $bad of $A_FRAMES frames differ; over those frames: $ulp"
    kv both "parity_A_$fx" "$bad/$A_FRAMES frames differ; over those: $ulp"
    A_OK=0
  fi
done
for fx in "${A_FIXTURES[@]}"; do   # the CPU target must not change .geo's output
  "$GEO3" a-verify "$HERE/fixtures/$fx.geo" "$A_FRAMES" "$RAW/h" "$RAW/d" >/dev/null
  cmp "$RAW/h" "$RAW/geo_a_$fx.txt" || die "geo_v3 and geo differ on $fx"
done
"$GEO3" b-verify "$B_FIXTURE" "$RAW/geo_v3_b.bin" >/dev/null
if [[ $A_OK == 0 ]]; then
  # Is libm the only difference? Run the same geo_bench binary on Rattle's libm.
  say "parity gate, on one libm"
  "$HERE/parity/libm_only.sh" "$A_FRAMES" | tee "$RAW/libm_only.txt"
  for fx in "${A_FIXTURES[@]}"; do
    kv both "parity_A_${fx}_same_libm" "$(sed -n "s/^$fx: on Rattle's libm, //p" "$RAW/libm_only.txt")"
  done
fi
"$GEO" b-verify "$B_FIXTURE" "$RAW/geo_b.bin" >/dev/null
"$RAT" b-verify "$B_FIXTURE" "$RAW/rattle_b.bin" >/dev/null
if cmp -s "$RAW/geo_b.bin" "$RAW/rattle_b.bin" && cmp -s "$RAW/geo_b.bin" "$RAW/geo_v3_b.bin"; then
  echo "B: every leaf record byte-identical"; kv both parity_B "byte-identical"; B_OK=1
else
  echo "B: leaf records differ"; kv both parity_B "DIFFERENT"; B_OK=0
fi
if [[ $A_OK == 0 && -z "${ALLOW_ULP:-}" ]]; then warn "Workload A is not byte-exact: it will not be timed (ALLOW_ULP=1 to override)"; fi
[[ $B_OK == 1 ]] || warn "Workload B outputs differ: it will not be timed"

# ── 3. measurement helpers ─────────────────────────────────────────────────
EVENTS="instructions,cycles,branches,branch-misses,L1-dcache-loads,L1-dcache-load-misses,LLC-loads,LLC-load-misses"
[[ $PMU == 1 ]] || EVENTS="task-clock,page-faults,context-switches,cpu-migrations"
kv run pmu "$PMU"
pin() { taskset -c "$CORE" "$@"; }

# perf stat over REPEAT runs; writes "event value" lines (means) to $1
perf_counts() {
  local out="$1"; shift
  perf stat -x, -r "$([[ $PMU == 1 ]] && echo "$REPEAT" || echo 1)" -e "$EVENTS" -o "$out.csv" -- taskset -c "$CORE" "$@" >/dev/null
  awk -F, '$1 ~ /^[0-9.]+$/ { print $3, $1 }' "$out.csv" > "$out"
}

# Hot-loop counts per iteration = (run with N iterations − run with 0) / N.
# This removes process start-up, file reading, loading and the warmup.
measure() {   # engine workload label N argv-with-N argv-with-0
  local eng="$1" wl="$2" n="$3"; shift 3
  local with=("${@:1:$(( $# / 2 ))}") without=("${@:$(( $# / 2 + 1 ))}")
  perf_counts "$RAW/${eng}_${wl}_N" "${with[@]}"
  perf_counts "$RAW/${eng}_${wl}_0" "${without[@]}"
  join <(sort "$RAW/${eng}_${wl}_N") <(sort "$RAW/${eng}_${wl}_0") |
    awk -v n="$n" '{ printf "%s %.3f\n", $1, ($2 - $3) / n }' > "$RAW/${eng}_${wl}_per_iter"
  while read -r ev v; do kv "$eng" "${wl}_${ev}_per_iter" "$v"; done < "$RAW/${eng}_${wl}_per_iter"

  pin "${with[@]}" > "$RAW/${eng}_${wl}_last.txt"
  for k in elements_per_iter checksum hot_allocs hot_alloc_bytes hot_reallocs arena_base_stable overflow \
           payload_bytes payload_ram_bytes payload_reserved_bytes ceiling_verts ceiling_idx ceiling_leaves \
           arena_static_bytes load_ns ttff_ns; do
    v=$(awk -F= -v k="$k" '$1==k{print $2}' "$RAW/${eng}_${wl}_last.txt")
    [[ -n "$v" ]] && kv "$eng" "${wl}_$k" "$v"
  done

  # peak RSS
  /usr/bin/time -f '%M' -o "$RAW/${eng}_${wl}_rss" taskset -c "$CORE" "${with[@]}" >/dev/null
  kv "$eng" "${wl}_peak_rss_kib" "$(tail -1 "$RAW/${eng}_${wl}_rss")"

  # memory syscalls in the hot loop (any growth, remap or new mapping), N vs 0
  if command -v strace >/dev/null; then
    local cN c0
    cN=$(strace -f -e trace=brk,mmap,munmap,mremap -o "$RAW/${eng}_${wl}_strace_N" "${with[@]}" >/dev/null; wc -l < "$RAW/${eng}_${wl}_strace_N")
    c0=$(strace -f -e trace=brk,mmap,munmap,mremap -o "$RAW/${eng}_${wl}_strace_0" "${without[@]}" >/dev/null; wc -l < "$RAW/${eng}_${wl}_strace_0")
    kv "$eng" "${wl}_hot_memory_syscalls" "$(( cN - c0 ))"
  fi

  copies "$eng" "$wl" "${with[@]}" -- "${without[@]}"
}

# memcpy/memmove calls and bytes in the hot loop: N against 0. geo_bench links
# libc's, so a preloaded pair counts them. Rattle's static executable has no such
# routine to call, which its symbol table shows.
copies() {
  local eng="$1" wl="$2"; shift 2
  local with=() without=() side=with a
  for a in "$@"; do if [[ "$a" == "--" ]]; then side=without; continue; fi
    if [[ $side == with ]]; then with+=("$a"); else without+=("$a"); fi; done
  if [[ $eng == rattle ]]; then
    if nm "${with[0]}" | grep -qiE 'mem(cpy|move)'; then kv "$eng" "${wl}_hot_memcpy" "not measured"
    else kv "$eng" "${wl}_hot_memcpy" "no such routine in the executable"; fi
    return
  fi
  local cN c0
  cN=$(LD_PRELOAD="$RAW/count_copies.so" "${with[@]}" 2>&1 >/dev/null | awk '/^copies/{print $2, $3}')
  c0=$(LD_PRELOAD="$RAW/count_copies.so" "${without[@]}" 2>&1 >/dev/null | awk '/^copies/{print $2, $3}')
  kv "$eng" "${wl}_hot_memcpy_calls" "$(( ${cN% *} - ${c0% *} ))"
  kv "$eng" "${wl}_hot_memcpy_bytes" "$(( ${cN#* } - ${c0#* } ))"
}

# Wall time inside the program: REPEAT pinned runs of each engine, taking turns so
# that a slow spell on the host does not land on one of them.
timed() {   # workload args...
  local wl="$1" eng; shift
  for eng in "${ENGINES[@]}"; do kv "$eng" "${wl}_iters" "${@: -1}"; done
  for eng in "${ENGINES[@]}"; do : > "$RAW/${eng}_${wl}_ns"; done
  for _ in $(seq "$REPEAT"); do for eng in "${ENGINES[@]}"; do
    pin "$(bin_of "$eng")" "$@" | awk -F= '$1=="ns_total"{print $2}' >> "$RAW/${eng}_${wl}_ns"
  done; done
  for eng in "${ENGINES[@]}"; do
    sort -n "$RAW/${eng}_${wl}_ns" | awk '{a[NR]=$1} END {print a[int((NR+1)/2)], a[1], a[NR]}' > "$RAW/med"
    read -r med lo hi < "$RAW/med"
    kv "$eng" "${wl}_ns_total_median" "$med"; kv "$eng" "${wl}_ns_total_min" "$lo"; kv "$eng" "${wl}_ns_total_max" "$hi"
  done
}

# Cachegrind: one process per run, so these may overlap; nothing here is a time.
# Caches are modelled on a Zen 2 core: 32 KiB 8-way L1s and one 16 MiB L3 slice.
vg() {   # engine workload tag args...
  local eng="$1" wl="$2" tag="$3" b; shift 3; b="$(bin_of "$eng")"
  local cmd=("$b"); [[ $eng == rattle ]] && cmd=("$RAW/premapped" "$b")
  valgrind --tool=cachegrind --cache-sim=yes --branch-sim=yes --I1=32768,8,64 --D1=32768,8,64 --LL=16777216,16,64 \
    --cachegrind-out-file="$RAW/cg_${eng}_${wl}_$tag" "${cmd[@]}" "$@" > "$RAW/vg_${eng}_${wl}_$tag.txt" 2> "$RAW/vg_${eng}_${wl}_$tag.err"
}
vg_collect() {   # engine workload N
  local f
  for f in N 0; do awk '/^events:/{split($0,e," ")} /^summary:/{split($0,v," "); for(i=2;i in v;i++) print e[i], v[i]}' "$RAW/cg_$1_$2_$f" | sort > "$RAW/cgs_$1_$2_$f"; done
  join "$RAW/cgs_$1_$2_N" "$RAW/cgs_$1_$2_0" | while read -r ev a b; do kv "$1" "${2}_vg_$ev" "$(awk -v a="$a" -v b="$b" -v n="$3" 'BEGIN{printf "%.1f", (a-b)/n}')"; done
}

# time-to-first-frame, outside view: a whole process that loads and builds ONE
# frame (N = 0, no warmup), wall clock, mean of 20 pinned runs
ttff_process() {
  local eng="$1" wl="$2"; shift 2
  perf stat -r 20 -x, -e task-clock -o "$RAW/${eng}_${wl}_ttff.csv" -- taskset -c "$CORE" "$@" >/dev/null
  kv "$eng" "${wl}_process_wall_ms_N0" "$(awk -F, '/task-clock/{print $1}' "$RAW/${eng}_${wl}_ttff.csv")"
}

# ── 4. measure ─────────────────────────────────────────────────────────────
gcc -O2 -fno-builtin -shared -fPIC -o "$RAW/count_copies.so" "$HERE/parity/count_copies.c"
gcc -O2 -o "$RAW/premapped" "$HERE/parity/premapped.c"
WLS=()
if [[ $A_OK == 1 || -n "${ALLOW_ULP:-}" ]]; then
  for fx in "${A_FIXTURES[@]}"; do
    f="$HERE/fixtures/$fx.geo"; WLS+=("A_$fx")
    say "Workload A/$fx"
    for eng in "${ENGINES[@]}"; do
      bin="$(bin_of "$eng")"
      measure "$eng" "A_$fx" "$A_ITERS" \
        "$bin" a-time "$f" "$A_FRAMES" "$A_WARMUP" "$A_ITERS" \
        "$bin" a-time "$f" "$A_FRAMES" "$A_WARMUP" 0
      ttff_process "$eng" "A_$fx" "$bin" a-time "$f" 1 0 0
    done
    timed "A_$fx" a-time "$f" "$A_FRAMES" "$A_WARMUP" "$A_ITERS"
  done
fi
if [[ $B_OK == 1 ]]; then
  say "Workload B"; WLS+=(B)
  for eng in "${ENGINES[@]}"; do
    bin="$(bin_of "$eng")"
    measure "$eng" B "$B_ITERS" \
      "$bin" b-time "$B_FIXTURE" "$B_WARMUP" "$B_ITERS" \
      "$bin" b-time "$B_FIXTURE" "$B_WARMUP" 0
    ttff_process "$eng" B "$bin" b-time "$B_FIXTURE" 0 0
  done
  timed B b-time "$B_FIXTURE" "$B_WARMUP" "$B_ITERS"
fi
say "cachegrind"
for wl in "${WLS[@]}"; do for eng in "${ENGINES[@]}"; do for tag in N 0; do
  while (( $(jobs -rp | wc -l) >= VG_JOBS )); do wait -n; done
  if [[ $wl == B ]]; then vg "$eng" B $tag b-time "$B_FIXTURE" 0 "$([[ $tag == N ]] && echo "$VG_B_ITERS" || echo 0)" &
  else vg "$eng" "$wl" $tag a-time "$HERE/fixtures/${wl#A_}.geo" "$A_FRAMES" 0 "$([[ $tag == N ]] && echo "$VG_A_ITERS" || echo 0)" & fi
done; done; done
wait
for wl in "${WLS[@]}"; do for eng in "${ENGINES[@]}"; do
  vg_collect "$eng" "$wl" "$([[ $wl == B ]] && echo "$VG_B_ITERS" || echo "$VG_A_ITERS")"
done; done

# the two engines must agree on the timed runs' checksums too (DCE canary)
for wl in $(awk -F'\t' '$2 ~ /_checksum$/ {sub(/_checksum$/, "", $2); print $2}' "$OUT/summary.tsv" | sort -u); do
  g=$(awk -F'\t' -v k="${wl}_checksum" '$1=="geo" && $2==k {print $3}' "$OUT/summary.tsv")
  r=$(awk -F'\t' -v k="${wl}_checksum" '$1=="rattle" && $2==k {print $3}' "$OUT/summary.tsv")
  g3=$(awk -F'\t' -v k="${wl}_checksum" '$1=="geo_v3" && $2==k {print $3}' "$OUT/summary.tsv")
  [[ "$g" == "$r" && "$g" == "$g3" ]] && kv both "${wl}_timed_checksums_match" yes || kv both "${wl}_timed_checksums_match" "NO ($g vs $r)"
done

say "summary"
python3 "$HERE/summarize.py" "$OUT/summary.tsv" "$OUT/machine.txt" > "$OUT/RESULTS.generated.md"
echo "raw:     $OUT/summary.tsv"
echo "table:   $OUT/RESULTS.generated.md"
