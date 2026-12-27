//! Functions written with plain values, or with the arguments of the original in memory, as the rest of the game calls them.
use crate::{clip, host::Host, math, music, sound, strings};

/// Options follow the command as further arguments, so they start at the caller's second slot.
pub fn command(w: &mut impl Host, what: u32, a: u32, b: u32, c: u32) -> u32 {
    let sp = w.push(0);
    for (k, v) in [a, b, c].into_iter().enumerate() { w.w32(sp + 4 + k as u32 * 4, v); }
    sound::command(w, what, sp + 4)
}
pub fn new_engine(w: &mut impl Host, a: u32, b: u32, c: u32, d: u32) -> u32 {
    let sp = w.push(0);
    for (k, v) in [a, b, c, d].into_iter().enumerate() { w.w32(sp + k as u32 * 4, v); }
    music::new_engine(w, sp)
}
/// The values follow as further arguments.
pub fn format(w: &mut impl Host, to: u32, pattern: u32, a: u32, b: u32) -> i32 {
    let sp = w.push(0);
    w.w32(sp + 8, a); w.w32(sp + 12, b);
    strings::format(w, to, pattern, sp + 8)
}
pub fn sin_cos(w: &mut impl Host, v: u32, s: u32, c: u32) { let r = w.tables().sin_cos(v); w.set(s, r.0); w.set(c, r.1); }
pub fn rotate(w: &mut impl Host, v: u32, x: u32, y: u32) { let p = (w.i32(x), w.i32(y)); let r = w.tables().rotate(v, p.0, p.1); w.set(x, r.0); w.set(y, r.1); }
pub fn line_side(w: &mut impl Host, x: i32, y: i32, ox: i32, oy: i32, a: u32) -> i32 { w.tables().line_side(x, y, ox, oy, a) }
pub fn length(w: &mut impl Host, x: i32, y: i32) -> i32 { w.tables().length(x, y) }
pub fn div_unsigned(_: &mut impl Host, n: u32, d: u32) -> u32 { math::div_unsigned(n, d) }
pub fn div(_: &mut impl Host, n: i32, d: i32) -> i32 { math::div(n, d) }
pub fn sqrt(_: &mut impl Host, v: u32) -> u32 { math::sqrt(v) }
pub fn line_visible(_: &mut impl Host, a: i32, b: i32, c: i32, d: i32) -> bool { clip::line_visible((a, b), (c, d), clip::SCREEN) }
