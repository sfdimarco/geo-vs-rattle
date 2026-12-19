# .geo vs Rattle

A head-to-head benchmark of two spatial-stream workloads, each written twice: once in
Rust and once in [Rattle](https://github.com/anthropics/rattle), a Rust-like language
whose compiler checks proofs.

- **A** builds animated character rigs with the unedited
  [`.geo` runtime kernel](https://github.com/sfdimarco/geo-runtime), against a Rattle port of it.
- **B** decodes a 4-bit Z-order quadtree stream. The format and both decoders were
  written for this benchmark; B does not use the kernel.

**Result: a speed tie, or `.geo` slightly ahead.** Rattle used about 40 % less peak
memory, and its quadtree decoder is proved never to read or write out of bounds, with
no run-time checks in the loop.

| | `.geo` (Rust) | Rattle | Rattle / `.geo` |
|---|---:|---:|---:|
| **A** · character rig, per frame | 171.5 µs | 170.8 µs | 1.00× |
| **A** · boots rig, per frame | 152.8 µs | 155.8 µs | 1.02× |
| **A** · leaves rig, per frame | 279.0 µs | 287.3 µs | 1.03× |
| **B** · quadtree stream, 285,344 leaves | 2,232 µs | 2,349 µs | 1.05× |
| Branches, B (exact count) | 1,572,279 | 765,710 | 0.49× |
| Peak memory, A character / B | 2,820 / 5,192 KiB | 1,724 / 3,220 KiB | 0.61× / 0.62× |
| Bounds checks in B's decode loop | at run time | none: proved before it runs | |

Median of 5 runs of 10,000 iterations on one pinned core of a Ryzen 7 3700X, 2026-12-19.
Both sides target x86-64-v3. Full numbers, method and proofs: [RESULTS.md](RESULTS.md).

## Limits

- **WSL2, not bare metal.** Treat gaps under about 3 % as a tie. There were no hardware
  counters: instruction and branch counts come from Cachegrind and are exact, but cache
  and branch *misses* are simulated, and cycles were not measured.
- **Native code, not WASM.** The `.geo` kernel ships as WASM. Here it runs as native
  Rust, so this says nothing about browser speed.
- **Workload A is not byte-identical.** 113 of 10,000 frames differ, by at most 7.7e-22.
  The cause is rounding in the math library: with Rattle's `sin`, `cos`, `asin` and
  `pow` swapped into the same `.geo` program, 0 frames differ. A was timed with that gap
  accepted. Workload B is byte-identical.
- **The bounds proof covers B only.** A checks its indexes at run time in both
  languages. B's proof covers memory safety, overflow, termination and the leaf count.
  It does not prove that each leaf's contents are right; the byte comparison covers
  that, for this one stream.
- **Why B is 5 % slower in Rattle is not known.** Removing the checks halved the
  branches but did not save time.
- **No compression claim.** Both sides read the same files.

## Run it again

You need x86-64 Linux with AVX2 (WSL2 works), and 32 GiB of RAM to build Rattle. On Ubuntu 24.04:

```sh
sudo apt-get install build-essential git curl time strace python3 util-linux valgrind linux-tools-generic
```

Also install [rustup](https://rustup.rs), and [Bazelisk](https://github.com/bazelbuild/bazelisk)
as `bazel`. Then build Rattle once, which took about 4.5 hours on 8 cores:

```sh
./setup_rattle.sh
```

Run the benchmark (about 30 minutes):

```sh
ALLOW_NO_PMU=1 ALLOW_ULP=1 ./run_bench.sh
```

The tables land in `out/RESULTS.generated.md`. `ALLOW_ULP=1` times Workload A in spite of
the rounding gap above. `ALLOW_NO_PMU=1` lets it run without hardware counters; leave it
out on bare metal. On WSL2, keep the terminal open: closing the last session stops the
job. If Ubuntu's `perf` rejects the WSL kernel, put the binary from
`/usr/lib/linux-tools/*-generic/perf` first on your `PATH`. Other knobs are at the top of
[run_bench.sh](run_bench.sh).

Outputs are compared before anything is timed, and the Rattle program that is timed is the
one whose proofs checked.

## What is here

| Path | What |
|---|---|
| `run_bench.sh`, `summarize.py` | build, compare outputs, measure, make the tables |
| `setup_rattle.sh` | fetch and build Rattle at the measured commit |
| `fixtures/` | the inputs: three test rigs and one quadtree stream |
| `geo_bench/` | the `.geo` side; `geokernel/` is an unedited copy from geo-runtime |
| `rattle_bench/` | the Rattle side: `src/geoq.rt` (B, with contracts), `src/vm.rs` (A), `specs/`, `proofs/` |
| `parity/` | is the math library the only difference? Plus counting helpers |
| `results/2026-12-19-wsl2/` | the measured run behind this page |

## License

Not chosen yet. `geo_bench/geokernel/` keeps the MIT license it already has in geo-runtime.
