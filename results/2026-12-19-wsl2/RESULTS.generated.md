### Machine

```
date: 2026-12-19T05:47:12-05:00
kernel: 6.18.58.1-microsoft-standard-WSL2
cpu: AMD Ryzen 7 3700X 8-Core Processor
pinned core: 2
governor: unknown
no_turbo: n/a
perf_event_paranoid: 2
rustc: rustc 1.100.1 (20ddd0171 2026-11-25)
rattle commit: 3237c1496
fixtures:
931c88e6e7f25f600ea4c89bfa9dcf31ba7587afea5c2c491a52fffe845686e2  character.geo
5021e6a0e3aacdaf14d3efade85d0b0a4f8cfc1b9f7aae63bc5a01bf3f893e62  boots.geo
0a3104b2a4a804c335886c996d84de61a69ecec8761a5e740012dde9d4ca6733  leaves.geo
cc025cf331f7a4f8806a263d615b18b66634439246455bc30b43327b41163928  stream.geoq
```

### Build and verification

| Metric | .geo (x86-64-v3) | .geo (baseline x86-64) | Rattle (proved, x86-64-v3) | Rattle / .geo v3 |
|---|---:|---:|---:|---:|
| Cold compile | 5,648 ms | 3,295 ms | 364,634 ms |  |
| Compile after a one-line edit (Rattle: with proofs) | — | 4,757 ms | 7,351 ms |  |
| The same, Rattle without proofs | — | — | 1,281 ms |  |
| Executable size | 2,595,304 B | 2,618,032 B | 302,080 B |  |

Cold Rattle compile: bazel clean: outputs rebuilt.

### Parity

- `A_boots`: 113/10000 frames differ; over those: bytes_identical=0 max_abs=7.68796e-22 max_ulp=936424813 mismatched_floats=1885 mismatched_ints=0
- `A_boots_same_libm`: 0 of 10000 frames differ
- `A_character`: 113/10000 frames differ; over those: bytes_identical=0 max_abs=7.68796e-22 max_ulp=936424813 mismatched_floats=1885 mismatched_ints=0
- `A_character_same_libm`: 0 of 10000 frames differ
- `A_leaves`: 113/10000 frames differ; over those: bytes_identical=0 max_abs=7.68796e-22 max_ulp=936424813 mismatched_floats=1885 mismatched_ints=0
- `A_leaves_same_libm`: 0 of 10000 frames differ
- `B`: byte-identical

### Workload A / boots

One iteration is one frame. Counts are (N − 0) / N, so start-up, loading and warmup cancel.

| Metric | .geo (x86-64-v3) | .geo (baseline x86-64) | Rattle (proved, x86-64-v3) | Rattle / .geo v3 |
|---|---:|---:|---:|---:|
| **Time / frame**, median (µs) | 152.83 | 161.46 | 155.77 | 1.02× |
| Range over the runs (µs) | 151.59–153.93 | 160.57–165.88 | 154.90–158.21 | |
| **Instructions / frame** (cachegrind, exact) | 1,132,280 | 1,243,244 | 1,404,023 | 1.24× |
| Branches / frame | 104,227 | 103,818 | 142,915 | 1.37× |
| Branch misses (simulated) | 7,678 | 7,770 | 3,100 | 0.40× |
| Data reads + writes | 377,849 | 392,188 | 566,537 | 1.50× |
| L1d misses (simulated) | 4,456 | 4,462 | 4,436 | 1.00× |
| Last-level misses (simulated) | 0.0 | 0.0 | 0.0 |  |
| Payload on disk (B) | 1840 | 1840 | 1840 | |
| Payload held in RAM (buffer reserved) (B) | 1840 (1048576) | 1840 (1048576) | 1840 (1048576) | |
| Declared ceiling (vertices) | 5043 | 5043 | 5043 | |
| Static arena | 15,745,024 B | 15,745,024 B | 15,745,024 B |  |
| Peak RSS | 3,052 KiB | 3,060 KiB | 1,724 KiB | 0.56× |
| Heap allocations in the hot loop | 0 | 0 | NA | |
| brk/mmap/munmap/mremap in the hot loop | 0 | 0 | 0 | |
| memcpy/memmove calls (bytes) in the hot loop | -4 (-656) | -4 (-655) | no such routine in the executable | |
| Arena base unchanged | yes | yes | yes | |
| Arena overflows refused | 0 | 0 | 0 | |
| Load + validate (µs) | 11.2 | 7.8 | 0.8 | 0.07× |
| Time to first frame, in process (µs) | 331.3 | 322.2 | 370.2 | 1.12× |
| Whole process, load + 1 frame (ms CPU) | 1.88 | 1.97 | 1.48 | 0.79× |
| Timed checksums agree | yes | | | |

### Workload A / character

One iteration is one frame. Counts are (N − 0) / N, so start-up, loading and warmup cancel.

| Metric | .geo (x86-64-v3) | .geo (baseline x86-64) | Rattle (proved, x86-64-v3) | Rattle / .geo v3 |
|---|---:|---:|---:|---:|
| **Time / frame**, median (µs) | 171.51 | 179.97 | 170.81 | 1.00× |
| Range over the runs (µs) | 169.15–172.94 | 179.09–184.25 | 169.79–172.00 | |
| **Instructions / frame** (cachegrind, exact) | 1,286,616 | 1,397,498 | 1,557,282 | 1.21× |
| Branches / frame | 119,449 | 118,998 | 161,159 | 1.35× |
| Branch misses (simulated) | 8,703 | 8,803 | 3,102 | 0.36× |
| Data reads + writes | 430,709 | 441,190 | 638,038 | 1.48× |
| L1d misses (simulated) | 5,089 | 5,088 | 5,070 | 1.00× |
| Last-level misses (simulated) | 0.0 | 0.0 | 0.0 |  |
| Payload on disk (B) | 2320 | 2320 | 2320 | |
| Payload held in RAM (buffer reserved) (B) | 2320 (1048576) | 2320 (1048576) | 2320 (1048576) | |
| Declared ceiling (vertices) | 5787 | 5787 | 5787 | |
| Static arena | 15,745,024 B | 15,745,024 B | 15,745,024 B |  |
| Peak RSS | 2,820 KiB | 2,992 KiB | 1,724 KiB | 0.61× |
| Heap allocations in the hot loop | 0 | 0 | NA | |
| brk/mmap/munmap/mremap in the hot loop | 0 | 0 | 0 | |
| memcpy/memmove calls (bytes) in the hot loop | -4 (-652) | 1 (22) | no such routine in the executable | |
| Arena base unchanged | yes | yes | yes | |
| Arena overflows refused | 0 | 0 | 0 | |
| Load + validate (µs) | 10.3 | 9.9 | 0.9 | 0.08× |
| Time to first frame, in process (µs) | 413.1 | 461.8 | 399.2 | 0.97× |
| Whole process, load + 1 frame (ms CPU) | 2.10 | 2.17 | 1.58 | 0.75× |
| Timed checksums agree | yes | | | |

### Workload A / leaves

One iteration is one frame. Counts are (N − 0) / N, so start-up, loading and warmup cancel.

| Metric | .geo (x86-64-v3) | .geo (baseline x86-64) | Rattle (proved, x86-64-v3) | Rattle / .geo v3 |
|---|---:|---:|---:|---:|
| **Time / frame**, median (µs) | 279.02 | 292.37 | 287.25 | 1.03× |
| Range over the runs (µs) | 277.57–283.91 | 289.26–294.79 | 286.30–291.11 | |
| **Instructions / frame** (cachegrind, exact) | 2,121,991 | 2,304,486 | 2,670,168 | 1.26× |
| Branches / frame | 197,645 | 196,877 | 274,230 | 1.39× |
| Branch misses (simulated) | 13,219 | 13,357 | 4,690 | 0.35× |
| Data reads + writes | 713,116 | 730,008 | 1,088,314 | 1.53× |
| L1d misses (simulated) | 8,708 | 8,720 | 8,612 | 0.99× |
| Last-level misses (simulated) | 0.0 | 0.0 | 0.0 |  |
| Payload on disk (B) | 3760 | 3760 | 3760 | |
| Payload held in RAM (buffer reserved) (B) | 3760 (1048576) | 3760 (1048576) | 3760 (1048576) | |
| Declared ceiling (vertices) | 9744 | 9744 | 9744 | |
| Static arena | 15,745,024 B | 15,745,024 B | 15,745,024 B |  |
| Peak RSS | 3,044 KiB | 3,080 KiB | 1,724 KiB | 0.57× |
| Heap allocations in the hot loop | 0 | 0 | NA | |
| brk/mmap/munmap/mremap in the hot loop | 0 | 0 | 0 | |
| memcpy/memmove calls (bytes) in the hot loop | -4 (-653) | -4 (-653) | no such routine in the executable | |
| Arena base unchanged | yes | yes | yes | |
| Arena overflows refused | 0 | 0 | 0 | |
| Load + validate (µs) | 4.8 | 7.6 | 0.9 | 0.18× |
| Time to first frame, in process (µs) | 589.9 | 604.1 | 600.2 | 1.02× |
| Whole process, load + 1 frame (ms CPU) | 2.35 | 2.65 | 2.09 | 0.89× |
| Timed checksums agree | yes | | | |

### Workload B

One iteration is one pass (285,344 leaves). Counts are (N − 0) / N, so start-up, loading and warmup cancel.

| Metric | .geo (x86-64-v3) | .geo (baseline x86-64) | Rattle (proved, x86-64-v3) | Rattle / .geo v3 |
|---|---:|---:|---:|---:|
| **Time / pass**, median (µs) | 2,232.33 | 2,296.91 | 2,348.90 | 1.05× |
| Range over the runs (µs) | 2,225.96–2,303.05 | 2,283.48–2,337.86 | 2,342.31–2,403.04 | |
| **Instructions / pass** (cachegrind, exact) | 18,140,362 | 18,497,188 | 17,334,093 | 0.96× |
| Instructions / leaf | 63.57 | 64.82 | 60.75 | 0.96× |
| Time / leaf (ns) | 7.82 | 8.05 | 8.23 | 1.05× |
| Branches / pass | 1,572,279 | 1,572,279 | 765,710 | 0.49× |
| Branch misses (simulated) | 237,638 | 237,636 | 237,877 | 1.00× |
| Data reads + writes | 2,917,944 | 3,132,038 | 2,665,323 | 0.91× |
| L1d misses (simulated) | 56,595 | 56,591 | 56,587 | 1.00× |
| Last-level misses (simulated) | 0.0 | 0.0 | 0.0 |  |
| Payload on disk (B) | 80515 | 80515 | 80515 | |
| Payload held in RAM (buffer reserved) (B) | 80515 (80515) | 80515 (80515) | 80515 (80515) | |
| Declared ceiling (leaves) | 285344 | 285344 | 285344 | |
| Static arena | 16,777,216 B | 16,777,216 B | 16,777,216 B |  |
| Peak RSS | 5,192 KiB | 5,260 KiB | 3,220 KiB | 0.62× |
| Heap allocations in the hot loop | 0 | 0 | NA | |
| brk/mmap/munmap/mremap in the hot loop | 0 | 0 | 0 | |
| memcpy/memmove calls (bytes) in the hot loop | -4 (-652) | -4 (-652) | no such routine in the executable | |
| Arena base unchanged | yes | yes | yes | |
| Arena overflows refused | 0 | 0 | 0 | |
| Load + validate (µs) | 147.1 | 173.9 | 265.1 | 1.80× |
| Time to first pass, in process (µs) | 3,719.7 | 3,879.5 | 3,948.2 | 1.06× |
| Whole process, load + 1 pass (ms CPU) | 7.85 | 7.89 | 7.07 | 0.90× |
| Timed checksums agree | yes | | | |

