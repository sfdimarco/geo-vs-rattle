// ═══════════════════════════════════════════════════════════════════════════
// geo_bench — the .geo side of the .geo vs Rattle head-to-head.
//
//   geo_bench gen-b   <out.geoq> <depth> <seed> <keep‰>     deterministic stream
//   geo_bench a-verify <in.geo>  <frames> <hashes.txt> <dump.bin> [f,f,..]   frames to dump
//   geo_bench a-time   <in.geo>  <frames> <warmup> <iters>
//   geo_bench b-verify <in.geoq> <leaves.bin>
//   geo_bench b-time   <in.geoq> <warmup> <iters>
//   geo_bench ulp      <dumpA.bin> <dumpB.bin>               parity diagnostics
//
// Workload A runs the vendored geokernel UNEDITED: geo_load + geo_build(t) over
// its static arena. Frame f is evaluated at t = (f / 1000) seconds, computed in
// f64 and rounded once to f32, so both engines see the same 32-bit t.
//
// Every timed mode prints `key=value` lines; run_bench.sh greps them, and
// rattle_bench prints the same keys.
// ═══════════════════════════════════════════════════════════════════════════
mod geoq;
// The Rattle-side port of Workload A, compiled here as plain Rust so `port-check`
// can prove the port faithful to geokernel before it ever meets the Rattle compiler.
#[path = "../../rattle_bench/src/vm.rs"]
#[allow(dead_code)]
mod vm;

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

// ── a counting allocator: the "0 heap allocations in the hot loop" claim is
//    measured, not asserted ────────────────────────────────────────────────
struct Counting;
static ALLOCS: AtomicU64 = AtomicU64::new(0);
static ALLOC_BYTES: AtomicU64 = AtomicU64::new(0);
static REALLOCS: AtomicU64 = AtomicU64::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Relaxed);
        ALLOC_BYTES.fetch_add(l.size() as u64, Relaxed);
        System.alloc(l)
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Relaxed);
        ALLOC_BYTES.fetch_add(l.size() as u64, Relaxed);
        System.alloc_zeroed(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) { System.dealloc(p, l) }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        REALLOCS.fetch_add(1, Relaxed);
        ALLOC_BYTES.fetch_add(n as u64, Relaxed);
        System.realloc(p, l, n)
    }
}
#[global_allocator]
static GLOBAL: Counting = Counting;

fn heap() -> (u64, u64, u64) {
    (ALLOCS.load(Relaxed), ALLOC_BYTES.load(Relaxed), REALLOCS.load(Relaxed))
}

// ── FNV-1a 64: the per-frame fingerprint both engines compute identically ──
struct Fnv(u64);
impl Fnv {
    fn new() -> Self { Fnv(0xcbf2_9ce4_8422_2325) }
    #[inline(always)]
    fn u32(&mut self, v: u32) {
        for b in v.to_le_bytes() {
            self.0 ^= b as u64;
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01B3);
        }
    }
    fn bytes(&mut self, s: &[u8]) {
        for &b in s {
            self.0 ^= b as u64;
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01B3);
        }
    }
}

#[inline(always)]
fn t_of(f: usize) -> f32 { (f as f64 / 1000.0) as f32 }

fn arg(a: &[String], i: usize) -> &str {
    a.get(i).map(|s| s.as_str()).unwrap_or_else(|| {
        eprintln!("missing argument {i}; see the header of src/main.rs");
        std::process::exit(2)
    })
}
fn num(a: &[String], i: usize) -> usize { arg(a, i).parse().expect("not a number") }

// ── Workload A: the geokernel's own arena, read in place ───────────────────
struct Frame<'a> { v: &'a [f32], i: &'a [u32], g: &'a [u32] }

fn frame() -> Frame<'static> {
    unsafe {
        Frame {
            v: std::slice::from_raw_parts(geokernel::mesh_ptr(), geokernel::mesh_len() as usize),
            i: std::slice::from_raw_parts(geokernel::idx_ptr(), geokernel::idx_len() as usize),
            g: std::slice::from_raw_parts(geokernel::groups_ptr(), geokernel::groups_len() as usize * 4),
        }
    }
}

fn hash_frame(fr: &Frame) -> u64 {
    let mut h = Fnv::new();
    for x in fr.v { h.u32(x.to_bits()); }
    for &x in fr.i { h.u32(x); }
    for &x in fr.g { h.u32(x); }
    h.0
}

/// Read the program and hand it to the VM. Returns (len, load_ns).
fn load_a(path: &str) -> (usize, u128) {
    let bytes = std::fs::read(path).expect("read .geo");
    let t0 = Instant::now();
    let cap = geokernel::geo_capacity() as usize;
    assert!(bytes.len() <= cap, "program larger than geo_capacity");
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), geokernel::geo_ptr(), bytes.len()) };
    let rc = geokernel::geo_load(bytes.len() as u32);
    let ns = t0.elapsed().as_nanos();
    if rc != 0 {
        eprintln!("geo_load refused the program: {rc}");
        std::process::exit(3);
    }
    (bytes.len(), ns)
}

const DUMP_FRAMES: [usize; 9] = [0, 1, 2, 3, 777, 1300, 2600, 5000, 9999];

fn a_verify(a: &[String]) {
    let frames = num(a, 3);
    let wanted: Vec<usize> = match a.get(6) {
        Some(l) => l.split(',').map(|x| x.parse().expect("not a frame")).collect(),
        None => DUMP_FRAMES.to_vec(),
    };
    load_a(arg(a, 2));
    let mut hashes = std::io::BufWriter::new(std::fs::File::create(arg(a, 4)).unwrap());
    let mut dump = std::io::BufWriter::new(std::fs::File::create(arg(a, 5)).unwrap());
    for f in 0..frames {
        geokernel::clear_overflow();
        let nv = geokernel::geo_build(t_of(f));
        assert_eq!(geokernel::overflow_count(), 0, "arena overflow at frame {f}");
        let fr = frame();
        writeln!(hashes, "{f} {nv} {} {} {}", fr.i.len(), fr.g.len() / 4, hash_frame(&fr)).unwrap();
        if wanted.contains(&f) {
            for v in [f as u32, fr.v.len() as u32, fr.i.len() as u32, fr.g.len() as u32] {
                dump.write_all(&v.to_le_bytes()).unwrap();
            }
            for x in fr.v { dump.write_all(&x.to_bits().to_le_bytes()).unwrap(); }
            for x in fr.i { dump.write_all(&x.to_le_bytes()).unwrap(); }
            for x in fr.g { dump.write_all(&x.to_le_bytes()).unwrap(); }
        }
    }
    println!("engine=geo workload=A mode=verify frames={frames}");
}

fn a_time(a: &[String]) {
    let start = Instant::now();
    let frames = num(a, 3).max(1);
    let warmup = num(a, 4);
    let iters = num(a, 5);
    let (len, load_ns) = load_a(arg(a, 2));
    // time-to-first-frame: process-side start → first geo_build returns
    let n0 = geokernel::geo_build(black_box(t_of(0)));
    let ttff_ns = start.elapsed().as_nanos();
    black_box(n0);

    let mut acc = 0u64;
    for k in 0..warmup {
        acc += geokernel::geo_build(black_box(t_of(k % frames))) as u64;
    }
    let base0 = geokernel::mesh_ptr() as usize;
    let h0 = heap();
    let t0 = Instant::now();
    for k in 0..iters {
        acc += geokernel::geo_build(black_box(t_of(k % frames))) as u64;
    }
    let ns = t0.elapsed().as_nanos();
    let h1 = heap();
    let base1 = geokernel::mesh_ptr() as usize;
    let fr = frame();

    let arena_static = geokernel::arena::MAX_VERTS * geokernel::arena::STRIDE * 4
        + geokernel::arena::MAX_IDX * 4
        + geokernel::geo::MAX_BIN
        + geokernel::geo::MAX_GROUPS * 16;
    println!("engine=geo workload=A mode=time");
    println!("frames={frames} warmup={warmup} iters={iters}");
    println!("ns_total={ns}");
    println!("ns_per_iter={:.1}", ns as f64 / iters.max(1) as f64);
    println!("elements_per_iter={}", geokernel::vert_count());
    println!("checksum={}", hash_frame(&fr) ^ acc);
    println!("hot_allocs={}", h1.0 - h0.0);
    println!("hot_alloc_bytes={}", h1.1 - h0.1);
    println!("hot_reallocs={}", h1.2 - h0.2);
    println!("arena_base_stable={}", (base0 == base1) as u8);
    println!("overflow={}", geokernel::overflow_count());
    println!("payload_bytes={len}");
    println!("payload_ram_bytes={len}");
    println!("payload_reserved_bytes={}", geokernel::geo::MAX_BIN);
    println!("ceiling_verts={}", geokernel::geo_max_verts());
    println!("ceiling_idx={}", geokernel::geo_max_idx());
    println!("arena_static_bytes={arena_static}");
    println!("load_ns={load_ns}");
    println!("ttff_ns={ttff_ns}");
}

// ── Workload B ─────────────────────────────────────────────────────────────
fn load_b(path: &str) -> (Vec<u8>, geoq::Header, u128) {
    let bytes = std::fs::read(path).expect("read .geoq");
    let t0 = Instant::now();
    let h = match geoq::load(&bytes) {
        Ok(h) => h,
        Err(rc) => {
            eprintln!("geoq load refused the stream: {rc}");
            std::process::exit(3);
        }
    };
    (bytes, h, t0.elapsed().as_nanos())
}

fn b_verify(a: &[String]) {
    let (bytes, h, _) = load_b(arg(a, 2));
    let mut out = vec![0u8; geoq::MAX_LEAVES * geoq::LEAF_STRIDE];
    let mut codes = vec![0u32; 2 * geoq::MAX_LEAVES];
    let body = &bytes[h.body_off..h.body_off + h.body_len];
    let n = geoq::decode(body, &h, &mut codes, &mut out);
    assert_eq!(n, h.n_leaves);
    std::fs::write(arg(a, 3), &out[..n * geoq::LEAF_STRIDE]).unwrap();
    println!("engine=geo workload=B mode=verify leaves={n}");
}

fn b_time(a: &[String]) {
    let start = Instant::now();
    let warmup = num(a, 3);
    let iters = num(a, 4);
    // the arena is allocated ONCE, before the stream is even read
    let mut out = vec![0u8; geoq::MAX_LEAVES * geoq::LEAF_STRIDE];
    let mut codes = vec![0u32; 2 * geoq::MAX_LEAVES];
    let (bytes, h, load_ns) = load_b(arg(a, 2));
    let body = &bytes[h.body_off..h.body_off + h.body_len];
    let n0 = geoq::decode(black_box(body), &h, &mut codes, &mut out);
    let ttff_ns = start.elapsed().as_nanos();

    let mut acc = n0 as u64;
    for _ in 0..warmup { acc += geoq::decode(black_box(body), &h, &mut codes, &mut out) as u64; }
    let base0 = out.as_ptr() as usize;
    let h0 = heap();
    let t0 = Instant::now();
    for _ in 0..iters { acc += geoq::decode(black_box(body), &h, &mut codes, &mut out) as u64; }
    let ns = t0.elapsed().as_nanos();
    let h1 = heap();
    let base1 = out.as_ptr() as usize;
    let mut f = Fnv::new();
    f.bytes(&out[..h.n_leaves * geoq::LEAF_STRIDE]);

    println!("engine=geo workload=B mode=time");
    println!("depth={} nodes={} leaves={} warmup={warmup} iters={iters}", h.depth, h.n_nodes, h.n_leaves);
    println!("ns_total={ns}");
    println!("ns_per_iter={:.1}", ns as f64 / iters.max(1) as f64);
    println!("elements_per_iter={}", h.n_leaves);
    println!("checksum={}", f.0 ^ acc);
    println!("hot_allocs={}", h1.0 - h0.0);
    println!("hot_alloc_bytes={}", h1.1 - h0.1);
    println!("hot_reallocs={}", h1.2 - h0.2);
    println!("arena_base_stable={}", (base0 == base1) as u8);
    println!("overflow=0");
    println!("payload_bytes={}", bytes.len());
    println!("payload_ram_bytes={}", bytes.len());
    println!("payload_reserved_bytes={}", bytes.len());
    println!("ceiling_leaves={}", h.n_leaves);
    println!("arena_static_bytes={}", geoq::MAX_LEAVES * (geoq::LEAF_STRIDE + 8));
    println!("load_ns={load_ns}");
    println!("ttff_ns={ttff_ns}");
}

// ── parity diagnostics: max ULP between two A dumps ────────────────────────
fn ulp(a: &[String]) {
    let x = std::fs::read(arg(a, 2)).unwrap();
    let y = std::fs::read(arg(a, 3)).unwrap();
    if x == y {
        println!("bytes_identical=1 max_ulp=0 mismatched_floats=0 mismatched_ints=0");
        return;
    }
    let w = |b: &[u8], o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let (mut ox, mut oy) = (0usize, 0usize);
    let (mut max_ulp, mut bad_f, mut bad_i) = (0u64, 0u64, 0u64);
    let mut max_abs = 0f32;
    while ox + 16 <= x.len() && oy + 16 <= y.len() {
        let hx: Vec<u32> = (0..4).map(|k| w(&x, ox + 4 * k)).collect();
        let hy: Vec<u32> = (0..4).map(|k| w(&y, oy + 4 * k)).collect();
        if hx != hy {
            println!("bytes_identical=0 header_mismatch frame={} vs {} (counts differ)", hx[0], hy[0]);
            std::process::exit(1);
        }
        ox += 16;
        oy += 16;
        for _ in 0..hx[1] {
            let (a, b) = (w(&x, ox) as i32, w(&y, oy) as i32);
            // ordered-integer view of f32, so adjacent floats differ by 1
            let ord = |v: i32| if v < 0 { i32::MIN.wrapping_sub(v) as i64 } else { v as i64 };
            let d = (ord(a) - ord(b)).unsigned_abs();
            if d != 0 { bad_f += 1; }
            max_ulp = max_ulp.max(d);
            max_abs = max_abs.max((f32::from_bits(a as u32) - f32::from_bits(b as u32)).abs());
            ox += 4;
            oy += 4;
        }
        for _ in 0..(hx[2] + hx[3]) {
            if w(&x, ox) != w(&y, oy) { bad_i += 1; }
            ox += 4;
            oy += 4;
        }
    }
    println!("bytes_identical=0 max_abs={max_abs:e} max_ulp={max_ulp} mismatched_floats={bad_f} mismatched_ints={bad_i}");
}

/// Run geokernel and the Rattle port (as Rust) side by side on every frame.
fn port_check(a: &[String]) {
    let frames = num(a, 3);
    let bytes = std::fs::read(arg(a, 2)).unwrap();
    load_a(arg(a, 2));
    let mut v = vm::Vm::new();
    assert_eq!(v.load(&bytes), 0, "port refused the program");
    let mut bad = 0usize;
    for f in 0..frames {
        let n1 = geokernel::geo_build(t_of(f));
        let n2 = v.build(t_of(f));
        let fr = frame();
        let mut h = Fnv::new();
        for x in &v.vbuf[..v.vn] { h.u32(x.to_bits()); }
        for &x in &v.ibuf[..v.in_] { h.u32(x); }
        for &x in &v.groups[..v.group_n * 4] { h.u32(x); }
        if n1 != n2 || hash_frame(&fr) != h.0 {
            if bad < 5 { eprintln!("frame {f}: geokernel {n1} verts, port {n2} verts, hashes differ"); }
            bad += 1;
        }
    }
    println!("port_check frames={frames} mismatched_frames={bad}");
    if bad != 0 { std::process::exit(1); }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match arg(&a, 1) {
        "gen-b" => {
            let s = geoq::generate(num(&a, 3), num(&a, 4) as u64, num(&a, 5) as u64);
            std::fs::write(arg(&a, 2), &s).unwrap();
            let h = geoq::load(&s).expect("generated stream must load");
            println!("wrote {} bytes: depth={} nodes={} leaves={}", s.len(), h.depth, h.n_nodes, h.n_leaves);
        }
        "a-verify" => a_verify(&a),
        "a-time" => a_time(&a),
        "b-verify" => b_verify(&a),
        "b-time" => b_time(&a),
        "ulp" => ulp(&a),
        "port-check" => port_check(&a),
        m => {
            eprintln!("unknown mode {m}");
            std::process::exit(2);
        }
    }
}
