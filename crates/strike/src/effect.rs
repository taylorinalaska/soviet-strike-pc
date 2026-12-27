//! Smoke, fire, explosions and the light they throw on the ground.
//!
//! An effect object keeps: frame timers (+0x5a, +0x5b), animation frame (+0x5c), kind (+0x6c),
//! attachment (+0x6d), flags (+0x70), life left (+0x72), position (+0x74), velocity (+0x80),
//! acceleration (+0x8c), scale (+0x98), what it is attached to (+0x9c) and its sound (+0xa0).
use crate::{draw, host::Host, land, list, math::{self, mul}, matrix, object::{self, FLAGS, ID, MODEL, POS, TIME}};

const CLOCK: u32 = 0x8007_e694;
fn flags(w: &mut impl Host, o: u32, clear: u32, set: u32) -> u32 { let v = w.u16(o + 0x70); w.w16(o + 0x70, (v & !clear | set) as u16); v }
fn elapsed(w: &mut impl Host, o: u32) -> i32 { w.i32(CLOCK).wrapping_sub(w.i32(o + TIME)) }

/// Advance an effect's animation and life. (0x800409c0)
pub fn think(w: &mut impl Host, o: u32) -> u32 {
    let kind = w.u8(o + 0x6c);
    let dt = elapsed(w, o);
    let mut t = dt.wrapping_add(w.u8(o + 0x5a) as i32);
    if w.u16(o + 0x70) & 0x80 != 0 {
        // Still waiting to start.
        if t < (w.u8(o + 0x6f) as i32) << 2 { w.w8(o + 0x5a, t as u8); return 0; }
        flags(w, o, 0x80, 0);
        t = 0;
    }
    let life = w.i16(o + 0x72);
    let mut over = false;
    if life != 0 { let left = life.wrapping_sub(dt); w.w16(o + 0x72, left as u16); over = left as i16 <= 0; }
    if over || w.u16(o + 0x70) & 0x8010 == 0x10 { object::destroy(w, o); return 0; }
    flags(w, o, 0x8000, 0); // "was drawn", set again by draw
    let step = w.i32(0x8007_6438 + kind * 4);
    if t < step { w.w8(o + 0x5a, t as u8); return 0; }
    let mut n = t as u32 / step as u32;
    w.w8(o + 0x5a, (t as u32 % step as u32) as u8);
    if w.u16(o + 0x70) & 0x1000 != 0 { n = 0; flags(w, o, 0x1000, 0); w.w8(o + 0x5a, 0); }
    if w.u16(o + 0x70) & 1 != 0 { animate(w, o, kind, n); }
    if w.u16(o + 0x70) & 0x800 != 0 && w.u8(o + 0x5b) > 1 {
        flags(w, o, 0x800, 0);
        let scale = w.r32(o + 0x98);
        w.call(0x8004_0858, &[o + POS, 0, scale, 2, 0, 0, 0, 0, 0, 0, 0]);
    }
    if w.u16(o + 0x70) & 2 != 0 {
        let k = w.u8(o + 0x6d);
        if k < w.u8(o + 0x6e) { w.w8(o + 0x6d, k as u8 + 1); let id = w.r32(o + ID); w.w32(o + 0xd8, id); w.call(0x8004_0838, &[o + 0xa8]); }
    }
    0
}
fn animate(w: &mut impl Host, o: u32, kind: u32, n: u32) {
    let old = w.r32(o + 0x5c);
    let frame = object::animate(w, old, o + 0x5b, n);
    w.w32(o + 0x5c, frame);
    if frame == 0 {
        if w.u16(o + 0x70) & 4 == 0 { object::destroy(w, o); } else { w.w32(o + 0x5c, old); w.w8(o + 0x5b, 0); }
        return;
    }
    if kind > 7 {
        let p = w.vec(o + POS);
        if w.u16(o + 0x70) & 0x404 == 0 {
            // First frame: light the ground if it is close enough.
            let up = land::clearance(w, o + POS);
            flags(w, o, 0, 0x400);
            let reach = w.i32(o + 0x98).wrapping_mul(4);
            if up < reach { light_ground(w, p[0], p[2], reach.wrapping_sub(up)); }
        } else if kind == 13 && list::random(w) >> 15 & 1 == 0 {
            let r = list::random(w) & 0x1_fffe;
            light_ground(w, p[0], p[2], r as i32);
        }
    }
    if w.u16(o + 0x70) & 8 != 0 && list::random(w) & 0xffff < 0x4000 { w.call(0x8004_0520, &[o + 0x6c, 1]); }
}
/// Move an effect, or keep it on what it is attached to. (0x80040cf0)
pub fn travel(w: &mut impl Host, o: u32) -> u32 {
    let steps = elapsed(w, o);
    let f = w.push(0x80);
    let a = [0x10, 0x20, 0x30, 0x40, 0x50].map(|k| f + k);
    if w.u16(o + 0x70) & 0x40 != 0 { launch(w, o, a); flags(w, o, 0x40, 0); }
    if w.u16(o + 0x70) & 0x20 == 0 {
        if steps > 0 {
            let (mut p, mut v, push) = (w.vec(o + 0x74), w.vec(o + 0x80), w.vec(o + 0x8c));
            let drag = w.u16(o + 0x70) & 0x100 != 0;
            for _ in 0..steps {
                for k in 0..3 {
                    v[k] = v[k].wrapping_add(push[k]);
                    p[k] = p[k].wrapping_add(v[k]);
                    if drag { v[k] = mul(v[k], 0xf333); }
                }
            }
            w.set_vec(o + 0x74, p);
            w.set_vec(o + 0x80, v);
        }
        let p = w.vec(o + 0x74);
        w.set_vec(o + POS, p);
    } else {
        let id = w.r32(o + 0x9c);
        let host = list::by_id(w, id);
        if host == 0 { object::destroy(w, o); } else if ready(w, host) {
            attachment(w, o, host, [a[2], a[3], a[4]]);
            let m = w.r32(host + MODEL);
            matrix::transform_point(w, m + 4, a[2], o + POS);
        } else { let p = w.vec(host + POS); w.set_vec(o + POS, p); }
    }
    w.pop(0x80);
    0
}
/// Bring the carrying object up to date; true if it has a placed model.
fn ready(w: &mut impl Host, host: u32) -> bool {
    if w.i32(host + FLAGS) >= 0 { object::update(w, host); }
    w.r32(host + FLAGS) & 0x1000_0000 != 0
}
fn attachment(w: &mut impl Host, o: u32, host: u32, out: [u32; 3]) {
    let k = w.u8(o + 0x6d);
    match w.u8(o + 0x6e) {
        0 => { object::attach_point(w, host, k, out[0], out[1], out[2]); }
        1 => { object::attach_point_2(w, host, k, out[0], out[1], out[2]); }
        2 => { w.call(0x8003_aee8, &[host, k, out[0], out[1], out[2]]); }
        _ => {}
    }
}
/// Start from an attachment point, flying the way it faces.
fn launch(w: &mut impl Host, o: u32, a: [u32; 5]) {
    let id = w.r32(o + 0x9c);
    let host = list::by_id(w, id);
    if host == 0 || !ready(w, host) { return object::destroy(w, o); }
    attachment(w, o, host, [a[0], a[1], a[2]]);
    let (speed, push) = (w.i32(o + 0x88), w.i32(o + 0x94));
    let m = w.r32(host + MODEL) + 4;
    matrix::transform_point(w, m, a[0], o + 0x74);
    matrix::rotate_point(w, m, a[1], o + 0x80);
    let way = w.vec(o + 0x80);
    w.set_vec(o + 0x80, way.map(|v| mul(v, speed)));
    w.set_vec(o + 0x8c, way.map(|v| mul(v, push)));
    let p = w.vec(o + 0x74);
    w.set_vec(o + POS, p);
}
/// Draw an effect as a sprite scaled by distance. (0x800413b4)
pub fn draw(w: &mut impl Host, o: u32) -> u32 {
    if w.u16(o + 0x70) & 0x81 != 1 { return 0; }
    flags(w, o, 0, 0x8000);
    let (kind, frame) = (w.u8(o + 0x6c), w.u8(o + 0x5b));
    let sound = w.r32(o + 0xa0);
    if frame == 0 && sound != 0 {
        let (v, p) = (w.r32(o + 0xa4), w.vec(o + POS));
        w.call(0x8002_4dcc, &[sound, 8, v, 0xf, p[0] as u32, 0x10, p[2] as u32, 0]);
    }
    let f = w.r32(o + FLAGS);
    let mode = (f >> 11 & 1) + if f & 0x400 != 0 { 2 } else { 0 };
    let cel = { let a = w.r32(o + 0x5c); w.r32(a + 4) + frame * 16 };
    let image = w.r32(0x8007_e3b8) + w.u16(cel) * 12;
    let [at, size, palette] = [0, 4, 8].map(|k| w.r32(image + k));
    let colour = w.r32(0x8007_6470 + (kind << mode) * 4);
    let blend = w.r32(0x8007_64a8 + kind * 4);
    let p = draw::slot(w);
    w.w8(p + 3, 9);
    w.w32(p + 4, colour | 0x2e00_0000);
    let (u0, v0) = (at & 0xff, at >> 8 & 0xff00);
    let (u1, v1) = ((u0 + (size & 0xff)).wrapping_sub(1) & 0xff, (v0 + (size >> 8)).wrapping_sub(0x100) & 0xff00);
    let page = blend | (at & 0xf00) << 8 | (at & 0x100_0000) >> 4 | (at & 0x200_0000) << 2;
    w.w32(p + 0xc, u0 | v0 | (palette & 0x3f0) << 12 | (palette & 0xffff_0000) << 6);
    w.w32(p + 0x14, u1 | v0 | page);
    w.w32(p + 0x1c, u0 | v1);
    w.w32(p + 0x24, u1 | v1);
    let s = w.push(0x40);
    matrix::project(w, o + POS, s + 0x18);
    let (x, y, near) = (w.i32(s + 0x18), w.i32(s + 0x1c), w.i32(s + 0x24));
    w.pop(0x40);
    let mut scale = w.i32(o + 0x98).min(0x1_0000);
    let life = w.i16(o + 0x72);
    if kind == 13 && life < 60 { scale = mul(scale, mul(life << 16, 0x444)); } // shrink over the last second
    let k = mul(scale, near);
    let anchor = w.r32(cel + 4);
    let (ax, ay) = (anchor & 0xffff, (anchor & 0xffff_0000) as i32);
    let side = |d: u32| d.wrapping_mul(k as u32) >> 16;
    let left = (x as u32).wrapping_sub(side(ax)) & 0xffff;
    let right = (x as u32).wrapping_add(side((size & 0xffff).wrapping_sub(ax))) & 0xffff;
    let top = (y << 16).wrapping_sub(mul(ay, k)) as u32 & 0xffff_0000;
    let bottom = (y << 16).wrapping_add(mul((size.wrapping_sub(anchor) & 0xffff_0000) as i32, k)) as u32 & 0xffff_0000;
    for (o, v) in [(8, left | top), (16, right | top), (24, left | bottom), (32, right | bottom)] { w.w32(p + o, v); }
    draw::done(w);
    0
}
/// Brighten the ground cells around a point, fading with distance. (0x8009aa0c)
pub fn light_ground(w: &mut impl Host, x: i32, z: i32, reach: i32) {
    if reach <= 0x1_0000 { return; }
    let n = ((reach << 1) as u32).min(0x64_0000) >> 16;
    let turn = 0x4_0000 / (reach >> 12);
    for r in 0..n as i32 {
        let row = (z.wrapping_sub(reach).wrapping_add(r << 16) >> 16) & 0x1ff;
        for c in 0..n as i32 {
            let cx = x.wrapping_sub(reach).wrapping_add(c << 16);
            let d = math::rough_distance(x, z, cx & 0x1ff_0000, (row << 16) + 0xffff);
            if d >= reach { continue; }
            let cos = w.tables().sin_cos(((d >> 12).wrapping_mul(turn) >> 8) as u32).1;
            let add = (mul(cos, reach) << 5).clamp(0, 0xff_0000);
            let (row, col) = (0x1ff - row as u32, (cx >> 16) as u32 & 0x1ff);
            let light = (land::cell_light(w, row, col) << 16).wrapping_add(add);
            let most = 0xff_0000 - ((land::cell_texture(w, row, col) as i32) << 16);
            let v = if light < 0 { 0 } else { light.min(most) };
            land::set_cell_light(w, row, col, (v >> 16) as u32);
        }
    }
}
