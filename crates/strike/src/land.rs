//! The map as the game stores it: 16 x 16 streamed blocks, plus a 64 x 64 working copy
//! of the cells around the camera. Each working cell is 5 bytes:
//! height (top bit is a flag), 0, texture, light, 0.
use crate::{host::{Host, V3}, math, matrix, terrain};

const LEFT: u32 = 0x8009_c798;
const TOP: u32 = 0x800a_189c;
const CELLS: u32 = 0x8009_c79c;
/// Non-zero when the height flag bit must be ignored.
const FLAGGED: u32 = 0x8009_c2f0;
/// Camera position.
pub const EYE: u32 = 0x8008_82a4;

fn cell(row: u32, col: u32) -> u32 { CELLS + (col & 63) * 5 + (row & 63) * 0x144 }
fn near(w: &mut impl Host, row: u32, col: u32) -> bool {
    let (l, t, r, c) = (w.i32(LEFT), w.i32(TOP), row as i32, col as i32);
    c >= l && r >= t && c < l + 64 && r < t + 64
}
/// Data for one 32x32 block of map cells, or 0. (0x800436d8)
pub fn map_layer(w: &mut impl Host, layer: u32, x: i32, z: i32) -> u32 {
    let slot = w.i8(0x8008_41a0u32.wrapping_add(((z >> 9) * 16 + (x >> 9)) as u32));
    if slot < 0 { return 0; }
    let p = w.r32(0x8008_8910 + slot as u32 * 4);
    if w.u8(p) >> (layer + 1 & 31) & 1 == 0 { return 0; }
    p + w.u16(p + layer * 2 + 2) * 4
}
fn block(w: &mut impl Host, row: u32, col: u32) -> u32 { map_layer(w, 3, (col as i32 >> 5) << 9, (row as i32 >> 5) << 9) }
/// Height byte of a map cell. (0x8009c1d8)
pub fn map_cell(w: &mut impl Host, row: u32, col: u32) -> u32 {
    match block(w, row, col) { 0 => terrain::NO_DATA as u32, p => w.u8(p + (row & 31) * 32 + (col & 31)) }
}
/// Texture byte of a map cell. (0x8009c170)
pub fn map_texture(w: &mut impl Host, row: u32, col: u32) -> u32 {
    match block(w, row, col) { 0 => 0x80, p => w.u8(p + (row & 31) * 32 + (col & 31) + 0x400) }
}
/// Copy a height into the working cells. (0x8009a748)
pub fn load_height(w: &mut impl Host, r: u32, c: u32, row: u32, col: u32) {
    let v = map_cell(w, row, col);
    let p = CELLS + c * 5 + r * 0x144;
    w.w8(p, v as u8);
    w.w8(p + 1, 0);
}
/// Copy a texture into the working cells and clear the light. (0x8009a7a8)
pub fn load_texture(w: &mut impl Host, r: u32, c: u32, row: u32, col: u32) {
    let v = map_texture(w, row, col);
    let p = CELLS + c * 5 + r * 0x144;
    w.w8(p + 2, v as u8);
    w.w8(p + 3, 0);
    w.w8(p + 4, 0);
}
/// Height byte at a cell, from the working copy when it is there.
pub fn height_byte(w: &mut impl Host, row: u32, col: u32) -> u8 {
    let b = if near(w, row, col) { w.r8(cell(row, col)) } else { map_cell(w, row, col) as u8 };
    if w.r32(FLAGGED) == 0 { b } else { b & 0x7f }
}
/// Ground height at a point. (0x8009accc)
pub fn height(w: &mut impl Host, x: i32, z: i32) -> i32 { terrain::height(x, z, |r, c| height_byte(w, r, c)) }
/// Height of a point above the ground. (0x8009b1e8)
pub fn clearance(w: &mut impl Host, p: u32) -> i32 { let v = w.vec(p); v[1].wrapping_sub(height(w, v[0], v[2])) }
/// Extra light on a working cell. (0x8009bfc0)
pub fn cell_light(w: &mut impl Host, row: u32, col: u32) -> i32 { if near(w, row, col) { w.i8(cell(row, col) + 4) } else { 0 } }
/// (0x8009c050)
pub fn set_cell_light(w: &mut impl Host, row: u32, col: u32, v: u32) {
    if near(w, row, col) {
        w.w32(0x8009_c8dc + (row & 63) * 0x144, 1); // row needs redrawing
        w.w8(cell(row, col) + 4, v as u8);
    }
}
/// (0x8009c0e0)
pub fn cell_texture(w: &mut impl Host, row: u32, col: u32) -> u32 { if near(w, row, col) { w.u8(cell(row, col) + 2) } else { 0 } }

/// Centre of a map cell in world units. (0x80043150)
pub fn cell_centre(w: &mut impl Host, col: u32, row: u32, out: u32) {
    for (k, v, size) in [(0, col, 0x8009_1078), (4, row, 0x8009_1088)] {
        let s = w.i32(size);
        w.set(out + k, ((v & 0xffff) as i32).wrapping_mul(s).wrapping_mul(0x1_0000).wrapping_add(s.wrapping_mul(0x1_0000) >> 1));
    }
}
/// Slant distance for a height at an angle. (0x8009b5c8)
pub fn over_cosine(w: &mut impl Host, v: i32, angle: u32) -> i32 { let c = w.tables().sin_cos(angle).1; math::div(v, c) }
/// Flat distance between two points. (0x8009b64c)
pub fn flat_distance(w: &mut impl Host, a: u32, b: u32) -> u32 {
    let (a, b) = (w.vec(a), w.vec(b));
    let (x, z) = (b[0].wrapping_sub(a[0]), b[2].wrapping_sub(a[2]));
    math::sqrt(math::mul(x, x).wrapping_add(math::mul(z, z)) as u32)
}

/// Where the line between two points meets the ground, by up to 10 halvings. (0x8009b7b0)
///
/// If both ends are on the same side it returns false and gives back the first point.
pub fn ray_to_ground(w: &mut impl Host, from: u32, to: u32, out: u32, tolerance: i32) -> bool {
    let (a, b) = (w.vec(from), w.vec(to));
    let hit = ray(w, a, b, tolerance);
    w.set_vec(out, hit.unwrap_or(a));
    hit.is_some()
}
fn ray(w: &mut impl Host, a: V3, b: V3, tolerance: i32) -> Option<V3> {
    let mut ground = |x: i32, z: i32| (height_byte(w, !z as u32 & 0x1ff, x as u32 & 0x1ff) as i32) << 13;
    let above = |g: i32, v: V3| g < v[1];
    let (mut hi, mut lo) = (a, b);
    let gb = ground(b[0] >> 16, b[2] >> 16);
    if above(ground(a[0] >> 16, a[2] >> 16), a) { if above(gb, b) { return None; } } else {
        if !above(gb, b) { return None; }
        (hi, lo) = (b, a);
    }
    let mut mid = a;
    for _ in 0..10 {
        let sum = [0, 1, 2].map(|k| hi[k].wrapping_add(lo[k]));
        mid = sum.map(|s| s / 2);
        // The cell is found from the sum, rounding towards zero.
        let part = |s: i32| s.wrapping_sub(s >> 31) >> 17;
        let g = ground(part(sum[0]), part(sum[2]));
        if g + tolerance / 2 < mid[1] { hi = mid; } else if g - tolerance / 2 <= mid[1] { break; } else { lo = mid; }
    }
    Some(mid)
}
/// Ground point under a screen position given relative to the centre. (0x8009bdf4)
pub fn screen_to_ground(w: &mut impl Host, sx: i32, sy: i32, out: u32) {
    let depth = w.i32(0x8007_e570) / 20;
    let v = [(sx << 16) / 20, (sy << 16) / 20, depth << 16];
    let p = matrix::to_world(w, 0x8009_2ee8, v);
    let e = w.vec(EYE);
    let down = p[1].wrapping_sub(e[1]);
    let kx = math::div(p[0].wrapping_sub(e[0]), down);
    let kz = math::div(p[2].wrapping_sub(e[2]), down);
    w.set_vec(out, [e[0].wrapping_sub(math::mul(kx, e[1])), 0, e[2].wrapping_sub(math::mul(kz, e[1]))]);
    ray_to_ground(w, EYE, out, out, 0x4000);
}
