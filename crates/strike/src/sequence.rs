//! Scripted effect sequences: a list of steps, each an effect, another sequence or a mission
//! action, with pauses between them.
//!
//! A running sequence: host object, effect id, position, turn (u16 at +0x14), then bytes: number,
//! next step (counted in words), ticks to wait, in use; and the time of the last update.
use crate::{ground, host::Host, list, math::{self, mul}, matrix, object};

const RUNNING: u32 = 0x8007_e3cc;
const SLOTS: u32 = 50;
const SIZE: u32 = 0x20;
const CLOCK: u32 = 0x8007_e694;

/// Random whole number below a limit. (0x800198ec)
pub fn random_below(w: &mut impl Host, n: i32) -> i32 { ((list::random(w) & 0x7fff).wrapping_mul(n as u32) >> 15) as i32 }
/// Scale a vector to a length. (0x8001a008)
pub fn set_length(w: &mut impl Host, n: i32, p: u32) {
    let old = math::sqrt(matrix::length_squared(w, p) as u32) as i32;
    if old > 0 { let k = math::div(n, old); let v = w.vec(p); w.set_vec(p, v.map(|x| mul(x, k))); }
}
/// Vector from a length and two angles. (0x8001b070)
pub fn from_polar(w: &mut impl Host, n: i32, pitch: u32, yaw: u32, out: u32) {
    let t = w.tables();
    let ((sy, cy), (sp, cp)) = (t.sin_cos(yaw), t.sin_cos(pitch));
    w.set_vec(out, [mul(sy, cp), sp, mul(cy, cp)]);
    set_length(w, n, out);
}

/// Start a sequence. (0x80042210)
pub fn begin(w: &mut impl Host, on: u32, at: u32, turn: u32, _: u32, number: u32) -> u32 {
    let base = w.r32(RUNNING);
    let Some(k) = (0..SLOTS).find(|k| w.r8(base + k * SIZE + 0x1b) == 0) else { return 0 };
    let s = base + k * SIZE;
    for (o, v) in [(0x1b, 1), (0x18, number as u8), (0x1a, 0), (0x19, 0)] { w.w8(s + o, v); }
    let t = w.r32(CLOCK);
    w.w32(s, on);
    w.w16(s + 0x14, turn as u16);
    w.w32(s + 0x1c, t);
    let v = w.vec(at);
    w.set_vec(s + 8, v);
    run(w, s);
    s
}
/// (0x800422cc)
pub fn run_all(w: &mut impl Host) { for k in 0..SLOTS { let s = w.r32(RUNNING) + k * SIZE; if w.r8(s + 0x1b) != 0 { w.call(0x8004_1b9c, &[s]); } } }

fn model_of(w: &mut impl Host, id: u32) -> (u32, u32) { let o = list::by_id(w, id); (o, if o == 0 { 0 } else { object::placed_model(w, o) }) }

/// Carry out the steps that are due. (0x80041b9c)
pub fn run(w: &mut impl Host, s: u32) -> u32 {
    const WAIT: u32 = 0x1a;
    /// Wait until the last effect is over.
    const FOR_EFFECT: u32 = 0xff;
    let header = w.r32(0x8007_e6d8) + w.u8(s + 0x18) * 8 + 4;
    let wait = w.u8(s + WAIT);
    // Ticks that have passed since the next step was due.
    let mut late = 0;
    if wait == FOR_EFFECT {
        let id = w.r32(s + 4);
        if list::by_id(w, id) == 0 { w.w8(s + WAIT, 0); }
    } else if wait != 0 {
        let passed = w.r32(CLOCK).wrapping_sub(w.r32(s + 0x1c));
        if passed <= wait { w.w8(s + WAIT, (wait - passed) as u8); } else { late = passed.wrapping_sub(wait) as i32; w.w8(s + WAIT, 0); }
    }
    let r = w.push(0x40);
    while w.r8(s + WAIT) == 0 && w.r8(s + 0x1b) != 0 {
        let step = w.i16(header) + w.u8(s + 0x19) as i32;
        let e = w.r32(0x8007_e6a4).wrapping_add((step * 4 + 4) as u32);
        perform(w, s, header, e, r + 0x20, &mut late);
        let next = w.r8(s + 0x19).wrapping_add(2);
        w.w8(s + 0x19, next);
        if w.i8(header + 2) <= next as i32 { w.w8(s + 0x1b, 0); }
    }
    w.pop(0x40);
    let t = w.r32(CLOCK);
    w.w32(s + 0x1c, t);
    0
}
/// One step: kind, what, wait, how it is placed, size, then an offset.
fn perform(w: &mut impl Host, s: u32, header: u32, e: u32, r: u32, late: &mut i32) {
    let (at, off) = (r, r + 0x10);
    let host = w.r32(s);
    let kind = w.u8(e);
    if kind & 0x80 != 0 {
        let k = w.u8(s + 0x18);
        w.call(0x8002_af3c, &[host, k << 17 | 0x3800, e]);
        return;
    }
    let (what, how, scale) = (w.u8(e + 1), w.i8(e + 3), (w.u8(e + 4) & 0x7f) << 12);
    let sequence = what & 0x80 != 0;
    match how {
        // Scattered around the start.
        -1 => for k in 0..3 {
            let spread = w.i8(header + 3);
            let d = random_below(w, spread << 1) - spread;
            let v = w.i32(s + 8 + k * 4).wrapping_add(d.wrapping_mul(0x1000));
            w.set(at + k * 4, v);
        },
        // At an offset, given directly or as length and angles.
        -3 | -2 => {
            let v = [w.i8(e + 5) << 12, w.i8(e + 6) << 12, w.i8(e + 7) << 12];
            if how == -3 { let (p, y) = (w.u8(e + 5) << 4, w.u8(e + 6) << 4); from_polar(w, v[2], p, y, off); } else { w.set_vec(off, v); }
            let turn = w.u16(s + 0x14);
            if turn != 0 {
                let v = w.vec(off);
                let (x, z) = w.tables().rotate(0x1000u32.wrapping_sub(turn), v[0], v[2]);
                w.set_vec(off, [x, v[1], z]);
            }
            let (_, m) = model_of(w, host);
            if m != 0 { matrix::rotate_point(w, m + 4, off, off); }
            let (a, b) = (w.vec(s + 8), w.vec(off));
            w.set_vec(at, [0, 1, 2].map(|k| a[k].wrapping_add(b[k])));
        }
        // At a point on the host's model. Effects find it themselves; sequences need it now.
        _ => if sequence {
            let (o, m) = model_of(w, host);
            if m == 0 || !object::attach_point_3(w, o, how as u32, at, off, off) { return; }
            matrix::transform_point(w, m + 4, at, at);
        }
    }
    if how < 0 {
        let v = w.vec(at);
        let floor = ground::cell_height(w, v[0], v[2]);
        if v[1] < floor || !sequence && what & 0x40 != 0 && how == -1 { w.set(at + 4, floor); }
    }
    let mut pause = |w: &mut _| {
        let n = Host::u8(w, e + 2) as i32;
        let left = if n < *late { *late -= n; 0 } else { let v = n - *late; *late = 0; v };
        Host::w8(w, s + 0x1a, left as u8);
    };
    if sequence {
        let turn = w.u16(s + 0x14) + (kind & 0x3f) * 0x40;
        w.call(0x8004_2210, &[host, at, turn, scale, what & 0x7f]);
        pause(w);
        return;
    }
    let (mut flags, mut life) = (0x8001, 0);
    let (host, group, point) = if how < 0 { (0, 0, 0) } else { flags = 0x8021; (host, 2, how as u32) };
    if what & 0x40 == 0 { pause(w); } else { flags |= 4; life = w.u8(e + 2) * 60; }
    if what & 0x3f != 0x3f {
        let sound = if kind == 0 { 0 } else { 0x14 };
        let id = w.call(0x8004_0858, &[if how < 0 { at } else { 0 }, 0, scale, what & 0x3f, life, flags, sound, kind, host, group, point]);
        w.w32(s + 4, id);
    }
}
