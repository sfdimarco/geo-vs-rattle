// rattle_bench — the Rattle side of the .geo vs Rattle head-to-head.
//
//   rattle_bench a-verify <in.geo>  <frames> <hashes.txt> <dump.bin> [f,f,..]   frames to dump
//   rattle_bench a-time   <in.geo>  <frames> <warmup> <iters>
//   rattle_bench b-verify <in.geoq> <leaves.bin>
//   rattle_bench libm   <calls.bin> <table.bin>      parity diagnostics: see parity/table_libm.c
//   rattle_bench b-time   <in.geoq> <warmup> <iters>
//
// The same modes, the same output keys and the same file formats as
// geo_bench, so run_bench.sh can `cmp` the two engines' outputs.
//
// This root is a `.rs` file, so it is in the Rust dialect: it does IO and its
// arithmetic is checked. Nothing here is timed except the calls into `vm`
// (Workload A, also the dialect) and `geoq::decode` (Workload B, plain Rattle
// with contracts, no run-time checks).

#![targets("x86_64-linux")]

mod geoq;
mod vm;

use std::env;
use std::fs;
use std::hint::black_box;
use std::time::Instant;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01B3;

fn fnv_u32(h: u64, v: u32) -> u64 {
    let mut h = h;
    for b in v.to_le_bytes() {
        h = (h ^ b as u64).wrapping_mul(FNV_PRIME);
    }
    h
}

fn fnv_bytes(h: u64, s: &[u8]) -> u64 {
    let mut h = h;
    for &b in s {
        h = (h ^ b as u64).wrapping_mul(FNV_PRIME);
    }
    h
}

/// Frame f is evaluated at t = f / 1000 s, in f64, rounded once to f32.
fn t_of(f: usize) -> f32 {
    (f as f64 / 1000.0) as f32
}

fn num(a: &[String], i: usize) -> usize {
    a[i].parse::<usize>().unwrap()
}

fn push_u32(out: &mut Vec<u8>, v: u32) {
    for b in v.to_le_bytes() {
        out.push(b);
    }
}

fn hash_frame(v: &vm::Vm) -> u64 {
    let mut h = FNV_OFFSET;
    for i in 0..v.vn {
        h = fnv_u32(h, v.vbuf[i].to_bits());
    }
    for i in 0..v.in_ {
        h = fnv_u32(h, v.ibuf[i]);
    }
    for i in 0..v.group_n * 4 {
        h = fnv_u32(h, v.groups[i]);
    }
    h
}

fn load_a(v: &mut vm::Vm, path: &str) -> (usize, u128) {
    let bytes = fs::read(path).unwrap();
    let t0 = Instant::now();
    let rc = v.load(&bytes);
    let ns = t0.elapsed().as_nanos();
    if rc != 0 {
        panic!("load refused the program: {}", rc);
    }
    (bytes.len(), ns)
}

const DUMP_FRAMES: [usize; 9] = [0, 1, 2, 3, 777, 1300, 2600, 5000, 9999];

fn a_verify(a: &[String]) {
    let frames = num(a, 3);
    let mut dumps: Vec<usize> = Vec::new();
    if a.len() > 6 {
        for x in a[6].split(',') {
            dumps.push(x.parse::<usize>().unwrap());
        }
    } else {
        for d in DUMP_FRAMES {
            dumps.push(d);
        }
    }
    let mut v = vm::Vm::new();
    load_a(&mut v, &a[2]);
    let mut hashes = String::new();
    let mut dump: Vec<u8> = Vec::new();
    for f in 0..frames {
        v.overflow = 0;
        let nv = v.build(t_of(f));
        if v.overflow != 0 {
            panic!("arena overflow at frame {}", f);
        }
        hashes.push_str(&format!("{} {} {} {} {}\n", f, nv, v.in_, v.group_n, hash_frame(&v)));
        let mut wanted = false;
        for &d in &dumps {
            if d == f {
                wanted = true;
            }
        }
        if wanted {
            push_u32(&mut dump, f as u32);
            push_u32(&mut dump, v.vn as u32);
            push_u32(&mut dump, v.in_ as u32);
            push_u32(&mut dump, (v.group_n * 4) as u32);
            for i in 0..v.vn {
                push_u32(&mut dump, v.vbuf[i].to_bits());
            }
            for i in 0..v.in_ {
                push_u32(&mut dump, v.ibuf[i]);
            }
            for i in 0..v.group_n * 4 {
                push_u32(&mut dump, v.groups[i]);
            }
        }
    }
    fs::write(&a[4], hashes).unwrap();
    fs::write(&a[5], dump).unwrap();
    println!("engine=rattle workload=A mode=verify frames={}", frames);
}

fn a_time(a: &[String]) {
    let start = Instant::now();
    let frames = num(a, 3).max(1);
    let warmup = num(a, 4);
    let iters = num(a, 5);
    let mut v = vm::Vm::new();
    let (len, load_ns) = load_a(&mut v, &a[2]);
    let n0 = v.build(black_box(t_of(0)));
    let ttff_ns = start.elapsed().as_nanos();
    black_box(n0);

    let mut acc: u64 = 0;
    for k in 0..warmup {
        acc = acc.wrapping_add(v.build(black_box(t_of(k % frames))) as u64);
    }
    let base0 = v.vbuf.as_ptr() as usize;
    let t0 = Instant::now();
    for k in 0..iters {
        acc = acc.wrapping_add(v.build(black_box(t_of(k % frames))) as u64);
    }
    let ns = t0.elapsed().as_nanos();
    let base1 = v.vbuf.as_ptr() as usize;

    println!("engine=rattle workload=A mode=time");
    println!("frames={} warmup={} iters={}", frames, warmup, iters);
    println!("ns_total={}", ns);
    println!("elements_per_iter={}", v.vn / vm::STRIDE);
    println!("checksum={}", hash_frame(&v) ^ acc);
    println!("hot_allocs=NA");
    println!("arena_base_stable={}", if base0 == base1 { 1 } else { 0 });
    println!("overflow={}", v.overflow);
    println!("payload_bytes={}", len);
    println!("payload_ram_bytes={}", len);
    println!("payload_reserved_bytes={}", vm::MAX_BIN);
    println!("ceiling_verts={}", v.ceiling_verts());
    println!("ceiling_idx={}", v.ceiling_idx());
    println!("arena_static_bytes={}", v.static_bytes());
    println!("load_ns={}", load_ns);
    println!("ttff_ns={}", ttff_ns);
}

fn load_b(path: &str) -> (geoq::Stream, u128) {
    let bytes = fs::read(path).unwrap();
    let t0 = Instant::now();
    match geoq::load(bytes) {
        Ok(s) => (s, t0.elapsed().as_nanos()),
        Err(rc) => panic!("geoq load refused the stream: {}", rc),
    }
}

fn b_verify(a: &[String]) {
    let mut arena = geoq::Arena::new();
    let (s, _) = load_b(&a[2]);
    let n = geoq::decode(&s, &mut arena);
    let bytes = arena.bytes();
    let mut out: Vec<u8> = Vec::new();
    for i in 0..n * geoq::LEAF_STRIDE {
        out.push(bytes[i]);
    }
    fs::write(&a[3], out).unwrap();
    println!("engine=rattle workload=B mode=verify leaves={}", n);
}

fn b_time(a: &[String]) {
    let start = Instant::now();
    let warmup = num(a, 3);
    let iters = num(a, 4);
    // the arena is allocated ONCE, before the stream is even read
    let mut arena = geoq::Arena::new();
    let (s, load_ns) = load_b(&a[2]);
    let n0 = geoq::decode(black_box(&s), &mut arena);
    let ttff_ns = start.elapsed().as_nanos();

    let mut acc: u64 = n0 as u64;
    for _ in 0..warmup {
        acc = acc.wrapping_add(geoq::decode(black_box(&s), &mut arena) as u64);
    }
    let base0 = arena.base() as usize;
    let t0 = Instant::now();
    for _ in 0..iters {
        acc = acc.wrapping_add(geoq::decode(black_box(&s), &mut arena) as u64);
    }
    let ns = t0.elapsed().as_nanos();
    let base1 = arena.base() as usize;
    let leaves = s.leaves() as usize;
    let bytes = arena.bytes();
    let h = fnv_bytes(FNV_OFFSET, &bytes[..leaves * geoq::LEAF_STRIDE]);

    println!("engine=rattle workload=B mode=time");
    println!("depth={} leaves={} warmup={} iters={}", s.depth(), leaves, warmup, iters);
    println!("ns_total={}", ns);
    println!("elements_per_iter={}", leaves);
    println!("checksum={}", h ^ acc);
    println!("hot_allocs=NA");
    println!("arena_base_stable={}", if base0 == base1 { 1 } else { 0 });
    println!("overflow=0");
    println!("payload_bytes={}", s.len());
    println!("payload_ram_bytes={}", s.len());
    println!("payload_reserved_bytes={}", s.len());
    println!("ceiling_leaves={}", leaves);
    println!("arena_static_bytes={}", arena.static_bytes());
    println!("load_ns={}", load_ns);
    println!("ttff_ns={}", ttff_ns);
}

/// Answer recorded math calls with Rattle's functions. Each is four u64s: which
/// function, x, y, and the answer. Prints how many answers differ from glibc's.
fn libm(a: &[String]) {
    let bytes = fs::read(&a[2]).unwrap();
    let mut out: Vec<u8> = Vec::new();
    let mut total = [0usize; 5];
    let mut other = [0usize; 5];
    let mut o = 0;
    while o + 32 <= bytes.len() {
        let mut w = [0u64; 4];
        for k in 0..4 {
            let mut v = 0u64;
            for b in 0..8 {
                v = v | ((bytes[o + 8 * k + b] as u64) << (8 * b as u32));
            }
            w[k] = v;
        }
        let x = f64::from_bits(w[1]);
        let r = match w[0] {
            1 => x.sin(),
            2 => x.cos(),
            3 => x.asin(),
            _ => x.powf(f64::from_bits(w[2])),
        };
        let f = w[0] as usize;
        total[f] += 1;
        if r.to_bits() != w[3] {
            other[f] += 1;
        }
        w[3] = r.to_bits();
        for v in w {
            for b in v.to_le_bytes() {
                out.push(b);
            }
        }
        o += 32;
    }
    fs::write(&a[3], out).unwrap();
    println!("calls where Rattle and glibc differ: sin {}/{} cos {}/{} asin {}/{} pow {}/{}",
        other[1], total[1], other[2], total[2], other[3], total[3], other[4], total[4]);
}

fn main() {
    let a: Vec<String> = env::args().collect();
    if a.len() < 2 {
        panic!("usage: rattle_bench a-verify|a-time|b-verify|b-time ...");
    }
    match a[1].as_str() {
        "a-verify" => a_verify(&a),
        "a-time" => a_time(&a),
        "b-verify" => b_verify(&a),
        "b-time" => b_time(&a),
        "libm" => libm(&a),
        m => panic!("unknown mode {}", m),
    }
}
