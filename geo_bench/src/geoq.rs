// ═══════════════════════════════════════════════════════════════════════════
// GEOQ v0 — the 4-bit Z-order quadtree stream (Workload B).
//
// One node = one 4-bit mask of which children exist (Binary Quadrant Reference):
//   bit3 TL · bit2 TR · bit1 BL · bit0 BR      — child index c = 0,1,2,3
// Z-order (Morton) child order TL, TR, BL, BR, y = 0 at the top, so a child's
// 2-bit address is (y_bit << 1) | x_bit and a leaf's Morton code IS its path.
//
// The stream is LEVEL-ORDER: every mask of depth 0, then every mask of depth 1,
// and so on, each level in Z-order. Because parents are in Z-order and children
// are appended TL→BR, every level comes out sorted by Morton code for free.
// Level order is also what makes the bound PROVABLE without a stack: the write
// index at level k+1 is the running popcount of level k, and the header declares
// that sum before the body is read.
//
// Layout (little-endian, fixed 4-bit stride, no pointers):
//   header, 32 bytes
//     0  u32 magic      "GEOQ" = 0x514F_4547
//     4  u16 version    = 0
//     6  u8  depth D    1..=15 (a code is 2·D ≤ 30 bits)
//     7  u8  flags      = 0
//     8  u32 n_nodes    masks in the body = Σ counts[0..D)
//    12  u32 n_leaves   = counts[D], the leaf arena's ceiling
//    16  u32 levels_off = 32
//    20  u32 body_off   = 32 + 4·(D+1)
//    24  u32 body_len   = ceil(n_nodes / 2)
//    28  u32 total_len
//   level table: (D+1) × u32 counts[k] = nodes at depth k; counts[0] = 1
//   body: masks, two per byte, HIGH nibble first.
//
// `load` checks that popcount(level k) == counts[k+1] for every level, so a
// stream that loads can never write past a level's declared count.
//
// Output, per leaf, 8 bytes in the arena: u32 morton · u16 x · u16 y.
// ═══════════════════════════════════════════════════════════════════════════

pub const HEADER: usize = 32;
pub const MAGIC: u32 = 0x514F_4547; // b"GEOQ" read little-endian
pub const MAX_DEPTH: usize = 15;
/// The static arena ceiling: leaves, and the width of any one level.
pub const MAX_LEAVES: usize = 1 << 20;
pub const LEAF_STRIDE: usize = 8;

#[inline(always)]
fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
#[inline(always)]
fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

/// Mask `i` of the body: high nibble first.
#[inline(always)]
fn mask(body: &[u8], i: usize) -> u32 {
    let byte = body[i >> 1] as u32;
    if i & 1 == 0 { byte >> 4 } else { byte & 0xF }
}

/// De-interleave a 2D Morton code: even bits → x (odd bits → y via `>> 1`).
#[inline(always)]
pub fn morton_x(mut v: u32) -> u32 {
    v &= 0x5555_5555;
    v = (v | (v >> 1)) & 0x3333_3333;
    v = (v | (v >> 2)) & 0x0F0F_0F0F;
    v = (v | (v >> 4)) & 0x00FF_00FF;
    v = (v | (v >> 8)) & 0x0000_FFFF;
    v
}

#[derive(Clone, Copy, Debug)]
pub struct Header {
    pub depth: usize,
    pub n_nodes: usize,
    pub n_leaves: usize,
    pub body_off: usize,
    pub body_len: usize,
    pub counts: [u32; MAX_DEPTH + 1],
}

/// Validate a stream completely, the way `geo_load` validates a GEO0 program:
/// a load that succeeds guarantees every later `decode` reads inside the body
/// and writes inside the declared counts. 0 = ok; negative codes as GEO0.
pub fn load(b: &[u8]) -> Result<Header, i32> {
    if b.len() < HEADER { return Err(-1); }
    if u32_at(b, 0) != MAGIC { return Err(-2); }
    if u16_at(b, 4) != 0 { return Err(-3); }
    let d = b[6] as usize;
    if d == 0 || d > MAX_DEPTH { return Err(-4); }
    let levels_off = u32_at(b, 16) as usize;
    let body_off = u32_at(b, 20) as usize;
    let body_len = u32_at(b, 24) as usize;
    if levels_off != HEADER || body_off != HEADER + 4 * (d + 1) { return Err(-4); }
    if u32_at(b, 28) as usize != b.len() || body_off.saturating_add(body_len) != b.len() {
        return Err(-4);
    }
    let mut counts = [0u32; MAX_DEPTH + 1];
    let mut nodes = 0usize;
    for k in 0..=d {
        counts[k] = u32_at(b, levels_off + 4 * k);
        if counts[k] as usize > MAX_LEAVES { return Err(-5); }
        if k < d { nodes += counts[k] as usize; }
    }
    if counts[0] != 1 { return Err(-6); }
    if u32_at(b, 8) as usize != nodes || u32_at(b, 12) != counts[d] { return Err(-7); }
    if body_len != (nodes + 1) / 2 { return Err(-4); }
    // the shape: each level's popcount is the next level's declared count
    let body = &b[body_off..];
    let mut base = 0usize;
    for k in 0..d {
        let mut sum = 0u32;
        for i in 0..counts[k] as usize {
            let m = mask(body, base + i);
            if m == 0 { return Err(-6); }
            sum += m.count_ones();
        }
        if sum != counts[k + 1] { return Err(-7); }
        base += counts[k] as usize;
    }
    Ok(Header { depth: d, n_nodes: nodes, n_leaves: counts[d] as usize, body_off, body_len, counts })
}

/// One leaf record: u32 morton, u16 x, u16 y, little-endian.
#[inline(always)]
fn put_leaf(out: &mut [u8], o: usize, code: u32) {
    let c = code.to_le_bytes();
    let x = morton_x(code).to_le_bytes();
    let y = morton_x(code >> 1).to_le_bytes();
    out[o] = c[0];
    out[o + 1] = c[1];
    out[o + 2] = c[2];
    out[o + 3] = c[3];
    out[o + 4] = x[0];
    out[o + 5] = x[1];
    out[o + 6] = y[0];
    out[o + 7] = y[1];
}

/// THE HOT LOOP. Decode every leaf into the preallocated arena, in Z-order.
/// `codes` is scratch for two levels of parent codes (2 × MAX_LEAVES u32).
/// Returns leaves written. Safe Rust: every index is bounds-checked by the
/// language unless LLVM proves it redundant, although `load` has already shown
/// at run time that none can fail.
pub fn decode(body: &[u8], h: &Header, codes: &mut [u32], out: &mut [u8]) -> usize {
    let d = h.depth;
    let (mut cur, mut nxt) = (0usize, MAX_LEAVES);
    codes[cur] = 0;
    let mut base = 0usize;
    let mut j = 0usize;
    for k in 0..d {
        let n = h.counts[k] as usize;
        j = 0;
        if k + 1 == d {
            for i in 0..n {
                let m = mask(body, base + i);
                let p = codes[cur + i] << 2;
                // the same four tests, in the same order, as rattle_bench's decode
                if m / 8 % 2 == 1 { put_leaf(out, j * LEAF_STRIDE, p); j += 1; }
                if m / 4 % 2 == 1 { put_leaf(out, j * LEAF_STRIDE, p | 1); j += 1; }
                if m / 2 % 2 == 1 { put_leaf(out, j * LEAF_STRIDE, p | 2); j += 1; }
                if m % 2 == 1 { put_leaf(out, j * LEAF_STRIDE, p | 3); j += 1; }
            }
        } else {
            for q in 0..n {
                let m = mask(body, base + q);
                let p = codes[cur + q] << 2;
                if m / 8 % 2 == 1 { codes[nxt + j] = p; j += 1; }
                if m / 4 % 2 == 1 { codes[nxt + j] = p | 1; j += 1; }
                if m / 2 % 2 == 1 { codes[nxt + j] = p | 2; j += 1; }
                if m % 2 == 1 { codes[nxt + j] = p | 3; j += 1; }
            }
            std::mem::swap(&mut cur, &mut nxt);
        }
        base += n;
    }
    j
}

// ── the deterministic generator ────────────────────────────────────────────

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

/// A stream of depth `d` where each child exists with probability
/// `keep_permille`/1000; a mask that comes out empty keeps one child.
pub fn generate(d: usize, seed: u64, keep_permille: u64) -> Vec<u8> {
    assert!((1..=MAX_DEPTH).contains(&d));
    let mut rng = Rng(seed.max(1));
    let mut counts = vec![1u32];
    let mut masks: Vec<u8> = Vec::new();
    for _k in 0..d {
        let n = *counts.last().unwrap();
        let mut next = 0u32;
        for _ in 0..n {
            let mut m = 0u8;
            for bit in (0..4).rev() {
                if rng.next() % 1000 < keep_permille { m |= 1 << bit; }
            }
            if m == 0 { m = 1 << (rng.next() % 4); }
            next += m.count_ones();
            masks.push(m);
        }
        assert!(next as usize <= MAX_LEAVES, "level too wide: {next}");
        counts.push(next);
    }
    let n = masks.len();
    let body_off = HEADER + 4 * (d + 1);
    let body_len = (n + 1) / 2;
    let total = body_off + body_len;
    let mut out = vec![0u8; total];
    out[0..4].copy_from_slice(&MAGIC.to_le_bytes());
    out[6] = d as u8;
    out[8..12].copy_from_slice(&(n as u32).to_le_bytes());
    out[12..16].copy_from_slice(&counts[d].to_le_bytes());
    out[16..20].copy_from_slice(&(HEADER as u32).to_le_bytes());
    out[20..24].copy_from_slice(&(body_off as u32).to_le_bytes());
    out[24..28].copy_from_slice(&(body_len as u32).to_le_bytes());
    out[28..32].copy_from_slice(&(total as u32).to_le_bytes());
    for (k, c) in counts.iter().enumerate() {
        out[HEADER + 4 * k..HEADER + 4 * k + 4].copy_from_slice(&c.to_le_bytes());
    }
    for (i, m) in masks.iter().enumerate() {
        let b = &mut out[body_off + i / 2];
        if i % 2 == 0 { *b |= m << 4; } else { *b |= m; }
    }
    out
}
