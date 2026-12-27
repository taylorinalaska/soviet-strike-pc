//! Parts of the console's own library that the game uses and that only compute something.
use crate::host::Host;

/// Angle of a slope from 0 to 1 in 1024 steps, 1025 entries: how far a point is turned from the x axis.
const SLOPES: u32 = 0x8007_c620;

/// Angle of (x, y) from the x axis, -2048 to 2048. (0x80060f30)
pub fn angle_of(w: &mut impl Host, y: i32, x: i32) -> i32 {
    let (far, side) = (x.wrapping_abs(), y.wrapping_abs());
    if far == 0 && side == 0 { return 0; }
    fn slope(w: &mut impl Host, small: i32, large: i32) -> i32 {
        // Large numbers lose their low bits here, not there, to stay within 32 bits.
        let k = if small & 0x7fe0_0000 == 0 { (small << 10).wrapping_div(large) } else { small.wrapping_div(large >> 10) };
        w.i16(SLOPES.wrapping_add(k.wrapping_mul(2) as u32))
    }
    let mut a = if side < far { slope(w, side, far) } else { 0x400 - slope(w, far, side) };
    if x < 0 { a = 0x800 - a; }
    if y < 0 { -a } else { a }
}
/// Where the parts of a picture file (TIM, from its second word) are and go: kind, place and size of the picture (+4) and its data (+12),
/// place and size of its colours (+16) and their data (+24). (0x8006078c)
pub fn picture_parts(w: &mut impl Host, from: u32, to: u32) {
    fn part(w: &mut impl Host, from: u32, to: u32) { for k in (0..8).step_by(2) { let v = w.r16(from + 4 + k); w.w16(to + k, v); } w.w32(to + 8, from + 12); }
    let kind = w.r32(from);
    w.w32(to, kind);
    let mut p = from + 4;
    if kind & 8 != 0 { part(w, p, to + 16); let n = w.r32(p); p = p.wrapping_add(n & !3); }
    part(w, p, to + 4);
}
/// Usual drawing surroundings for a part of video memory: clip, offset, page 10, dither, no clearing. (0x8005fefc)
pub fn draw_place(w: &mut impl Host, to: u32, x: i32, y: i32, wide: i32, high: i32) -> u32 {
    for (k, v) in [x, y, wide, high, x, y, 0, 0, 0, 0, 10].into_iter().enumerate() { w.w16(to + k as u32 * 2, v as u16); }
    for (o, v) in [(0x16, 1), (0x17, 0), (0x18, 0), (0x19, 0), (0x1a, 0), (0x1b, 0)] { w.w8(to + o, v); }
    to
}
/// Usual settings to show a part of video memory. (0x8005ffbc)
pub fn show_place(w: &mut impl Host, to: u32, x: i32, y: i32, wide: i32, high: i32) -> u32 {
    for (k, v) in [x, y, wide, high, 0, 0, 0, 0].into_iter().enumerate() { w.w16(to + k as u32 * 2, v as u16); }
    w.w32(to + 0x10, 0);
    to
}
/// Number of a texture page. (0x8005fff8)
pub fn texture_page(_: &mut impl Host, colours: u32, blend: u32, x: u32, y: u32) -> u32 {
    (colours & 3) << 7 | (blend & 3) << 5 | (y & 0x100) >> 4 | (x & 0x3ff) >> 6 | (y & 0x200) << 2
}
