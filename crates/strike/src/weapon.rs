//! Weapons: ammunition, rate of fire, choosing targets and launching shots.
//!
//! A gun: owner, type (+4), barrels and current barrel (+5), barrel mask (+6), shots in this burst
//! (+7), ammunition (+8), flags (+10: 1 barrel part hidden, 2 special load, 4 special load in use,
//! 8 endless), kind (+11), normal type and load (+13, +14), time of next shot (+16), next gun (+20).
//! A gun type, 0x2c bytes: model (+0), model number (+4), shot kind (+6, top bit unguided), sound
//! (+7), speeds (+8, +12), mount (+16), burst length (+17), delays (+18, +20), blast (+24),
//! damage (+28), two flashes (+30, +31), full load (+32), range (+36).
use crate::{flight, ground, host::Host, land, list, matrix, motion, object::{self, method, *}, player::SOUND, spawn, sweep, vehicle};

const TYPES: u32 = 0x8007_e6bc;
const PLAYER: u32 = 0x8007_e170;
const MISSION: u32 = 0x8007_e6ec;
const CLOCK: u32 = 0x8007_e694;
/// Marks a weaker or better-armed owner, depending on the side.
const LEVEL: u32 = 0x8_0000;
const NONE: u32 = 0xff;
const RATAN2: u32 = 0x8006_0f30;
const TURN: u32 = 0xfff_ffff;
const fn name(b: &[u8; 4]) -> u32 { u32::from_be_bytes(*b) }
fn kind_name(w: &mut impl Host, o: u32) -> u32 { let k = w.r32(o + KIND); w.r32(k) }
fn type_of(w: &mut impl Host, gun: u32) -> u32 { w.r32(TYPES) + w.u8(gun + 4) * 0x2c }
fn owner(w: &mut impl Host, gun: u32) -> u32 { let o = w.r32(gun); let id = w.r32(o + CARRIER); list::by_id(w, id) }
fn mission_flags(w: &mut impl Host) -> u32 { let m = w.r32(MISSION); w.r32(m + 12) }

/// Vary a computer player's delay by up to half: shorter for a marked owner.
fn vary(w: &mut impl Host, n: i32, marked: bool) -> i32 { let d = (list::random(w) as i32).wrapping_rem(n) / 2; if marked { n - d } else { n + d } }
/// Time between shots. (0x8004b774)
pub fn delay(w: &mut impl Host, gun: u32) -> i32 {
    let (t, o) = (type_of(w, gun), owner(w, gun));
    let n = w.i16(t + 0x12);
    if n >= 0 || o == w.r32(PLAYER) { return n; }
    let marked = w.r32(o + FLAGS) & LEVEL != 0;
    vary(w, -n, marked)
}
/// Time between bursts. (0x8004b5d4)
pub fn rest(w: &mut impl Host, gun: u32) -> i32 {
    let (t, o) = (type_of(w, gun), owner(w, gun));
    let n = w.i16(t + 0x14);
    if o == w.r32(PLAYER) { return n; }
    let marked = w.r32(o + FLAGS) & LEVEL != 0;
    if n < 0 { let v = vary(w, -n, marked); if marked { v / 4 } else { v } } else if marked { n >> 2 } else { n }
}
/// Fill a gun up, to its full load if no amount is given. (0x8004bfdc)
pub fn refill(w: &mut impl Host, gun: u32, amount: u32) {
    let full = |w: &mut _, at: u32| {
        if amount as u16 != 0 { return amount as u16; }
        let t = Host::r32(w, TYPES) + Host::u8(w, gun + at) * 0x2c;
        (Host::u16(w, t + 0x20) * (Host::u8(w, gun + 5) & 15)) as u16
    };
    let f = w.r8(gun + 10);
    if f & 2 != 0 {
        if f & 4 == 0 { let n = full(w, 13); w.w16(gun + 14, n); return; }
        let t = w.r8(gun + 13);
        w.w8(gun + 4, t);
        w.w8(gun + 10, f & 0xf9);
    }
    let n = full(w, 4);
    w.w16(gun + 8, n);
}
/// Move on to the next barrel and return its place in the mask. (0x8004c4e0)
pub fn next_barrel(w: &mut impl Host, gun: u32) -> u32 {
    let v = w.r32(gun + 4);
    let mut mask = w.u8(gun + 6);
    let mut left = (v >> 12 & 15) + 1;
    w.w32(gun + 4, v & 0xffff_0fff | if left < v >> 8 & 15 { (left & 15) << 12 } else { 0 });
    let mut k = 0;
    while mask != 0 {
        if mask & 1 != 0 { left -= 1; if left == 0 { break; } }
        mask >>= 1;
        k += 1;
    }
    k
}
/// (0x8004c56c)
pub fn part_number(w: &mut impl Host, mut o: u32, k: u32) -> u32 { while o != 0 && w.i16(o + 0x2a) as u32 != k { o = w.r32(o + PART); } o }
/// (0x8004c114)
pub fn gun_of_kind(w: &mut impl Host, mut gun: u32, kind: u32) -> u32 { while gun != 0 && kind as u8 != 0xff && w.r8(gun + 11) != kind as u8 { gun = w.r32(gun + 20); } gun }

/// Fire all the shots due by a time. Returns 1 if any, -1 if empty. (0x8004c154)
pub fn fire(w: &mut impl Host, gun: u32, now: u32) -> i32 {
    let endless = w.u8(gun + 10) >> 3 & 1 != 0;
    let mut fired = 0;
    let gap = |w: &mut _| -> i8 { let d: i32 = Host::call(w, 0x8004_b774, &[gun]) as i32; d.checked_div((Host::u8(w, gun + 5) & 15) as i32).unwrap_or(0) as i8 };
    while w.r32(gun + 16) <= now && (w.r16(gun + 8) != 0 || endless) {
        let t = type_of(w, gun);
        if !endless || w.r8(gun + 10) & 2 != 0 { let n = w.r16(gun + 8); w.w16(gun + 8, n.wrapping_sub(1)); }
        // Unlimited ammunition.
        if mission_flags(w) & 2 != 0 && w.r32(gun) == w.r32(PLAYER) && w.r16(gun + 8) == 0 && w.r8(gun + 10) & 6 != 2 { w.call(0x8004_bfdc, &[gun, 0]); }
        let mut d = gap(w);
        if d == 0 && fired != 0 { d = 1; }
        if w.r32(gun + 16).wrapping_add(((d as i32 + 1) / 2) as u32) < now {
            w.w32(gun + 16, now);
            if w.r8(gun + 7) != 0 { w.w8(gun + 7, 0); }
        }
        let shots = w.r8(gun + 7).wrapping_add(1);
        w.w8(gun + 7, shots);
        let burst = w.u8(t + 0x11);
        let mut wait = d as i32;
        if burst != 0 && shots as i8 as i32 >= (burst * (w.u8(gun + 5) & 15)) as i32 {
            wait += w.call(0x8004_b5d4, &[gun]) as i32;
            w.w8(gun + 7, 0);
        }
        w.add(gun + 16, wait);
        w.call(0x8004_c59c, &[gun, 0]);
        fired = 1;
        let f = w.r8(gun + 10);
        if w.r16(gun + 8) == 0 && f & 2 != 0 {
            // The special load is used up: back to the normal one.
            let (t, n) = (w.r8(gun + 13), w.r16(gun + 14));
            w.w8(gun + 4, t);
            w.w16(gun + 8, n);
            w.w8(gun + 10, f & 0xf9);
        } else {
            let o = w.r32(gun);
            if kind_name(w, o) == name(b"VEHI") { let v = w.r16(o + 0xd0); w.w16(o + 0xd0, v | 0x20); }
        }
    }
    if fired == 0 && w.r16(gun + 8) == 0 && w.r32(gun + 16) <= now {
        let d = gap(w);
        w.w32(gun + 16, now.wrapping_add(if d == 0 { 1 } else { d as i32 } as u32));
        return -1;
    }
    fired
}
/// (0x8003cf10)
pub fn step_along(w: &mut impl Host, p: u32, by: i32, angles: u32) {
    use crate::math::mul;
    let (yaw, pitch) = (w.i16(angles + 2) as u32, w.i16(angles + 6) as u32);
    let t = w.tables();
    let ((sy, cy), (sp, cp)) = (t.sin_cos(yaw), t.sin_cos(pitch));
    let v = w.vec(p);
    w.set_vec(p, [v[0].wrapping_add(mul(mul(sy, cp), by)), v[1].wrapping_add(mul(sp, by)), v[2].wrapping_add(mul(mul(cy, cp), by))]);
}
/// Heading and slope of a direction. (0x8003d1c0)
pub fn angles_of(w: &mut impl Host, v: u32, out: u32) { let v = w.vec(v); let a = way_of(w, v); w.w32(out, a.0); w.w32(out + 4, a.1); w.w32(out + 8, 0); }
fn way_of(w: &mut impl Host, v: [i32; 3]) -> (u32, u32) {
    let yaw = w.call(RATAN2, &[v[2] as u32, v[0].wrapping_neg() as u32]).wrapping_mul(0x1_0000).wrapping_add(0xfc00_0000) & TURN;
    let z = w.tables().rotate(yaw >> 16, v[0], v[2]).1;
    let pitch = w.call(RATAN2, &[z as u32, v[1] as u32]);
    (yaw, 0x400_0000u32.wrapping_sub(pitch.wrapping_mul(0x1_0000)) & TURN)
}
/// Launch one shot. (0x8004c59c)
pub fn launch(w: &mut impl Host, gun: u32) {
    let o = w.r32(gun);
    let t = type_of(w, gun);
    let r = w.push(0x80);
    launch_from(w, gun, o, t, r);
    w.pop(0x80);
}
fn launch_from(w: &mut impl Host, gun: u32, o: u32, t: u32, r: u32) {
    let (from, near, far, way, at, dir, out, ahead) = (r, r + 0x10, r + 0x20, r + 0x30, r + 0x40, r + 0x50, r + 0x60, r + 0x70);
    let mut part = 0;
    let (barrel, found) = match w.r8(t + 0x10) {
        0 => { let k = next_barrel(w, gun); (k, object::attach_point_2(w, o, k, at, dir, 0)) }
        1 => {
            // The shot is itself a part of the model: hide it, or show it again while reloading.
            let f = w.r8(gun + 10);
            if f & 1 != 0 {
                let k = w.r32(gun + 4) >> 12 & 15;
                let p = part_number(w, o, k);
                if p != 0 { w.bits(p + FLAGS, 0x800_0000, 0); w.w8(gun + 10, f & 0xfe); }
                return;
            }
            let k = next_barrel(w, gun);
            part = part_number(w, o, k);
            if part == 0 { return; }
            w.bits(part + FLAGS, 0, 0x800_0000);
            w.w8(gun + 10, f | 1);
            (k, object::attach_point(w, o, k, at, dir, 0))
        }
        _ => return,
    };
    let (number, model) = if part == 0 { (w.i16(t + 4), w.r32(t)) } else {
        if object::kind_flags(w, part) & NO_MODEL != 0 { return; }
        let n = w.i16(part + 0x5c);
        (n, if n >= 1 { object::refresh_model(w, part) } else {
            let m = w.r32(part + MODEL);
            if w.r32(part + FLAGS) & PLACED == 0 { m } else { w.r32(m) }
        })
    };
    let guided = w.r8(t + 6) & 0x80 == 0;
    let shot_kind = w.u8(t + 6) & 0x7f;
    let blast = w.r32(t + 0x18);
    let id = w.r32(o + ID);
    let carrier = w.r32(o + CARRIER);
    if carrier == id {
        if !found {
            method(w, o, 0x5c, out, 0);
            let p = w.r32(out);
            let (a, b) = (w.vec(p), w.vec(o + POS));
            w.set_vec(at, [0, 1, 2].map(|k| a[k].wrapping_sub(b[k])));
        }
        let p = w.vec(o + POS);
        w.set_vec(from, p);
        motion::advance(w, from, at, o + ANGLE, 1);
        aim_ahead(w, o, o + ANGLE, 0, far, near);
        // From a cell higher than the ground ahead, look further out.
        let up = ground::cell_height(w, p[0], p[2]).wrapping_sub(w.i32(far + 4));
        if up > 0 { aim_ahead(w, o, o + ANGLE, up.wrapping_mul(2), far, near); }
        let mut target = look_for(w, o, t, near, far);
        if target == 0 && kind_name(w, o) == name(b"DUDE") { target = w.r32(PLAYER); }
        let (mut aim, mut target_id) = (far, 0);
        if target != 0 && !(o == w.r32(PLAYER) && mission_flags(w) & 0x400 != 0) {
            target_id = w.r32(target + ID);
            if guided { method(w, target, 0x5c, out, 0); aim = w.r32(out); }
        }
        flight::angles_between(w, from, aim, way);
        let power = damage(w, o, t);
        let decoy = shot_kind == 8;
        let shot = shoot(w, t, [from, way, shot_kind, number as u32, model, id, target_id, power, if decoy { !0 } else { blast }]);
        if decoy && w.r32(o + FLAGS) & PLACED != 0 && w.u8(t + 0x1e) != NONE {
            crate::effect::start(w, 0, 0, 0x3_0000, 3, 0, 0x20, 0, 0, shot, 2, 0);
            let (x, z) = (w.i32(from), w.i32(from + 8));
            lure(w, x, z, blast as i32, 0, shot);
        }
    } else {
        let base = list::by_id(w, carrier);
        let a = w.vec(base + ANGLE);
        let own = w.i32(o + ANGLE);
        w.set_vec(ahead, [a[0].wrapping_sub(own) & TURN as i32, a[1], a[2]]);
        aim_ahead(w, base, ahead, 0, far, near);
        let k = kind_name(w, base);
        let mut target = 0;
        if (k == name(b"VEHI") || k == name(b"BOAT")) && list::random(w) & 3 != 0 { let id = w.r32(base + 0xc4); target = list::by_id(w, id); }
        if target == 0 { target = look_for(w, base, t, near, far); }
        if found && w.r32(o + FLAGS) & PLACED != 0 {
            let m = w.r32(o + MODEL) + 4;
            matrix::transform_point(w, m, at, from);
            matrix::rotate_point(w, m, dir, dir);
            angles_of(w, dir, way);
        } else {
            let p = w.vec(base + POS);
            w.set_vec(from, p);
            if target == 0 { target = w.r32(PLAYER); }
            let q = w.vec(target + POS);
            w.set_vec(far, q);
            flight::angles_between(w, from, far, way);
        }
        if guided && target != 0 {
            // The gun points the way it is built, but follows the target up and down.
            let (p, q) = (w.vec(from), w.vec(target + POS));
            let a = way_of(w, [0, 1, 2].map(|k| q[k].wrapping_sub(p[k])));
            w.w32(way + 4, a.1);
        }
        let target_id = if target == 0 { 0 } else { w.r32(target + ID) };
        let power = damage(w, base, t);
        shoot(w, t, [from, way, shot_kind, number as u32, model, id, target_id, power, blast]);
    }
    let flash = w.u8(t + 0x1f);
    if flash != NONE { crate::effect::start(w, from, 0, 0x1_0000, flash, 0, 0, 0, 0, 0, 0, 0); }
    let flash = w.u8(t + 0x1e);
    if w.r32(o + FLAGS) & PLACED != 0 && flash != NONE { crate::effect::start(w, 0, 0, 0x6666, flash, 4, 0x20, 0, 0, id, 1, barrel); }
    let sound = w.u8(t + 7);
    if sound < 0x42 { let (x, z) = (w.r32(from), w.r32(from + 8)); w.call(SOUND, &[0x14, 8, sound, 0xf, x, 0x10, z, 0]); }
}
/// Points on the ground 12 and 9 cells ahead.
fn aim_ahead(w: &mut impl Host, o: u32, angles: u32, more: i32, far: u32, near: u32) {
    let p = w.vec(o + POS);
    for (at, by) in [(far, 0xc_0000), (near, 0x9_0000)] { w.set_vec(at, p); step_along(w, at, more.wrapping_add(by), angles); }
    for at in [far, near] { let v = w.vec(at); let y = land::height(w, v[0], v[2]); w.set(at + 4, y); }
}
fn look_for(w: &mut impl Host, o: u32, t: u32, near: u32, far: u32) -> u32 {
    let reach = w.i32(t + 0x24);
    let mut look = |at: u32, reach: i32| { let (x, z) = (w.r32(at), w.r32(at + 8)); w.call(0x8002_4348, &[o, x, z, reach as u32, 0x8002_4564, 0x8002_44bc]) };
    let v = look(near, reach.wrapping_sub(reach / 4));
    if v != 0 { v } else { look(far, reach) }
}
/// Id of what the next shot of the player's gun would go for, or 0; found as `launch` does.
pub fn target_of(w: &mut impl Host, gun: u32) -> u32 {
    let (o, t) = (w.r32(gun), type_of(w, gun));
    // Neither tanks nor decoys are aimed.
    if matches!(w.u8(t + 6) & 0x7f, 7 | 8) || mission_flags(w) & 0x400 != 0 { return 0; }
    let r = w.push(0x20);
    let (near, far) = (r, r + 0x10);
    aim_ahead(w, o, o + ANGLE, 0, far, near);
    let p = w.vec(o + POS);
    let up = ground::cell_height(w, p[0], p[2]).wrapping_sub(w.i32(far + 4));
    if up > 0 { aim_ahead(w, o, o + ANGLE, up.wrapping_mul(2), far, near); }
    let v = look_for(w, o, t, near, far);
    w.pop(0x20);
    if v == 0 { 0 } else { w.r32(v + ID) }
}
/// Damage of a shot, by who fires it.
fn damage(w: &mut impl Host, o: u32, t: u32) -> u32 {
    let v = w.r16(t + 0x1c);
    let marked = w.r32(o + FLAGS) & LEVEL != 0;
    let me = o == w.r32(PLAYER);
    if me && mission_flags(w) & 0x80 != 0 { (v << 2) as i16 as u32 } else if !marked { v as i16 as u32 } else if me { (v >> 1) as u32 } else { (v << 1) as i16 as u32 }
}
fn shoot(w: &mut impl Host, t: u32, [from, way, kind, number, model, id, target, power, blast]: [u32; 9]) -> u32 {
    let (a, b, time) = (w.r32(t + 8), w.r32(t + 12), w.r32(CLOCK).wrapping_sub(2));
    w.call(0x8003_eec0, &[from, way, a, b, time, kind, number, model, id, target, power, blast])
}
/// Add a shot to the world. (0x8003eec0)
#[allow(clippy::too_many_arguments)]
pub fn add_shot(w: &mut impl Host, from: u32, way: u32, a: u32, b: u32, time: u32, kind: u32, number: u32, model: u32, id: u32, target: u32, power: u32, blast: u32) -> u32 {
    if number as i16 >= 1 { return 0; }
    let r = w.push(0x70);
    let (new, own) = (r, r + 0x48);
    w.w8(own, kind as u8);
    w.w16(own + 2, power as u16);
    for (k, v) in [(4, blast), (8, id), (12, target), (16, b), (20, model)] { w.w32(own + k, v); }
    let (p, q) = (w.vec(from), w.vec(way));
    w.set_vec(new, p);
    w.set_vec(new + 12, q);
    for (k, v) in [(0x18, 0), (0x1c, 0), (0x20, a), (0x24, time), (0x28, 0), (0x2c, own), (0x30, 0)] { w.w32(new + k, v); }
    w.w16(new + 0x34, number as u16);
    for k in 0..6 { w.w16(new + 0x36 + k * 2, 0); }
    let table = w.r32(0x8007_60d0u32.wrapping_add((kind as i8 as i32 * 4) as u32));
    let o = spawn::add(w, table, 0, 0, new);
    w.pop(0x70);
    o
}
/// Draw missiles near a decoy towards it. (0x8003f638)
pub fn lure(w: &mut impl Host, x: i32, z: i32, reach: i32, _: u32, decoy: u32) {
    if reach == 0 { return; }
    let r = w.push(0x38);
    for (k, v) in [x as u32, z as u32, reach as u32, decoy].into_iter().enumerate() { w.w32(r + 0x20 + k as u32 * 4, v); }
    visit_big(w, x, z, reach, 0x8003_f68c, 0, 0x8003_f6a8, r + 0x20);
    w.pop(0x38);
}
/// (0x8003f68c)
pub fn is_missile(w: &mut impl Host, o: u32) -> bool { kind_name(w, o) == name(b"MISL") }
/// (0x8003f6a8)
pub fn lure_one(w: &mut impl Host, o: u32, rec: u32) -> u32 {
    let (p, x, z) = (w.vec(o + POS), w.i32(rec), w.i32(rec + 4));
    let near = crate::math::rough_distance(p[0], p[2], x, z) < w.i32(rec + 8) / 2;
    let decoy = if near { w.r32(rec + 12) } else { 0 };
    w.w32(o + 0xd4, decoy);
    if near { w.bits(o + FLAGS, 0, 0x800); }
    0
}
/// Visit the moving objects near a point. (0x800337d0)
#[allow(clippy::too_many_arguments)]
pub fn visit_big(w: &mut impl Host, x: i32, z: i32, reach: i32, first: u32, first_arg: u32, last: u32, last_arg: u32) -> u32 {
    let r = w.push(0x40);
    let mut o = w.r32(0x8009_06d0);
    let mut stop = 0;
    loop {
        let next = w.r32(o);
        if next == 0 { break; }
        if w.r32(o + FLAGS) & ASLEEP == 0 && (w.r32(0x8007_e318) == 0 || w.call(first, &[o, first_arg]) != 0) {
            method(w, o, 0x5c, r + 0x20, 0);
            let p = w.r32(r + 0x20);
            let p = w.vec(p);
            if crate::math::rough_distance(p[0], p[2], x, z) <= reach && last != 0 && w.call(last, &[o, last_arg]) != 0 { stop = 1; break; }
        }
        o = next;
    }
    w.pop(0x40);
    stop
}
/// Hurt everything around a blast; a negative reach hurts all alike. (0x8003f438)
pub fn blast(w: &mut impl Host, x: i32, z: i32, reach: i32, power: u32, by: u32) {
    if power == 0 || reach == 0 { return; }
    let n = reach.wrapping_abs();
    let Some(share) = (power << 16).checked_div((n >> 8) as u32) else { return };
    let r = w.push(0x40);
    for (k, v) in [x as u32, z as u32, n as u32, (reach < 0) as u32, share, by].into_iter().enumerate() { w.w32(r + 0x20 + k as u32 * 4, v); }
    sweep::visit_near(w, x, z, n, 0, 0, 0x8003_f4d0, r + 0x20, 1);
    w.pop(0x40);
}
/// (0x8003f4d0)
pub fn blast_one(w: &mut impl Host, o: u32, rec: u32) -> u32 {
    if land::clearance(w, o + POS) >= 0x1_0001 { return 0; }
    let mut left = w.i32(rec + 8);
    if w.r32(rec + 12) == 0 { let (p, x, z) = (w.vec(o + POS), w.i32(rec), w.i32(rec + 4)); left = left.wrapping_sub(crate::math::rough_distance(p[0], p[2], x, z)); }
    let v = ((left >> 8).wrapping_mul(w.i32(rec + 16)) >> 16).max(1);
    let by = w.r32(rec + 20);
    vehicle::damage(w, o, by, v as u32);
    crate::effect::start(w, o + POS, 0, v.wrapping_mul(0x1_0000) / 64 + 0x2e14, 10, 0, 0, 0x14, 0xd, 0, 0, 0);
    0
}
/// Best target within reach, by a test and a way of comparing. (0x80024348)
pub fn best_target(w: &mut impl Host, o: u32, x: i32, z: i32, reach: i32, test: u32, compare: u32) -> u32 {
    let r = w.push(0x40);
    let rec = r + 0x20;
    for (k, v) in [o, x as u32, z as u32, 0, 0x270f_0000, 0xffff_ff80].into_iter().enumerate() { w.w32(rec + k as u32 * 4, v); }
    sweep::visit_near(w, x, z, reach, test, o, compare, rec, 0);
    let v = w.r32(rec + 12);
    w.pop(0x40);
    v
}
/// Prefer dangerous and close targets. (0x800244bc)
pub fn compare_threat(w: &mut impl Host, o: u32, rec: u32) -> u32 {
    let me = w.r32(rec);
    let (p, q, d) = (w.vec(o + POS), w.vec(me + POS), w.r32(o + DATA));
    let score = ((w.r32(d + 0x20) & 0x7800) >> 11) as i32 - (motion::rough(p, q) >> 16);
    if w.i32(rec + 20) < score { w.w32(rec + 12, o); w.set(rec + 20, score); }
    0
}
/// Keep or change what an object is fighting; `new` forces a target. (0x8004a930)
pub fn keep_target(w: &mut impl Host, o: u32, mind: u32, new: u32) -> u32 {
    let (id, left) = (mind + 0x1c, mind + 0x20);
    if new != 0 { w.w32(left, 0xf0); let v = w.r32(new + ID); w.w32(id, v); return new; }
    let dt = w.i32(CLOCK).wrapping_sub(w.i32(o + TIME));
    if w.add(left, dt.wrapping_neg()) >= 1 {
        let v = w.r32(id);
        let t = list::by_id(w, v);
        if t != 0 && w.r32(t + FLAGS) & BIG != 0 { w.w32(id, 0); return 0; }
        return t;
    }
    let reach = w.i32(mind + 0x24);
    let reach = if w.r32(o + FLAGS) & LEVEL == 0 { reach.wrapping_mul(3) } else { reach << 2 };
    let (x, z) = (w.r32(o + POS), w.r32(o + POS + 8));
    let t = w.call(0x8002_4348, &[o, x, z, reach as u32, 0x8002_4564, 0x8002_44bc]);
    let v = if t == 0 { 0 } else { w.r32(t + ID) };
    w.w32(id, v);
    w.w32(left, if t == 0 { 0x18 } else { 0x78 });
    t
}
/// Steer a missile at its target; without one it falls. (0x8003efc4)
pub fn home(w: &mut impl Host, o: u32) -> u32 {
    let dt = w.i32(CLOCK).wrapping_sub(w.i32(o + TIME));
    if w.r32(o + FLAGS) & 0x800 != 0 { w.add(o + ANGLE + 4, dt.wrapping_mul(-0x78_0000)); return 0; }
    let id = w.r32(o + 0xd4);
    let t = list::by_id(w, id);
    if t == 0 { return 0; }
    let r = w.push(0x18);
    flight::angles_between(w, o + POS, t + POS, r);
    let want = [w.i32(r), w.i32(r + 4)];
    w.pop(0x18);
    let most = dt.wrapping_mul(0x1e_0000);
    for k in 0..2 {
        let a = o + ANGLE + k * 4;
        let turn = (want[k as usize].wrapping_sub(w.i32(a)).wrapping_add(0x800_0000) & TURN as i32).wrapping_sub(0x800_0000);
        w.add(a, if turn < most.wrapping_neg() { most.wrapping_neg() } else { turn.min(most) });
    }
    0
}

/// Refill the weapons of a list that have a number: -1 is all but kind 4, -2 only those. (0x8004bd78)
pub fn refill_matching(w: &mut impl Host, mut gun: u32, which: u32, amount: u32) {
    let which = which as i8;
    while gun != 0 {
        let fourth = w.r8(gun + 11) == 4;
        if w.r8(gun + 13) as i8 == which || which == -1 && !fourth || which == -2 && fourth { refill(w, gun, amount as i16 as u32); }
        gun = w.r32(gun + 20);
    }
}
/// Exchange a weapon for another type. (0x8004be34)
pub fn exchange(w: &mut impl Host, mut gun: u32, which: u32, to: u32, how: u32) {
    while gun != 0 { if w.r8(gun + 13) == which as u8 { set_type(w, gun, to, how); return; } gun = w.r32(gun + 20); }
}
/// (0x8004be88)
pub fn set_type(w: &mut impl Host, gun: u32, to: u32, how: u32) {
    w.w8(gun + 4, to as u8);
    let t = w.r32(0x8007_e6bc) + (to & 0xff) * 0x2c;
    if w.r32(t) == 0 { let v = w.r8(gun + 13); w.w8(gun + 4, v); return; }
    let f = w.r8(gun + 10);
    let f = match how {
        0 => { if f & 2 == 0 { let v = w.r16(gun + 8); w.w16(gun + 14, v); } f & 0xfb | 2 }
        1 => { w.w16(gun + 14, 0); f | 6 }
        _ => return,
    };
    w.w8(gun + 10, f);
    let n = w.r32(t + 32).wrapping_mul(w.u8(gun + 5) & 15);
    w.w16(gun + 8, n as u16);
}
