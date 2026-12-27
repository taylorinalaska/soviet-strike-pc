//! Shots in flight: bullets, shells, rockets and missiles.
//!
//! A shot keeps its damage (+0x60, also the size of its blast), drive (+0x68), smoke trail
//! (+0x7c), last position (+0x80), owner (+0xd0) and when it burns out (+0xd8).
use crate::{effect, host::Host, land, list, math::mul, matrix, motion, object::{self, FLAGS, KIND, MODEL, PLACED, POS, TIME}};

const BULLET: u32 = u32::from_be_bytes(*b"BULT");
const CLOCK: u32 = 0x8007_e694;
fn is_bullet(w: &mut impl Host, o: u32) -> bool { let k = w.r32(o + KIND); w.r32(k) == BULLET }

/// Straight flight. (0x8003fa34)
pub fn fly(w: &mut impl Host, o: u32) -> u32 {
    if w.r32(CLOCK) >= w.r32(o + 0xd8) { object::destroy(w, o); return 0; }
    let p = w.vec(o + POS);
    w.set_vec(o + 0x80, p);
    let (trail, v) = (w.r32(o + 0x7c), w.r32(o + 0x64));
    w.w32(trail + 0x24, v);
    let dt = w.i32(CLOCK).wrapping_sub(w.i32(o + TIME));
    motion::drive(w, o, o + 0x68, dt);
    0
}
/// Fly by the shot's own way of steering, leaving smoke. (0x8003ee3c)
pub fn think(w: &mut impl Host, o: u32, way: u32, a: u32, b: u32) -> u32 {
    let f = w.r32(0x8007_5e70u32.wrapping_add(way));
    let r = w.call(f, &[o, way, a, b]);
    if r == 0 { trail(w, o); }
    r
}
/// Leave a puff of smoke behind. (0x8003f774)
pub fn trail(w: &mut impl Host, o: u32) {
    if is_bullet(w, o) || w.r32(o + FLAGS) & PLACED == 0 { return; }
    let m = w.r32(o + MODEL);
    let back = w.vec(m + 0x1c).map(|v| v.wrapping_neg() >> 4);
    let v = back.map(|v| v.wrapping_add(0x3d7).wrapping_sub(((list::random(w) & 0xffff) * 0x7ae >> 16) as i32));
    let f = w.push(0x58);
    w.set_vec(f + 0x30, v);
    effect::start(w, o + 0x80, f + 0x30, 0x1_4000, 4, 0, 0x4000, 0, 0, 0, 0, 0);
    w.pop(0x58);
}
/// Has it gone into the ground? If so move it back to the surface. (0x8003fc3c)
pub fn hit_ground(w: &mut impl Host, o: u32) -> bool {
    let (p, old) = (w.vec(o + POS), w.vec(o + 0x80));
    let ground = land::height(w, p[0], p[2]);
    let under = p[1].wrapping_sub(ground);
    if under >= 1 { return false; }
    let drop = old[1].wrapping_sub(p[1]);
    if drop == 0 { w.set_vec(o + POS, old); return true; }
    let k = matrix::reciprocal(w, drop.wrapping_abs());
    let back = mul(under, k) >> 2;
    let to = |k: usize| p[k].wrapping_add(back.wrapping_mul(p[k].wrapping_sub(old[k]) >> 2) >> 12);
    w.set_vec(o + POS, [to(0), ground, to(2)]);
    true
}
/// Splash, puff or blast where a shot meets the ground. (0x8003fab4)
pub fn land_hit(w: &mut impl Host, o: u32) {
    object::destroy(w, o);
    let damage = w.i32(o + 0x60);
    if damage < 0 { return; }
    let p = w.vec(o + POS);
    let bullet = is_bullet(w, o);
    let ground = land::height(w, p[0], p[2]);
    if ground == w.i32(0x8009_c394) {
        effect::start(w, o + POS, 0, if bullet { 0x6666 } else { 0x2_8000 }, 7, 0, 0x4000, 0x14, 0x17, 0, 0, 0);
    } else if bullet && damage <= 0xffff {
        effect::start(w, o + POS, 0, 0xb333, 0, 0, 0, 0x14, 0x12, 0, 0, 0);
    } else {
        let look = if list::random(w) & 3 != 0 { 0xc } else { 10 };
        effect::start(w, o + POS, 0, damage, look, 0, 0, 0x14, 0xc, 0, 0, 0);
        let [x, z, d, owner] = [POS, POS + 8, 0x60, 0xd0].map(|k| w.r32(o + k));
        let side = w.i16(o + 0x5e);
        w.call(0x8003_f438, &[x, z, d, side as u32, owner]);
    }
}
/// Set up a new shot. (0x8003ecf8)
pub fn set_up(w: &mut impl Host, o: u32, _: u32, new: u32) -> u32 {
    use crate::model;
    let own = w.r32(new + 0x2c);
    let kind = w.i8(own);
    let v = w.vec(new + 0x18);
    w.set_vec(o + 0x68, v);
    let n = w.r16(new + 0x34);
    w.w16(o + 0x5c, n);
    let (m, shape) = (o + 0x8c, w.r32(own + 0x14));
    model::set_up(w, m, shape);
    model::set_angles(w, m, o + object::ANGLE);
    model::set_position(w, m, o + POS);
    model::update_centre(w, m, shape);
    for (k, v) in [(0x78, 0x100), (0x74, 0), (0x76, 0), (0x7a, 0)] { w.w16(o + k, v); }
    let p = w.vec(o + POS);
    w.set_vec(o + 0x80, p);
    w.w32(o + MODEL, m);
    w.bits(o + FLAGS, 0, PLACED);
    let axes = w.r32(0x8007_6274u32.wrapping_add((kind * 4) as u32));
    w.w32(o + 0x7c, axes);
    for (to, from) in [(0xd0, 8), (0xd4, 12), (0x60, 4), (0x64, 16)] { let v = w.r32(own + from); w.w32(o + to, v); }
    let v = w.r16(own + 2);
    w.w16(o + 0x5e, v);
    let t = w.r32(CLOCK).wrapping_add(0x78);
    w.w32(o + 0xd8, t);
    0
}
/// A shot reaches something. (0x8003f198)
pub fn hit(w: &mut impl Host, o: u32, _: u32, target: u32) {
    let kind = w.r32(target + KIND);
    let mut sound = if w.r32(kind) == u32::from_be_bytes(*b"DUDE") { 0x13 } else { 0x11 };
    let data = w.r32(target + object::DATA);
    if data != 0 { sound = (w.r32(data + 0x20) >> 8 & 7) + 0x10; }
    explode_on(w, o, target, 0x4ccc, 8, sound);
}
/// Damage a target, unless one of the player's enemies hit another, and end the shot. (0x8003f208)
pub fn explode_on(w: &mut impl Host, o: u32, target: u32, scale: u32, look: u32, sound: u32) -> u32 {
    let owner = w.r32(o + 0xd0);
    let me = w.r32(0x8007_e170);
    let counts = owner == w.r32(me + object::ID) || {
        let by = list::by_id(w, owner);
        by != 0 && {
            let (a, b) = (w.r32(target + object::DATA), w.r32(by + object::DATA));
            let (side, foes) = (w.r32(a + 0x20) >> 19 & 15, w.r32(b + 0x20) >> 15 & 15);
            let mission = w.r32(0x8007_e6ec);
            side & foes != 0 && w.r32(mission + 12) & 0x40 == 0
        }
    };
    if counts {
        // The blast is for what stands around; the target takes the damage once.
        const PROTECT: u32 = 0x8003_f408;
        object::each_part(w, target, PROTECT, 1);
        let (x, z, reach, power) = (w.r32(o + POS), w.r32(o + POS + 8), w.r32(o + 0x60), w.i16(o + 0x5e) as u32);
        w.call(0x8003_f438, &[x, z, reach, power, owner]);
        object::each_part(w, target, PROTECT, 0);
        let power = w.i16(o + 0x5e) as u32;
        w.call(0x8003_a9dc, &[target, owner, power]);
    }
    object::destroy(w, o);
    effect::start(w, 0x8008_8b44, 0, scale as i32, look, 0, 0, 0x14, sound, 0, 0, 0);
    0
}
/// Kinds of shot with larger explosions. (0x8003f134)
pub fn hit_large(w: &mut impl Host, o: u32, _: u32, target: u32) { explode_on(w, o, target, 0x2_0000, 10, 13); }
/// (0x8003f164)
pub fn hit_medium(w: &mut impl Host, o: u32, _: u32, target: u32) { explode_on(w, o, target, 0x1_8000, 10, 13); }
