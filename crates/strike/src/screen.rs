//! The drawing part of the console's library: commands and pictures for the graphics chip, and what it shows. The chip is reached
//! through three functions of `Host`. Everything is done at once, so there is never anything to wait for.
//!
//! Drawing settings (92 bytes): clip x, y, w, h; offset x, y; texture window x, y, w, h; +20 texture page, +22 dither,
//! +23 draw on the shown lines too, +24 clear first, +25 red, green, blue; +28 the commands made of these.
//! Display settings (20 bytes): place x, y, w, h; window on the television x, y, w, h; +16 interlaced, +17 24-bit colours.
use crate::host::Host;

const CHIP: u8 = 3;
/// Kind of chip, debug level (+2), size of video memory (+4, +6), last drawing settings (+16) and display settings (+108).
const LIBRARY: u32 = 0x8007_c4ec;
const DRAWING: u32 = LIBRARY + 0x10;
const SHOWN: u32 = LIBRARY + 0x6c;
/// The empty command every list ends with.
const LAST: u32 = 0x0007_c5a8;
const WIDTH: i32 = 1024;
const HEIGHT: i32 = 512;
/// Leaves nothing as it was, so the next settings are sent whole.
fn forget(w: &mut impl Host, p: u32, bytes: u32) { for k in 0..bytes { w.w8(p + k, 0xff); } }
fn copy(w: &mut impl Host, to: u32, from: u32, bytes: u32) { for k in (0..bytes).step_by(4) { let v = w.r32(from + k); w.w32(to + k, v); } }

/// Start afresh (mode 0), or stop drawing. (0x8005d14c)
pub fn reset(w: &mut impl Host, mode: u32) -> u32 {
    if mode & 7 != 0 { return 0; }
    for k in 0..0x80 { w.w8(LIBRARY + k, 0); }
    w.call(0x8005_c624, &[]);
    w.screen_control(0);
    w.w8(LIBRARY, CHIP);
    w.w8(LIBRARY + 1, 1);
    w.w16(LIBRARY + 4, WIDTH as u16);
    w.w16(LIBRARY + 6, HEIGHT as u16);
    forget(w, DRAWING, 0x5c);
    forget(w, SHOWN, 0x14);
    CHIP as u32
}
/// (0x8005d3bc)
pub fn set_debug(w: &mut impl Host, level: u32) -> u32 { let v = w.r8(LIBRARY + 2); w.w8(LIBRARY + 2, level as u8); v as u32 }
/// Kind of graphics chip. The library treats this one like the first. (0x8005d4d4)
pub fn chip(w: &mut impl Host) -> u32 { w.r8(LIBRARY) as u32 }
/// Show the picture, or black. (0x8005d550)
pub fn show(w: &mut impl Host, on: u32) {
    if on == 0 { forget(w, SHOWN, 0x14); }
    w.screen_control(0x300_0000 | (on == 0) as u32);
}
/// Wait until all is drawn, or ask how much is left. (0x8005d5ec)
pub fn sync(_: &mut impl Host, _ask: u32) -> u32 { 0 }

/// Place and size as the chip takes them; a size out of range is made to fit, also for the caller.
fn area(w: &mut impl Host, r: u32, wide: i32, high: i32) -> [u32; 2] {
    let (x, y) = (w.i16(r + 4).clamp(0, wide), w.i16(r + 6).clamp(0, high));
    w.w16(r + 4, x as u16);
    w.w16(r + 6, y as u16);
    [w.r32(r), w.r32(r + 4)]
}
/// Fill a part of video memory. (0x8005d780)
pub fn clear(w: &mut impl Host, r: u32, red: u32, green: u32, blue: u32) -> u32 {
    let c = (blue << 16 | green << 8 | red) & 0xff_ffff;
    let [at, size] = area(w, r, WIDTH - 1, HEIGHT - 1);
    if at & 0x3f == 0 && size & 0x3f == 0 { w.screen_send(&[0xe600_0000, 0x200_0000 | c, at, size]); return 0; }
    // The quick way only does whole columns of 16 pixels in this library's view, so draw a rectangle without clip or offset.
    let [from, to, shift] = [3, 4, 5].map(|k| { w.screen_control(0x1000_0000 | k); w.screen_take() & 0xff_ffff });
    w.screen_send(&[0xe300_0000, 0xe4ff_ffff, 0xe500_0000, 0xe600_0000, 0x6000_0000 | c, at, size, 0xe300_0000 | from, 0xe400_0000 | to, 0xe500_0000 | shift]);
    0
}
/// Send a picture to video memory. (0x8005d814)
pub fn load(w: &mut impl Host, r: u32, from: u32) -> u32 {
    let [at, size] = area(w, r, WIDTH, HEIGHT);
    let n = ((size & 0xffff) * (size >> 16)).div_ceil(2);
    if n == 0 { return 0; }
    let mut words = vec![0x100_0000, 0xa000_0000, at, size];
    for k in 0..n { words.push(w.r32(from + k * 4)); }
    w.screen_send(&words);
    0
}
/// Fetch a picture from video memory. (0x8005d878)
pub fn store(w: &mut impl Host, r: u32, to: u32) -> u32 {
    let [at, size] = area(w, r, WIDTH, HEIGHT);
    let n = ((size & 0xffff) * (size >> 16)).div_ceil(2);
    if n == 0 { return 0; }
    w.screen_send(&[0x100_0000, 0xc000_0000, at, size]);
    for k in 0..n { let v = w.screen_take(); w.w32(to + k * 4, v); }
    0
}
/// Copy within video memory. (0x8005d8dc)
pub fn shift(w: &mut impl Host, r: u32, x: u32, y: u32) -> i32 {
    let (at, size) = (w.r32(r), w.r32(r + 4));
    if size & 0xffff == 0 || size >> 16 == 0 { return -1; }
    w.screen_send(&[0x8000_0000, at, y << 16 | x & 0xffff, size]);
    0
}
/// Make an empty list of `n` places, drawn from the last to the first. (0x8005da58)
pub fn empty_list(w: &mut impl Host, list: u32, n: u32) -> u32 {
    for k in 1..n { let p = list + k * 4; w.w32(p, (p - 4) & 0xff_ffff); }
    w.w32(list, LAST);
    list
}
fn send(w: &mut impl Host, p: u32, n: u32) {
    let words: Vec<u32> = (0..n).map(|k| w.r32(p + 4 + k * 4)).collect();
    w.screen_send(&words);
}
/// Draw one shape. (0x8005daf0)
pub fn draw_one(w: &mut impl Host, p: u32) { let n = w.r8(p + 3) as u32; send(w, p, n); }
/// Draw a list: each entry has the place of the next (24 bits) and its number of words. (0x8005db50)
pub fn draw_list(w: &mut impl Host, list: u32) {
    let mut p = list;
    loop {
        let head = w.r32(p);
        send(w, p, head >> 24);
        if head & 0x80_0000 != 0 { break; }
        p = head & 0xff_ffff | 0x8000_0000;
    }
}

fn corner(kind: u32, x: i32, y: i32) -> u32 { kind | (y.clamp(0, HEIGHT - 1) as u32) << 10 | x.clamp(0, WIDTH - 1) as u32 }
fn mode(all_lines: u32, dither: u32, page: u32) -> u32 { 0xe100_0000 | ((dither != 0) as u32) << 9 | page & 0x9ff | ((all_lines != 0) as u32) << 10 }
fn window(w: &mut impl Host, r: u32) -> u32 {
    if r == 0 { return 0; }
    let part = |v: i32| ((-v) as u32 & 0xff) >> 3;
    0xe200_0000 | (w.u8(r + 2) >> 3) << 15 | (w.u8(r) >> 3) << 10 | part(w.i16(r + 6)) << 5 | part(w.i16(r + 4))
}
/// Make a command that sets texture page, dither and texture window. (0x8005e27c)
pub fn make_mode(w: &mut impl Host, p: u32, all_lines: u32, dither: u32, page: u32, r: u32) {
    w.w8(p + 3, 2);
    w.w32(p + 4, mode(all_lines, dither, page & 0xffff));
    let v = window(w, r);
    w.w32(p + 8, v);
}
/// Make the commands of drawing settings `e`. (0x8005e2d4)
pub fn make_settings(w: &mut impl Host, p: u32, e: u32) {
    let [x, y, wide, high, dx, dy] = [0, 2, 4, 6, 8, 10].map(|o| w.i16(e + o));
    // Sums are cut to 16 bits, as in the original.
    let end = |a: i32, n: i32| (a + n - 1) as i16 as i32;
    let page = w.u16(e + 20);
    let (dither, all_lines) = (w.u8(e + 22), w.u8(e + 23));
    let win = window(w, e + 12);
    let mut code = vec![corner(0xe300_0000, x, y), corner(0xe400_0000, end(x, wide), end(y, high)),
        0xe500_0000 | (dy as u32 & 0x7ff) << 11 | dx as u32 & 0x7ff, mode(all_lines, dither, page), win, 0xe600_0000];
    if w.r8(e + 24) != 0 {
        let c = w.u8(e + 25) | w.u8(e + 26) << 8 | w.u8(e + 27) << 16;
        let (wide, high) = (wide.clamp(0, WIDTH - 1) as u32, high.clamp(0, HEIGHT - 1) as u32);
        let place = |x: i32, y: i32| (y as u32) << 16 | x as u32 & 0xffff;
        if x & 0x3f == 0 && wide & 0x3f == 0 { code.extend([0x200_0000 | c, place(x, y)]); } else { code.extend([0x6000_0000 | c, place(x - dx, y - dy)]); }
        code.push(high << 16 | wide);
    }
    w.w8(p + 3, code.len() as u8);
    for (k, v) in code.into_iter().enumerate() { w.w32(p + 4 + k as u32 * 4, v); }
}
/// Use drawing settings. (0x8005dbc4)
pub fn use_settings(w: &mut impl Host, e: u32) -> u32 {
    make_settings(w, e + 28, e);
    w.bits(e + 28, 0, 0xff_ffff);
    draw_list(w, e + 28);
    copy(w, DRAWING, e, 0x5c);
    e
}
/// (0x8005dc88)
pub fn settings(w: &mut impl Host, to: u32) -> u32 { copy(w, to, DRAWING, 0x5c); to }
/// Use display settings. Only what changed is sent. (0x8005dcc0)
pub fn use_display(w: &mut impl Host, e: u32) -> u32 {
    let [x, y, wide, high, left, top, across, down] = [0, 2, 4, 6, 8, 10, 12, 14].map(|o| w.i16(e + o));
    w.screen_control(0x500_0000 | (y as u32 & 0x3ff) << 10 | x as u32 & 0x3ff);
    let same = |w: &mut _, o: u32| Host::r32(w, SHOWN + o) == Host::r32(w, e + o);
    if !(same(w, 8) && same(w, 12)) {
        w.w8(e + 18, 0);
        let from = left * 10 + 0x260;
        let to = if across == 0 { left * 10 + 0xc60 } else { from + across * 10 };
        let from = from.clamp(500, 0xcda);
        let to = if to < from + 0x50 { from + 0x50 } else { to.min(0xcda) };
        w.screen_control(0x600_0000 | (to as u32 & 0xfff) << 12 | from as u32 & 0xfff);
        let from = top + 16;
        let to = if down == 0 { from + 0xf0 } else { from + down };
        let from = from.clamp(0, 0xfe);
        let to = if to < from + 1 { from + 1 } else { to.min(0x100) };
        w.screen_control(0x700_0000 | (to as u32 & 0x3ff) << 10 | from as u32 & 0x3ff);
    }
    if !(same(w, 16) && same(w, 0) && same(w, 4)) {
        w.w8(e + 18, 0);
        let columns = match wide { ..=0x118 => 0, ..=0x160 => 1, ..=0x190 => 0x40, ..=0x230 => 2, _ => 3 };
        let (laced, deep) = (w.r8(e + 16) != 0, w.r8(e + 17) != 0);
        w.screen_control(0x800_0000 | columns | (deep as u32) << 4 | (laced as u32) << 5 | if high > 0x100 { 0x24 } else { 0 });
    }
    copy(w, SHOWN, e, 0x14);
    e
}
/// (0x8005e0e4)
pub fn display(w: &mut impl Host, to: u32) -> u32 { copy(w, to, SHOWN, 0x14); to }
