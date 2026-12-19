// The .geo v0 VM (Workload A), ported from geokernel into Rattle's Rust dialect.
//
// Source of truth: geo_bench/geokernel/src/{geo,mesh,arena}.rs, which is
// the geokernel crate vendored unedited. This port keeps every expression in
// the same order and the same precision (f64 arithmetic, f32 storage), so the
// arena it writes can be compared with the original byte for byte.
//
// What changed, and why:
//   - Rattle has no `static mut`, so the static arrays became fields of `Vm`,
//     allocated ONCE at the same sizes (MAX_VERTS, MAX_IDX, MAX_BIN, ...).
//   - `f64::clamp`/`max` are not in Rattle's core yet, so `clamp`/`fmax` below
//     reproduce Rust's results for every non-NaN input.
//   - The `vec3!` macro and the closures in `segment`/`sweep` became methods.
//
// This is the Rust dialect, so indexing is checked at run time, as in the
// original. Moving the byte reads into plain Rattle, with `geo_load`'s validation
// as a ghost invariant (as `geoq.rt` does), is not done.

pub const STRIDE: usize = 8;
pub const MAX_VERTS: usize = 262_144;
pub const MAX_IDX: usize = 1_572_864;
pub const MAX_BIN: usize = 1 << 20;
pub const MAX_GROUPS: usize = 1024;
pub const MAX_PTS: usize = 256;

const MAGIC: u32 = 0x304F_4547;
const HEADER: usize = 64;
const PART: usize = 96;
const CHAN: usize = 48;
const BEAT: usize = 24;
const PI: f64 = 3.141592653589793;

#[inline(always)]
fn clamp(x: f64, lo: f64, hi: f64) -> f64 {
    if x < lo { lo } else if x > hi { hi } else { x }
}
#[inline(always)]
fn clamp32(x: f32, lo: f32, hi: f32) -> f32 {
    if x < lo { lo } else if x > hi { hi } else { x }
}
#[inline(always)]
fn fmax(a: f64, b: f64) -> f64 {
    if a < b { b } else { a }
}
#[inline(always)]
fn fmin(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

#[inline(always)]
fn grid_verts(nu: usize, nv: usize) -> usize {
    nu.saturating_add(1).saturating_mul(nv.saturating_add(1))
}
#[inline(always)]
fn grid_idx(nu: usize, nv: usize) -> usize {
    nu.saturating_mul(nv).saturating_mul(6)
}

#[derive(Clone, Copy)]
struct Chan {
    from: [f64; 3],
    mid: [f64; 3],
    to: [f64; 3],
    w: f64,
    taper: f64,
    off: bool,
}

#[derive(Clone, Copy)]
pub struct Host {
    pub x: f64,
    pub y0: f64,
    pub y1: f64,
    pub w: f64,
    pub dw: f64,
    pub prof: u32,
    pub k: f64,
}

// ── vector helpers (mesh.rs) ───────────────────────────────────────────────
#[inline(always)]
fn h3(a: [f64; 3]) -> f64 { (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt() }
#[inline(always)]
fn nrm(a: [f64; 3]) -> [f64; 3] {
    let l = h3(a);
    let l = if l == 0.0 { 1.0 } else { l };
    [a[0] / l, a[1] / l, a[2] / l]
}
#[inline(always)]
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// The profile generators, five closed forms (mesh.rs `prof`).
#[inline]
pub fn prof(id: u32, k: f64, v: f64) -> f64 {
    let u = if v < 0.0 { 0.0 } else if v > 1.0 { 1.0 } else { v };
    match id {
        0 => 2.0 * (u * (1.0 - u)).sqrt(),
        1 => 1.0 - k * (u * PI).sin(),
        2 => k + (1.0 - k) * u,
        3 => {
            let r = k;
            if u < r {
                let t = (r - u) / r;
                (1.0 - t * t).sqrt()
            } else if u > 1.0 - r {
                let t = (u - (1.0 - r)) / r;
                (1.0 - t * t).sqrt()
            } else { 1.0 }
        }
        4 => 0.58 + 0.46 * (u * 1.9).sin(),
        5 => 0.52 + 0.62 * (u.powf(0.78) * PI).sin(),
        _ => 1.0,
    }
}

#[inline(always)]
fn pt(e: [f64; 3], dw: f64) -> [f64; 3] {
    let (r, az, y) = (e[0], e[1], e[2]);
    [az.sin() * r, 1.0 - y, az.cos() * r * dw]
}

pub struct Vm {
    bin: Vec<u8>,
    loaded: bool,
    pub vbuf: Vec<f32>,
    pub ibuf: Vec<u32>,
    pub vn: usize,
    pub in_: usize,
    pub overflow: u32,
    pub groups: Vec<u32>,
    pub group_n: usize,
    pts: Vec<[f64; 3]>,
}

impl Vm {
    /// Every buffer, allocated once at its ceiling. Nothing below allocates.
    pub fn new() -> Vm {
        Vm {
            bin: vec![0u8; MAX_BIN],
            loaded: false,
            vbuf: vec![0.0f32; MAX_VERTS * STRIDE],
            ibuf: vec![0u32; MAX_IDX],
            vn: 0,
            in_: 0,
            overflow: 0,
            groups: vec![0u32; MAX_GROUPS * 4],
            group_n: 0,
            pts: vec![[0.0f64; 3]; MAX_PTS],
        }
    }

    pub fn static_bytes(&self) -> usize {
        MAX_VERTS * STRIDE * 4 + MAX_IDX * 4 + MAX_BIN + MAX_GROUPS * 16
    }

    // ── raw reads ──────────────────────────────────────────────────────────
    #[inline(always)]
    fn u8_at(&self, o: usize) -> u8 { self.bin[o] }
    #[inline(always)]
    fn u16_at(&self, o: usize) -> u16 { u16::from_le_bytes([self.bin[o], self.bin[o + 1]]) }
    #[inline(always)]
    fn u32_at(&self, o: usize) -> u32 {
        u32::from_le_bytes([self.bin[o], self.bin[o + 1], self.bin[o + 2], self.bin[o + 3]])
    }
    #[inline(always)]
    fn f32_at(&self, o: usize) -> f32 {
        f32::from_le_bytes([self.bin[o], self.bin[o + 1], self.bin[o + 2], self.bin[o + 3]])
    }

    // ── header ─────────────────────────────────────────────────────────────
    fn n_parts(&self) -> usize { self.u16_at(8) as usize }
    fn n_poses(&self) -> usize { self.u16_at(10) as usize }
    fn n_beats(&self) -> usize { self.u16_at(12) as usize }
    fn n_solids(&self) -> usize { self.u16_at(14) as usize }
    fn n_limbs(&self) -> usize { self.u16_at(16) as usize }
    fn n_hands(&self) -> usize { self.u16_at(18) as usize }
    fn n_leaves(&self) -> usize { self.u16_at(20) as usize }
    fn loft_u(&self) -> usize { self.u8_at(22) as usize }
    fn loft_v(&self) -> usize { self.u8_at(23) as usize }
    fn sweep_nu(&self) -> usize { self.u8_at(24) as usize }
    fn noodle_nv(&self) -> usize { self.u8_at(25) as usize }
    fn mitt_u(&self) -> usize { self.u8_at(26) as usize }
    fn mitt_v(&self) -> usize { self.u8_at(27) as usize }
    fn leaf_u(&self) -> usize { self.u8_at(28) as usize }
    fn leaf_v(&self) -> usize { self.u8_at(29) as usize }
    fn flags(&self) -> u16 { self.u16_at(6) }
    fn doc_dw(&self) -> f32 { self.f32_at(32) }
    fn plan_end(&self) -> f32 { self.f32_at(36) }
    fn parts_off(&self) -> usize { self.u32_at(48) as usize }
    fn poses_off(&self) -> usize { self.u32_at(52) as usize }
    fn plan_off(&self) -> usize { self.u32_at(56) as usize }

    pub fn max_verts_from_header(&self) -> usize {
        self.n_solids().saturating_mul(grid_verts(self.loft_u(), self.loft_v()))
            .saturating_add(self.n_limbs().saturating_mul(grid_verts(self.sweep_nu(), self.noodle_nv())))
            .saturating_add(self.n_hands().saturating_mul(grid_verts(self.mitt_u(), self.mitt_v())))
            .saturating_add(self.n_leaves().saturating_mul(grid_verts(self.leaf_u(), self.leaf_v())))
    }
    pub fn max_idx_from_header(&self) -> usize {
        self.n_solids().saturating_mul(grid_idx(self.loft_u(), self.loft_v()))
            .saturating_add(self.n_limbs().saturating_mul(grid_idx(self.sweep_nu(), self.noodle_nv())))
            .saturating_add(self.n_hands().saturating_mul(grid_idx(self.mitt_u(), self.mitt_v())))
            .saturating_add(self.n_leaves().saturating_mul(grid_idx(self.leaf_u(), self.leaf_v())))
    }

    // ── load (geo.rs `load`), after copying the program in ─────────────────
    pub fn load(&mut self, program: &[u8]) -> i32 {
        self.loaded = false;
        let len = program.len();
        if len > MAX_BIN { return -4; }
        let mut i = 0;
        while i < len {
            self.bin[i] = program[i];
            i += 1;
        }
        if len < HEADER { return -1; }
        if self.u32_at(0) != MAGIC { return -2; }
        if self.u16_at(4) != 0 { return -3; }

        let np = self.n_parts();
        let nq = self.n_poses();
        let nb = self.n_beats();
        let po = self.parts_off();
        let so = self.poses_off();
        let lo = self.plan_off();

        if po > len || np.saturating_mul(PART).saturating_add(po) > len { return -4; }
        if so > len || nq.saturating_mul(np).saturating_mul(CHAN).saturating_add(so) > len { return -4; }
        if lo > len || nb.saturating_mul(BEAT).saturating_add(lo) > len { return -4; }
        if np > 255 || np == 0 || nq > 4096 || nb > 4096 { return -4; }

        let mv = self.u32_at(40) as usize;
        let mi = self.u32_at(44) as usize;
        if mv != self.max_verts_from_header() || mi != self.max_idx_from_header() { return -5; }
        if mv > MAX_VERTS || mi > MAX_IDX { return -5; }
        if np > MAX_GROUPS { return -5; }
        if self.noodle_nv() + 1 > MAX_PTS { return -5; }
        if (self.n_solids() > 0 && (self.loft_u() == 0 || self.loft_v() == 0))
            || (self.n_limbs() > 0 && (self.sweep_nu() == 0 || self.noodle_nv() == 0))
            || (self.n_hands() > 0 && (self.mitt_u() == 0 || self.mitt_v() == 0))
            || (self.n_leaves() > 0 && (self.leaf_u() == 0 || self.leaf_v() == 0)) { return -5; }

        let mut solids = 0usize;
        let mut limbs = 0usize;
        let mut hands = 0usize;
        let mut leaves = 0usize;
        for i in 0..np {
            let b = po + i * PART;
            let kind = self.u8_at(b);
            let fl = self.u8_at(b + 1);
            let host = self.u8_at(b + 2) as usize;
            if host != 0xFF && host >= np { return -6; }
            if self.u8_at(b + 3) > 6 { return -6; }
            if fl & 4 != 0 && (kind != 1 || fl & 2 == 0) { return -6; }
            if fl & 1 != 0 { continue; }
            match kind {
                0 => solids += 1,
                1 => {
                    limbs += 1;
                    if fl & 2 != 0 { hands += 1; }
                }
                2 => leaves += 1,
                _ => return -6,
            }
        }
        if solids != self.n_solids() || limbs != self.n_limbs()
            || hands != self.n_hands() || leaves != self.n_leaves() { return -7; }

        let nq1 = if nq == 0 { 1 } else { nq };
        for k in 0..nb {
            if self.u16_at(lo + k * BEAT) as usize >= nq1 { return -6; }
        }
        self.loaded = true;
        0
    }

    pub fn ceiling_verts(&self) -> usize { if self.loaded { self.max_verts_from_header() } else { 0 } }
    pub fn ceiling_idx(&self) -> usize { if self.loaded { self.max_idx_from_header() } else { 0 } }

    // ── arena (arena.rs) ───────────────────────────────────────────────────
    #[inline(always)]
    fn reset(&mut self) {
        self.vn = 0;
        self.in_ = 0;
    }

    #[inline(always)]
    fn push(&mut self, p: [f32; 3], uv: [f32; 2], n: [f32; 3]) {
        let i = self.vn;
        if i + STRIDE > MAX_VERTS * STRIDE {
            self.overflow += 1;
            return;
        }
        self.vbuf[i] = p[0];
        self.vbuf[i + 1] = p[1];
        self.vbuf[i + 2] = p[2];
        self.vbuf[i + 3] = uv[0];
        self.vbuf[i + 4] = uv[1];
        self.vbuf[i + 5] = n[0];
        self.vbuf[i + 6] = n[1];
        self.vbuf[i + 7] = n[2];
        self.vn = i + STRIDE;
    }

    #[inline(always)]
    fn quads(&mut self, base: usize, nu: usize, nv: usize) {
        let need = grid_idx(nu, nv);
        // no indices for a grid whose vertices were refused (arena.rs `quads`)
        let verts_end = base.saturating_add(grid_verts(nu, nv));
        if self.in_.saturating_add(need) > MAX_IDX || verts_end > self.vn / STRIDE {
            self.overflow += 1;
            return;
        }
        let mut k = self.in_;
        for iv in 0..nv {
            for iu in 0..nu {
                let a = (base + iv * (nu + 1) + iu) as u32;
                let b = a + 1;
                let c = a + (nu + 1) as u32;
                let d = c + 1;
                self.ibuf[k] = a;
                self.ibuf[k + 1] = c;
                self.ibuf[k + 2] = b;
                self.ibuf[k + 3] = b;
                self.ibuf[k + 4] = c;
                self.ibuf[k + 5] = d;
                k += 6;
            }
        }
        self.in_ = k;
    }

    #[inline(always)]
    fn emit(&mut self, p: [f64; 3], n: [f64; 3], u: f64, w: f64) {
        self.push(
            [p[0] as f32, p[1] as f32, p[2] as f32],
            [u as f32, w as f32],
            [n[0] as f32, n[1] as f32, n[2] as f32],
        );
    }

    // ── the ease (geo.rs `curve_at`) ───────────────────────────────────────
    fn curve_at(ho: [f32; 2], hi: [f32; 2], w: f64) -> f64 {
        let p1x = clamp32(ho[0], 0.0, 1.0) as f64;
        let p1y = ho[1] as f64;
        let p2x = clamp32(1.0 + hi[0], 0.0, 1.0) as f64;
        let p2y = (1.0 + hi[1]) as f64;
        let wd = w;
        let mut lo = 0.0f64;
        let mut up = 1.0f64;
        let mut t = 0.5f64;
        for _ in 0..26 {
            t = (lo + up) * 0.5;
            let u = 1.0 - t;
            let x = 3.0 * u * u * t * p1x + 3.0 * u * t * t * p2x + t * t * t;
            if x < wd { lo = t; } else { up = t; }
        }
        let u = 1.0 - t;
        3.0 * u * u * t * p1y + 3.0 * u * t * t * p2y + t * t * t
    }

    /// One channel of the `vec3!` macro in geo.rs `resolve`.
    #[inline(always)]
    fn lerp3(&self, ma: u8, mb: u8, bit: u8, ca: usize, cb: usize, off: usize, dst: [f64; 3], w: f64) -> [f64; 3] {
        let sa = ma & bit != 0;
        let sb = mb & bit != 0;
        let mut out = dst;
        if sa || sb {
            for j in 0..3 {
                let va = if sa { self.f32_at(ca + off + j * 4) as f64 } else { out[j] };
                let vb = if sb { self.f32_at(cb + off + j * 4) as f64 } else { out[j] };
                out[j] = va + (vb - va) * w;
            }
        }
        out
    }

    fn resolve(&self, i: usize, pa: usize, pb: usize, w: f64) -> Chan {
        let b = self.parts_off() + i * PART;
        let np = self.n_parts();
        let so = self.poses_off();
        let mut c = Chan {
            from: [self.f32_at(b + 48) as f64, self.f32_at(b + 52) as f64, self.f32_at(b + 56) as f64],
            mid: [self.f32_at(b + 60) as f64, self.f32_at(b + 64) as f64, self.f32_at(b + 68) as f64],
            to: [self.f32_at(b + 72) as f64, self.f32_at(b + 76) as f64, self.f32_at(b + 80) as f64],
            w: self.f32_at(b + 24) as f64,
            taper: self.f32_at(b + 36) as f64,
            off: self.u8_at(b + 1) & 1 != 0,
        };
        if self.n_poses() == 0 { return c; }

        let ca = so + (pa * np + i) * CHAN;
        let cb = so + (pb * np + i) * CHAN;
        let ma = self.u8_at(ca);
        let mb = self.u8_at(cb);

        c.from = self.lerp3(ma, mb, 1, ca, cb, 4, c.from, w);
        c.mid = self.lerp3(ma, mb, 2, ca, cb, 16, c.mid, w);
        c.to = self.lerp3(ma, mb, 4, ca, cb, 28, c.to, w);

        if ma & 8 != 0 || mb & 8 != 0 {
            let va = if ma & 8 != 0 { self.f32_at(ca + 40) as f64 } else { c.w };
            let vb = if mb & 8 != 0 { self.f32_at(cb + 40) as f64 } else { c.w };
            c.w = va + (vb - va) * w;
        }
        if ma & 16 != 0 || mb & 16 != 0 {
            let va = if ma & 16 != 0 { self.f32_at(ca + 44) as f64 } else { c.taper };
            let vb = if mb & 16 != 0 { self.f32_at(cb + 44) as f64 } else { c.taper };
            c.taper = va + (vb - va) * w;
        }
        // a cleared bit says nothing: the authored value stands (geo.rs `resolve`)
        if ma & 32 != 0 || mb & 32 != 0 {
            let va = ma & 32 != 0 || c.off;
            let vb = mb & 32 != 0 || c.off;
            c.off = if w < 0.5 { va } else { vb };
        }
        c
    }

    fn beat_pose(&self, k: usize) -> usize { self.u16_at(self.plan_off() + k * BEAT) as usize }
    fn beat_t(&self, k: usize) -> f32 { self.f32_at(self.plan_off() + k * BEAT + 4) }
    fn handles(&self, k: usize) -> ([f32; 2], [f32; 2]) {
        let lo = self.plan_off();
        if self.u16_at(lo + k * BEAT + 2) & 1 != 0 {
            ([self.f32_at(lo + k * BEAT + 8), self.f32_at(lo + k * BEAT + 12)],
             [self.f32_at(lo + k * BEAT + 16), self.f32_at(lo + k * BEAT + 20)])
        } else {
            ([1.0 / 3.0, 0.0], [-1.0 / 3.0, 0.0])
        }
    }

    fn segment(&self, t: f32) -> (usize, usize, f64) {
        let nb = self.n_beats();
        let nq = self.n_poses();
        if nb == 0 || nq == 0 { return (0, 0, 0.0); }
        let end = self.plan_end() as f64;
        let mut u = t as f64;
        if self.flags() & 1 != 0 && end > 0.0 {
            u = ((u % end) + end) % end;
        }
        if u <= self.beat_t(0) as f64 { return (self.beat_pose(0), self.beat_pose(0), 0.0); }

        let mut i = 0usize;
        while i < nb - 1 && (self.beat_t(i + 1) as f64) <= u { i += 1; }

        if i >= nb - 1 {
            if self.flags() & 1 == 0 { return (self.beat_pose(i), self.beat_pose(i), 0.0); }
            let w = (u - self.beat_t(i) as f64) / fmax(end - self.beat_t(i) as f64, 1e-3);
            let (ho, _) = self.handles(i);
            let (_, hi) = self.handles(0);
            return (self.beat_pose(i), self.beat_pose(0), Vm::curve_at(ho, hi, w));
        }
        let w = (u - self.beat_t(i) as f64) / fmax(self.beat_t(i + 1) as f64 - self.beat_t(i) as f64, 1e-3);
        let (ho, _) = self.handles(i);
        let (_, hi) = self.handles(i + 1);
        (self.beat_pose(i), self.beat_pose(i + 1), Vm::curve_at(ho, hi, w))
    }

    fn group_push(&mut self, start: usize, count: usize, a: u32, b: u32) {
        if self.group_n >= MAX_GROUPS { return; }
        let g = self.group_n * 4;
        self.groups[g] = start as u32;
        self.groups[g + 1] = count as u32;
        self.groups[g + 2] = a;
        self.groups[g + 3] = b;
        self.group_n += 1;
    }

    /// Execute the program at time `t`. Returns the vertex count written.
    pub fn build(&mut self, t: f32) -> u32 {
        if !self.loaded { return 0; }
        self.reset();
        self.group_n = 0;

        let np = self.n_parts();
        let po = self.parts_off();
        let ddw = self.doc_dw() as f64;
        let (pa, pb, w) = self.segment(t);

        for i in 0..np {
            let b = po + i * PART;
            if self.u8_at(b) != 0 { continue; }
            let c = self.resolve(i, pa, pb, w);
            if c.off { continue; }
            let i0 = self.in_;
            let (x, y0, y1, dw) = (self.f32_at(b + 12) as f64, self.f32_at(b + 16) as f64,
                                   self.f32_at(b + 20) as f64, self.f32_at(b + 32) as f64);
            let (pid, pk) = (self.u8_at(b + 3) as u32, self.f32_at(b + 28) as f64);
            let (lu, lv) = (self.loft_u(), self.loft_v());
            self.loft(x, y0, y1, c.w, dw, pid, pk, lu, lv);
            let (ca, cb) = (self.u32_at(b + 4), self.u32_at(b + 8));
            let n = self.in_ - i0;
            self.group_push(i0, n, ca, cb);
        }

        for i in 0..np {
            let b = po + i * PART;
            let kind = self.u8_at(b);
            if kind == 0 { continue; }
            let c = self.resolve(i, pa, pb, w);
            if c.off { continue; }
            let dw = self.f32_at(b + 32) as f64;

            if kind == 1 {
                let host = self.u8_at(b + 2) as usize;
                let seat = self.f32_at(b + 40) as f64;
                let p0 = if host == 0xFF { pt(c.from, dw) } else { self.root_on(host, c.from, seat, pa, pb, w) };
                let p2 = pt(c.to, dw);
                let pm = pt(c.mid, dw);
                let ctrl = [
                    2.0 * pm[0] - (p0[0] + p2[0]) * 0.5,
                    2.0 * pm[1] - (p0[1] + p2[1]) * 0.5,
                    2.0 * pm[2] - (p0[2] + p2[2]) * 0.5,
                ];
                let i0 = self.in_;
                let (nv, nu) = (self.noodle_nv(), self.sweep_nu());
                self.noodle(p0, ctrl, p2, c.w, c.taper, dw, nv, nu);
                let (ca, cb) = (self.u32_at(b + 4), self.u32_at(b + 8));
                let n = self.in_ - i0;
                self.group_push(i0, n, ca, cb);

                if self.u8_at(b + 1) & 2 != 0 {
                    let r = c.w * 2.2 * self.f32_at(b + 44) as f64;
                    let along = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
                    let i1 = self.in_;
                    let (mu, mv) = (self.mitt_u(), self.mitt_v());
                    let col = if self.u8_at(b + 1) & 4 != 0 {
                        let (pid, pk) = (self.u8_at(b + 3) as u32, self.f32_at(b + 28) as f64);
                        let (len, back) = (self.f32_at(b + 88) as f64, self.f32_at(b + 84) as f64);
                        self.hand_prof(p2, along, r, pid, pk, len, back, dw, mu, mv);
                        self.u32_at(b + 92)
                    } else {
                        self.mitt(p2, along, r, mu, mv);
                        self.u32_at(b + 4)
                    };
                    let n = self.in_ - i1;
                    self.group_push(i1, n, col, col);
                }
            } else if kind == 2 {
                let host = self.u8_at(b + 2) as usize;
                let i0 = self.in_;
                let h = self.host_profile(host, pa, pb, w);
                let (az, y, hh, bow) = (self.f32_at(b + 92) as f64, self.f32_at(b + 16) as f64,
                                        self.f32_at(b + 88) as f64, self.f32_at(b + 84) as f64);
                let (lu, lv) = (self.leaf_u(), self.leaf_v());
                self.leaf(h, az, y, c.w, hh, bow, ddw, lu, lv);
                let (ca, cb) = (self.u32_at(b + 4), self.u32_at(b + 8));
                let n = self.in_ - i0;
                self.group_push(i0, n, ca, cb);
            }
        }
        (self.vn / STRIDE) as u32
    }

    fn host_profile(&self, host: usize, pa: usize, pb: usize, w: f64) -> Host {
        if host == 0xFF || host >= self.n_parts() {
            return Host { x: 0.0, y0: 0.3, y1: 0.9, w: 0.16, dw: 1.0, prof: 255, k: 0.0 };
        }
        let b = self.parts_off() + host * PART;
        let c = self.resolve(host, pa, pb, w);
        Host {
            x: self.f32_at(b + 12) as f64,
            y0: self.f32_at(b + 16) as f64,
            y1: self.f32_at(b + 20) as f64,
            w: c.w,
            dw: self.f32_at(b + 32) as f64,
            prof: self.u8_at(b + 3) as u32,
            k: self.f32_at(b + 28) as f64,
        }
    }

    fn root_on(&self, host: usize, from: [f64; 3], seat: f64, pa: usize, pb: usize, w: f64) -> [f64; 3] {
        let h = self.host_profile(host, pa, pb, w);
        let e_az = from[1];
        let e_y = from[2];
        let t = clamp((e_y - h.y0) / fmax(h.y1 - h.y0, 1e-6), 0.0, 1.0);
        let rad = prof(h.prof, h.k, t) * h.w * seat;
        [h.x + e_az.sin() * rad, 1.0 - e_y, e_az.cos() * rad * h.dw]
    }

    // ── the surface primitives (mesh.rs) ───────────────────────────────────
    fn loft(&mut self, cx: f64, y0: f64, y1: f64, r_: f64, dw: f64, pid: u32, pk: f64, nu: usize, nv: usize) {
        let dy = y1 - y0;
        let base = self.vn / STRIDE;
        let e = 1.0 / (nv as f64 * 40.0);
        for iv in 0..=nv {
            let v = iv as f64 / nv as f64;
            let r = prof(pid, pk, v) * r_;
            let hi = if v + e > 1.0 { 1.0 } else { v + e };
            let lo = if v - e < 0.0 { 0.0 } else { v - e };
            let rp = (prof(pid, pk, hi) - prof(pid, pk, lo)) * r_ / (hi - lo);
            let yy = 1.0 - (y0 + dy * v);
            for iu in 0..=nu {
                let a = (iu as f64 / nu as f64) * PI * 2.0;
                let s = a.sin();
                let c = a.cos();
                let n = nrm([dw * dy * s, dw * rp, dy * c]);
                self.emit([cx + r * s, yy, r * c * dw], n, iu as f64 / nu as f64, v);
            }
        }
        self.quads(base, nu, nv);
    }

    fn tan_at(&self, i: usize, last: usize) -> [f64; 3] {
        let (a, b) = if i == 0 { (self.pts[1], self.pts[0]) }
                     else if i == last { (self.pts[last], self.pts[last - 1]) }
                     else { (self.pts[i + 1], self.pts[i - 1]) };
        nrm([a[0] - b[0], a[1] - b[1], a[2] - b[2]])
    }

    fn sweep(&mut self, npts: usize, r0: f64, r1: f64, dw: f64, nu: usize) {
        if npts < 2 { return; }
        let last = npts - 1;
        let mut t = self.tan_at(0, last);
        let mut u = nrm(cross(if t[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }, t));
        let mut v = cross(t, u);
        let base = self.vn / STRIDE;
        for i in 0..=last {
            let tt = i as f64 / last as f64;
            let p = self.pts[i];
            let tn = self.tan_at(i, last);
            let ax = cross(t, tn);
            let s = h3(ax);
            if s > 1e-6 {
                let k = nrm(ax);
                let th = (if s > 1.0 { 1.0 } else { s }).asin();
                let cs = th.cos();
                let sn = th.sin();
                let kd = k[0] * u[0] + k[1] * u[1] + k[2] * u[2];
                let kc = cross(k, u);
                u = nrm([
                    u[0] * cs + kc[0] * sn + k[0] * kd * (1.0 - cs),
                    u[1] * cs + kc[1] * sn + k[1] * kd * (1.0 - cs),
                    u[2] * cs + kc[2] * sn + k[2] * kd * (1.0 - cs),
                ]);
                v = cross(tn, u);
            }
            t = tn;
            let r = r0 + (r1 - r0) * tt;
            for iu in 0..=nu {
                let a = (iu as f64 / nu as f64) * PI * 2.0;
                let ca = a.cos();
                let sa = a.sin();
                let n = nrm([u[0] * ca + v[0] * sa, u[1] * ca + v[1] * sa, u[2] * ca + v[2] * sa]);
                self.emit([p[0] + n[0] * r, p[1] + n[1] * r, p[2] + n[2] * r * dw], n, iu as f64 / nu as f64, tt);
            }
        }
        self.quads(base, nu, last);
    }

    fn noodle(&mut self, p0: [f64; 3], c: [f64; 3], p2: [f64; 3], w: f64, taper: f64, dw: f64, nv: usize, nu: usize) {
        let nv = if nv + 1 > MAX_PTS { MAX_PTS - 1 } else { nv };
        for iv in 0..=nv {
            let t = iv as f64 / nv as f64;
            let m = 1.0 - t;
            self.pts[iv] = [
                m * m * p0[0] + 2.0 * m * t * c[0] + t * t * p2[0],
                m * m * p0[1] + 2.0 * m * t * c[1] + t * t * p2[1],
                m * m * p0[2] + 2.0 * m * t * c[2] + t * t * p2[2],
            ];
        }
        self.sweep(nv + 1, w, w * (1.0 - taper), dw, nu);
    }

    fn mitt(&mut self, tip: [f64; 3], along: [f64; 3], r: f64, nu: usize, nv: usize) {
        let base = self.vn / STRIDE;
        let t = nrm(if along[0] != 0.0 || along[1] != 0.0 || along[2] != 0.0 { along } else { [0.0, -1.0, 0.0] });
        let u = nrm(cross(if t[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }, t));
        let v = cross(t, u);
        let long = 1.30;
        let thin = 0.52;
        let c = [tip[0] + t[0] * r * 0.45, tip[1] + t[1] * r * 0.45, tip[2] + t[2] * r * 0.45];
        for iv in 0..=nv {
            let ph = (iv as f64 / nv as f64) * PI;
            let sr = ph.sin();
            let cr = ph.cos();
            for iu in 0..=nu {
                let a = (iu as f64 / nu as f64) * PI * 2.0;
                let sx = sr * a.cos();
                let sy = cr;
                let sz = sr * a.sin();
                let p = [
                    c[0] + u[0] * sx * r + t[0] * sy * r * long + v[0] * sz * r * thin,
                    c[1] + u[1] * sx * r + t[1] * sy * r * long + v[1] * sz * r * thin,
                    c[2] + u[2] * sx * r + t[2] * sy * r * long + v[2] * sz * r * thin,
                ];
                let n = nrm([
                    u[0] * sx + t[0] * sy / long + v[0] * sz / thin,
                    u[1] * sx + t[1] * sy / long + v[1] * sz / thin,
                    u[2] * sx + t[2] * sy / long + v[2] * sz / thin,
                ]);
                self.emit(p, n, iu as f64 / nu as f64, iv as f64 / nv as f64);
            }
        }
        self.quads(base, nu, nv);
    }

    fn hand_prof(&mut self, tip: [f64; 3], along: [f64; 3], r: f64, pid: u32, pk: f64, len: f64, back: f64,
                 dw: f64, nu: usize, nv: usize) {
        let base = self.vn / STRIDE;
        let t = nrm(if along[0] != 0.0 || along[1] != 0.0 || along[2] != 0.0 { along } else { [0.0, -1.0, 0.0] });
        let ua = nrm(cross(if t[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }, t));
        let va = cross(t, ua);
        let l = len * r;
        let e = 1.0 / (nv as f64 * 40.0);
        for iv in 0..=nv {
            let vv = iv as f64 / nv as f64;
            let rad = prof(pid, pk, vv) * r;
            let hi = if vv + e > 1.0 { 1.0 } else { vv + e };
            let lo = if vv - e < 0.0 { 0.0 } else { vv - e };
            let rp = (prof(pid, pk, hi) - prof(pid, pk, lo)) * r / (hi - lo);
            let s = l * vv - back * r;
            let k = if l.abs() < 1e-9 { 0.0 } else { -rp * dw / l };
            for iu in 0..=nu {
                let a = (iu as f64 / nu as f64) * PI * 2.0;
                let ca = a.cos();
                let sa = a.sin();
                self.emit(
                    [tip[0] + t[0] * s + va[0] * rad * ca + ua[0] * rad * dw * sa,
                     tip[1] + t[1] * s + va[1] * rad * ca + ua[1] * rad * dw * sa,
                     tip[2] + t[2] * s + va[2] * rad * ca + ua[2] * rad * dw * sa],
                    nrm([t[0] * k + ua[0] * sa + va[0] * dw * ca,
                         t[1] * k + ua[1] * sa + va[1] * dw * ca,
                         t[2] * k + ua[2] * sa + va[2] * dw * ca]),
                    iu as f64 / nu as f64, vv);
            }
        }
        self.quads(base, nu, nv);
    }

    fn leaf(&mut self, h: Host, az: f64, y: f64, w: f64, hh: f64, bow: f64, doc_dw: f64, nu: usize, nv: usize) {
        let has_host = h.prof != 255;
        let t0 = clamp((y - h.y0) / fmax(h.y1 - h.y0, 1e-6), 0.0, 1.0);
        let rad = if has_host { prof(h.prof, h.k, t0) * h.w } else { w };
        let (cx, cz) = if has_host { (h.x + az.sin() * rad, az.cos() * rad * h.dw) } else { (0.0, 0.0) };
        let base = self.vn / STRIDE;
        let spread = fmin(w / fmax(rad, 1e-6), 2.8);
        for iv in 0..=nv {
            let v = iv as f64 / nv as f64;
            let yy = y + hh * v;
            let mut rr = rad;
            if has_host {
                let t = clamp((yy - h.y0) / fmax(h.y1 - h.y0, 1e-6), 0.0, 1.0);
                rr = prof(h.prof, h.k, t) * h.w;
                if rr < rad * 0.25 { rr = rad * 0.25; }
            }
            let r = rr * (1.0 + bow * v);
            for iu in 0..=nu {
                let u = iu as f64 / nu as f64;
                let s = (u - 0.5) * 2.0;
                let a = az + s * spread * 0.5;
                let yout = 1.0 - yy;
                let (px, pz) = if has_host { (h.x + a.sin() * r * 1.04, a.cos() * r * 1.04 * h.dw) } else { (cx + s * w, cz) };
                let n0 = if has_host { [a.sin(), 0.26, a.cos() * h.dw] } else { [0.0, 0.26, doc_dw * 0.0 + 1.0] };
                self.emit([px, yout, pz], nrm(n0), u, v);
            }
        }
        self.quads(base, nu, nv);
    }
}
