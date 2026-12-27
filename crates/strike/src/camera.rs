//! The view: a camera matrix, its inverse, and a copy flipped for the ground.
use crate::{host::Host, matrix};

const POSITION: u32 = 0x8008_82a4;
const PLACED: u32 = 0x8009_2ee8;
const INVERSE: u32 = 0x8009_2f18;
const FLIPPED: u32 = 0x8009_2f98;

/// Turn rows into columns. (0x800194f4)
pub fn transpose(w: &mut impl Host, m: u32, out: u32) { for k in 0..9 { let v = w.r32(m + (k % 3 * 3 + k / 3) * 4); w.w32(out + k * 4, v); } }
/// Inverse of a rotation with a position. (0x80018f9c)
pub fn invert(w: &mut impl Host, m: u32, out: u32) {
    transpose(w, m, out);
    matrix::rotate_point(w, out, m + 0x24, out + 0x24);
    let v = w.vec(out + 0x24);
    w.set_vec(out + 0x24, v.map(i32::wrapping_neg));
}
fn moved(w: &mut impl Host) {
    let p = w.vec(POSITION);
    w.set_vec(PLACED + 0x24, p);
    matrix::rotate_point(w, INVERSE, POSITION, INVERSE + 0x24);
    let v = w.vec(INVERSE + 0x24);
    w.set_vec(INVERSE + 0x24, v.map(i32::wrapping_neg));
}
/// Move the camera without turning it. (0x80016cd8)
pub fn move_to(w: &mut impl Host, p: u32) { let v = w.vec(p); w.set_vec(POSITION, v); moved(w); }
/// Move the camera along its line of sight. (0x80016e40)
pub fn move_forward(w: &mut impl Host, by: i32) { matrix::add_scaled(w, POSITION, PLACED + 0x18, by, POSITION); moved(w); }
/// Set angles and position. (0x80016f04)
pub fn place(w: &mut impl Host, yaw: u32, pitch: u32, roll: u32, p: u32) {
    w.w32(0x8007_e574, roll);
    w.w32(0x8007_e5ec, pitch);
    w.w32(0x8007_e77c, yaw);
    matrix::from_angles(w, yaw, pitch, roll, PLACED);
    let v = w.vec(p);
    w.set_vec(POSITION, v);
    w.set_vec(PLACED + 0x24, v);
    invert(w, PLACED, INVERSE);
    matrix::copy(w, INVERSE, FLIPPED);
    for k in [4, 16, 28, 40] { let v = w.i32(FLIPPED + k); w.set(FLIPPED + k, v.wrapping_neg()); }
}
