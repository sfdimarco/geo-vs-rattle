#!/usr/bin/env python3
"""summary.tsv (engine, key, value) -> the side-by-side tables for RESULTS.md.

Usage: summarize.py out/summary.tsv out/machine.txt
"""
import sys
from collections import defaultdict

tsv, machine = sys.argv[1], sys.argv[2]
d = defaultdict(dict)
for line in open(tsv, encoding="utf-8"):
    parts = line.rstrip("\n").split("\t")
    if len(parts) == 3:
        d[parts[0]][parts[1]] = parts[2]

def num(eng, key):
    try:
        return float(d[eng][key])
    except (KeyError, ValueError):
        return None

def fmt(x, digits=1):
    if x is None:
        return "—"
    if abs(x) >= 1e6:
        return f"{x:,.0f}"
    return f"{x:,.{digits}f}"

def raw(eng, key):
    return d[eng].get(key, "—")

E = ("geo_v3", "geo", "rattle")
HEAD = "| .geo (x86-64-v3) | .geo (baseline x86-64) | Rattle (proved, x86-64-v3) | Rattle / .geo v3 |"
pmu = d["run"].get("pmu") == "1"
out = ["### Machine\n", "```\n" + open(machine, encoding="utf-8").read().strip() + "\n```\n"]

def table(rows):
    out.append("| Metric " + HEAD)
    out.append("|---|---:|---:|---:|---:|")
    out.extend(rows)
    out.append("")

def cells(label, vals, digits=1, unit="", ratio=True):
    g, r = vals[0], vals[2]
    q = f"{r / g:.2f}×" if ratio and g and r is not None else ""
    return f"| {label} | " + " | ".join("—" if v is None else fmt(v, digits) + unit for v in vals) + f" | {q} |"

def texts(label, vals):
    return f"| {label} | " + " | ".join(vals) + " | |"

out.append("### Build and verification\n")
table([
    cells("Cold compile", [num(e, "compile_cold_ms") for e in E], 0, " ms", False),
    cells("Compile after a one-line edit (Rattle: with proofs)", [num(e, "compile_incremental_ms") for e in E], 0, " ms", False),
    cells("The same, Rattle without proofs", [None, None, num("rattle", "compile_incremental_unproved_ms")], 0, " ms", False),
    cells("Executable size", [num(e, "binary_bytes") for e in E], 0, " B", False),
])
out.append(f"Cold Rattle compile: {raw('rattle', 'compile_cold_scope')}.\n")
out.append("### Parity\n")
for k, v in sorted(d["both"].items()):
    if k.startswith("parity"):
        out.append(f"- `{k[7:]}`: {v}")
out.append("")

for wl in sorted({k[: -len("_ns_total_median")] for e in E for k in d[e] if k.endswith("_ns_total_median")}):
    a = wl.startswith("A")
    unit, elem, elems = ("frame", "vertex", "vertices") if a else ("pass", "leaf", "leaves")
    N = lambda key: [num(e, f"{wl}_{key}") for e in E]
    T = lambda key: [raw(e, f"{wl}_{key}") for e in E]
    el = num("rattle", f"{wl}_elements_per_iter")
    iters = 10000
    for e in E:  # the iteration count the runs were made with
        iters = num(e, f"{wl}_iters") or iters
    out.append(f"### Workload {wl.replace('_', ' / ', 1)}\n")
    out.append(f"One iteration is one {unit}" + (f" ({fmt(el, 0)} {elems})" if not a else "") +
               ". Counts are (N − 0) / N, so start-up, loading and warmup cancel.\n")
    div = lambda vals, by: [None if v is None or not by else v / by for v in vals]
    rows = [cells(f"**Time / {unit}**, median (µs)", div(N("ns_total_median"), iters * 1000), 2),
            texts("Range over the runs (µs)", [f"{fmt(lo / iters / 1000, 2)}–{fmt(hi / iters / 1000, 2)}" if lo else "—"
                                               for lo, hi in zip(N("ns_total_min"), N("ns_total_max"))]),
            cells(f"**Instructions / {unit}** (cachegrind, exact)", N("vg_Ir"), 0)]
    if not a:
        rows += [cells("Instructions / leaf", div(N("vg_Ir"), el), 2), cells("Time / leaf (ns)", div(N("ns_total_median"), iters * el), 2)]
    rows += [cells(f"Branches / {unit}", [None if x is None else x + y for x, y in zip(N("vg_Bc"), N("vg_Bi"))], 0),
             cells("Branch misses (simulated)", [None if x is None else x + y for x, y in zip(N("vg_Bcm"), N("vg_Bim"))], 0),
             cells("Data reads + writes", [None if x is None else x + y for x, y in zip(N("vg_Dr"), N("vg_Dw"))], 0),
             cells("L1d misses (simulated)", [None if x is None else x + y for x, y in zip(N("vg_D1mr"), N("vg_D1mw"))], 0),
             cells("Last-level misses (simulated)", [None if x is None else x + y for x, y in zip(N("vg_DLmr"), N("vg_DLmw"))], 1)]
    if pmu:
        rows += [cells(f"PMU: {ev} / {unit}", N(f"{ev}_per_iter"), 0) for ev in
                 ("instructions", "cycles", "branches", "branch-misses", "L1-dcache-loads", "L1-dcache-load-misses", "LLC-loads", "LLC-load-misses")]
    rows += [texts("Payload on disk (B)", T("payload_bytes")),
             texts("Payload held in RAM (buffer reserved) (B)", [f"{x} ({y})" for x, y in zip(T("payload_ram_bytes"), T("payload_reserved_bytes"))]),
             texts(f"Declared ceiling ({elems})", T("ceiling_verts" if a else "ceiling_leaves")),
             cells("Static arena", N("arena_static_bytes"), 0, " B", False),
             cells("Peak RSS", N("peak_rss_kib"), 0, " KiB"),
             texts("Heap allocations in the hot loop", T("hot_allocs")),
             texts("brk/mmap/munmap/mremap in the hot loop", T("hot_memory_syscalls")),
             texts("memcpy/memmove calls (bytes) in the hot loop",
                   [d[e].get(f"{wl}_hot_memcpy") or f"{raw(e, wl + '_hot_memcpy_calls')} ({raw(e, wl + '_hot_memcpy_bytes')})" for e in E]),
             texts("Arena base unchanged", ["yes" if v == "1" else v for v in T("arena_base_stable")]),
             texts("Arena overflows refused", T("overflow")),
             cells("Load + validate (µs)", div(N("load_ns"), 1000), 1),
             cells(f"Time to first {unit}, in process (µs)", div(N("ttff_ns"), 1000), 1),
             cells("Whole process, load + 1 " + unit + " (ms CPU)", N("process_wall_ms_N0"), 2),
             f"| Timed checksums agree | {d['both'].get(wl + '_timed_checksums_match', '—')} | | | |"]
    table(rows)

sys.stdout.reconfigure(encoding="utf-8")
print("\n".join(out))
