//! Vehicles following routes across the map.
//!
//! A route follower keeps: route (+0x60), step (+0x64), flags (+0x66: 1 reversing, 4 in formation,
//! 8 leader, 0x10 and 0x20 waiting), last distance (+0x68), what it waits for (+0x6c), next
//! waypoint (+0x70, +0x72), pace bits (+0x74), formation place (+0x75), height mode (+0x76),
//! catch-up (+0x7a) and the next in formation (+0x80).
use crate::{host::Host, land, list, motion, object::{self, method, ANGLE, ID, KIND, POS, TIME}};

const CLOCK: u32 = 0x8007_e694;
const NO_ROUTE: u32 = 0xf000_0000;
const ROUTES: u32 = 0x8008_8818;
const HALF_TURN: i32 = 0x800_0000;

/// (0x800296ec)
pub fn kind(w: &mut impl Host, route: u32) -> u32 {
    let k = motion::surface_direction(w, route);
    if k == NO_ROUTE { 1 } else { let t = w.r32(ROUTES); w.u8(t + k * 16) }
}
/// (0x8003d6e8)
pub fn set_wait(w: &mut impl Host, o: u32, bits: u32) { wait(w, o, bits, |v, b| v | b) }
/// (0x8003d744)
pub fn clear_wait(w: &mut impl Host, o: u32, bits: u32) { wait(w, o, bits, |v, b| v & !b) }
fn wait(w: &mut impl Host, o: u32, bits: u32, f: impl Fn(u32, u32) -> u32) {
    let v = f(w.u16(o + 0x66), bits);
    w.w16(o + 0x66, v as u16);
    if bits & 0x30 == 0 || v & 8 == 0 { return; }
    let mut n = w.r32(o + 0x80);
    while n != 0 { let v = f(w.u16(n + 0x66), bits & 0x30); w.w16(n + 0x66, v as u16); n = w.r32(n + 0x80); }
}
/// Can the follower take its route's next leg yet?
fn way_ahead(w: &mut impl Host, o: u32, junction: u32) -> u32 { if w.u16(o + 0x66) & 4 == 0 { w.call(0x8002_a448, &[junction]) } else { w.call(0x8002_a610, &[junction, o]) } }
/// (0x8002973c)
pub fn blocked(w: &mut impl Host, o: u32) -> bool {
    let route = w.r32(o + 0x60);
    let k = motion::surface_direction(w, route);
    if k == NO_ROUTE { return true; }
    let t = w.r32(ROUTES);
    let j = w.i16(t + k * 16 + 8);
    if j == -1 { return true; }
    let p = w.r32(0x8008_8828).wrapping_add((j * 8) as u32);
    way_ahead(w, o, p) == 0
}
/// Read the next step of the route, or move on to the next route. (0x800298dc)
pub fn next_step(w: &mut impl Host, o: u32) {
    let route = w.r32(o + 0x60);
    let k = motion::surface_direction(w, route);
    if k == NO_ROUTE { return; }
    let r = w.r32(ROUTES) + k * 16;
    let steps = w.u8(r + 1);
    let mut p = w.r32(0x8008_8820) + (w.u16(r + 2) + w.u16(o + 0x64)) * 4;
    let b = w.r8(p);
    w.w8(o + 0x74, b >> 5 & 3);
    w.w8(o + 0x75, b >> 3 & 3);
    let keep = b & 3 == 0 && w.r8(o + 0x76).wrapping_sub(2) < 2;
    w.w8(o + 0x76, if keep { 4 } else { b & 3 });
    let f = w.u16(o + 0x66) & !1;
    w.w16(o + 0x66, (f | (b >> 2 & 1) as u32) as u16);
    let mut n = w.u16(o + 0x64) + 1;
    p += 4;
    while w.r8(p) & 0x80 != 0 && n < steps {
        // A command between waypoints.
        let (id, route) = (w.r32(o + ID), w.r32(o + 0x60));
        w.call(0x8002_af3c, &[id, route, p]);
        n += 2;
        p += 8;
    }
    if n < steps { w.w16(o + 0x64, n as u16); return; }
    let j = w.i16(r + 8);
    if j == -1 {
        let route = w.r32(o + 0x60);
        w.call(0x8002_9b90, &[o, route]);
        w.w32(o + 0x60, NO_ROUTE);
        w.w16(o + 0x64, 0xffff);
        w.w16(o + 0x70, 0x4000);
        w.w16(o + 0x72, 0x4000);
        w.w32(o + 0x7c, 0);
        w.w32(o + 0x80, 0);
        return;
    }
    let junction = w.r32(0x8008_8828).wrapping_add((j * 8) as u32);
    if way_ahead(w, o, junction) == 0 {
        w.w16(o + 0x64, steps as u16);
        return set_wait(w, o, 0x10);
    }
    let e = w.i16(junction + 2) + w.i8(junction + 1);
    let route = w.r32(o + 0x60);
    w.call(0x8002_9b90, &[o, route]);
    let t = w.r32(0x8008_8830);
    let next = w.u16(t.wrapping_add((e * 2) as u32));
    let route = w.call(0x8002_9b3c, &[o, next]);
    w.w32(o + 0x60, route);
    w.w16(o + 0x64, 0);
    w.call(0x8002_9da4, &[route, 0, o + 0x70, o + 0x72]);
    clear_wait(w, o, 0x10);
}
fn turn_round(w: &mut impl Host, o: u32) { for a in [ANGLE, 0x9c] { let v = w.i32(o + a).wrapping_add(HALF_TURN); w.set(o + a, v & 0xfff_ffff); } }
/// Drive towards the next waypoint for some time steps. `drive` is the speed control. (0x8003dfb0)
pub fn follow(w: &mut impl Host, o: u32, drive: u32, steps: i32) {
    let f = w.push(0x60);
    follow_from(w, o, drive, steps, f + 0x28);
    w.pop(0x60);
}
fn follow_from(w: &mut impl Host, o: u32, drive: u32, steps: i32, at: u32) {
    // Take waypoints until one is far enough away.
    let distance = loop {
        let p = w.vec(o + POS);
        w.set_vec(at, p);
        let (x, z) = (w.i16(o + 0x70), w.i16(o + 0x72));
        let d = motion::waypoint_distance(w, at, x, z) as u32;
        let last = w.r32(o + 0x68);
        if d >= 0x10 && !(last < d && last < 0x20) { break d; }
        next_step(w, o);
        let (route, step) = (w.r32(o + 0x60), w.u16(o + 0x64));
        w.call(0x8002_9da4, &[route, step, o + 0x70, o + 0x72]);
        w.w32(o + 0x68, 0x7ff_ffff);
        if w.i16(o + 0x64) == -1 || w.u16(o + 0x66) & 0x10 != 0 {
            w.w16(drive + 16, 0);
            w.set_vec(drive, [0; 3]);
            return;
        }
        if w.u16(o + 0x66) & 4 != 0 { w.call(0x8003_e5c8, &[o]); }
    };
    let pace = (w.u8(o + 0x74) & 3) as i32;
    let cruise = motion::cruise_speed(w, pace) as i32;
    let gain = if distance < 0x41 { w.i16(o + 0x7a) * cruise / 64 } else { 0 };
    let speed = w.i32(drive + 8);
    w.w32(o + 0x68, distance);
    if w.u16(o + 0x66) & 1 != 0 { turn_round(w, o); }
    let (x, z) = (w.i16(o + 0x70), w.i16(o + 0x72));
    let k = w.r32(o + KIND);
    if w.r32(k) == u32::from_be_bytes(*b"DUDE") || w.r32(0x8007_e718) & 1 == 0 {
        let old = w.i32(o + ANGLE);
        w.w32(o + 0xa0, 0);
        w.set(o + 0x9c, old);
        let mut turn = motion::waypoint_heading(w, at, x, z).wrapping_sub(old);
        if turn < 0 { turn = turn.wrapping_add(0x1000_0000); }
        let left = turn > HALF_TURN;
        if left { turn = 0x1000_0000 - turn; }
        let share = w.r32(0x8007_5ec0 + pace as u32 * 4) >> 8;
        let turn = (share as i32).wrapping_mul(turn >> 8);
        let v = w.i32(o + ANGLE).wrapping_add(if left { -turn } else { turn });
        w.set(o + ANGLE, v & 0xfff_ffff);
    } else {
        let to = w.call(0x8002_a044, &[at, x as u32, z as u32]);
        w.call(0x8004_adf8, &[to, o + ANGLE, o + 0x9c, 0, 0x22_0000, o + 0xa0, 0x4_8d15, steps as u32]);
    }
    if w.u16(o + 0x66) & 4 != 0 { let place = w.u8(o + 0x75); if w.r32(0x8007_5ed0 + place * 4) != 0 { w.call(0x8003_e444, &[o]); } }
    let b = w.u8(o + 0x74) as i32;
    let want = (cruise + gain + (b >> 5) * 500 - (b >> 2 & 7) * 500).max(0);
    w.w8(o + 0x74, b as u8 & 3);
    w.w16(drive + 16, match want.cmp(&speed) { std::cmp::Ordering::Equal => 0x40, std::cmp::Ordering::Greater => 0xff, _ => 0xff80 });
    motion::drive(w, o, drive, steps);
    if w.u16(o + 0x66) & 1 != 0 { turn_round(w, o); }
    let mode = w.u8(o + 0x76);
    if mode == 0 { return; }
    let up = w.call(0x8002_9f10, &[mode]) as i32;
    if up != 0 {
        let p = w.vec(o + POS);
        let rise = up.wrapping_add(land::height(w, p[0], p[2])).wrapping_sub(p[1]);
        w.set(o + POS + 4, p[1].wrapping_add(rise.wrapping_div(distance as i32)));
    }
}
/// Keep an object moving along its route. (0x8003dd18)
pub fn travel(w: &mut impl Host, o: u32, drive: u32) {
    if w.i16(o + 0x64) == -1 { return; }
    let route = w.r32(o + 0x60);
    let k = kind(w, route);
    if k & 4 != 0 {
        // The end of the route destroys it.
        let f = w.push(0x20);
        w.w32(f + 0x10, 10);
        method(w, o, 0x40, f + 0x10, 0);
        w.pop(0x20);
        return;
    }
    if k & 3 != 0 { w.w16(drive + 16, 0); return; }
    let flags = w.u16(o + 0x66);
    if flags & 0x20 == 0 {
        if flags & 0x10 != 0 && blocked(w, o) { return; }
        let p = w.vec(o + POS);
        w.set_vec(0x8009_10b0, p);
        w.w32(0x8007_e5fc, o);
        let mut left = w.r32(CLOCK).wrapping_sub(w.r32(o + TIME));
        while left > 5 { follow(w, o, drive, 5); left -= 5; }
        if left != 0 { follow(w, o, drive, left as i32); }
        return;
    }
    // Waiting for something ahead to get out of the way.
    let id = w.r32(o + 0x6c);
    if id != 0 {
        let other = list::by_id(w, id);
        if other == 0 { w.call(0x8001_fe8c, &[0x8001_0bc8]); } else {
            let (a, b) = (w.vec(o + POS), w.vec(other + POS));
            let d = motion::rough(b, a);
            if d - (d >> 2) < object::size(w, other, 0).wrapping_add(object::size(w, o, 0)) { return; }
        }
        w.w32(o + 0x6c, 0);
    }
    clear_wait(w, o, 0x20);
}
