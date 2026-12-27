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

const NEAREST: u32 = 0x8007_e100;
/// Last leader of a formation that joined a route.
const LEADER: u32 = 0x8007_e104;
/// Put an object on a route, if it is on none. The message holds bits (+1) and the route (+2). (0x8003dae0)
pub fn take(w: &mut impl Host, o: u32, m: u32) {
    let now = w.r32(o + 0x60);
    if now != 0 && now != NO_ROUTE && w.r16(o + 0x64) != 0xffff { return; }
    let f = w.r16(o + 0x66) | w.r8(m + 1) as u16;
    w.w16(o + 0x66, f);
    let number = w.u16(m + 2);
    let route = crate::junction::join(w, o, number);
    w.w32(o + 0x60, route);
    if route == 0 || route == NO_ROUTE { return; }
    w.w16(o + 0x64, 0);
    next_step(w, o);
    w.w16(o + 0x64, 0);
    let route = w.r32(o + 0x60);
    w.call(0x8002_9da4, &[route, 0, o + 0x70, o + 0x72]);
    let (x, z) = (w.i16(o + 0x70), w.i16(o + 0x72));
    let d = motion::waypoint_distance(w, o + POS, x, z);
    w.set(o + 0x68, d);
    if w.r8(o + 0x76) != 0 {
        w.w32(NEAREST, 0x4_0000);
        let (x, z) = (w.i32(o + POS), w.i32(o + POS + 8));
        crate::sweep::visit_near(w, x, z, 0x4_0000, 0x8003_e8b8, o, 0x8003_e960, o, 0);
    }
    let f = w.r16(o + 0x66);
    if f & 8 != 0 { w.w32(LEADER, o); return; }
    if f & 4 == 0 { return; }
    let first = w.r32(LEADER);
    if first == 0 || w.r32(first + 0x60) != w.r32(o + 0x60) { w.w16(o + 0x66, f & 0xfffb); return; }
    // Take the place behind the leader.
    let next = w.r32(first + 0x80);
    w.w32(o + 0x7c, first);
    w.w32(o + 0x80, next);
    if next != 0 { w.w32(next + 0x7c, o); }
    w.w32(first + 0x80, o);
    let (a, b) = (w.vec(first + POS), w.vec(o + POS));
    let turn = w.i16(first + ANGLE + 2) as u32;
    let (x, z) = w.tables().rotate(turn, a[0].wrapping_sub(b[0]), a[2].wrapping_sub(b[2]));
    w.w8(o + 0x78, (x >> 12) as u8);
    w.w8(o + 0x79, (z >> 12) as u8);
    keep_place(w, o);
}
/// The nearest building so far, to stand on. (0x8003e8b8)
pub fn is_nearest(w: &mut impl Host, o: u32, me: u32) -> bool {
    let k = w.r32(o + KIND);
    if w.r32(k) != u32::from_be_bytes(*b"STAT") { return false; }
    let (a, b) = (w.vec(me + POS), w.vec(o + POS));
    let d = motion::rough(a, b);
    let nearer = d < w.i32(NEAREST);
    if nearer { w.set(NEAREST, d); }
    nearer
}
/// (0x8003e960)
pub fn stand_on(w: &mut impl Host, on: u32, o: u32) -> u32 {
    let y = w.i32(on + POS + 4);
    let high = object::size(w, on, 2);
    if w.r32(on + object::FLAGS) & 0x40_0000 == 0 { let f = w.r16(o + 0x66); w.w16(o + 0x66, f | 0x40); let id = w.r32(on + ID); w.w32(o + 0x6c, id); }
    w.set(o + POS + 4, high.wrapping_mul(2).wrapping_add(y));
    0
}
/// Shift the next waypoint sideways to keep a place in a formation. (0x8003e5c8)
pub fn keep_place(w: &mut impl Host, o: u32) {
    use crate::{junction, math};
    let most = { let k = w.u8(o + 0x75); w.i32(0x8007_5ed0 + k * 4) };
    if most == 0 { return; }
    let (x, z) = (w.i16(o + 0x70), w.i16(o + 0x72));
    let heading = motion::waypoint_heading(w, o + POS, x, z);
    let (route, step) = (w.r32(o + 0x60), w.u16(o + 0x64));
    let r = w.push(0x58);
    let (px, pz) = (r + 0x28, r + 0x2a);
    let point = |w: &mut _, step: u32| { junction::waypoint(w, route, step, px, pz); (Host::u16(w, px) as i32, Host::u16(w, pz) as i32) };
    let after = junction::step_after(w, route, step);
    let (nx, nz) = point(w, after);
    let way = motion::direction(z - nz, x - nx);
    let side = w.i8(o + 0x78);
    let side = if most < side { most } else { side.max(-most) };
    let bend = way.wrapping_add(0x80).wrapping_mul(0x10_0000).wrapping_sub(heading) as u32;
    let middle = heading.wrapping_sub((HALF_TURN - (bend & 0x7ff_ffff) as i32) / 2) >> 16;
    let (s, c) = w.tables().sin_cos(middle as u32);
    let (s, c) = (math::mul(s, side << 12) >> 12, math::mul(c, side << 12) >> 12);
    let (x, z) = if bend & 0xfff_ffff < 0x800_0000 { (x + s, z + c) } else { (x - c, z + s) };
    w.w16(o + 0x70, x as u16);
    w.w16(o + 0x72, z as u16);
    // How much longer this way is than along the route.
    let here = { let p = w.vec(o + POS); (p[0], p[2]) };
    let before = junction::step_before(w, route, step);
    let from = if before == 0xffff { here } else { let p = point(w, before); (p.0 << 12, p.1 << 12) };
    let to = point(w, step);
    w.pop(0x58);
    let long = |a: (i32, i32), b: (i32, i32)| { let (x, z) = (b.0.wrapping_sub(a.0), b.1.wrapping_sub(a.1)); math::sqrt(math::mul(x, x).wrapping_add(math::mul(z, z)) as u32) as i32 };
    let along = long(from, (to.0 << 12, to.1 << 12));
    let (x, z) = (w.i16(o + 0x70), w.i16(o + 0x72));
    let own = long(here, (x << 12, z << 12));
    w.w16(o + 0x7a, (own >> 12).wrapping_sub(along >> 12) as u16);
}

/// Speed up or slow down to stay level with the leader of a formation. (0x8003e444)
pub fn keep_up(w: &mut impl Host, o: u32) {
    let mut first = w.r32(o + 0x7c);
    while first != 0 && w.r16(first + 0x66) & 8 == 0 { first = w.r32(first + 0x7c); }
    let route = w.r32(o + 0x60);
    if first == 0 || w.r32(first + 0x60) != route { return; }
    let (step, its) = (w.u16(o + 0x64), w.u16(first + 0x64));
    let back = w.i8(o + 0x79);
    let left = if step == its { w.i32(o + 0x68) - back } else {
        if crate::junction::step_after(w, route, step) != its { return; }
        let r = w.push(0x30);
        crate::junction::waypoint(w, route, its, r + 0x10, r + 0x12);
        let (x, z) = (w.u16(r + 0x10) as i32, w.u16(r + 0x12) as i32);
        w.pop(0x30);
        let (x, z) = ((w.i16(o + 0x70) - x).abs(), (w.i16(o + 0x72) - z).abs());
        w.i32(o + 0x68) + (x + z - (x.min(z) >> 1)) - back
    };
    let behind = w.i32(first + 0x68) - (left - w.i16(o + 0x7a));
    let v = w.r8(o + 0x74);
    if behind >= 5 { w.w8(o + 0x74, (v & 0xe3) + 4); } else if behind <= -5 { w.w8(o + 0x74, (v & 0x1f) + 0x20); }
}
/// How high above the ground something on a route travels. (0x80029f10)
pub fn lift(_: &mut impl Host, k: u32) -> u32 { match k { 3 => 0x3_0000, 4 => 1, _ => 0 } }
/// Leave the route; whoever follows leads the formation. (0x8003da68)
pub fn quit(w: &mut impl Host, o: u32) -> u32 {
    let route = w.r32(o + 0x60);
    if route != 0 && route != NO_ROUTE {
        crate::junction::leave(w, o, route);
        let next = w.r32(o + 0x80);
        if next != 0 && w.r16(next + 0x66) & 8 != 0 { let f = w.r16(next + 0x66); w.w16(next + 0x66, f & 0xfff9 | 8); w.w32(next + 0x7c, 0); }
    }
    0
}
/// Exact heading to a waypoint. (0x8002a044)
pub fn heading_to(w: &mut impl Host, p: u32, x: i32, z: i32) -> u32 {
    let v = w.vec(p);
    let a = w.call(0x8006_0f30, &[(v[0] >> 12).wrapping_sub(x) as u32, (v[2] >> 12).wrapping_sub(z) as u32]);
    (a << 16).wrapping_add(0x800_0000) & 0xfff_ffff
}
