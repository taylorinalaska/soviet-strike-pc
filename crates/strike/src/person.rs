//! People: walking, following the helicopter, shooting, falling, and their flat animated pictures.
//!
//! An animation state (+0xac of a person): picture set, name playing (+4), name to play next (+8),
//! sequence (+0xc), direction (+0x10), frame (+0x14), time of next frame (+0x18), rounds (+0x1c),
//! mirrored (+0x20). Names are four letters; the top bit marks a name rather than a number.
use crate::{draw, effect, flight, host::Host, land, list, matrix, motion, object::{self, method, *}, route, vehicle};

const CLOCK: u32 = 0x8007_e694;
/// Name of the falling animation, which is also a state of its own.
const FALLING: u32 = 0x29a;
/// Go on repeating the one that is playing.
const REPEAT: u32 = 999;
const PLAIN: u32 = 0x7fff_ffff;
const SPLASH: u32 = 0xf36c_7053;
const WAVE: u32 = 0xe576_6157;
const RUN: u32 = 0xa06e_7552;
const STAND: u32 = 0xe46e_7453;
const SHOOT: u32 = 0xc874_6853;
const AIM: u32 = 0xc86d_6941;
const ANIMATION: u32 = 0xac;
const SPEED: u32 = 0x94;
const HELD: u32 = 0x400;
const NO_ROUTE: u32 = 0xf000_0000;

/// Name of a numbered animation. (0x800277b4)
pub fn animation_name(w: &mut impl Host, k: u32) -> u32 { let t = w.r32(0x8008_886c); if (k as i32) < 0 { w.r32(t) } else { w.r32(t + k * 4) } }
/// (0x8001234c)
pub fn find_animation(w: &mut impl Host, set: u32, name: u32) -> u32 {
    let mut p = w.r32(set + 12) + 12;
    for _ in 0..w.i32(set + 0x18) { if w.r32(p) == name { return p; } p += 16; }
    0
}
/// The animation asked for, or else the set's first. (0x800123ac)
pub fn animation(w: &mut impl Host, set: u32, name: u32) -> u32 {
    let p = w.call(0x8001_234c, &[set, name]);
    if p != 0 { p } else { w.r32(set + 12) + 12 }
}
/// Ask for an animation once the present one ends. (0x80012054)
pub fn play_next(w: &mut impl Host, a: u32, name: u32) -> u32 {
    let ended = name == FALLING && w.r32(a + 8) == FALLING && { let s = w.r32(a + 12); let d = w.r32(s + 8); w.i32(d + 4) - 1 <= w.i32(a + 20) };
    w.w32(if ended { a + 4 } else { a + 8 }, name);
    1
}
fn restart(w: &mut impl Host, a: u32) { w.w32(a + 16, 0); w.w32(a + 20, 0); w.w8(a + 28, 0); }
/// Start an animation now. (0x80011f84)
pub fn play(w: &mut impl Host, a: u32, name: u32) -> bool {
    let plain = if (name as i32) < 0 { w.w32(a + 4, name); name & PLAIN } else {
        let v = if name == FALLING { name } else { animation_name(w, name) };
        w.w32(a + 4, v);
        v
    };
    let set = w.r32(a);
    let s = w.call(0x8001_23ac, &[set, plain]);
    w.w32(a + 12, s);
    if w.r32(s) != plain { return false; }
    restart(w, a);
    let long = if name == REPEAT { 0xe10 } else { w.r32(s + 12) };
    let t = w.r32(CLOCK);
    w.w32(a + 24, t.wrapping_add(long));
    true
}
/// Go on to the next frame when it is due. (0x800120ac)
pub fn animate(w: &mut impl Host, a: u32) {
    if w.r32(CLOCK) < w.r32(a + 24) { return; }
    let frame = w.add(a + 20, 1);
    let frames = { let s = w.r32(a + 12); let d = w.r32(s + 8); w.i32(d + 4) };
    if frame >= frames {
        match w.r32(a + 8) {
            REPEAT => { w.w32(a + 20, 0); let v = w.r8(a + 28); w.w8(a + 28, v.wrapping_add(1)); }
            FALLING => if w.r32(a + 4) == SPLASH { w.w32(a + 4, FALLING); } else { w.set(a + 20, frames - 1); },
            next => {
                w.w32(a + 4, next);
                w.w32(a + 8, REPEAT);
                let plain = if (next as i32) < 0 { next & PLAIN } else { animation_name(w, next) };
                let set = w.r32(a);
                let s = w.call(0x8001_23ac, &[set, plain]);
                w.w32(a + 12, s);
                restart(w, a);
            }
        }
    }
    let s = w.r32(a + 12);
    let t = w.r32(s + 12).wrapping_add(w.r32(CLOCK));
    w.w32(a + 24, t);
}
/// Which side is seen; half of them are mirrored. (0x800121cc)
pub fn face(w: &mut impl Host, a: u32, angle: u32) {
    let sides = { let s = w.r32(a + 12); w.i32(s + 4) };
    let mut k = 0;
    if sides > 0 {
        let mut d = w.i32(angle).wrapping_sub(w.i32(crate::ground::YAW) << 16);
        if d < -0x800_0000 { d = d.wrapping_add(0x1000_0000); }
        if d > 0x800_0000 { d = d.wrapping_sub(0x1000_0000); }
        k = d.wrapping_add(0xfa_0000).wrapping_mul(sides) / 0x800_0000;
        let mirrored = k < 0 && -k != sides;
        w.w32(a + 32, mirrored as u32);
        k = k.abs();
        if k > sides { k = sides - 1; }
    }
    w.set(a + 16, k);
}
/// Set up the picture of one frame and return its record. (0x8001250c)
pub fn picture(w: &mut impl Host, set: u32, palette: u32, k: i32) -> u32 {
    let own = w.r32(set + 8) == 0x9100_0006;
    let t = w.r32(set + if own { 0x18 } else { 0x14 });
    let k = if k < w.i32(t + 8) { k } else { 0 };
    let p = t.wrapping_add((k * 12 + 12) as u32);
    let image = w.r32(set + 16);
    let out = w.r32(image + 0x1c);
    for (at, from) in [(0, 2), (2, 0), (4, 8), (6, 10)] { let v = w.r16(p + from); w.w16(out + at, v); }
    let v = if own { let t = w.r32(set + 0x14); w.r32(t + palette * 4 + 12) } else { !0 };
    let out = w.r32(image + 0x20);
    w.w32(out, v);
    p
}
/// (0x80012478)
pub fn picture_own(w: &mut impl Host, set: u32, palette: u32, k: i32) -> u32 { picture(w, set, palette, k) }
/// (0x80012724)
pub fn frame(w: &mut impl Host, set: u32, animation: u32, side: u32, k: u32) -> u32 {
    let p = w.r32(animation + side * 16 + 8) + k * 4 + 16;
    let (palette, n) = (w.u8(p + 1), w.u16(p + 2) as i32 - 1);
    w.call(0x8001_250c, &[set, palette, n as u32])
}
/// (0x80034d5c)
pub fn draw(w: &mut impl Host, o: u32) -> u32 {
    const BASE_U: u32 = 0x8007_e0b0;
    const BASE_V: u32 = 0x8007_e0b4;
    let a = o + ANIMATION;
    w.call(0x8001_20ac, &[a]);
    if w.r32(a + 4) == FALLING { return 0; }
    face(w, a, o + ANGLE);
    let [set, name, side, k] = [0, 12, 16, 20].map(|k| w.r32(a + k));
    let rec = frame(w, set, name, side, k);
    let image = w.r32(set + 16);
    let (u, v) = (w.r32(BASE_U), w.r32(BASE_V));
    let own = { let p = w.r32(image + 0x20); w.r32(p) };
    let (pu, pv) = if own == !0 { (w.u16(o + 0xd0), w.u16(o + 0xd2)) } else { (own >> 16, own) };
    let palette = u.wrapping_add(pu) & 0xffff | v.wrapping_add(pv) << 16;
    let at = { let p = w.r32(image + 0x1c); [w.i16(p) as u32, w.i16(p + 2) as u32] };
    let texel = u.wrapping_add(at[0]).wrapping_mul(4) & 0xffff | v.wrapping_add(at[1]) << 16;
    let size = w.r32(rec + 8);
    let p = draw::slot(w);
    w.w8(p + 3, 9);
    w.w32(p + 4, 0x2e80_8080);
    let (left, top) = (texel & 0xff, texel >> 8 & 0xff00);
    let right = left.wrapping_add(size & 0xff).wrapping_sub(1) & 0xff;
    let bottom = top.wrapping_add(size >> 8).wrapping_sub(0x100) & 0xff00;
    w.w32(p + 0xc, left | top | (palette & 0x3f0) << 12 | (palette & 0xffff_0000) << 6);
    let page = (texel & 0xf00) << 8 | if w.r32(0x8007_e644).wrapping_sub(1) < 2 { (texel & 0x300_0000) >> 3 } else { (texel & 0x100_0000) >> 4 | (texel & 0x200_0000) << 2 };
    w.w32(p + 0x14, right | top | page);
    w.w32(p + 0x1c, left | bottom);
    w.w32(p + 0x24, right | bottom);
    let r = w.push(0x38);
    matrix::project(w, o + POS, r + 0x10);
    let exact = w.exact(14);
    let (x, y, scale) = (w.r32(r + 0x10), w.r32(r + 0x14), w.r32(r + 0x1c));
    w.pop(0x38);
    let sized = |v: u32| v.wrapping_mul(scale).wrapping_add(0x8000);
    let mut wide = sized(size & 0xffff) >> 16;
    let high = sized(size >> 16);
    let foot = w.r32(rec + 4);
    let (mut dx, dy) = if foot & 0xffff == 0 { (wide >> 1, high) } else { (sized(foot & 0xffff) >> 16, sized(foot >> 16)) };
    if w.r32(a + 32) == 1 { wide = wide.wrapping_neg(); dx = dx.wrapping_neg(); }
    let x0 = x.wrapping_sub(dx) & 0xffff;
    let x1 = x0.wrapping_add(wide) & 0xffff;
    let y0 = (y << 16).wrapping_sub(dy) & 0xffff_0000;
    let y1 = y0.wrapping_add(high) & 0xffff_0000;
    for (at, v) in [(8, x0 | y0), (0x10, x1 | y0), (0x18, x0 | y1), (0x20, x1 | y1)] { w.w32(p + at, v); }
    let k = scale as f32 / 65536.0;
    let (mut wide, high) = ((size & 0xffff) as f32 * k, (size >> 16) as f32 * k);
    let (mut dx, dy) = if foot & 0xffff == 0 { (wide / 2.0, high) } else { ((foot & 0xffff) as f32 * k, (foot >> 16) as f32 * k) };
    if w.r32(a + 32) == 1 { wide = -wide; dx = -dx; }
    let (x0, y0) = (exact[0] - dx, exact[1] - dy);
    for (at, x, y) in [(8, x0, y0), (0x10, x0 + wide, y0), (0x18, x0, y0 + high), (0x20, x0 + wide, y0 + high)] { w.note(p + at, [x, y, exact[2]]); }
    draw::done(w);
    0
}
/// Is it the helicopter, and on our side? (0x8002441c)
pub fn friend_landed(w: &mut impl Host, o: u32, me: u32) -> bool {
    let k = w.r32(o + KIND);
    w.r32(k) == u32::from_be_bytes(*b"HELO") && { let (a, b) = (w.r32(me + DATA), w.r32(o + DATA)); (w.r32(a + 0x20) & w.r32(b + 0x20)) >> 19 & 15 != 0 }
}
/// (0x800243b4)
pub fn distance(w: &mut impl Host, a: u32, b: u32) -> i32 { let (p, q) = (w.vec(a + POS), w.vec(b + POS)); motion::rough(p, q) }
/// (0x80024460)
pub fn compare_distance(w: &mut impl Host, o: u32, rec: u32) -> u32 {
    let me = w.r32(rec);
    let d = distance(w, me, o);
    if d < w.i32(rec + 16) { w.w32(rec + 12, o); w.set(rec + 16, d); }
    0
}
/// (0x800343a8)
pub fn think(w: &mut impl Host, o: u32) -> u32 {
    let dt = w.i32(CLOCK).wrapping_sub(w.i32(o + TIME));
    object::report_pickup(w, o, 1);
    w.w16(o + SPEED, 0);
    w.bits(o + FLAGS, 0, 0x800);
    if w.r32(o + 0xb4) == FALLING { fall(w, o, dt); return 0; }
    let a = o + ANIMATION;
    let next = |w: &mut _, name: u32| if Host::r32(w, o + FLAGS) & HELD == 0 { Host::call(w, 0x8001_2054, &[a, name]); };
    let r = w.push(0x60);
    let (way, spot) = (r + 0x30, r + 0x50);
    let data = { let d = w.r32(o + DATA); w.r32(d + 0x20) };
    let ours = { let me = w.r32(0x8007_e170); let d = w.r32(me + DATA); (w.r32(d + 0x20) & data) >> 19 & 15 != 0 };
    let mut following = false;
    if data >> 29 != 0 && w.r32(o + FLAGS) & 0x4_0000 == 0 && ours {
        // Someone to rescue: run to the helicopter and wave.
        let left = w.r16(o + 0xa8).wrapping_sub(dt as u16);
        w.w16(o + 0xa8, left);
        let t = if (left as i16) < 0 {
            w.w16(o + 0xa8, 0x5a);
            let (x, z) = (w.r32(o + POS), w.r32(o + POS + 8));
            let t = w.call(0x8002_4348, &[o, x, z, 0x4_0000, 0x8002_441c, 0x8002_4460]);
            let id = if t == 0 { 0 } else { w.r32(t + ID) };
            w.w32(o + 0xa4, id);
            t
        } else { let id = w.r32(o + 0xa4); list::by_id(w, id) };
        let mut near = true;
        if t != 0 {
            following = true;
            near = distance(w, o, t) < 0x5999;
            flight::angles_between(w, o + POS, t + POS, way);
        }
        w.w16(o + SPEED, if near { 0 } else { 0x100 });
        next(w, if near { WAVE } else { RUN });
    }
    if following {
        let to = w.r32(way);
        motion::turn_towards(w, to, o + ANGLE, 0x32, 0x44_0000, 0x1000_0000, dt);
        motion::drive(w, o, o + 0x84, dt);
    } else if w.r32(o + 0x5c) != 0 {
        let reach = w.r32(0x8007_5560 + (data & 3) * 4) << 3;
        let t = w.call(0x8003_4b50, &[o, reach]);
        if t == 0 { next(w, STAND); } else {
            flight::angles_between(w, o + POS, t + POS, way);
            let off = (w.i32(way).wrapping_sub(w.i32(o + ANGLE)).wrapping_add(0x800_0000) & 0xfff_ffff).wrapping_sub(0x800_0000);
            if (off.wrapping_abs() as f64) < f64::from_bits(0x4149_07f6_e5d4_c3b3) {
                method(w, t, 0x5c, spot, 0);
                let to = w.r32(spot);
                if vehicle::in_sight(w, o + POS, to, 0x8000) != 0 {
                    let (gun, now) = (w.r32(o + 0x5c), w.r32(CLOCK));
                    let fired = vehicle::fire(w, gun, 0xff, now);
                    if fired != 0 && w.r32(o + FLAGS) & HELD == 0 { w.call(0x8001_1f84, &[a, SHOOT]); }
                    let name = if w.r16(o + SPEED) == 0 { AIM } else { RUN };
                    next(w, name);
                }
            }
            flight::angles_between(w, o + POS, t + POS, way);
            let to = w.r32(way);
            motion::turn_towards(w, to, o + ANGLE, 0x32, 0x44_0000, 0x71_0000, dt);
        }
    }
    w.pop(0x60);
    let route = w.r32(o + 0x60);
    if !following && route != 0 && route != NO_ROUTE {
        route::travel(w, o, o + 0x84);
        w.bits(o + FLAGS, 0x800, 0);
        if w.r16(o + SPEED) != 0 { next(w, RUN); } else if w.r32(o + 0xb4) & PLAIN == RUN & PLAIN { next(w, STAND); }
    }
    if w.u16(o + 0x66) & 0x40 != 0 {
        // Standing on something.
        let id = w.r32(o + 0x6c);
        let on = list::by_id(w, id);
        if on != 0 {
            let y = w.i32(on + POS + 4);
            let high = object::size(w, on, 2);
            w.set(o + POS + 4, high.wrapping_mul(2).wrapping_add(y));
            if w.r32(on + FLAGS) & 0x40_0000 != 0 { let v = w.r16(o + 0x66); w.w16(o + 0x66, v & 0xffbf); }
        }
    }
    if w.r8(o + 0x76) == 0 { let p = w.vec(o + POS); let y = land::height(w, p[0], p[2]); w.set(o + POS + 4, y); }
    0
}
/// Thrown through the air: speeds at +0x70, +0x72 and +0x74.
fn fall(w: &mut impl Host, o: u32, dt: i32) {
    let a = o + ANIMATION;
    let mut up = w.i8(o + 0x74);
    for (at, v) in [(POS, 0x70), (POS + 8, 0x72)] { let v = w.i16(o + v).wrapping_mul(dt); w.add(o + at, v); }
    let p = w.vec(o + POS);
    let ground = land::height(w, p[0], p[2]);
    for _ in 0..dt { w.add(o + POS + 4, up * 0x100); if up > -0x10 { up -= 1; } }
    if ground < w.i32(o + POS + 4) { w.w8(o + 0x74, up as u8); return; }
    w.w8(o + 0x74, 0);
    w.set(o + POS + 4, ground);
    if ground == w.i32(0x8009_c394) {
        w.w16(o + 0x70, 0);
        w.w16(o + 0x72, 0);
        let set = w.r32(a);
        if w.call(0x8001_234c, &[set, SPLASH]) == 0 {
            w.call(0x8001_1f84, &[a, FALLING]);
            effect::start(w, o + POS, 0, 0x4ccc, 7, 0, 0, 0x14, 0x19, 0, 0, 0);
        } else if w.r32(a + 4) & PLAIN != SPLASH & PLAIN { w.call(0x8001_1f84, &[a, SPLASH]); }
        return;
    }
    for at in [0x70, 0x72] { let v = w.i16(o + at); if v >= 0x40 { w.w16(o + at, (v - 0x40) as u16); } else if v < -0x3f { w.w16(o + at, (v + 0x40) as u16); } }
    w.call(0x8001_2054, &[a, FALLING]);
}
/// Sequence that a kind of thing starts when it is destroyed, plus one. (0x800278a8)
pub fn last_sequence(w: &mut impl Host, look: u32, part: i32) -> u32 {
    let k = w.r32(look);
    let t = w.r32(0x8008_87f4);
    let first = w.u16(t.wrapping_add(k * 2)) as i32;
    let t = w.r32(0x8008_87fc);
    w.u8(t.wrapping_add((first + part) as u32 * 24) + 0x21)
}
/// A person is told something. (0x80033960)
pub fn message(w: &mut impl Host, o: u32, way: u32, m: u32, by: u32) -> u32 {
    use crate::{junction, sequence, weapon};
    let a = o + ANIMATION;
    let what = w.r8(m);
    let data = w.r32(o + DATA);
    let (first, count, occasions) = (w.u16(data + 10), w.i16(data + 8) as u32, w.r32(data + 4));
    match what & 0x7f {
        2 if w.i16(m + 2) == 1 => {
            play(w, a, STAND);
            play_next(w, a, REPEAT);
            let route = w.r32(o + 0x60);
            junction::leave(w, o, route);
            return 0;
        }
        9 => { let route = w.r32(o + 0x60); junction::leave(w, o, route); }
        10 => {
            // Killed: thrown into the air.
            if w.r32(o + FLAGS) & 0x10_0000 != 0 || w.r32(o + 0xb4) == FALLING { return 0; }
            w.bits(o + FLAGS, 0, 0x4400_0000);
            w.w32(o + 0x60, NO_ROUTE);
            for at in [0x70, 0x72] { let v = list::random(w) & 0xffff; w.w16(o + at, (v >> 4) as u16); }
            w.w8(o + 0x74, 15);
            play_next(w, a, FALLING);
            if count != 0 && occasions >> (what & 31) & 1 != 0 { let id = w.r32(o + ID); w.call(0x8002_b148, &[by, id, first, count, 10]); }
            let cry = match list::random(w) as u16 { 0xaaab.. => 14, 0x5556.. => 15, _ => 20 };
            let (x, z) = (w.r32(o + POS), w.r32(o + POS + 8));
            w.call(crate::player::SOUND, &[0x14, 8, cry, 15, x, 16, z, 0]);
            play_next(w, a, FALLING);
            let (look, part) = (w.r32(o + DATA), w.i16(o + NUMBER));
            let k = last_sequence(w, look, part);
            if k != 0 { let id = w.r32(o + ID); sequence::begin(w, id, o + POS, 0, 0, k - 1); }
            return 0;
        }
        0x15 => {
            let name = w.u16(m + 2);
            if !play(w, a, name) { return 0; }
            if w.r32(o + 0xb4) != FALLING { play_next(w, a, REPEAT); }
            let now = w.r32(a + 4) & PLAIN;
            if ![STAND, RUN, AIM, SHOOT, WAVE].iter().any(|n| n & PLAIN == now) { w.bits(o + FLAGS, 0, HELD); }
            return 0;
        }
        0x1d => {
            let v = w.r8(m + 1);
            if w.r32(o + 0xb4) == FALLING {
                w.w32(o + 0x60, NO_ROUTE);
                w.w16(o + 0x70, ((v & 0xf0) as i8 as i16 * 16) as u16);
                w.w8(o + 0x74, 15);
                w.w16(o + 0x72, ((v << 4) as i8 as i16 * 16) as u16);
                return 0;
            }
            let r = object::usual(w, o, way, m, by);
            let d = w.r32(o + DATA);
            let p = w.vec(o + POS);
            for (at, v) in [(0x14, p[0]), (0x16, p[1]), (0x18, 0x1ff_ffffi32.wrapping_sub(p[2]))] { w.w16(d + at, (v >> 9) as u16); }
            return r;
        }
        0x1e => { let (gun, k, n) = (w.r32(o + 0x5c), w.u8(m + 1), w.i16(m + 2) as u32); weapon::refill_matching(w, gun, k, n); return 0; }
        0x2a => { route::take(w, o, m); return 0; }
        0x2c => { let (gun, v, how) = (w.r32(o + 0x5c), w.u16(m + 2), w.u8(m + 1)); weapon::exchange(w, gun, v & 0xff, v >> 8, how); return 0; }
        _ => {}
    }
    object::usual(w, o, way, m, by)
}
/// (0x80033ec0)
pub fn remove(w: &mut impl Host, o: u32) -> u32 { route::quit(w, o) }
/// A guard at a post cannot be sent away. (0x80036b18)
pub fn guard_message(w: &mut impl Host, o: u32, way: u32, m: u32, by: u32) -> u32 {
    if w.r8(m) & 0x7f != 2 { let f = w.r32(0x8007_5770u32.wrapping_add(way)); return w.call(f, &[o, way, m, by]); }
    if w.i16(m + 2) == 1 { 0 } else { object::usual(w, o, way, m, by) }
}
/// (0x80036c34)
pub fn guard_meet(w: &mut impl Host, o: u32, _: u32, other: u32) -> u32 {
    if object::kind_flags(w, other) & 1 != 0 { w.bits(o + FLAGS, 0, 0x100); }
    0
}
