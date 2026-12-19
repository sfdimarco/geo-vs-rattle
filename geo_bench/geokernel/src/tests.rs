// ═══════════════════════════════════════════════════════════════════════════
// Unit tests — the logic that can be wrong SILENTLY.
//
// The browser harnesses (validate · fuzz · sprint1) are the real proof, but they
// take minutes and need Chromium. These run in milliseconds and gate a commit.
//
// ⚠ The kernel is a pile of `static mut` by design, so every test that touches
//   the arena or the program serialises on one lock. Without it `cargo test`'s
//   thread pool races them and the failures are nondeterministic — which is the
//   worst kind of test.
// ═══════════════════════════════════════════════════════════════════════════
use crate::{arena, geo, mesh};
use std::sync::{Mutex, MutexGuard};

static LOCK: Mutex<()> = Mutex::new(());
fn guard() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

const HEADER: usize = 64;
const PART: usize = 96;

/// A minimal, valid one-solid program. `res` sets both loft resolutions.
fn minimal(res: u8) -> Vec<u8> {
    let nu = res as usize;
    let mv = (nu + 1) * (nu + 1);
    let mi = nu * nu * 6;
    let mut b = vec![0u8; HEADER + PART];
    b[0..4].copy_from_slice(&0x304F_4547u32.to_le_bytes()); // "GEO0"
    b[4..6].copy_from_slice(&0u16.to_le_bytes());           // version
    b[6..8].copy_from_slice(&1u16.to_le_bytes());           // loop
    b[8..10].copy_from_slice(&1u16.to_le_bytes());          // n_parts
    b[10..12].copy_from_slice(&0u16.to_le_bytes());         // n_poses
    b[12..14].copy_from_slice(&0u16.to_le_bytes());         // n_beats
    b[14..16].copy_from_slice(&1u16.to_le_bytes());         // n_solids
    b[22] = res; b[23] = res;                               // loft_u, loft_v
    b[24] = 4; b[25] = 4; b[26] = 4; b[27] = 4; b[28] = 4; b[29] = 4;
    b[32..36].copy_from_slice(&1.0f32.to_le_bytes());       // dw
    b[36..40].copy_from_slice(&1.0f32.to_le_bytes());       // plan_end
    b[40..44].copy_from_slice(&(mv as u32).to_le_bytes());  // max_verts
    b[44..48].copy_from_slice(&(mi as u32).to_le_bytes());  // max_idx
    b[48..52].copy_from_slice(&(HEADER as u32).to_le_bytes());
    b[52..56].copy_from_slice(&((HEADER + PART) as u32).to_le_bytes());
    b[56..60].copy_from_slice(&((HEADER + PART) as u32).to_le_bytes());
    b[60..64].copy_from_slice(&((HEADER + PART) as u32).to_le_bytes());

    let p = HEADER;
    b[p] = 0;        // solid
    b[p + 1] = 0;    // flags
    b[p + 2] = 0xFF; // no host
    b[p + 3] = 0;    // sphere
    for (i, v) in [0.0f32, 0.1, 0.9, 0.25, 0.0, 1.0, 0.0, 1.0, 1.0].iter().enumerate() {
        b[p + 12 + i * 4..p + 16 + i * 4].copy_from_slice(&v.to_le_bytes());
    }
    b
}

fn load(bytes: &[u8]) -> i32 {
    unsafe {
        geo::BIN[..bytes.len()].copy_from_slice(bytes);
        geo::load(bytes.len())
    }
}

// ── the profile generators ────────────────────────────────────────────────
#[test]
fn profiles_hit_their_endpoints() {
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-12, "{a} != {b}");
    near(mesh::prof(0, 0.0, 0.0), 0.0);            // sphere pinches to a pole
    near(mesh::prof(0, 0.0, 1.0), 0.0);
    near(mesh::prof(0, 0.0, 0.5), 1.0);            // and is widest at the middle
    near(mesh::prof(2, 0.33, 0.0), 0.33);          // cone starts at its top
    near(mesh::prof(2, 0.33, 1.0), 1.0);
    near(mesh::prof(1, 0.4, 0.5), 0.6);            // pinch takes k out of the waist
    near(mesh::prof(1, 0.4, 0.0), 1.0);
    near(mesh::prof(6, 0.0, 0.5), 1.0);            // tube is a tube
    near(mesh::prof(3, 0.35, 0.5), 1.0);           // slab is flat through the middle
    near(mesh::prof(3, 0.35, 0.0), 0.0);           // and round at the ends
}

#[test]
fn profiles_clamp_outside_the_unit_interval() {
    // ⚠ a leaf reads its host's profile ABOVE and BELOW the host's own span
    assert_eq!(mesh::prof(0, 0.0, -3.0), mesh::prof(0, 0.0, 0.0));
    assert_eq!(mesh::prof(2, 0.5, 9.0), mesh::prof(2, 0.5, 1.0));
    assert!(mesh::prof(5, 0.0, -1.0).is_finite());
    assert!(mesh::prof(4, 0.0, 2.0).is_finite());
}

// ── the bounds arithmetic that the fuzz caught ────────────────────────────
#[test]
fn grid_bounds_saturate_instead_of_wrapping() {
    // ⚠⚠ THE REGRESSION TEST FOR THE HOLE THE FUZZ FOUND.
    //   usize is 32-bit on wasm32, so a plain multiply here lands on a SMALL
    //   number that then passes the arena check — a bounded VM talked out of
    //   its bound by arithmetic.
    assert_eq!(arena::grid_verts(4, 4), 25);
    assert_eq!(arena::grid_idx(4, 4), 96);
    // the widest a header field can go today
    assert_eq!(arena::grid_verts(255, 255), 65_536);
    // and TOTALITY: no input panics, none wraps. `nu + 1` is the one that bit.
    assert_eq!(arena::grid_verts(usize::MAX, usize::MAX), usize::MAX);
    assert_eq!(arena::grid_verts(usize::MAX, 0), usize::MAX);
    assert_eq!(arena::grid_verts(0, usize::MAX), usize::MAX);
    assert_eq!(arena::grid_idx(usize::MAX, usize::MAX), usize::MAX);
}

#[test]
fn a_header_that_cannot_fit_the_arena_is_refused() {
    let _g = guard();
    // the largest thing a header can even ask for: every count and every
    // resolution at its field maximum
    let mut b = minimal(4);
    b[14..16].copy_from_slice(&65535u16.to_le_bytes());   // n_solids
    b[16..18].copy_from_slice(&65535u16.to_le_bytes());   // n_limbs
    b[18..20].copy_from_slice(&65535u16.to_le_bytes());   // n_hands
    b[20..22].copy_from_slice(&65535u16.to_le_bytes());   // n_leaves
    for i in 22..30 { b[i] = 255; }
    let mv = unsafe {
        geo::BIN[..b.len()].copy_from_slice(&b);
        geo::max_verts_from_header()
    };
    assert!(mv > arena::MAX_VERTS,
            "the biggest header a file can express must not land under the arena ceiling ({mv})");
    assert_eq!(load(&b), -5, "an impossible ceiling must be refused");
}

// ── load: every rejection path, by code ───────────────────────────────────
#[test]
fn load_accepts_a_minimal_program() {
    let _g = guard();
    assert_eq!(load(&minimal(4)), 0);
    unsafe {
        assert!(geo::LOADED);
        assert_eq!(geo::max_verts_from_header(), 25);
        assert_eq!(geo::max_idx_from_header(), 96);
    }
}

#[test]
fn load_rejects_with_the_documented_codes() {
    let _g = guard();

    assert_eq!(load(&[0u8; 8]), -1, "too short for a header");

    let mut b = minimal(4);
    b[0] = 0;
    assert_eq!(load(&b), -2, "bad magic");

    let mut b = minimal(4);
    b[4..6].copy_from_slice(&7u16.to_le_bytes());
    assert_eq!(load(&b), -3, "unsupported version");

    let mut b = minimal(4);
    b[48..52].copy_from_slice(&9_000_000u32.to_le_bytes());
    assert_eq!(load(&b), -4, "a section outside the binary");

    let mut b = minimal(4);
    b[40..44].copy_from_slice(&(25u32 + 1).to_le_bytes());
    assert_eq!(load(&b), -5, "a header lying about its own ceiling");

    let mut b = minimal(4);
    b[HEADER + 2] = 9;              // host index past n_parts
    assert_eq!(load(&b), -6, "a host index out of range");

    let mut b = minimal(4);
    b[14..16].copy_from_slice(&2u16.to_le_bytes());   // says 2 solids, has 1
    assert_eq!(load(&b), -5, "the ceiling no longer matches the counts");

    let mut b = minimal(4);
    b[HEADER] = 1;                  // a limb, but the header still says solid
    assert_eq!(load(&b), -7, "kind counts disagreeing with the part table");
}

#[test]
fn a_program_with_no_poses_and_no_plan_still_builds() {
    let _g = guard();
    assert_eq!(load(&minimal(4)), 0);
    unsafe {
        arena::OVERFLOW = 0;
        let n = geo::build(0.0);
        assert_eq!(n, 25, "one 4×4 loft is exactly (4+1)²");
        assert_eq!(n as usize, geo::max_verts_from_header(), "the bound is tight");
        assert_eq!(arena::IN_, 96);
        assert_eq!(arena::OVERFLOW, 0);
        assert_eq!(geo::GROUP_N, 1);
    }
}

#[test]
fn build_is_deterministic_and_time_only_moves_the_pose() {
    let _g = guard();
    assert_eq!(load(&minimal(6)), 0);
    unsafe {
        let n0 = geo::build(0.0);
        let first: Vec<f32> = arena::VBUF[..n0 as usize * 8].to_vec();
        // no poses, so no time can change the geometry
        for t in [0.0f32, 0.37, 9.9, -4.2, f32::MAX, f32::MIN] {
            let n = geo::build(t);
            assert_eq!(n, n0, "vertex count moved at t={t}");
            assert_eq!(&arena::VBUF[..n as usize * 8], &first[..], "geometry moved at t={t}");
        }
    }
}

#[test]
fn a_hostile_time_cannot_break_the_bound() {
    let _g = guard();
    assert_eq!(load(&minimal(8)), 0);
    unsafe {
        arena::OVERFLOW = 0;
        let ceil = geo::max_verts_from_header() as u32;
        for t in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1e30, -1e30] {
            let n = geo::build(t);
            assert!(n <= ceil, "t={t} wrote {n} past the ceiling {ceil}");
        }
        assert_eq!(arena::OVERFLOW, 0);
    }
}

#[test]
fn building_before_loading_emits_nothing() {
    let _g = guard();
    unsafe {
        geo::LOADED = false;
        arena::OVERFLOW = 0;
        assert_eq!(geo::build(1.0), 0, "an unloaded VM must not emit geometry");
        assert_eq!(arena::OVERFLOW, 0);
    }
}

// ── the arena's own alarm ─────────────────────────────────────────────────
#[test]
fn the_arena_refuses_and_counts_instead_of_writing_past_its_end() {
    let _g = guard();
    unsafe {
        arena::reset();
        arena::OVERFLOW = 0;
        arena::VN = arena::MAX_VERTS * arena::STRIDE - arena::STRIDE;
        arena::push([1.0, 2.0, 3.0], [0.0, 0.0], [0.0, 1.0, 0.0]);   // the last slot
        assert_eq!(arena::OVERFLOW, 0);
        arena::push([9.0, 9.0, 9.0], [0.0, 0.0], [0.0, 1.0, 0.0]);   // one too many
        assert_eq!(arena::OVERFLOW, 1, "an overrun must be COUNTED, never silent");
        arena::reset();
        arena::OVERFLOW = 0;
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// v0.1 — A HAND THAT CARRIES A PROFILE
//
// The bug this closes: a `solid` has a fixed x/y and no parent, and POSE_KEYS
// is limb-only, so a boot modelled as a solid COULD NOT BE KEYED IN ANY POSE.
// Two parts were agreeing about a coordinate and one of them moved — measured
// as a 0.094 gap when the stomp lifted the leg.
//
// A hand has no position of its own. It is placed at the limb's RESOLVED tip
// every frame, so the claim below is not "it usually stays on": it is that the
// distance from tip to foot is a CONSTANT the cast declares, whatever the limb
// does. That is the whole difference between attachment and agreement.
// ═══════════════════════════════════════════════════════════════════════════

/// A solid plus one limb that carries a hand. Resolutions are 4 everywhere, so
/// every group is a 5x5 grid and ring vertex `iu` and `iu+2` are ANTIPODAL —
/// their midpoint is the ring's axis point EXACTLY, with no closure bias.
fn limb_with_hand(profiled: bool, prof_id: u8, back: f32, len: f32) -> Vec<u8> {
    const N: usize = 2;
    let g = 5 * 5;                       // grid_verts(4, 4)
    let mut b = vec![0u8; HEADER + N * PART];
    b[0..4].copy_from_slice(&0x304F_4547u32.to_le_bytes());
    b[6..8].copy_from_slice(&1u16.to_le_bytes());           // loop
    b[8..10].copy_from_slice(&(N as u16).to_le_bytes());    // n_parts
    b[14..16].copy_from_slice(&1u16.to_le_bytes());         // n_solids
    b[16..18].copy_from_slice(&1u16.to_le_bytes());         // n_limbs
    b[18..20].copy_from_slice(&1u16.to_le_bytes());         // n_hands
    for i in 22..30 { b[i] = 4; }                           // every resolution
    b[32..36].copy_from_slice(&1.0f32.to_le_bytes());       // doc dw
    b[36..40].copy_from_slice(&1.0f32.to_le_bytes());       // plan_end
    b[40..44].copy_from_slice(&((3 * g) as u32).to_le_bytes());
    b[44..48].copy_from_slice(&((3 * 4 * 4 * 6) as u32).to_le_bytes());
    b[48..52].copy_from_slice(&(HEADER as u32).to_le_bytes());
    let end = (HEADER + N * PART) as u32;
    b[52..56].copy_from_slice(&end.to_le_bytes());
    b[56..60].copy_from_slice(&end.to_le_bytes());
    b[60..64].copy_from_slice(&end.to_le_bytes());

    // part 0 — the host solid
    let p = HEADER;
    b[p] = 0; b[p + 2] = 0xFF; b[p + 3] = 0;
    for (i, v) in [0.0f32, 0.1, 0.9, 0.25, 0.0, 1.0, 0.0, 1.0, 1.0].iter().enumerate() {
        b[p + 12 + i * 4..p + 16 + i * 4].copy_from_slice(&v.to_le_bytes());
    }

    // part 1 — a limb carrying a hand, rooted at its own `from` (no host)
    let p = HEADER + PART;
    b[p] = 1;
    b[p + 1] = 2 | if profiled { 4 } else { 0 };
    b[p + 2] = 0xFF;
    b[p + 3] = if profiled { prof_id } else { 6 };
    //          x    y0   y1   w     profK  dw   taper seat handScale
    for (i, v) in [0.0f32, 0.0, 0.0, 0.02, 0.35, 1.0, 0.0, 1.0, 1.0].iter().enumerate() {
        b[p + 12 + i * 4..p + 16 + i * 4].copy_from_slice(&v.to_le_bytes());
    }
    let pi2 = -core::f32::consts::FRAC_PI_2;
    for (off, e) in [(48usize, [0.10f32, pi2, 0.50]), (60, [0.10, pi2, 0.65]), (72, [0.10, pi2, 0.80])] {
        for (i, v) in e.iter().enumerate() {
            b[p + off + i * 4..p + off + 4 + i * 4].copy_from_slice(&v.to_le_bytes());
        }
    }
    b[p + 84..p + 88].copy_from_slice(&back.to_le_bytes());   // hand back-offset, in r
    b[p + 88..p + 92].copy_from_slice(&len.to_le_bytes());    // hand length, in r
    b[p + 92..p + 96].copy_from_slice(&0x00FF_00u32.to_le_bytes()); // its own colour
    b
}

/// The axis point of ring `row` in the group whose first vertex is `base`,
/// from two ANTIPODAL vertices — exact, unlike a centroid over a closed ring.
fn axis_point(base: usize, row: usize) -> [f64; 3] {
    unsafe {
        let a = (base + row * 5) * arena::STRIDE;
        let c = (base + row * 5 + 2) * arena::STRIDE;
        [((arena::VBUF[a] + arena::VBUF[c]) * 0.5) as f64,
         ((arena::VBUF[a + 1] + arena::VBUF[c + 1]) * 0.5) as f64,
         ((arena::VBUF[a + 2] + arena::VBUF[c + 2]) * 0.5) as f64]
    }
}
fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

const LIMB_BASE: usize = 25;   // after the solid's 5x5
const HAND_BASE: usize = 50;   // after the limb's 5x5
const HAND_R: f64 = 0.02 * 2.2 * 1.0;

#[test]
fn a_profiled_hand_sits_on_the_limb_tip_wherever_the_tip_GOES() {
    let _g = guard();
    // ⭐ THE CLAIM. The tip is moved between loads — a different reach, a
    //   different height, a different side — and the foot's near cap stays
    //   EXACTLY `back * r` behind it every time. Not "close": constant.
    let back = 0.5f32;
    for (r, y) in [(0.10f32, 0.80f32), (0.30, 0.55), (0.02, 0.98), (0.22, 0.31)] {
        let mut b = limb_with_hand(true, 3, back, 3.0);
        let p = HEADER + PART;
        b[p + 72..p + 76].copy_from_slice(&r.to_le_bytes());   // to.r
        b[p + 80..p + 84].copy_from_slice(&y.to_le_bytes());   // to.y
        assert_eq!(load(&b), 0, "to = ({r}, {y})");
        unsafe { geo::build(0.0) };
        let d = dist(axis_point(LIMB_BASE, 4), axis_point(HAND_BASE, 0));
        assert!((d - back as f64 * HAND_R).abs() < 1e-6,
                "foot drifted to {d} from the tip at to = ({r}, {y})");
    }
}

#[test]
fn a_hands_length_is_the_length_the_cast_declared() {
    let _g = guard();
    // tube, so the profile is flat and the far cap is a real ring rather than
    // a pole — the span from near cap to far cap must be exactly `len * r`
    for len in [1.0f32, 2.6, 4.0] {
        let b = limb_with_hand(true, 6, 0.5, len);
        assert_eq!(load(&b), 0);
        unsafe { geo::build(0.0) };
        let span = dist(axis_point(HAND_BASE, 0), axis_point(HAND_BASE, 4));
        assert!((span - len as f64 * HAND_R).abs() < 1e-6, "len {len} gave a span of {span}");
    }
}

#[test]
fn the_profile_flag_actually_changes_the_hand() {
    let _g = guard();
    // a flag the VM accepts and then ignores is the fail-open shape this
    // project keeps meeting — so prove the mitt and the slab are not the same
    let mitt = { assert_eq!(load(&limb_with_hand(false, 0, 0.85, 2.6)), 0);
                 unsafe { geo::build(0.0); arena::VBUF[HAND_BASE * 8..(HAND_BASE + 25) * 8].to_vec() } };
    let slab = { assert_eq!(load(&limb_with_hand(true, 3, 0.85, 2.6)), 0);
                 unsafe { geo::build(0.0); arena::VBUF[HAND_BASE * 8..(HAND_BASE + 25) * 8].to_vec() } };
    assert_ne!(mitt, slab, "the profile flag was accepted and then ignored");
}

#[test]
fn a_hand_profile_is_refused_where_it_has_no_meaning() {
    let _g = guard();
    // on a limb with no hand
    let mut b = limb_with_hand(true, 3, 0.5, 2.6);
    let p = HEADER + PART;
    b[p + 1] = 4;                                   // profiled, but no hand
    // ⚠ n_hands is deliberately LEFT AT 1 so the ceiling still matches the
    //   header. Zeroing it makes the load fail at -5 (the ceiling check, which
    //   runs first) and the test would pass for the wrong reason.
    assert_eq!(load(&b), -6, "a profiled hand on a limb that has no hand");

    // on a solid
    let mut b = limb_with_hand(true, 3, 0.5, 2.6);
    b[HEADER + 1] = 4;
    assert_eq!(load(&b), -6, "a profiled hand on a solid");

    // and the profile id is still bounded
    let mut b = limb_with_hand(true, 3, 0.5, 2.6);
    b[HEADER + PART + 3] = 7;
    assert_eq!(load(&b), -6, "profile id 7");
}


// Regression: a host-supplied length past the program buffer is an error code.
#[test]
fn a_length_past_the_program_buffer_is_refused_not_a_panic() {
    let _g = guard();
    let mut p = minimal(4);
    // parts table placed just past the 1 MiB program buffer
    let po = (geo::MAX_BIN + 4) as u32;
    p[48..52].copy_from_slice(&po.to_le_bytes());
    p[52..56].copy_from_slice(&po.to_le_bytes());
    p[56..60].copy_from_slice(&po.to_le_bytes());
    unsafe { geo::BIN[..64].copy_from_slice(&p[..64]); }
    let r = std::panic::catch_unwind(|| unsafe { geo::load(geo::MAX_BIN + 200) });
    assert!(matches!(r, Ok(c) if c != 0), "geo_load(len > capacity) must return an error code, got {r:?}");
}

// ═══════════════════════════════════════════════════════════════════════════
// Regression: an `off` part is not counted by load, so a pose must not be able
// to switch it back on — otherwise build() writes past the header's ceiling.
// ═══════════════════════════════════════════════════════════════════════════
fn off_part_reanimated_by_pose() -> Vec<u8> {
    const CHAN: usize = 48;
    const BEAT: usize = 24;
    let mut b = minimal(8);
    // two parts: part 0 is the counted solid, part 1 is a solid marked `off`
    b.resize(HEADER + 2 * PART, 0);
    b.copy_within(HEADER..HEADER + PART, HEADER + PART);
    b[HEADER + PART + 1] = 1;                              // flag 1 = off
    b[8..10].copy_from_slice(&2u16.to_le_bytes());         // n_parts
    b[10..12].copy_from_slice(&2u16.to_le_bytes());        // n_poses
    b[12..14].copy_from_slice(&2u16.to_le_bytes());        // n_beats
    b[6..8].copy_from_slice(&0u16.to_le_bytes());          // no loop
    let so = b.len();
    b.resize(so + 2 * 2 * CHAN, 0);
    b[so + CHAN] = 32;                                     // pose 0, part 1: sets `off`
    let lo = b.len();
    b.resize(lo + 2 * BEAT, 0);
    b[lo..lo + 2].copy_from_slice(&0u16.to_le_bytes());    // beat 0 → pose 0 at t=0
    b[lo + 4..lo + 8].copy_from_slice(&0.0f32.to_le_bytes());
    b[lo + BEAT..lo + BEAT + 2].copy_from_slice(&1u16.to_le_bytes()); // beat 1 → pose 1 at t=1
    b[lo + BEAT + 4..lo + BEAT + 8].copy_from_slice(&1.0f32.to_le_bytes());
    b[52..56].copy_from_slice(&(so as u32).to_le_bytes());
    b[56..60].copy_from_slice(&(lo as u32).to_le_bytes());
    b
}

#[test]
fn a_pose_cannot_switch_on_a_part_the_ceiling_did_not_count() {
    let _g = guard();
    let p = off_part_reanimated_by_pose();
    assert_eq!(load(&p), 0);
    unsafe {
        arena::OVERFLOW = 0;
        let ceil = geo::max_verts_from_header() as u32;
        for t in [0.0f32, 0.25, 0.5, 0.75, 0.9, 1.0] {
            let n = geo::build(t);
            assert!(n <= ceil, "t={t} wrote {n} verts past the declared ceiling {ceil}");
            assert!(geo::GROUP_N <= 1, "t={t} emitted a part load counted as off");
        }
    }
}


// Regression: a grid whose vertices the arena refused must not get indices —
// they would point at vertices that were never written this frame.
#[test]
fn a_grid_the_arena_could_not_hold_gets_no_indices() {
    let _g = guard();
    unsafe {
        arena::reset();
        arena::OVERFLOW = 0;
        let base = arena::MAX_VERTS - 4;
        arena::VN = base * arena::STRIDE;
        for _ in 0..9 {                                   // a 2x2 grid is 9 vertices
            arena::push([0.0; 3], [0.0; 2], [0.0, 1.0, 0.0]);
        }
        assert!(arena::OVERFLOW > 0, "the arena must have refused some vertices");
        arena::quads(base, 2, 2);
        assert_eq!(arena::IN_, 0, "indices were written for vertices the arena refused");
        arena::reset();
        arena::OVERFLOW = 0;
    }
}

// Regression: the sprint-0 entry point takes `tiles` from the host. A count
// whose grid cannot fit is refused at once instead of wrapping or spinning.
#[test]
fn hello_refuses_a_tile_count_the_arena_cannot_hold() {
    let _g = guard();
    unsafe {
        arena::OVERFLOW = 0;
        assert_eq!(crate::build_hello(u32::MAX), 0);
        assert_eq!(crate::build_hello(112), 0, "112 tiles is 263,473 vertices, past the arena");
        assert!(arena::OVERFLOW > 0);
        arena::OVERFLOW = 0;
        assert!(crate::build_hello(6) > 0, "a normal tile count still builds");
        assert_eq!(arena::OVERFLOW, 0);
        assert_eq!(arena::IN_, crate::hello::max_idx(6));
    }
    assert!(crate::bound_hello(u32::MAX) >= arena::MAX_VERTS as u32);
}

// Regression: a zero resolution divides by zero in the primitives (NaN mesh).
#[test]
fn a_zero_resolution_is_refused() {
    let _g = guard();
    assert_eq!(load(&minimal(0)), -5);
    assert_eq!(load(&minimal(1)), 0, "the smallest real grid still loads");
}

// The `off` merge follows the spec: a cleared bit says nothing, so a part
// authored ON is still switched off by a pose that sets the bit.
#[test]
fn a_pose_can_still_switch_off_a_part_authored_on() {
    const CHAN: usize = 48;
    let _g = guard();
    let mut p = off_part_reanimated_by_pose();
    p[HEADER + PART + 1] = 0;                              // part 1 authored ON
    p[14..16].copy_from_slice(&2u16.to_le_bytes());        // both solids count
    let mv = 2 * 81u32; let mi = 2 * 8 * 8 * 6u32;
    p[40..44].copy_from_slice(&mv.to_le_bytes());
    p[44..48].copy_from_slice(&mi.to_le_bytes());
    let so = u32::from_le_bytes([p[52], p[53], p[54], p[55]]) as usize;
    assert_eq!(p[so + CHAN], 32, "pose 0 sets off on part 1");
    assert_eq!(load(&p), 0);
    unsafe {
        assert_eq!(geo::build(0.0), 81, "pose 0: part 1 is off");
        assert_eq!(geo::build(1.0), 162, "pose 1 says nothing: part 1 is on as authored");
    }
}
