//! Vehicles that fight: orders, chasing, keeping their distance, and getting out of the way.
//!
//! The mind (+0xa8): orders, home position (+4), goal (+0x10), target id and time (+0x1c, +0x20),
//! reach (+0x24), what it has noticed (+0x28), and the order being carried out (+0x30).
use crate::{flight, ground, host::Host, junction, land, list, motion, object::{self, method, *}, route, sweep, vehicle};

const CLOCK: u32 = 0x8007_e694;
const MISSION: u32 = 0x8007_e6ec;
const KEEP_TARGET: u32 = 0x8004_a930;
const MIND: u32 = 0xa8;
const GOAL: u32 = 0xb8;
const DRIVE: u32 = 0x84;
/// Off its route, on its own.
const FREE: u32 = 0x800;
const TURN: i32 = 0xfff_ffff;
const fn name(b: &[u8; 4]) -> u32 { u32::from_be_bytes(*b) }
fn kind_name(w: &mut impl Host, o: u32) -> u32 { let k = w.r32(o + KIND); w.r32(k) }
fn elapsed(w: &mut impl Host, o: u32) -> i32 { w.i32(CLOCK).wrapping_sub(w.i32(o + TIME)) }
fn hostile(w: &mut impl Host, by: u32, to: u32) -> bool {
    let (a, b, m) = (w.r32(by + DATA), w.r32(to + DATA), w.r32(MISSION));
    w.r32(a + 0x20) >> 15 & w.r32(b + 0x20) >> 19 & 15 != 0 && w.r32(m + 12) & 0x40 == 0
}
fn set16(w: &mut impl Host, a: u32, clear: u16, set: u16) { let v = w.r16(a); w.w16(a, v & !clear | set); }

/// Undo a movement. (0x8003d5e0)
pub fn move_back(w: &mut impl Host, pos: u32, vel: u32, angles: u32, steps: i32) {
    let t = w.tables();
    let v = w.vec(vel).map(|v| v.wrapping_mul(steps));
    let (roll, pitch, yaw) = (w.i32(angles + 8), w.i32(angles + 4), w.i16(angles + 2));
    let (x, y) = t.rotate((roll.wrapping_neg() >> 16) as u32, v[0], v[1]);
    let (y, z) = t.rotate((pitch.wrapping_neg() >> 16) as u32, y, v[2]);
    let (z, x) = t.rotate(yaw as u32, z, x);
    let p = w.vec(pos);
    w.set_vec(pos, [p[0].wrapping_sub(x), p[1].wrapping_sub(y), p[2].wrapping_sub(z)].map(|v| v & 0x1ff_ffff));
}
/// Take back the last frame's driving. (0x8003ebd4)
pub fn back_off(w: &mut impl Host, o: u32, drive: u32, steps: i32) {
    let mut axis = w.r32(drive + 0x14);
    let mut lift = 0;
    loop {
        if lift == 0 { lift = w.i32(axis + 4); }
        if w.r16(axis + 0x16) != 0 { break; }
        axis += 24;
    }
    w.call(0x8003_d5e0, &[o + POS, drive, o + ANGLE, steps as u32]);
    w.add(drive + 4, lift.wrapping_neg());
}
fn halt(w: &mut impl Host, o: u32) {
    let dt = elapsed(w, o);
    w.call(0x8003_ebd4, &[o, o + DRIVE, dt as u32]);
    w.set_vec(o + DRIVE, [0; 3]);
    set16(w, o + 0xd0, 0, 0x40);
    think_again(w, o + MIND);
}
/// (0x80024044)
pub fn think_again(w: &mut impl Host, mind: u32) { w.w16(mind + 0x2c, 0); }
/// Follow the first order that suits what has been noticed. (0x8002404c)
pub fn choose_order(w: &mut impl Host, o: u32, mind: u32) {
    let left = w.r16(mind + 0x2c).wrapping_sub(elapsed(w, o) as u16);
    w.w16(mind + 0x2c, left);
    if left as i16 >= 1 { return; }
    w.w16(mind + 0x2c, 0);
    let orders = w.r32(mind);
    let mut e = w.r32(orders + 4);
    while w.r16(e + 2) & w.r16(mind + 0x28) == 0 { e += 6; }
    let what = w.r8(e);
    if what != w.r8(mind + 0x30) { w.w8(mind + 0x30, what); let t = w.r16(e + 4); w.w16(mind + 0x2c, t); }
}
/// Look round for enemies and shots from time to time. (0x800240d4)
pub fn notice(w: &mut impl Host, o: u32, mind: u32) {
    let orders = w.r32(mind);
    let cares = w.r16(orders + 8);
    let dt = elapsed(w, o) as u16;
    let left = w.r16(mind + 0x2e).wrapping_sub(dt);
    w.w16(mind + 0x2e, left);
    if left as i16 >= 0 { return; }
    w.w16(mind + 0x2e, 0x78);
    let memory = w.r16(mind + 0x2a).wrapping_sub(dt);
    w.w16(mind + 0x2a, memory);
    if (memory as i16) < 0 { w.w16(mind + 0x2a, memory.wrapping_add(600)); set16(w, mind + 0x28, 12, 0); }
    // 4: shots, 8: enemies. Only look for what is not known yet.
    let look = cares & 12 & !w.r16(mind + 0x28);
    let how = match look { 12 => 2, 0 => return, v if v & 4 != 0 => 1, _ => 0 };
    let (x, z, reach) = (w.r32(o + POS), w.r32(o + POS + 8), w.r32(mind + 0x24));
    let seen = w.call(0x8002_4248, &[o, x, z, reach, how]);
    if seen != 0 { let v = if object::kind_flags(w, seen) & 1 == 0 { 8 } else { 4 }; set16(w, mind + 0x28, 0, v); }
}
/// (0x80024234)
pub fn forget(w: &mut impl Host, mind: u32) { set16(w, mind + 0x28, 0x42, 0); }
/// Anything to notice nearby: 0 enemies, 1 shots, 2 both. (0x80024248)
pub fn look_round(w: &mut impl Host, o: u32, x: i32, z: i32, reach: i32, how: u32) -> u32 {
    let r = w.push(0x38);
    let rec = r + 0x20;
    w.w32(rec, o);
    w.w8(rec + 4, how as u8);
    w.w32(rec + 8, 0);
    sweep::visit_near(w, x, z, reach, 0x8002_42a8, rec, 0x8002_4340, 0, 0);
    let v = w.r32(rec + 8);
    w.pop(0x38);
    v
}
/// (0x800242a8)
pub fn noticeable(w: &mut impl Host, o: u32, rec: u32) -> u32 {
    let how = w.r8(rec + 4);
    let seen = how != 0 && object::kind_flags(w, o) & 1 != 0 || how != 1 && { let me = w.r32(rec); hostile(w, me, o) };
    if seen { w.w32(rec + 8, o); }
    seen as u32
}
/// (0x80049e08)
pub fn think(w: &mut impl Host, o: u32) -> u32 {
    let p = w.vec(o + POS);
    let wet = ground::cell_height(w, p[0], p[2]) == w.i32(0x8009_c394);
    if wet && w.r8(o + 0x76) == 0 { halt(w, o); }
    w.call(0x8004_9f14, &[o]);
    w.call(0x8004_a044, &[o]);
    if w.r8(o + 0x76) != 0 { w.w32(o + ANGLE + 4, 0); w.w32(o + ANGLE + 8, 0); return 0; }
    let heading = w.i32(o + ANGLE);
    let v = ground::slope(w, o + POS, heading, 0x8000);
    w.w32(o + ANGLE + 4, v.wrapping_neg());
    let v = ground::slope(w, o + POS, heading.wrapping_add(0x400_0000), 0x2000);
    w.w32(o + ANGLE + 8, v);
    let p = w.vec(o + POS);
    let y = land::height(w, p[0], p[2]);
    w.set(o + POS + 4, y);
    0
}
/// Fire the hull's own guns when they bear. (0x80049f14)
pub fn shoot(w: &mut impl Host, o: u32) {
    if w.r32(o + 0xa4) == 0 { return; }
    let t = w.call(KEEP_TARGET, &[o, o + MIND, 0]);
    if t == 0 { return; }
    let r = w.push(0x40);
    flight::angles_between(w, o + POS, t + POS, r + 0x18);
    let off = (w.i32(r + 0x18).wrapping_sub(w.i32(o + ANGLE)).wrapping_add(0x800_0000) & TURN).wrapping_sub(0x800_0000);
    if (off.wrapping_abs() as f64) < f64::from_bits(0x4149_07f6_e5d4_c3b3) {
        method(w, o, 0x5c, r + 0x28, 0);
        method(w, t, 0x5c, r + 0x2c, 0);
        let (a, b) = (w.r32(r + 0x28), w.r32(r + 0x2c));
        if vehicle::in_sight(w, a, b, 0x8000) != 0 || w.r16(o + 0xd0) & 2 != 0 { let (gun, time) = (w.r32(o + 0xa4), w.r32(o + TIME)); vehicle::fire(w, gun, 0xff, time); }
    }
    w.pop(0x40);
}
fn dist(w: &mut impl Host, a: u32, b: u32) -> i32 { let (p, q) = (w.vec(a), w.vec(b)); motion::rough(p, q) }
fn go_to(w: &mut impl Host, o: u32, p: u32) { let v = w.vec(p); w.set_vec(o + GOAL, v); }
/// Carry out the current order. (0x8004a044)
pub fn drive(w: &mut impl Host, o: u32) {
    let order = w.r8(o + 0xd8);
    let mind = o + MIND;
    let r = w.push(0x50);
    let way = r + 0x20;
    // Unset in the original when there is nothing to turn to, which happens to jets; it was always 0 when seen.
    w.w32(way, 0);
    w.bits(o + FLAGS, FREE, 0);
    w.call(0x8002_40d4, &[o, mind]);
    w.call(0x8002_404c, &[o, mind]);
    let home = mind + 4;
    let speed = |w: &mut _, v: u16| Host::w16(w, o + 0x94, v);
    let find = |w: &mut _| Host::call(w, KEEP_TARGET, &[o, mind, 0]);
    match order {
        0 => {}
        // Run from the enemy, or go home.
        2 => {
            let reach = w.i32(mind + 0x24);
            let t = if dist(w, o + POS, home) < reach { find(w) } else { 0 };
            if t != 0 { go_to(w, o, t + POS); flight::angles_between(w, o + GOAL, o + POS, way); } else { go_to(w, o, home); flight::angles_between(w, o + POS, o + GOAL, way); }
            speed(w, 0x100);
            w.bits(o + FLAGS, 0, FREE);
        }
        // Stand and face the enemy.
        3 => { let t = find(w); if t != 0 { go_to(w, o, t + POS); flight::angles_between(w, o + POS, o + GOAL, way); speed(w, 0); } }
        // Stop once close enough.
        4 => {
            let t = find(w);
            if t != 0 {
                go_to(w, o, t + POS);
                if dist(w, o + POS, o + GOAL) <= 0x9_ffff { speed(w, 0); let dt = elapsed(w, o); motion::drive(w, o, o + DRIVE, dt); w.bits(o + FLAGS, 0, FREE); }
            }
        }
        // Chase, but not too far from home.
        5 => {
            let reach = w.i32(mind + 0x24);
            if dist(w, o + POS, home) < reach || reach > 0xf_0000 {
                let t = find(w);
                if t != 0 {
                    w.bits(o + FLAGS, 0, FREE);
                    go_to(w, o, t + POS);
                    let d = dist(w, o + POS, o + GOAL);
                    flight::angles_between(w, o + POS, o + GOAL, way);
                    speed(w, if d < 0xe_0000 { 0 } else if d < 0x12_0000 { 0x99 } else { 0x100 });
                }
            } else { go_to(w, o, home); flight::angles_between(w, o + POS, o + GOAL, way); speed(w, 0xc0); }
        }
        // Reverse.
        6 => { speed(w, 0xff67); let dt = elapsed(w, o); motion::drive(w, o, o + DRIVE, dt); w.bits(o + FLAGS, 0, FREE); }
        // Turn towards somewhere at random.
        _ => {
            let x = list::random(w) & 0x1ff_ffff;
            w.w32(o + GOAL, x);
            let p = w.vec(o + POS);
            let y = land::height(w, p[0], p[2]);
            w.set(o + GOAL + 4, y);
            let z = list::random(w) & 0x1ff_ffff;
            w.w32(o + GOAL + 8, z);
            flight::angles_between(w, o + POS, o + GOAL, way);
            speed(w, 0);
        }
    }
    if w.r16(o + 0xd0) & 0x80 == 0 || w.r32(o + FLAGS) & FREE != 0 {
        if order != 6 && order != 4 {
            let dt = elapsed(w, o);
            if w.i32(o + 0x8c) > 300 || w.r32(o + FLAGS) & 0x400 != 0 { let way = w.i32(way); steer(w, way, o + ANGLE, o + 0x9c, 0, 0x22_0000, o + 0xa0, 0x1_2345, dt); }
            motion::drive(w, o, o + DRIVE, dt);
        }
    } else {
        route::travel(w, o, o + DRIVE);
        let at = [w.i16(o + 0x70) << 12, 0, w.i16(o + 0x72) << 12];
        w.set_vec(home, at);
    }
    let turret = w.r32(o + PART);
    if turret != 0 && kind_name(w, turret) == name(b"TURR") {
        if matches!(order, 3..=5) { w.bits(turret + FLAGS, FREE, 0); } else { w.bits(turret + FLAGS, 0, FREE); }
    }
    w.call(0x8002_4234, &[mind]);
    w.pop(0x50);
}
/// Turn smoothly: the steering follows the wanted heading, and the hull follows it. (0x8004adf8)
#[allow(clippy::too_many_arguments)]
pub fn steer(w: &mut impl Host, want: i32, angle: u32, wheel: u32, least: i32, most: i32, rate: u32, gain: i32, steps: i32) {
    for _ in 0..steps {
        let v = w.i32(wheel);
        let d = (want.wrapping_sub(v).wrapping_add(0x800_0000) & TURN).wrapping_sub(0x800_0000);
        w.set(wheel, v.wrapping_add(d / 16) & TURN);
    }
    let v = w.i32(rate);
    if v < most { w.set(rate, v.wrapping_add(gain).max(least)); }
    let (to, now) = (w.r32(wheel), w.i32(rate));
    let turned = motion::turn_towards(w, to, angle, 4, least, now, steps);
    w.set(rate, turned.wrapping_abs());
}
/// Something is in the way, or a shot has passed close by. (0x8004aa88)
pub fn meet(w: &mut impl Host, o: u32, how: u32, other: u32) -> u32 {
    if object::kind_flags(w, other) & 1 != 0 {
        let by = w.r32(other + 0xd0);
        let from = list::by_id(w, by);
        if from == 0 || !hostile(w, from, o) { return 0; }
        if w.r32(o + 0xc4) != by { think_again(w, o + MIND); w.call(KEEP_TARGET, &[o, o + MIND, from]); }
        set16(w, o + 0xd0, 0, 2);
        w.bits(o + FLAGS, 0, 0x100);
        return 0;
    }
    let k = kind_name(w, other);
    if k == name(b"DUDE") || k == name(b"BOAT") || junction::give_way(w, o, how, other) != 0 || w.vec(o + DRIVE) == [0; 3] { return 0; }
    if k == name(b"VEHI") && (w.r32(other + 0x60) ^ w.r32(o + 0x60)) & TURN as u32 == 0 { return 0; }
    let fixed = k == name(b"STAT") || k == name(b"LIVE") || k == name(b"FNCE");
    let stop = w.r32(o + FLAGS) & FREE != 0 || !fixed || hostile(w, o, other) && w.r32(o + 0xc4) != 0;
    if stop && w.i32(o + SIZE + 4) < w.i32(other + SIZE + 4) << 1 { halt(w, o); }
    0
}
/// Keep turning rate and lean while moving: `share` of the turn since the last tick.
fn lean(w: &mut impl Host, o: u32, was: i32, share: i32) {
    let dt = elapsed(w, o);
    let turn = (w.i32(o + ANGLE).wrapping_sub(was).wrapping_add(0x800_0000) & TURN).wrapping_sub(0x800_0000);
    w.set(o + ANGLE + 8, turn.wrapping_mul(share).wrapping_div(dt) & TURN);
}
/// A boat: stays on water, rocks, and leans into turns. (0x8004a67c)
pub fn boat_think(w: &mut impl Host, o: u32) -> u32 {
    let r = if w.r32(0x8007_e718) & 1 == 0 { w.call(0x8004_9c04, &[o]) } else {
        let was = w.i32(o + ANGLE);
        let p = w.vec(o + POS);
        let level = w.call(0x8009_9f38, &[p[0] as u32, p[2] as u32]) as i32;
        let afloat = level == w.i32(0x8009_c394) || level == 13;
        if !afloat {
            let dt = elapsed(w, o);
            back_off(w, o, o + DRIVE, dt);
            w.set_vec(o + DRIVE, [0; 3]);
            set16(w, o + 0xd0, 0, 0x40);
            think_again(w, o + MIND);
        }
        w.call(0x8004_a044, &[o]);
        w.call(0x8004_9f14, &[o]);
        if afloat {
            lean(w, o, was, 8);
            let t = w.i32(CLOCK) & 0xff;
            w.set(o + POS + 4, level + if t < 0x80 { t } else { 0x100 - t } * 64);
            w.w32(o + ANGLE + 4, 0);
        }
        0
    };
    w.call(0x8004_98a0, &[o, 0, 0, 0]);
    r
}
/// A jet: leans into turns once it is off the ground. (0x8004a814)
pub fn jet_think(w: &mut impl Host, o: u32) -> u32 {
    let r = if w.r32(0x8007_e718) & 1 == 0 { w.call(0x8004_9c04, &[o]) } else {
        let was = w.i32(o + ANGLE);
        w.call(0x8004_a044, &[o]);
        w.call(0x8004_9f14, &[o]);
        if land::clearance(w, o + POS) < 0x4001 { w.bits(o + FLAGS, 0x400, 0); } else { lean(w, o, was, 16); w.bits(o + FLAGS, 0, 0x400); }
        0
    };
    w.call(0x8004_98a0, &[o, 0, 0, 0]);
    r
}
