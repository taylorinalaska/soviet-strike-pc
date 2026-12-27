//! Ground height.
use crate::math::mul;

/// Ground height at a world position, blended between the four nearest map cells.
/// `cell(row, column)` returns the stored height of a cell; the map is 512 x 512 cells
/// and rows count down as `z` grows. (0x8009accc, gameplay overlay)
pub fn height(x: i32, z: i32, mut cell: impl FnMut(u32, u32) -> u8) -> i32 {
    let (c0, r0) = ((x >> 16) as u32 & 0x1ff, !(z >> 16) as u32 & 0x1ff);
    let (c1, r1) = (c0 + (c0 < 0x1ff) as u32, r0 + (r0 < 0x1ff) as u32);
    let (fx, fz) = (x & 0xffff, !z & 0xffff);
    let mut at = |r, c| (cell(r, c) as i32) << 13;
    let (a, b, d, e) = (at(r0, c0), at(r0, c1), at(r1, c1), at(r1, c0));
    let near = a + mul(fx, b - a);
    let far = e + mul(fx, d - e);
    near + mul(fz, far - near)
}
/// Height of cells that have no map data. (0x8009c1d8)
pub const NO_DATA: u8 = 13;
