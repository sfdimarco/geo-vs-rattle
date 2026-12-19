# RESULTS: .geo vs Rattle

**Measured 2026-12-19** on a Ryzen 7 3700X under WSL2 (Ubuntu 24.04), Rattle
commit 3237c1496, rustc 1.100.1. Every number here was measured. The full tables
are in
[results/2026-12-19-wsl2/](results/2026-12-19-wsl2/RESULTS.generated.md).

**In short:** the speed is close to a tie. Rattle is level to 3 % slower on the
rig (A) and 5 % slower on the quadtree stream (B). In B, proofs replace every
bounds check in the decoder: half the branches and 4 % fewer instructions, but no
gain in time. B's outputs are byte-identical. A's are not, on 1.1 % of frames, and
libm rounding is the only cause.

## Side by side

`.geo` is compiled for x86-64-v3, the target that Rattle always uses. The
generated tables also have `.geo` at rustc's default target, 3 to 6 % slower.

| Metric | Workload | .geo (native Rust) | Rattle (proved, O3) | Rattle / .geo |
|---|---|---:|---:|---:|
| **Time / iteration** (median of 5) | A · character | 171.5 µs | 170.8 µs | 1.00× |
| | A · boots | 152.8 µs | 155.8 µs | 1.02× |
| | A · leaves | 279.0 µs | 287.3 µs | 1.03× |
| | B · 285,344 leaves | 2,232 µs | 2,349 µs | 1.05× |
| **Instructions / iteration** (exact) | A · character | 1,286,616 | 1,557,282 | 1.21× |
| | A · boots | 1,132,280 | 1,404,023 | 1.24× |
| | A · leaves | 2,121,991 | 2,670,168 | 1.26× |
| | B | 18,140,362 | 17,334,093 | 0.96× |
| **Instructions / leaf** | B | 63.57 | 60.75 | 0.96× |
| **Branches / iteration** | A · character | 119,449 | 161,159 | 1.35× |
| | B | 1,572,279 | 765,710 | **0.49×** |
| **Branch misses** (simulated) | A · character | 8,703 | 3,102 | 0.36× |
| | B | 237,638 | 237,877 | 1.00× |
| **L1d misses** (simulated) | A · character | 5,089 | 5,070 | 1.00× |
| | B | 56,595 | 56,587 | 1.00× |
| **Last-level misses** (simulated) | A / B | 0 / 0 | 0 / 0 | |
| **Payload** (same files) | A | 2,320 / 1,840 / 3,760 B | same | |
| | B | 80,515 B | same | |
| **Static arena** | A / B | 15,745,024 / 16,777,216 B | same | |
| **Peak RSS** | A · character | 2,820 KiB | 1,724 KiB | 0.61× |
| | B | 5,192 KiB | 3,220 KiB | 0.62× |
| **Heap allocations in the hot loop** | A / B | 0 / 0 (counted) | not counted | |
| **Memory syscalls in the hot loop** | A / B | 0 / 0 | 0 / 0 | |
| **memcpy/memmove in the hot loop** | A / B | 0 / 0 (see limit 7) | no such routine in the executable | |
| **Arena moved or overflowed** | A / B | no | no | |
| **Time to first frame** (in process, one sample) | A · character | 413 µs | 399 µs | |
| | B | 3,720 µs | 3,948 µs | |
| **Cold compile** | | 5.6 s | 365 s, proving `std` and the crate | |
| **Compile after a one-line edit** | | 4.8 s (default target) | 7.4 s with proofs, 1.3 s without | |
| **Executable** | | 2.6 MB (with debug info) | 0.3 MB | |

Cycles, IPC and real cache and branch-miss rates are **not measured**: this VM has
no hardware counters.

## Parity

- **B: byte-identical**, all 285,344 leaf records.
- **A: not byte-identical on glibc.** 113 of 10,000 frames differ, the same 113 on
  all three rigs, which share those parts. 1,885 floats differ over those frames.
  The largest gap is 7.7e-22, on values that should be zero. (The raw ULP count is
  huge, which says little that close to zero.) No index or group differs.
- **libm is the only cause.** `parity/libm_only.sh` runs the same geo_bench
  executable, unmodified, on Rattle's own `sin`, `cos`, `asin` and `pow`. Then **0
  of 10,000 frames differ, on all three rigs.** glibc and Rattle disagree on about
  0.2 % of the distinct calls that these rigs make, mostly in `asin`.
- So A fails the strict rule "byte-identical before timing", and was timed under
  the explicit override `ALLOW_ULP=1`. The timed `.geo` runs used its normal glibc.

## What is proved

`bazel build //:rattle_bench` exits 0, and that executable is the one measured.

- **Workload B, plain Rattle.** `load` checks the stream once and returns a `Stream`
  that carries the proof `IsShaped`. From that, `decode` is proved to stay inside
  its slices, to overflow nothing, to finish, and to return the declared number of
  leaves. Its loop has no run-time check.
- **Not proved:** that each leaf record holds the *right* code and coordinates. The
  byte comparison with the Rust decoder covers that, for this stream only.
- **Workload A, the Rust dialect.** It is proved free of undefined behaviour, but it
  may panic and its indexing is checked at run time.
- **The proof catches bugs.** Without `load`'s child-count check, `loop-level-preserved`
  stays open. With one record written 8 bytes late, `put_leaf`'s bound stays open.
  Both builds are refused.

## Reading the numbers

- **B: fewer checks, no speed-up.** The bounds checks that `.geo` keeps are almost
  never mispredicted (both sides miss about 237,700 branches a pass), so dropping
  them saves little. Why Rattle is still 5 % slower is not established: that needs
  real cycle counters.
- **A: more instructions, about the same time.** Both sides check indices here. The
  counts include two different math libraries, so the 21 to 26 % gap is not the
  compiler's alone.
- **Memory.** The arenas are the same size, so the smaller RSS comes from outside
  them. It was not broken down further.

## Method

- **Same input, same algorithm.** Both engines read the same files. A's Rattle VM is
  a line-for-line port of geokernel; compiled as Rust, it matches geokernel on all
  10,000 frames of each rig. B's two decoders share their loop structure.
- **Time** is the median of 5 runs of 10,000 iterations, pinned to one core, with the
  engines taking turns.
- **Counts** come from cachegrind, as (N − 0) / N, so start-up and loading cancel out.
  Instruction counts are exact. Cache and branch misses are simulated (32 KiB L1, 16
  MiB L3), not read from the CPU.
- **No dead-code elimination.** Inputs come from files and argv, `t` goes through
  `black_box`, and the engines' timed checksums agree.
- **`.geo` runs as native Rust,** not in its production WASM host, so no WASM or JS
  overhead is included.

## Trade-offs & Limits

**The machine**

1. **WSL2, not bare metal.** There are no hardware counters, and the CPU governor and
   boost can't be controlled. Runs of one engine spread by 1 to 4 %, so treat gaps
   under about 3 % as a tie.

**Rattle (research preview)**

2. **x86-64 Linux only, built from source.** The bootstrap took about 4.5 h here.
3. **Only Workload B has its bounds checks proved away.** Plain Rattle wants a no-NaN
   proof for every float operation, and geo_build has hundreds. A's byte reads
   could be moved into plain Rattle; that is not done.
4. **No `static mut`.** geokernel's arenas are statics; the port allocates the same
   sizes once, before loading.
5. **Different libm, different bits.** Anything that compares float output across
   engines or platforms needs a shared libm or a tolerance. `.geo` has this issue
   with itself: Windows and Linux builds differ on 87 of 10,000 `leaves` frames.
6. **Heap calls are counted on the `.geo` side only.** For both engines, the hot loop
   makes no brk, mmap, munmap or mremap call.
7. **memcpy.** The `.geo` count for a whole run of 10,000 iterations differs from that
   of 0 iterations by −4 to +1 calls, so the loop makes none. The rest is the
   printing of the results. Copies inlined by a compiler are invisible to this.
8. **Compile times are not like for like.** The Rattle build also checks proofs. Each
   figure is a single sample, as are the load and first-frame times.

**Coverage**

9. **Every primitive and every profile is covered.** `fixtures/leaves.geo`
   (3,760 B, 9,744-vertex ceiling) is built by `fixtures/make_leaves.mjs`
   from the boots cast with geo-runtime's own compiler. It adds the pinch,
   pear, sack and tube solids, three leaves (hosted on the ball body, hosted
   on the sack, and unhosted), and a limb whose hand is a sack. That puts
   `powf` in play twice: the sack loft and the sack hand. Its poses lerp `w`
   on a leaf and on the tail, and switch a leaf `off` for 2,799 of 10,000
   frames. The libm calls in play are now sin, cos, asin, sqrt and powf.
10. **Workload B's format is level-order.** It was changed from depth-first
    during the build, for both engines, because level order makes the bound a
    running popcount that Rattle can prove (no stack, no simulation argument).
    It is still a fixed 4-bit stride, still Z-ordered, and still bounded depth.

**.geo side**

11. geokernel is vendored unedited (hashes in
    `geo_bench/geokernel/VENDORED.sha256`). Its production path is WASM behind a
    zero-copy `Float32Array` view. That view is not part of this measurement, but the
    property it relies on is: the arena never moves.

## Reproduce

See [README.md](README.md). With Rattle bootstrapped:
`ALLOW_NO_PMU=1 ALLOW_ULP=1 ./run_bench.sh` (about 30 minutes).
