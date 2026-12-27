//! What each kind of object does when it is made: take its model, size and strength from the description,
//! and pick up its weapons.
use crate::{create, host::Host, model, object::{FLAGS, MODEL}, person};

/// In a description: +0x18 speed, +0x2c model, +0x34 its number, +0x3a turning, +0x3c strength (whole points).
fn look(w: &mut impl Host, o: u32, d: u32) { let (m, n) = (w.r32(d + 0x2c), w.r16(d + 0x34)); w.w16(o + 0x5c, n); w.w32(o + MODEL, m); }
fn strength(w: &mut impl Host, d: u32, usual: i32) -> i32 { let v = w.i16(d + 0x3c); if v == 0 { usual } else { v << 16 } }
fn three(w: &mut impl Host, from: u32, to: u32) { for k in 0..3 { let v = w.r32(from + k * 4); w.w32(to + k * 4, v); } }

/// Only a model. (0x80036374)
pub fn plain(w: &mut impl Host, o: u32, _: u32, d: u32) -> u32 { look(w, o, d); 0 }
/// (0x8003685c)
pub fn building(w: &mut impl Host, o: u32, _: u32, d: u32) -> u32 { look(w, o, d); let v = strength(w, d, 0x200_0000); w.set(o + 0x60, v); 0 }
/// Things that move by themselves or are thrown; a negative turning rate turns them the other way. (0x80036934)
pub fn moving(w: &mut impl Host, o: u32, _: u32, d: u32) -> u32 {
    look(w, o, d);
    for a in [0x68, 0x64, 0x60] { w.w32(o + a, 0); }
    let v = w.i16(d + 0x3a);
    w.set(o + 0x6c, v.abs());
    if v < 0 { w.bits(o + FLAGS, 0, 0x400); }
    0
}
/// (0x800369a4)
pub fn push(w: &mut impl Host, o: u32, _: u32, speed: u32) -> u32 { three(w, speed, o + 0x60); w.bits(o + FLAGS, 0, 0x800); 0 }
/// (0x80036b8c)
pub fn speed(w: &mut impl Host, o: u32, _: u32, out: u32) -> u32 { three(w, o + 0x60, out); 0 }
/// (0x80036bb8)
pub fn light_building(w: &mut impl Host, o: u32, _: u32, d: u32) -> u32 { look(w, o, d); let v = strength(w, d, 0xaa_0000); w.set(o + 0x60, v); 0 }
/// A thing whose model has moving parts of its own. (0x800317e4)
pub fn jointed(w: &mut impl Host, o: u32, _: u32, d: u32) -> u32 {
    let (n, shape) = (w.r16(d + 0x34), w.r32(d + 0x2c));
    w.w16(o + 0x5c, n);
    model::set_up(w, o + 0x60, shape);
    w.w32(o + MODEL, o + 0x60);
    w.bits(o + FLAGS, 0, 0x1000_0000);
    let v = strength(w, d, 0xaa_0000);
    w.set(o + 0xa4, v);
    let v = w.i16(d + 0x3a);
    w.set(o + 0xa8, v);
    0
}
/// Turrets; one that sits on something starts at its middle. (0x800455c0)
pub fn turret(w: &mut impl Host, o: u32, _: u32, d: u32) -> u32 {
    look(w, o, d);
    if w.r32(o + 0x1c) != w.r32(o + 0x20) { for a in [0x34, 0x30, 0x2c] { w.w32(o + a, 0); } }
    w.w32(o + 0x60, 0);
    let v = strength(w, d, 0x4f_0000);
    w.set(o + 0x68, v);
    0
}
/// (0x8004563c)
pub fn arm_turret(w: &mut impl Host, o: u32, _: u32, order: u32) -> u32 { create::arm(w, o, o + 0x64, order); 0 }
/// (0x80033d74)
pub fn arm_person(w: &mut impl Host, o: u32, _: u32, order: u32) -> u32 { create::arm(w, o, o + 0x5c, order); 0 }
/// (0x80034ce0)
pub fn person_speed(w: &mut impl Host, o: u32, _: u32, out: u32) -> u32 { three(w, o + 0x84, out); 0 }
/// (0x80033d94)
pub fn person(w: &mut impl Host, o: u32, _: u32, d: u32) -> u32 {
    let a = o + 0xac;
    for k in 0..4 { w.w16(o + 0x90 + k * 2, 0); }
    three(w, d + 0x18, o + 0x84);
    w.w32(o + 0x98, 0x8007_55ec);
    create::set_up_motion(w, o);
    w.w32(o + 0x44, 0x2e14); w.w32(o + 0x48, 0x9999); w.w32(o + 0x4c, 0x9999);
    w.bits(o + FLAGS, 0, 0x40_0000);
    let set = w.r32(d + 0x2c);
    let (first, now) = (w.r32(set + 12), w.r32(0x8007_e694));
    w.w32(a, set);
    for k in [0x10, 4, 0x14, 8] { w.w32(a + k, 0); }
    w.w32(a + 0x18, now);
    w.w8(a + 0x1c, 0);
    w.w32(a + 12, first.wrapping_add(12));
    for k in 0..2 { let v = w.r16(d + 0x3c + k * 2); w.w16(o + 0xd0 + k * 2, v); }
    person::play_next(w, a, 999);
    person::animate(w, a);
    w.w32(o + 0x5c, 0); w.w32(o + 0xa4, 0); w.w16(o + 0xa8, 0);
    0
}
