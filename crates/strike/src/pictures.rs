//! Decoder for packed pictures (films and the pause screen's stills), in place of the console's decoder chip and its library.
//!
//! A picture is a row of squares of 16 x 16 pixels, going down each column. A square has six blocks of 8 x 8: two for colour at half
//! size, then four for brightness. A block is a list of 16-bit codes: first 6 bits of scale and 10 bits of average; then 6 bits of
//! places to skip and a 10-bit weight; 0xfe00 ends it. Weights are in zigzag order of rising frequency.
use crate::host::Host;

/// Tables of the game: divisors for brightness and for colour, and the cosine table.
const FINE: u32 = 0x8007_dda0;
const COARSE: u32 = 0x8007_dde0;
const WAVES: u32 = 0x8007_de24;
/// Functions called when all codes are taken, and when the pixels asked for are there. They are in the library's table
/// of such functions.
const ON_CODES: u32 = 0x8007_c480;
const ON_PIXELS: u32 = 0x8007_c484;
const END: u16 = 0xfe00;
const ORDER: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28,
    35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63];

pub struct Tables { fine: [i32; 64], coarse: [i32; 64], waves: [i64; 64] }

/// Take one block from the codes. None at the end of the picture.
fn block(codes: &mut std::iter::Peekable<impl Iterator<Item = u16>>, divisors: &[i32; 64], waves: &[i64; 64]) -> Option<[i32; 64]> {
    while codes.next_if_eq(&END).is_some() {}
    let weight = |c: u16| ((c << 6) as i16 >> 6) as i32;
    let first = codes.next()?;
    let scale = (first >> 10) as i32;
    let mut b = [0i64; 64];
    let mut put = |k: usize, v: i32| b[if scale > 0 { ORDER[k] } else { k }] = v.clamp(-0x400, 0x3ff) as i64;
    put(0, if scale == 0 { weight(first) * 2 } else { weight(first) * divisors[0] });
    let mut k = 0;
    while let Some(c) = codes.next() {
        k += (c >> 10) as usize + 1;
        if k > 63 { break; }
        put(k, if scale == 0 { weight(c) * 2 } else { (weight(c) * divisors[k] * scale + 4) / 8 });
    }
    // From frequencies to points, first down, then across.
    let mut t = [0i64; 64];
    for x in 0..8 { for y in 0..8 { t[x + y * 8] = (0..8).map(|z| b[x + z * 8] * waves[y + z * 8]).sum(); } }
    let mut out = [0; 64];
    for x in 0..8 { for y in 0..8 {
        let v: i64 = (0..8).map(|z| t[z + y * 8] * waves[x + z * 8]).sum();
        out[x + y * 8] = ((v + 0x200_0000) >> 26).clamp(-128, 127) as i32;
    } }
    Some(out)
}
/// Decode to 15-bit colours with the top bit as given, or to 24-bit ones.
pub fn decode(codes: impl Iterator<Item = u16>, t: &Tables, deep: bool, mark: bool) -> Vec<u8> {
    let mut codes = codes.peekable();
    let mut out = vec![];
    let mut square = || {
        let red = block(&mut codes, &t.coarse, &t.waves)?;
        let blue = block(&mut codes, &t.coarse, &t.waves)?;
        let mut light = [[0; 64]; 4];
        for l in &mut light { *l = block(&mut codes, &t.fine, &t.waves)?; }
        Some((red, blue, light))
    };
    while let Some((red, blue, light)) = square() {
        for y in 0..16 { for x in 0..16 {
            let c = x / 2 + y / 2 * 8;
            let (r, b) = (red[c] as f32, blue[c] as f32);
            let l = light[x / 8 + y / 8 * 2][x % 8 + y % 8 * 8];
            let [r, g, b] = [1.402 * r, -0.3437 * b - 0.7143 * r, 1.772 * b].map(|v| ((l + v as i32).clamp(-128, 127) + 128) as u8);
            if deep { out.extend([r, g, b]); }
            else { out.extend((r as u16 >> 3 | (g as u16 >> 3) << 5 | (b as u16 >> 3) << 10 | (mark as u16) << 15).to_le_bytes()); }
        } }
    }
    out
}

/// Forget the picture; mode 0 also starts the console's interrupts afresh. (0x8007267c)
pub fn reset(w: &mut impl Host, mode: u32) {
    if mode == 0 { w.call(0x8005_c624, &[]); }
    w.decoded().clear();
}
/// Decode a picture: its number of words, then codes. Mode: 1 24-bit colours, 2 top bit of each 15-bit colour. (0x800727ac)
pub fn put(w: &mut impl Host, from: u32, mode: u32) {
    let (deep, mark) = (mode & 1 != 0, mode & 2 != 0);
    let head = w.r32(from) & !0xa00_0000 | ((!deep) as u32) << 27 | (mark as u32) << 25;
    w.w32(from, head);
    let codes: Vec<u16> = (0..(head & 0xffe0) * 2).map(|k| w.r16(from + 4 + k * 2)).collect();
    let mut table = |at: u32| std::array::from_fn(|k| w.u8(at + k as u32) as i32);
    let (fine, coarse) = (table(FINE), table(COARSE));
    let t = Tables { fine, coarse, waves: std::array::from_fn(|k| (w.i16(WAVES + k as u32 * 2) / 8) as i64) };
    w.decoded().extend(decode(codes.into_iter(), &t, deep, mark));
    let f = w.r32(ON_CODES);
    if f != 0 { w.interrupt(f); }
}
/// Fetch the next `n` words of pixels. (0x80072828)
pub fn take(w: &mut impl Host, to: u32, n: u32) {
    for k in 0..n & !31 { let v = [0; 4].map(|_: u8| w.decoded().pop_front().unwrap_or(0)); w.w32(to + k * 4, u32::from_le_bytes(v)); }
    let f = w.r32(ON_PIXELS);
    if f != 0 { w.interrupt(f); }
}
/// (0x80072848)
pub fn codes_done(_: &mut impl Host, _ask: u32) -> u32 { 0 }
/// (0x80072868)
pub fn pixels_done(_: &mut impl Host, _ask: u32) -> u32 { 0 }
/// Choose the function to call when the codes are taken; the one before. (0x80072888)
pub fn on_codes(w: &mut impl Host, f: u32) -> u32 { let old = w.r32(ON_CODES); w.w32(ON_CODES, f); old }
/// (0x800728ac)
pub fn on_pixels(w: &mut impl Host, f: u32) -> u32 { let old = w.r32(ON_PIXELS); w.w32(ON_PIXELS, f); old }
