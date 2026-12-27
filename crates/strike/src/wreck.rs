//! Flying wreckage: single faces of a destroyed model.
use crate::{effect, host::Host, land, list, matrix, model, object::{self, method, ANGLE, DATA, FLAGS, MODEL, POS, SIZE, TIME}, sequence, spawn};

const CLOCK: u32 = 0x8007_e694;
/// Pieces in the air, and those of the player's helicopter.
const PIECES: u32 = 0x8007_e578;
const OWN_PIECES: u32 = 0x8007_e68c;
const MOST: i32 = 108;
const HELICOPTER: u32 = u32::from_be_bytes(*b"HELO");
const SPIN: u32 = 0x60;
const CORNERS: u32 = 0x6c;
const SPEED: u32 = 0x8c;
const PULL: u32 = 0x98;

/// Break a model into pieces. Returns how many. (0x80038a00)
pub fn break_up(w: &mut impl Host, o: u32) -> u32 {
    let kf = object::kind_flags(w, o);
    let d = w.r32(o + DATA);
    let room = MOST - w.i32(PIECES);
    if kf & object::NO_MODEL != 0 || w.r8(d + 0x1f) == 0xc9 || room < 1 || w.r32(o + FLAGS) & object::PLACED == 0 { return 0; }
    let placed = w.r32(o + MODEL);
    if w.i16(o + 0x5c) > 0 && object::refresh_model(w, o) == 0 { return 0; }
    let shape = w.r32(placed);
    if shape == 0 { return 0; }
    w.bits(placed + 0x40, 0, if kf & 0x1000_0000 == 0 { 0x100_0000 } else { 0 });
    let faces = w.r32(shape + 0x30);
    let n = w.r32(faces);
    let mut usable = vec![];
    for k in 0..n { usable.push((w.r32(faces + 4 + k * 8) >> 10 & 0x3f).wrapping_sub(2) < 2); }
    let count = usable.iter().filter(|u| **u).count() as i32;
    if count < 3 { return 0; }
    let kind = w.r32(o + object::KIND);
    let helicopter = w.r32(kind) == HELICOPTER;
    let wanted = if helicopter { count } else { count.min(18) }.min(room);
    let r = w.push(0x190);
    let new = r + 0x10;
    let (mut taken, mut found, mut made) = (vec![false; n as usize], 0, 0);
    for _ in 0..wanted {
        // Every face once; after that any.
        let k = loop {
            let k = list::random(w) % n;
            if usable[k as usize] && !(taken[k as usize] && found < count) { break k; }
        };
        taken[k as usize] = true;
        found += 1;
        w.w32(r + 0x58, k);
        w.w32(r + 0x5c, o);
        let p = w.vec(o + POS);
        w.set_vec(new, [p[0], p[1].wrapping_add(1), p[2]]);
        method(w, o, 0x58, r + 0x28, 0);
        let (t, d) = (w.r32(CLOCK), w.r32(o + DATA));
        for (at, v) in [(0x24, t), (0x28, if helicopter { 0x40_0800 } else { 0x40_0000 }), (0x2c, r + 0x58), (0x30, d)] { w.w32(new + at, v); }
        let (m, health) = (w.r16(o + 0x5c), w.r16(o + 0x28));
        for (at, v) in [(0x34, m), (0x36, 0), (0x38, health), (0x3a, 0), (0x3c, 0), (0x3e, 0), (0x40, 0)] { w.w16(new + at, v); }
        if spawn::add(w, 0x8007_5da4, 0, 0, new) != 0 { made += 1; }
    }
    w.pop(0x190);
    made
}
/// (0x80038d50)
pub fn burst(w: &mut impl Host, o: u32) -> u32 {
    if w.r32(0x8007_e718) & 1 == 0 { return 0; }
    let n = break_up(w, o);
    w.w32(0x8007_e350, n);
    n
}
/// Set up one piece. (0x80038d8c)
pub fn set_up(w: &mut impl Host, o: u32, _: u32, new: u32) {
    let own = w.r32(new + 0x2c);
    let (face, whole) = (w.r32(own), w.r32(own + 4));
    let placed = w.r32(whole + MODEL);
    let (n, shape) = (w.r16(new + 0x34), w.r32(placed));
    w.w16(o + 0x5c, n);
    w.w16(o + 0x5e, face as u16);
    w.w32(o + MODEL, shape);
    let f = w.r32(shape + 0x30) + face * 8 + 4;
    let points = w.r32(shape + 0x28) + 4;
    let c = [0, 1, 2, 3].map(|k| { let p = points + w.u8(f + 4 + k) * 8; [0, 2, 4].map(|a| w.i16(p + a) << 8) });
    let middle = [0, 1, 2].map(|k| c.iter().fold(0i32, |s, p| s.wrapping_add(p[k])) >> 2);
    let r = w.push(0x88);
    let (dir, corner) = (r + 0x10, r + 0x54);
    w.set_vec(dir, middle);
    let mut size = -1;
    for (k, p) in c.iter().enumerate() {
        w.set_vec(corner, *p);
        size = size.max(matrix::rough_distance(w, dir, corner));
        let at = o + CORNERS + k as u32 * 8;
        for a in 0..3 { w.w16(at + a * 2, (p[a as usize].wrapping_sub(middle[a as usize]) >> 8) as u16); }
        w.w16(at + 6, 0);
    }
    w.set_vec(o + SIZE, [size, size, size >> 1]);
    // Small pieces spin faster.
    let most = ((0x2_8000 - size.min(0x2_8000)) / 0x280 + 1) as u32;
    for k in 0..3 { let v = list::random(w) & most; w.w32(o + SPIN + k * 4, v); }
    matrix::transform_point(w, placed + 4, dir, o + POS);
    let down = -0xa0 - (list::random(w) & 0x1f) as i32;
    matrix::rough_normalize(w, dir);
    let a = list::random(w);
    let (s, c) = w.tables().sin_cos(a);
    let side = [s, (list::random(w) & 0xffff) as i32, c];
    w.set_vec(o + PULL, [s, (down << 12) + side[1], c]);
    let v = w.vec(dir);
    w.set_vec(dir, [0, 1, 2].map(|k| v[k].wrapping_add(side[k])));
    matrix::rough_normalize(w, dir);
    let v = w.vec(dir);
    w.pop(0x88);
    w.set_vec(o + SPEED, [v[0], v[1] << 4, v[2]]);
    w.add(PIECES, 1);
    if w.r32(o + FLAGS) & 0x800 != 0 { w.add(OWN_PIECES, 1); }
    let t = w.r32(CLOCK);
    w.w32(o + TIME, t.wrapping_sub(1));
    think(w, o);
}
/// (0x80039270)
pub fn remove(w: &mut impl Host, o: u32) -> u32 { w.add(PIECES, -1); if w.r32(o + FLAGS) & 0x800 != 0 { w.add(OWN_PIECES, -1); } 0 }
/// Fall and tumble until the ground. (0x800393c4)
pub fn think(w: &mut impl Host, o: u32) -> bool {
    let dt = w.i32(CLOCK).wrapping_sub(w.i32(o + TIME)).wrapping_mul(0x400);
    matrix::move_along(w, o + SPEED, o + PULL, dt, o + SPEED);
    matrix::move_along(w, o + POS, o + SPEED, dt, o + POS);
    let p = w.vec(o + POS);
    let ground = land::height(w, p[0], p[2]);
    let down = p[1].wrapping_add(w.i32(o + SIZE + 4) >> 1) <= ground;
    if down { object::destroy(w, o); land_puff(w, o, ground); } else { for k in [0, 4, 8] { let v = w.i32(o + SPIN + k); w.add(o + ANGLE + k, v); } }
    down
}
/// (0x800394b4)
pub fn draw(w: &mut impl Host, o: u32) -> u32 {
    let n = w.i16(o + 0x5c);
    let d = w.r32(o + DATA);
    if n < 0 || { let (x, z) = (w.u16(d + 0x14) << 9, w.u16(d + 0x18) << 9); object::streamed_model(w, n, x as i32, z as i32) != 0 } {
        let r = w.push(0x50);
        let m = r + 0x18;
        let a = w.vec(o + ANGLE).map(|v| v as u32);
        matrix::from_angles(w, a[0], a[1], a[2], m);
        let p = w.vec(o + POS);
        w.set_vec(m + 0x24, p);
        let (shape, face) = (w.r32(o + MODEL), w.i16(o + 0x5e) as u32);
        model::draw_loose(w, shape, m, o + CORNERS, face);
        w.pop(0x50);
    } else {
        object::destroy(w, o);
        let y = w.i32(o + POS + 4);
        land_puff(w, o, y);
    }
    0
}
/// Splash or dust where a piece lands. (0x800392a4)
pub fn land_puff(w: &mut impl Host, o: u32, ground: i32) {
    let (wide, tall) = (w.i32(o + SIZE), w.i32(o + SIZE + 4));
    let (look, life, flags, scale, sound) = if ground == w.i32(0x8009_c394) { (7, 0, 1, tall << 1, 0x18) } else {
        let k = sequence::random_below(w, 4) as u32 * 4;
        (w.r8(0x8007_5e20 + k), w.r16(0x8007_5e30 + k), if wide > 0x3_0000 { 9 } else { 1 }, tall, 13)
    };
    let r = w.push(0xa0);
    let d = r + 0x18;
    let p = w.vec(o + POS);
    describe(w, d, look, flags, life, [p[0], ground, p[2].wrapping_add(1)], scale, 0x14);
    w.w32(d + 0x38, sound);
    effect::create(w, d);
    w.pop(0xa0);
}
/// Fill in the description of an effect that stays where it is. The sound's number is left to the caller.
#[allow(clippy::too_many_arguments)]
pub fn describe(w: &mut impl Host, d: u32, look: u8, flags: u16, life: u16, at: [i32; 3], scale: i32, sound: u32) {
    for (k, b) in [look, 0, 5, 1].into_iter().enumerate() { w.w8(d + k as u32, b); }
    w.w16(d + 4, flags);
    w.w16(d + 6, life);
    w.set_vec(d + 8, at);
    w.set_vec(d + 0x14, [0; 3]);
    w.set_vec(d + 0x20, [0; 3]);
    w.set(d + 0x2c, scale);
    w.w32(d + 0x30, 0);
    w.w32(d + 0x34, sound);
}
