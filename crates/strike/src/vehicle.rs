//! Ground vehicles and gun turrets: moving, choosing targets, aiming.
use crate::{host::Host, land, list, math, matrix, motion, object::{self, method, ANGLE, CARRIER, DATA, FLAGS, ID, KIND, PART, POS, TIME}, camera, nearest, route};

const CLOCK: u32 = 0x8007_e694;
const PLAYER: u32 = 0x8007_e170;
const CAMERA_TARGET: u32 = 0x800a_18d8;
const IDLE: u32 = 0x800;
const NO_ROUTE: u32 = 0xf000_0000;
const fn name(b: &[u8; 4]) -> u32 { u32::from_be_bytes(*b) }
fn elapsed(w: &mut impl Host, o: u32) -> i32 { w.i32(CLOCK).wrapping_sub(w.i32(o + TIME)) }
fn data_flags(w: &mut impl Host, o: u32) -> u32 { let d = w.r32(o + DATA); w.r32(d + 0x20) }

/// (0x80033ff4)
pub fn think(w: &mut impl Host, o: u32) -> u32 {
    if w.r32(o + CARRIER) != w.r32(o + ID) { return 0; }
    let mission = w.r32(0x8007_e6ec);
    if w.r32(mission + 12) & 0x800 == 0 { return if w.r32(0x8007_e718) & 1 == 0 { patrol(w, o) } else { w.call(0x8003_43a8, &[o]) }; }
    // Following the player.
    let player = w.r32(PLAYER);
    let (a, b) = (w.vec(o + POS), w.vec(player + POS));
    let near = motion::rough(a, b) < 0xc_0000;
    let f = w.push(0x38);
    crate::flight::angles_between(w, o + POS, player + POS, f + 0x18);
    let way = w.r32(f + 0x18);
    w.pop(0x38);
    w.w16(o + 0x94, if near { 0 } else { 0x100 });
    if w.r32(o + FLAGS) & 0x400 == 0 { w.call(0x8001_2054, &[o + 0xac, if near { 0xe576_6157 } else { 0xa06e_7552 }]); }
    let dt = elapsed(w, o);
    motion::turn_towards(w, way, o + ANGLE, 0x32, 0x44_0000, 0x1000_0000, dt);
    motion::drive(w, o, o + 0x84, dt);
    let p = w.vec(o + POS);
    let y = land::height(w, p[0], p[2]);
    w.set(o + POS + 4, y);
    0
}
/// Tell an off-screen target it is being shot at.
fn threaten(w: &mut impl Host, o: u32, target: u32, shift: u32) {
    let (t, c) = (w.vec(target + POS), w.vec(CAMERA_TARGET));
    let player = w.r32(PLAYER);
    if motion::rough(t, c) > 0x1e_0000 && w.r32(target + CARRIER) != w.r32(player + CARRIER) {
        let (id, d) = (w.r32(o + ID), data_flags(w, o));
        damage(w, target, id, (d & 0x7800) >> shift);
    }
}
/// (0x8003a9dc)
pub fn damage(w: &mut impl Host, target: u32, by: u32, amount: u32) {
    let f = w.push(0x20);
    w.w32(f + 0x10, 8 | amount << 16);
    method(w, target, 0x40, f + 0x10, by);
    w.pop(0x20);
}
fn drive_route(w: &mut impl Host, o: u32) { route::travel(w, o, o + 0x84); }
fn idle(w: &mut impl Host, o: u32) -> bool { let r = w.r32(o + 0x60); r == 0 || r == NO_ROUTE }
/// (0x800341f0)
pub fn patrol(w: &mut impl Host, o: u32) -> u32 {
    object::report_pickup(w, o, 0);
    if idle(w, o) { w.bits(o + FLAGS, 0, IDLE); } else { drive_route(w, o); w.bits(o + FLAGS, IDLE, 0); }
    if w.r32(o + 0x5c) == 0 { return 0; }
    let r = list::random(w) & 0x3_ffff;
    if r >= (elapsed(w, o) as u32).wrapping_mul(0xa3) { return 0; }
    let d = data_flags(w, o);
    let reach = w.r32(0x8007_5560 + (d & 3) * 4) << 3;
    let t = target(w, o, reach);
    if t != 0 { threaten(w, o, t, 7); }
    0
}
/// Current target, looking for a new one from time to time. (0x80034b50)
pub fn target(w: &mut impl Host, o: u32, reach: u32) -> u32 {
    let left = (w.u16(o + 0xa8) as i32).wrapping_sub(elapsed(w, o));
    w.w16(o + 0xa8, left as u16);
    if left as i16 <= 0 {
        let (x, z) = (w.r32(o + POS), w.r32(o + POS + 8));
        let t = w.call(0x8002_4348, &[o, x, z, reach, 0x8002_4564, 0x8002_44bc]);
        let id = if t == 0 { 0 } else { w.r32(t + ID) };
        w.w32(o + 0xa4, id);
        w.w16(o + 0xa8, if t == 0 { 0x2d } else { 0xb4 });
        return t;
    }
    let id = w.r32(o + 0xa4);
    let t = list::by_id(w, id);
    if t != 0 && w.r32(t + FLAGS) & object::BIG != 0 { w.w32(o + 0xa4, 0); return 0; }
    t
}
/// (0x80049b94)
pub fn armed_think(w: &mut impl Host, o: u32) -> u32 {
    let r = if w.r32(0x8007_e718) & 1 == 0 { armed_patrol(w, o) } else { w.call(0x8004_9e08, &[o]) };
    nearest::offer_enemy(w, o);
    r
}
/// (0x80049c04)
pub fn armed_patrol(w: &mut impl Host, o: u32) -> u32 {
    let orders = w.r32(o + 0xa8);
    let turret = w.r32(o + PART);
    if turret != 0 && { let k = w.r32(turret + KIND); w.r32(k) == name(b"TURR") } {
        w.bits(turret + FLAGS, 0, IDLE);
        if w.r32(turret + 0x64) != 0 && w.r32(orders) != 1 && list::random(w) & 0x3_ffff < (elapsed(w, o) as u32).wrapping_mul(0x51e) {
            let t = w.call(0x8004_a930, &[o, o + 0xa8, 0]);
            if t != 0 { threaten(w, o, t, 10); }
        }
    }
    let holding = w.r32(o + 0xc4) != 0 && { let p = w.r32(o + 0xa8); w.r32(p).wrapping_sub(3) < 2 };
    if idle(w, o) || holding { w.bits(o + FLAGS, 0, IDLE); } else { drive_route(w, o); w.bits(o + FLAGS, IDLE, 0); }
    0
}
/// Turn a gun to its target and fire. (0x800456f4)
pub fn aim(w: &mut impl Host, o: u32) -> u32 {
    let id = w.r32(o + CARRIER);
    let base = list::by_id(w, id);
    let m = object::placed_model(w, base);
    if m == 0 || w.r32(o + 0x64) == 0 { return 0; }
    let k = { let k = w.r32(base + KIND); w.r32(k) };
    let target = if k == name(b"VEHI") || k == name(b"BOAT") { let id = w.r32(base + 0xc4); list::by_id(w, id) } else {
        let player = w.r32(PLAYER);
        let mission = w.r32(0x8007_e6ec);
        if data_flags(w, base) >> 15 & data_flags(w, player) >> 19 & 0xf != 0 && w.r32(mission + 12) & 0x40 == 0 && w.r32(player + FLAGS) & object::BIG == 0 { player } else { 0 }
    };
    if target == 0 { return 0; }
    let dt = w.i32(CLOCK).wrapping_sub(w.i32(o + TIME));
    let (to, from) = (w.vec(target + POS), w.vec(base + POS));
    let sure = (w.r32(base + FLAGS) | w.r32(o + FLAGS)) & 0x100 != 0;
    if !(sure || motion::rough(from, to) < 0x10_0000) || w.r32(o + FLAGS) & IDLE != 0 {
        if w.r32(o + ANGLE) != 0 { motion::turn_towards(w, 0, o + ANGLE, 0x40, 0xb_0000, 0x1000_0000, dt); }
        return 0;
    }
    let f = w.push(0xa8);
    let way = [0, 1, 2].map(|k| to[k].wrapping_sub(from[k]));
    let (at, out, inverse) = (f + 0x38, f + 0x28, f + 0x48);
    w.set_vec(at, way);
    camera::transpose(w, m + 4, inverse);
    matrix::rotate_point(w, inverse, at, out);
    let v = if base == o { way } else { w.vec(out) };
    let mut want = w.call(0x8006_0f30, &[v[2] as u32, v[0] as u32]).wrapping_mul(0x1_0000).wrapping_add(0xfc00_0000) & 0xfff_ffff;
    if base == o { want = want.wrapping_neg(); }
    let old = w.i32(o + ANGLE);
    let turn = ((want.wrapping_sub(old as u32).wrapping_add(0x800_0000) & 0xfff_ffff).wrapping_add(0xf800_0000)) as i32;
    let most = dt.wrapping_mul(0x14_0000);
    let step = if turn < most.wrapping_neg() { most.wrapping_neg() } else if turn > most { most } else { turn };
    w.set(o + ANGLE, old.wrapping_add(step) & 0xfff_ffff);
    if (turn.wrapping_abs() as f64) < f64::from_bits(0x4149_07f6_e5d4_c3b3) {
        let (a, b) = (f + 0x70, f + 0x74);
        method(w, o, 0x5c, a, 0);
        method(w, target, 0x5c, b, 0);
        let (p, q) = (w.r32(a), w.r32(b));
        if sure || in_sight(w, p, q, 0x8000) != 0 { let (gun, side) = (w.r32(o + 0x64), w.r32(base + 0x18)); fire(w, gun, 0xff, side); }
        if sure && list::random(w) & 0x3_ffff < dt.wrapping_mul(0x147a) as u32 { w.bits(base + FLAGS, 0x100, 0); w.bits(o + FLAGS, 0x100, 0); }
    }
    w.pop(0xa8);
    0
}
/// Fire the first weapon of a kind in a list, or simply the first for 0xff. (0x8004c0b0)
pub fn fire(w: &mut impl Host, mut gun: u32, kind: u32, side: u32) -> i32 {
    while gun != 0 {
        if kind as u8 == 0xff || w.r8(gun + 11) == kind as u8 { return w.call(0x8004_c154, &[gun, side]) as i8 as i32; }
        gun = w.r32(gun + 0x14);
    }
    0
}
/// Is the line between two points clear of objects? (0x800245d8)
pub fn in_sight(w: &mut impl Host, a: u32, b: u32, wide: u32) -> u32 {
    let (p, q) = (w.vec(a), w.vec(b));
    let f = w.push(0x60);
    let c = f + 0x20;
    w.set_vec(c, p);
    w.set_vec(c + 12, q);
    crate::flight::angles_between(w, a, b, c + 0x18);
    w.w32(c + 0x24, wide);
    w.w32(c + 0x28, 1);
    let d = math::rough_distance(p[0], p[2], q[0], q[2]);
    crate::sweep::visit_near(w, p[0].wrapping_add(q[0]) / 2, p[2].wrapping_add(q[2]) / 2, d / 3, 0x8002_473c, 0, 0x8002_4758, c, 0);
    let r = w.r32(c + 0x28);
    w.pop(0x60);
    r
}
/// Spin at a steady rate. (0x80036bf8)
pub fn rotate(w: &mut impl Host, o: u32) -> u32 {
    let (a, v, dt) = (w.i32(o + ANGLE), w.i32(o + 0x60), elapsed(w, o));
    w.set(o + ANGLE, a.wrapping_sub(v.wrapping_mul(dt)) & 0xfff_ffff);
    0
}
/// Place an object's model, on its carrier if it has one. (0x8003c67c)
pub fn place(w: &mut impl Host, o: u32) -> u32 {
    use crate::model;
    let m = object::placed_model(w, o);
    if m == 0 { return 0; }
    let id = w.r32(o + CARRIER);
    if id == w.r32(o + ID) {
        model::set_position(w, m, o + POS);
        model::set_angles(w, m, o + ANGLE);
    } else {
        let c = list::by_id(w, id);
        if c != 0 { place_on(w, o, m, c); }
        let p = w.vec(m + 0x28);
        w.set_vec(o + POS, p);
    }
    let shared = object::model(w, o);
    model::update_centre(w, m, shared);
    0
}
fn place_on(w: &mut impl Host, o: u32, m: u32, c: u32) {
    use crate::model;
    let cm = object::placed_model(w, c);
    if cm == 0 { model::set_position(w, m, c + POS); return model::set_angles(w, m, c + ANGLE); }
    let f = w.push(0x58);
    let at = f + 0x18;
    let id = w.r32(o + ID);
    // Ask the carrier where this part goes: a point and two directions.
    match method(w, c, 0x60, at, id) {
        1 => {
            matrix::use_matrix(w, cm + 4, 0, 8);
            for (from, to) in [(0, 0x28), (12, 0x10), (24, 0x1c)] { let v = w.vec(at + from); let v = matrix::transform(w, v); w.set_vec(m + to, v); }
            matrix::cross(w, m + 0x1c, m + 0x10, m + 4);
            for k in 0..3 { let d = w.i32(c + POS + k * 4); w.add(m + 0x28 + k * 4, d); }
            model::add_angles(w, m, o + ANGLE);
        }
        2 => {}
        _ => matrix::copy(w, cm + 4, m + 4),
    }
    w.pop(0x58);
}
/// Where a part sits on its carrier: the attachment point numbered like the part. (0x8003ca90)
pub fn part_place(w: &mut impl Host, o: u32, _: u32, out: u32, id: u32) -> bool {
    let p = list::by_id(w, id);
    if p == 0 || w.r32(o + CARRIER) != w.r32(p + CARRIER) || w.r32(p + ID) == w.r32(o + ID) { return false; }
    let k = w.i16(p + 0x2a);
    object::attach_point(w, o, k as u32, out, out + 12, out + 24)
}
/// Draw an object and its parts, with shadows unless its kind has none. (0x8003cc94)
pub fn draw(w: &mut impl Host, o: u32) -> u32 {
    if object::kind_flags(w, o) & 0x10_0000 == 0 { shadows(w, o); }
    let d = w.r32(o + DATA);
    let look = if d == 0 { 0 } else { w.r32(d + 0x10) };
    let mut p = o;
    while p != 0 {
        if w.r32(p + FLAGS) & 0x800_0000 == 0 { let m = object::placed_model(w, p); if m != 0 && object::model(w, p) != 0 { crate::model::place_in_view(w, m, 0, 0); crate::model::draw_model(w, m, look); } }
        p = w.r32(p + PART);
    }
    0
}
/// (0x8003cb5c)
pub fn shadows(w: &mut impl Host, mut o: u32) {
    while o != 0 {
        if w.r32(o + FLAGS) & 0x800_0004 == 0 { let m = object::placed_model(w, o); if m != 0 && object::model(w, o) != 0 { w.call(0x8004_29e4, &[o, m]); } }
        o = w.r32(o + PART);
    }
}

/// Something is in the way of a vehicle that does not fight. (0x80033ef8)
pub fn meet(w: &mut impl Host, o: u32, how: u32, other: u32) -> u32 {
    if object::kind_flags(w, other) & 1 != 0 { w.bits(o + FLAGS, 0, 0x100); }
    let dude = { let k = w.r32(other + KIND); w.r32(k) == name(b"DUDE") };
    if w.r32(o + FLAGS) & 0x800 == 0 && !dude || w.call(0x8003_d7a4, &[o, how, other]) != 0 { return 0; }
    if dude && (w.r32(other + 0x60) ^ w.r32(o + 0x60)) & 0xfff_ffff == 0 { return 0; }
    let dt = elapsed(w, o);
    crate::combat::back_off(w, o, o + 0x84, dt);
    w.set_vec(o + 0x84, [0; 3]);
    0
}
/// (0x80049b68)
pub fn speeds(w: &mut impl Host, o: u32, _: u32, out: u32) -> u32 { let v = w.vec(o + 0x84); w.set_vec(out, v); 0 }
/// A vehicle is told something. (0x8004991c)
pub fn message(w: &mut impl Host, o: u32, way: u32, m: u32, by: u32) -> u32 {
    use crate::{junction, spawn, weapon};
    let guns = w.r32(o + 0xa4);
    match w.r8(m) & 0x7f {
        8 => {
            let id = w.r32(o + ID);
            object::usual(w, o, way, m, by);
            let o = list::by_id(w, id);
            if o == 0 { return 0; }
            let health = w.i16(o + 0x28);
            let d = w.r32(o + DATA);
            let (look, part) = (w.r32(d), w.i16(o + object::NUMBER));
            if ((spawn::model_number(w, look, part) & 0xffff) >> 2) as i32 <= health { return 0; }
            let v = w.r16(o + 0xd0);
            w.w16(o + 0xd0, v | 0x10);
            0
        }
        9 => { let route = w.r32(o + 0x60); junction::leave(w, o, route); object::usual(w, o, way, m, by) }
        0x1e => { let (k, n) = (w.u8(m + 1), w.i16(m + 2) as u32); weapon::refill_matching(w, guns, k, n); object::next_part(w, o, way, m, by) }
        0x2a => { route::take(w, o, m); let v = w.r16(o + 0xd0); w.w16(o + 0xd0, v | 0x80); 0 }
        0x2c => { let (v, how) = (w.u16(m + 2), w.u8(m + 1)); weapon::exchange(w, guns, v & 0xff, v >> 8, how); object::next_part(w, o, way, m, by) }
        0x39 => { let k = w.u16(m + 2) & 0x7f; set_aim(w, k, o + 0xa8); 0 }
        _ => object::usual(w, o, way, m, by),
    }
}
/// (0x8002402c)
pub fn set_aim(w: &mut impl Host, k: u32, out: u32) { let v = w.r32(0x8007_511c + k * 4); w.w32(out, v); }
/// Sort objects and what goes with them by depth. (0x80049690)
pub fn sort_by_depth(w: &mut impl Host, t: u32, with: u32, n: i32) {
    let mut gap = 1;
    while gap <= n { gap = gap * 3 + 1; }
    while gap > 2 {
        gap /= 3;
        for i in gap..n {
            let at = |k: i32| k as u32 * 4;
            let (o, v) = (w.r32(t + at(i)), w.r32(with + at(i)));
            let d = w.i32(o + 0x50);
            let mut j = i - gap;
            while j >= 0 {
                let p = w.r32(t + at(j));
                if w.i32(p + 0x50) <= d { break; }
                let q = w.r32(with + at(j));
                w.w32(t + at(j + gap), p);
                w.w32(with + at(j + gap), q);
                j -= gap;
            }
            if j != i - gap { w.w32(t + at(j + gap), o); w.w32(with + at(j + gap), v); }
        }
    }
}
/// (0x800498e4)
pub fn remove(w: &mut impl Host, o: u32) -> u32 { route::quit(w, o) }
/// A turret meets something: its vehicle does. (0x80045c38)
pub fn turret_meet(w: &mut impl Host, o: u32, way: u32, other: u32, b: u32) -> u32 {
    if object::kind_flags(w, other) & 1 != 0 { w.bits(o + FLAGS, 0, 0x100); }
    let id = w.r32(o + CARRIER);
    if id != w.r32(o + ID) {
        let c = list::by_id(w, id);
        if object::kind_flags(w, c) & 6 != 0 { object::method(w, c, way + 0x2c, other, b); }
    }
    0
}
/// (0x80045618)
pub fn turret_remove(_: &mut impl Host, _: u32) -> u32 { 0 }
/// A turret is told something. (0x8004565c)
pub fn turret_message(w: &mut impl Host, o: u32, way: u32, m: u32, by: u32) -> u32 {
    use crate::weapon;
    let guns = w.r32(o + 0x64);
    match w.r8(m) & 0x7f {
        0x1e => { let (k, n) = (w.u8(m + 1), w.i16(m + 2) as u32); weapon::refill_matching(w, guns, k, n); 0 }
        0x2c => { let (v, how) = (w.u16(m + 2), w.u8(m + 1)); weapon::exchange(w, guns, v & 0xff, v >> 8, how); 0 }
        _ => object::usual(w, o, way, m, by),
    }
}
/// Dark patches under a model, where the sun puts them on the ground. (0x800429e4)
pub fn ground_shadow(w: &mut impl Host, o: u32, m: u32) {
    use crate::{draw, math, matrix, model};
    if object::placed_model(w, o) == 0 { return; }
    let shape = if w.i16(o + 0x5c) < 1 { let p = w.r32(o + object::MODEL); w.r32(p) } else { object::refresh_model(w, o) };
    if w.r32(shape + 0x40) == 0 { return; }
    let r = w.push(0xf8);
    let mut k = 0;
    loop {
        let boxes = w.r32(shape + 0x40);
        if k >= w.r32(boxes) { break; }
        let b = boxes + 4 + k * 24;
        k += 1;
        let v = w.r32(0x8007_e128);
        w.w32(r + 0x18, v);
        let (c, half) = (w.vec(b), w.vec(b + 12));
        for (n, (x, z)) in [(-1, -1), (1, -1), (1, 1), (-1, 1)].into_iter().enumerate() {
            let p = r + 0x20 + n as u32 * 8;
            for (at, v) in [(0, c[0] + x * half[0]), (2, 0), (4, c[2] + z * half[2])] { w.w16(p + at, (v >> 8) as u16); }
        }
        matrix::copy(w, m + 4, r + 0x60);
        let sun = w.vec(0x8009_3004);
        w.add(r + 0x84, -math::mul(sun[0], 0x1000));
        w.add(r + 0x8c, -math::mul(sun[2], 0x1000));
        let id = w.r32(o + CARRIER);
        let whole = list::by_id(w, id);
        let whole = w.r32(whole + object::MODEL);
        let y = w.r32(whole + 0x2c);
        w.w32(r + 0x88, y);
        model::to_view(w, r + 0x60, r + 0x90);
        matrix::project_points(w, r + 0x90, r + 0x20, r + 0x40, r + 0x18, 4);
        let p = draw::slot(w);
        w.call(0x8005_e27c, &[p, 0, 0, 0, 0]);
        draw::done(w);
        let p = draw::slot(w);
        w.w8(p + 3, 5);
        w.w32(p + 4, 0x2a00_0000);
        for (n, c) in [0, 1, 3, 2].into_iter().enumerate() { let v = w.r32(r + 0x40 + c * 8); w.w32(p + 8 + n as u32 * 4, v); }
        draw::done(w);
    }
    w.pop(0xf8);
}
