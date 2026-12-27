//! Routes: how many followers they hold, their waypoints, and the junctions between them.
//!
//! A route is 16 bytes: closed flags (3 bits), step count, first step (u16), room, a byte,
//! followers on it, a byte, junction (i16, -1 for none). A step is 4 bytes: pace, place, turn and
//! height mode, then x and z of 12 bits each; steps with the top bit set are 8-byte actions.
//! A junction is 8 bytes: choice (-1 at random, -2 the next open one), current, first entry of the
//! list of routes (i16), count.
use crate::{host::Host, motion, object::KIND, route, sequence, sweep};

const NO_ROUTE: u32 = 0xf000_0000;
const NOWHERE: u16 = 0x4000;
const ROUTES: u32 = 0x8008_8818;
const STEPS: u32 = 0x8008_8820;
const JUNCTIONS: u32 = 0x8008_8828;
const CHOICES: u32 = 0x8008_8830;

fn record(w: &mut impl Host, id: u32) -> Option<u32> { let k = motion::surface_direction(w, id); if k == NO_ROUTE { None } else { Some(w.r32(ROUTES) + k * 16) } }
fn choice(w: &mut impl Host, j: u32, k: i32) -> u32 { let t = w.r32(CHOICES); let e = w.i16(j + 2) + k; w.u16(t.wrapping_add((e * 2) as u32)) }
fn open(w: &mut impl Host, route: u32) -> bool { let r = w.r32(ROUTES) + route * 16; w.r8(r) & 7 == 0 && w.u8(r + 6) + 1 < w.u8(r + 4) }

/// Change a route: skip its pauses, or open and close it. (0x800297e0)
pub fn change(w: &mut impl Host, _: u32, id: u32, e: u32) -> u32 {
    let Some(r) = record(w, id) else { return !0 };
    let v = w.r8(r);
    match w.r8(e) & 0x7f {
        0x32 => { w.call(0x8002_a264, &[id]); }
        0x33 => w.w8(r, v & 0xfe),
        0x34 => w.w8(r, v | 1),
        0x35 => w.w8(r, v & 0xfd),
        0x36 => w.w8(r, v | 2),
        0x37 => w.w8(r, v | 4),
        _ => {}
    }
    0
}
/// Join a route if there is room. (0x80029b3c)
pub fn join(w: &mut impl Host, _: u32, route: u32) -> u32 {
    let r = w.r32(ROUTES) + (route & 0xffff) * 16;
    let n = w.r8(r + 6);
    if n >= w.r8(r + 4) { return NO_ROUTE; }
    w.w8(r + 6, n + 1);
    id_of(w, route)
}
/// (0x80029ec4)
pub fn id_of(_: &mut impl Host, route: u32) -> u32 { (route & 0xffff) << 13 | 0x1200 }
/// (0x80029b90)
pub fn leave(w: &mut impl Host, o: u32, id: u32) -> u32 {
    w.w32(o + 0x60, NO_ROUTE);
    if let Some(r) = record(w, id) { let n = w.r8(r + 6); if n != 0 { w.w8(r + 6, n - 1); return 0; } }
    !0
}
/// Take a whole formation off its route. (0x8003ea04)
pub fn leave_all(w: &mut impl Host, o: u32) {
    if w.u16(o + 0x66) & 8 != 0 {
        let mut n = w.r32(o + 0x80);
        while n != 0 { let id = w.r32(n + 0x60); w.call(0x8002_9b90, &[n, id]); n = w.r32(n + 0x80); }
    }
    let id = w.r32(o + 0x60);
    w.call(0x8002_9b90, &[o, id]);
}
/// Step before this one that is a waypoint. (0x80029c3c)
pub fn step_before(w: &mut impl Host, id: u32, mut step: u32) -> u32 {
    let Some(r) = record(w, id) else { return 0xffff };
    if step < 2 { return if step == 1 { 0 } else { 0xffff }; }
    loop {
        step -= 2;
        let p = w.r32(STEPS) + (w.u16(r + 2) + step) * 4;
        if w.r8(p) & 0x80 == 0 { return step + 1; }
        if step <= 2 { return 0xffff; }
    }
}
/// Step after this one that is a waypoint. (0x80029cf0)
pub fn step_after(w: &mut impl Host, id: u32, step: u32) -> u32 {
    let Some(r) = record(w, id) else { return 0xffff };
    let mut n = step.wrapping_add(1);
    let mut p = w.r32(STEPS).wrapping_add(w.u16(r + 2).wrapping_add(n).wrapping_mul(4));
    let last = w.u8(r + 1);
    while w.r8(p) & 0x80 != 0 && n < last { p += 8; n += 2; }
    if n < last || w.i16(r + 8) != -1 { n } else { 0xffff }
}
/// Position of a step, which may lie on the next route. (0x80029da4)
pub fn waypoint(w: &mut impl Host, id: u32, mut step: u32, x: u32, z: u32) {
    let r = if step == 0xffff { None } else { record(w, id) };
    let Some(mut r) = r else { w.w16(x, NOWHERE); w.w16(z, NOWHERE); return };
    let n = w.u8(r + 1);
    if step >= n {
        let j = w.i16(r + 8);
        if j == -1 { w.w16(x, NOWHERE); w.w16(z, NOWHERE); return; }
        let j = w.r32(JUNCTIONS).wrapping_add((j * 8) as u32);
        step -= n;
        let k = w.i8(j + 1);
        r = w.r32(ROUTES) + choice(w, j, k) * 16;
    }
    let p = w.r32(STEPS) + (w.u16(r + 2) + step) * 4;
    let v = unpack(w, p);
    w.w16(x, v.0 as u16);
    w.w16(z, v.1 as u16);
}
fn unpack(w: &mut impl Host, p: u32) -> (i32, i32) {
    let v = w.u8(p + 1) << 16 | w.u8(p + 2) << 8 | w.u8(p + 3);
    ((v >> 11 & 0x1ffe) as i32, 0x2000 - ((v & 0xfff) * 2) as i32)
}
/// (0x8002a1bc)
pub fn step_position(w: &mut impl Host, p: u32, x: u32, z: u32) { let v = unpack(w, p); w.set(z, v.1); w.set(x, v.0); }
/// (0x8002a1a8)
pub fn is_junction(_: &mut impl Host, id: u32) -> bool { id >> 9 & 15 == 10 }
/// (0x8002a16c)
pub fn number(w: &mut impl Host, id: u32) -> u32 { if is_junction(w, id) { id >> 13 & 0xfff } else { NO_ROUTE } }
/// Set which way a junction leads. (0x8002a0a0)
pub fn set_choice(w: &mut impl Host, _: u32, id: u32, e: u32) -> u32 {
    let k = number(w, id);
    if k != NO_ROUTE && w.r8(e) & 0x7f == 0x29 { let j = w.r32(JUNCTIONS) + k * 8; let v = w.r8(e + 2); w.w8(j, v); }
    0
}
/// Choose the next route; is it open? (0x8002a448)
pub fn choose(w: &mut impl Host, j: u32) -> bool {
    let (mode, n) = (w.i8(j), w.i8(j + 4));
    let next = match mode {
        -1 => {
            let k = sequence::random_below(w, n);
            w.w8(j + 1, k as u8);
            let r = choice(w, j, k);
            if !open(w, r) {
                w.w8(j, 0xfe);
                w.call(0x8002_a448, &[j]);
                w.w8(j, 0xff);
            }
            // The original then reads the entry before the first, as for a fixed choice of -1.
            w.w8(j + 1, 0xff);
            choice(w, j, -1)
        }
        -2 => {
            let old = w.i8(j + 1);
            let mut k = old;
            loop {
                k += 1;
                if k >= n { k = 0; }
                let r = choice(w, j, k);
                if open(w, r) || k == old { w.w8(j + 1, k as u8); break r; }
            }
        }
        _ => { w.w8(j + 1, mode as u8); choice(w, j, mode) }
    };
    open(w, next)
}
/// Choose the leader's route if it is open. (0x8002a610)
pub fn choose_leader(w: &mut impl Host, j: u32, o: u32) -> u32 {
    let mut leader = w.r32(o + 0x7c);
    while leader != 0 && w.u16(leader + 0x66) & 8 == 0 { leader = w.r32(leader + 0x7c); }
    if leader != 0 {
        let id = w.r32(leader + 0x60);
        let want = motion::surface_direction(w, id);
        for k in 0..w.i8(j + 4) {
            let r = choice(w, j, k);
            if r == want { if open(w, r) { w.w8(j + 1, k as u8); return 1; } break; }
        }
    }
    w.call(0x8002_a448, &[j])
}
/// Is an object on this route? (0x8002a210)
pub fn follows(w: &mut impl Host, o: u32, id: u32) -> bool { let k = w.r32(o + KIND); w.r32(k + 0x14) & 6 != 0 && w.r32(o + 0x60) == id }
/// (0x8002a244)
pub fn skip_pause(w: &mut impl Host, o: u32) -> u32 { let v = w.r8(o + 0x74); if v != 0 { w.w8(o + 0x74, v - 1); } 0 }
/// Lower the pace mark of every step, and of the followers there now. (0x8002a264)
pub fn lower_pace(w: &mut impl Host, id: u32) {
    let Some(r) = record(w, id) else { return };
    let mut n = w.u16(r + 2);
    let end = n + w.u8(r + 1);
    let mut p = w.r32(STEPS) + n * 4;
    let (mut x, mut z) = ((0, 0), (0, 0));
    let widen = |r: &mut (i32, i32), v: i32| if v < r.0 { r.0 = v } else if v > r.1 { r.1 = v };
    while n < end {
        let b = w.r8(p);
        if b & 0x80 != 0 { p += 8; n += 2; continue; }
        let pace = b >> 5 & 3;
        if pace != 0 { w.w8(p, b & 0x9f | (pace - 1) << 5); }
        let v = unpack(w, p);
        widen(&mut x, v.0);
        widen(&mut z, v.1);
        p += 4;
        n += 1;
    }
    if w.r8(r + 6) == 0 { return; }
    let reach = (x.1 - x.0).max(z.1 - z.0);
    sweep::visit_near(w, (x.0 + x.1) / 2 << 12, (z.0 + z.1) / 2 << 12, reach << 12, 0x8002_a210, id, 0x8002_a244, id, 0);
}
/// Give way to another vehicle in front. Returns whether that settles the meeting. (0x8003d7a4)
pub fn give_way(w: &mut impl Host, o: u32, _: u32, mut other: u32) -> u32 {
    use crate::{flight, list, object::{self, ANGLE, CARRIER, FLAGS, ID, POS}};
    /// The object being moved this frame and where it came from.
    const MOVING: u32 = 0x8007_e5fc;
    const CAME_FROM: u32 = 0x8009_10b0;
    const TURN: u32 = 0xfff_ffff;
    const DUDE: u32 = u32::from_be_bytes(*b"DUDE");
    let route = w.r32(o + 0x60);
    if route == 0 || route == NO_ROUTE { return 0; }
    let carrier = w.r32(other + CARRIER);
    if carrier != w.r32(other + ID) { other = list::by_id(w, carrier); }
    if object::kind_flags(w, other) & 6 == 0 { return 0; }
    let f = w.push(0x10);
    flight::angles_between(w, o + POS, other + POS, f);
    let way = w.r32(f);
    w.pop(0x10);
    let mine = way.wrapping_sub(w.r32(o + ANGLE)) & TURN;
    if mine.wrapping_add(0xfc00_0000) < 0x800_0000 { return 1; }
    let theirs = way.wrapping_sub(w.r32(other + ANGLE).wrapping_sub(0x800_0000)) & TURN;
    if theirs.wrapping_add(0xfc00_0000) > 0x7ff_ffff {
        let small = |v: u32| if v > 0x800_0000 { 0x1000_0000 - v } else { v };
        if small(theirs) < small(mine) { return 1; }
    }
    let id = w.r32(other + ID);
    w.w32(o + 0x6c, id);
    let moving = w.r32(MOVING) == o;
    let undo = |w: &mut _| { let v = Host::vec(w, CAME_FROM); Host::set_vec(w, o + POS, v); };
    if w.u16(other + 0x66) & 0x10 != 0 {
        if moving { undo(w); }
        route::set_wait(w, o, 0x10);
        return 1;
    }
    if w.r32(other + 0x60) == NO_ROUTE {
        if moving { undo(w); }
        w.call(0x8003_ea04, &[o]);
        return 1;
    }
    let name = |w: &mut _, o: u32| { let k = Host::r32(w, o + KIND); Host::r32(w, k) };
    if name(w, o) == DUDE && name(w, other) == DUDE { return 1; }
    if w.r32(o + FLAGS) & 0x800 != 0 { return 0; }
    if !moving { return 1; }
    undo(w);
    w.set_vec(o + 0x84, [0; 3]);
    route::set_wait(w, o, 0x20);
    1
}
