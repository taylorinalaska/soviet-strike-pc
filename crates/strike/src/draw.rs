//! 2D drawing: shapes in the frame's packet buffer, and text.
use crate::{host::Host, text::GLYPH_SIZE};

/// Every shape takes one fixed-size slot, already linked to the next.
const SLOT: i32 = 0x34;
const NEXT: u32 = 0x8007_e58c;
const USED: u32 = 0x8007_e6f8;
const LIMIT: u32 = 0x8007_e5e0;

/// Take the next slot.
pub fn slot(w: &mut impl Host) -> u32 { let p = w.r32(NEXT); w.add(NEXT, SLOT); w.placed(p); p }
/// Count a finished shape, and draw the buffer early if it is full. (0x80013778 flushes)
pub fn done(w: &mut impl Host) { if w.add(USED, 1) >= w.i32(LIMIT) { w.call(0x8001_3778, &[]); } }

/// Wait for the graphics chip, adding the leftover work to a counter.
pub fn sync(w: &mut impl Host) {
    let lost = if w.r32(FLIP) == 0 { 0x8007_e520 } else { 0x8007_e738 };
    let n = w.call(0x8005_d5ec, &[1]);
    w.add(lost, n as i32);
    w.call(0x8005_d5ec, &[0]);
    while w.r32(FLIP) != 0 { w.call(0x8005_c430, &[0]); }
}
/// Screen waiting to be shown.
pub const FLIP: u32 = 0x8007_e634;
/// Buffer on the screen next, and the one being drawn.
pub const SHOWN: u32 = 0x8007_e774;
pub const DRAWN: u32 = 0x8007_e750;
/// Display settings, 20 bytes each.
pub const DISPLAYS: u32 = 0x8009_0654;
/// Go to the other buffer and begin a picture in it.
pub fn begin(w: &mut impl Host) {
    let v = w.r32(SHOWN) ^ 1;
    w.w32(SHOWN, v);
    w.w32(DRAWN, v);
    set_drawing(w);
}
/// Send the drawing settings of the current buffer. The original sets the first buffer's colour twice, never the second's.
pub fn set_drawing(w: &mut impl Host) {
    let c = w.r32(0x8007_df24);
    for k in 0..3 { w.w8(0x8009_0539 + k, (c >> (8 * k)) as u8); }
    let v = w.r32(0x8007_e554);
    for a in [0x8009_0534, 0x8009_0590] { w.w8(a + 2, v as u8); w.w16(a, 5); }
    let k = w.r32(DRAWN);
    w.call(0x8005_dbc4, &[0x8009_0520 + k * 92]);
}
/// Have the finished picture shown at the next vertical blank.
pub fn show(w: &mut impl Host) { let k = w.r32(DRAWN); w.w32(FLIP, DISPLAYS + k * 20); }
/// Send the filled buffer to be drawn and start the other one. (0x80013778)
pub fn flush(w: &mut impl Host) {
    const WHICH: u32 = 0x8007_e6e0;
    const ORDER: u32 = 0x8007_e1f8;
    const PAUSED: u32 = 0x8007_def8;
    /// For each buffer: last slot used, start, and head of the drawing list.
    const LAST: u32 = 0x8007_e1fc;
    const START: u32 = 0x8007_e704;
    const HEAD: u32 = 0x8007_e798;
    if w.i32(USED) <= 0 { return; }
    if w.r32(PAUSED) != 0 { while w.r32(PAUSED) != 0 { sync(w); } return; }
    w.add(NEXT, -SLOT);
    sync(w);
    let (p, order, k) = (w.r32(NEXT), w.r32(ORDER), w.r32(WHICH) * 4);
    w.w32(USED, 0);
    w.bits(p, 0, 0xff_ffff);
    let first = w.r32(START + k);
    w.w32(LAST + k, p);
    w.w32(HEAD + k, first);
    w.call(0x8005_db50, &[order]);
    let which = 1u32.wrapping_sub(w.r32(WHICH));
    let k = which * 4;
    let first = w.r32(START + k);
    w.w32(WHICH, which);
    w.w32(ORDER, HEAD + k);
    w.w32(NEXT, first);
    w.call(0x8005_da58, &[HEAD + k, 2]);
    let p = { let k = w.r32(WHICH) * 4; w.r32(LAST + k) };
    w.bits(p, 0xff_ffff, p + SLOT as u32 & 0xff_ffff);
}
/// Outline of a rectangle given as blend_rect takes it. (0x80013c7c)
pub fn outline(w: &mut impl Host, colour: u32, r: u32) {
    let p = slot(w);
    w.w8(p + 3, 7);
    w.w32(p + 4, colour | 0x4c00_0000);
    w.w32(p + 0x1c, 0x5555_5555);
    let (at, size) = (w.r32(r), w.r32(r + 4));
    for (k, v) in [0, size & 0xffff, size, size & 0xffff_0000, 0].into_iter().enumerate() { w.w32(p + 8 + k as u32 * 4, at.wrapping_add(v)); }
    done(w);
}

/// See-through rectangle; size is packed height and width. (0x80013e5c)
pub fn blend_rect(w: &mut impl Host, colour: u32, r: u32) {
    let p = slot(w);
    let (at, size) = (w.r32(r), w.r32(r + 4));
    w.w8(p + 3, 5);
    for (k, v) in [colour | 0x2a00_0000, at, at.wrapping_add(size & 0xffff), at.wrapping_add(size & 0xffff_0000), at.wrapping_add(size)].into_iter().enumerate() { w.w32(p + 4 + k as u32 * 4, v); }
    done(w);
}
/// Flat four-cornered shape from corners stored as 32-bit pairs. (0x80013efc)
pub fn flat_quad(w: &mut impl Host, corners: u32, colour: u32) {
    let p = slot(w);
    w.w8(p + 3, 5);
    w.w32(p + 4, colour | 0x2800_0000);
    for (k, c) in [0, 1, 3, 2].into_iter().enumerate() {
        let v = w.u16(corners + c * 8) | w.u16(corners + c * 8 + 4) << 16;
        w.w32(p + 8 + k as u32 * 4, v);
    }
    done(w);
}
/// Texture page number for a colour depth, blend mode and position.
pub fn texture_page(depth: u32, blend: u32, x: u32, y: u32) -> u32 { (depth & 3) << 7 | (blend & 3) << 5 | (y & 0x100) >> 4 | (x & 0x3ff) >> 6 | (y & 0x200) << 2 }
/// Palette number for a position.
pub fn palette_id(x: u32, y: u32) -> u32 { (y << 6 | x >> 4 & 0x3f) & 0xffff }
/// Palette of an image, found by walking its blocks. (0x80050b94)
pub fn image_palette(w: &mut impl Host, mut p: u32) -> i32 {
    while p != 0 {
        let v = w.r32(p);
        if v & 0xf7 == 0x23 { let (x, y) = (w.i16(p + 12), w.i16(p + 14)); return palette_id(x as u32, y as u32) as i16 as i32; }
        p = if v & 0xffff_ff00 == 0 { 0 } else { p.wrapping_add((v as i32 >> 8) as u32) };
    }
    0
}
/// Textured four-cornered shape: packed corner positions and texture positions. (0x80050c38)
pub fn image_quad(w: &mut impl Host, image: u32, xy: [u32; 4], uv: [u32; 4], flags: u32) {
    let p = slot(w);
    w.w8(p + 3, 9);
    w.w32(p + 4, flags | 0x2d00_0000);
    let pal = image_palette(w, image) as u32;
    let (x, y) = (w.u16(image + 12), w.u16(image + 14));
    let page = (y & 0x100) << 12 | (x & 0x3ff) << 10 | (y & 0x200) << 18;
    for (k, v) in [xy[0], uv[0] | pal << 16, xy[1], uv[1] | page, xy[3], uv[3], xy[2], uv[2]].into_iter().enumerate() { w.w32(p + 8 + k as u32 * 4, v); }
    done(w);
}
pub fn image_quad_at(w: &mut impl Host, image: u32, xy: u32, uv: u32, flags: u32) {
    let xy = [0, 4, 8, 12].map(|k| w.r32(xy + k));
    let uv = [0, 4, 8, 12].map(|k| w.r32(uv + k));
    image_quad(w, image, xy, uv, flags);
}
/// Part of an image at a screen position. (0x80050dbc)
pub fn image_part(w: &mut impl Host, x: u32, y: u32, image: u32, u: u32, v: u32, wide: u32, high: u32) {
    let quad = |x: u32, y: u32, up: u32| {
        let (y0, y1) = (y.wrapping_mul(up), y.wrapping_mul(up).wrapping_add(high.wrapping_mul(up)));
        [x | y0, x.wrapping_add(wide) | y0, x.wrapping_add(wide) | y1, x | y1]
    };
    image_quad(w, image, quad(x, y, 0x1_0000), quad(u, v, 0x100), 0x200_0000);
}

// Text state.
const PEN_X: u32 = 0x8008_8d54;
const PEN_Y: u32 = 0x8008_8d58;
const OFF_X: u32 = 0x8008_8d5c;
const OFF_Y: u32 = 0x8008_8d60;
const ASCENT: u32 = 0x8008_8d6c;
const DESCENT: u32 = 0x8008_8d70;
const GLYPHS: u32 = 0x8008_8dc4;
const GLYPH: u32 = 0x8008_8dd4;
const IMAGE: u32 = 0x8008_8dd8;
/// Hooks for drawing one glyph and reading one character.
const DRAW: u32 = 0x8008_8de4;
const READ: u32 = 0x8008_8df0;
const LEFT_MARGIN: u32 = 0x8007_e50c;

/// Pick the palette row for text. (0x80050b78)
pub fn text_colour(w: &mut impl Host, k: u32) { let v = w.u16(0x8007_e18c).wrapping_add(k); w.w16(0x8008_8d32, v as u16); }
/// (0x80051b10)
pub fn move_pen(w: &mut impl Host, x: i32, y: i32) { w.set(PEN_X, x); w.set(PEN_Y, y); }
/// Bits per pixel class of a font image. (0x80050c10)
pub fn pixels_per_unit(w: &mut impl Host, p: u32) -> u32 { if w.r8(p) == b'D' { 1 } else { 4 } }
/// (0x80051008)
pub fn draw_glyphs_normally(w: &mut impl Host) { w.w32(DRAW, 0x8005_0dbc); }
/// Make a font current. (0x800519e8)
pub fn use_font(w: &mut impl Host, f: u32) {
    w.w32(0x8008_8dcc, 100);
    let v = [0x10, 0x11, 0x12, 0x13].map(|k| w.i8(f + k));
    for (a, x) in [(OFF_X, v[0]), (OFF_Y, v[1]), (ASCENT, v[2]), (DESCENT, v[3]), (0x8008_8d74, v[2] + v[3]), (0x8008_8d78, v[2] + v[3]), (0x8008_8d68, 1)] { w.set(a, x); }
    let image = f + w.r32(f + 0x1c);
    let (n, g) = (w.u16(f + 10), f + w.r32(f + 0x14));
    let unit = pixels_per_unit(w, image);
    let wide = w.i16(image + 4);
    let pitch = wide.wrapping_mul(unit as i32).wrapping_add(0x1f) & !0x1f;
    for (a, x) in [(GLYPHS, n), (GLYPH, g), (0x8008_8dd0, f), (IMAGE, image), (0x8008_8d64, unit), (READ, 0x8005_147c), (0x8008_8dc8, (pitch >> 3) as u32)] { w.w32(a, x); }
    draw_glyphs_normally(w);
}
/// Glyphs are 11 bytes long, so their 16-bit fields can sit at odd addresses.
fn field(w: &mut impl Host, a: u32) -> u32 { w.u8(a) | w.u8(a + 1) << 8 }
/// Order of two character codes. (0x80051494)
pub fn compare_codes(w: &mut impl Host, a: u32, b: u32) -> i32 { field(w, a) as i32 - field(w, b) as i32 }
/// Address of a character's glyph, or 0. (0x80051568)
///
/// The first guess reads past a short font's table, as the original does.
pub fn glyph(w: &mut impl Host, code: u32) -> u32 {
    let table = w.r32(GLYPH);
    let size = GLYPH_SIZE as u32;
    let guess = table.wrapping_add(code.wrapping_sub(0x20).wrapping_mul(size));
    if field(w, guess) == code { return guess; }
    let (mut base, mut n) = (table, w.i32(GLYPHS));
    while n != 0 {
        let mid = base.wrapping_add((n >> 1) as u32 * size);
        match (code & 0xffff).cmp(&field(w, mid)) {
            std::cmp::Ordering::Equal => return mid,
            std::cmp::Ordering::Greater => { base = mid + size; n -= 1; }
            _ => {}
        }
        n >>= 1;
    }
    0
}
/// Next character of a string. (0x8005147c)
pub fn next_char(w: &mut impl Host, s: u32) -> u32 { let p = w.r32(s); let c = w.u8(p); w.w32(s, p + 1); c }
/// Read through the current reader; `s` moves on.
fn read(w: &mut impl Host, reader: u32, s: &mut u32) -> i32 {
    if reader == 0x8005_147c { *s += 1; return w.u8(*s - 1) as i32; }
    let f = w.push(8);
    w.w32(f, *s);
    let c = w.call(reader, &[f]);
    *s = w.r32(f);
    w.pop(8);
    c as i32
}
/// Draw text at the pen. (0x800515e4)
pub fn text(w: &mut impl Host, mut s: u32) {
    let (reader, draw) = (w.r32(READ), w.r32(DRAW));
    let (ox, oy) = (w.i32(OFF_X), w.i32(OFF_Y));
    let (mut x, mut y) = (w.i32(PEN_X).wrapping_add(ox), w.i32(PEN_Y).wrapping_add(oy));
    let space = match glyph(w, 0x20) { 0 => 0, g => w.i8(g + 8) };
    loop {
        let c = read(w, reader, &mut s);
        if c > 0x20 {
            let g = glyph(w, c as u32);
            if g == 0 { continue; }
            let image = w.r32(IMAGE);
            let (gx, gy) = (x.wrapping_add(w.i8(g + 9)) as u32, y.wrapping_add(w.i8(g + 10)) as u32);
            let (u, v, wide, high) = (field(w, g + 4), field(w, g + 6), w.u8(g + 2), w.u8(g + 3));
            if draw == 0x8005_0dbc { image_part(w, gx, gy, image, u, v, wide, high); } else { w.call(draw, &[gx, gy, image, u, v, wide, high]); }
            x = x.wrapping_add(w.i8(g + 8));
            continue;
        }
        if c == 0 { break; }
        x = x.wrapping_add(space);
        if c == 10 { y = y.wrapping_add(w.i32(ASCENT)).wrapping_add(w.i32(DESCENT)); x = w.i32(LEFT_MARGIN); }
    }
    let (ox, oy) = (w.i32(OFF_X), w.i32(OFF_Y));
    move_pen(w, x.wrapping_sub(ox), y.wrapping_sub(oy));
}
/// Left, top, width and tallest glyph of the text about to be drawn.
fn measure_from_pen(w: &mut impl Host, mut s: u32, limit: i32) -> [i32; 4] {
    let x = w.i32(PEN_X).wrapping_add(w.i32(OFF_X));
    let y = w.i32(PEN_Y).wrapping_sub(w.i32(ASCENT)).wrapping_add(w.i32(OFF_Y));
    let (mut wide, mut high, mut top, mut left) = (0i32, 0, 100_000, limit);
    loop {
        let reader = w.r32(READ);
        let c = read(w, reader, &mut s);
        if c == 0 || left <= 0 { break; }
        let g = glyph(w, c as u32);
        if g != 0 {
            wide = wide.wrapping_add(w.i8(g + 8));
            high = high.max(w.u8(g + 3) as i32);
            top = top.min(w.i8(g + 10));
        }
        left -= 1;
    }
    [x, y.wrapping_add(top), wide, high]
}
/// (0x80051810)
pub fn measure(w: &mut impl Host, s: u32, limit: i32, x: u32, y: u32, wide: u32, high: u32) {
    let v = measure_from_pen(w, s, limit);
    for (p, v) in [x, y, wide, high].into_iter().zip(v) { w.set(p, v); }
}
/// (0x80051990)
pub fn width_of(w: &mut impl Host, s: u32, limit: i32) -> i32 { measure_from_pen(w, s, limit)[2] }
/// (0x800519c8)
pub fn width(w: &mut impl Host, s: u32) -> i32 { width_of(w, s, 0x200) }
/// (0x80051768)
pub fn text_at(w: &mut impl Host, s: u32, x: i32, y: i32) { move_pen(w, x, y); text(w, s); }
/// Centre text of a known width. (0x800506fc)
pub fn text_centred_by(w: &mut impl Host, s: u32, x: i32, y: i32, wide: i32) { text_at(w, s, x.wrapping_sub(wide >> 1), y); }
/// (0x800506a8)
pub fn text_centred(w: &mut impl Host, s: u32, x: i32, y: i32) { let n = width(w, s); text_centred_by(w, s, x, y, n); }
/// Centred text with a drop shadow; `wide` below 1 means measure it. (0x800373a8)
pub fn text_shadowed(w: &mut impl Host, s: u32, x: i32, y: i32, wide: i32, colour: u32) {
    let one = |w: &mut _, d: i32| if wide < 1 { text_centred(w, s, x.wrapping_add(d), y.wrapping_add(d)) } else { text_centred_by(w, s, x.wrapping_add(d), y.wrapping_add(d), wide) };
    let d = w.i32(0x8007_e0e0);
    if d != 0 { text_colour(w, 3); one(w, d); }
    text_colour(w, colour);
    one(w, 0);
}
/// Colour of a gauge reading: normal, low or critical. (0x80037224)
pub fn gauge_colour(w: &mut impl Host, v: i32, low: i32, critical: i32) -> u32 { let k = if v > low { 0 } else if critical < v { 1 } else { 2 }; text_colour(w, k); k }

/// Line between two points given as 32-bit pairs. (0x80013d34)
pub fn line(w: &mut impl Host, a: u32, b: u32, colour: u32) {
    let p = slot(w);
    w.w8(p + 3, 3);
    w.w32(p + 4, colour | 0x4000_0000);
    for (k, e) in [a, b].into_iter().enumerate() { let v = w.u16(e) | w.u16(e + 4) << 16; w.w32(p + 8 + k as u32 * 4, v); }
    done(w);
}
/// Plain rectangle, given as for `blend_rect`. (0x80013dbc)
pub fn rect(w: &mut impl Host, colour: u32, r: u32) {
    let p = slot(w);
    let (at, size) = (w.r32(r), w.r32(r + 4));
    w.w8(p + 3, 5);
    for (k, v) in [colour | 0x2800_0000, at, at.wrapping_add(size & 0xffff), at.wrapping_add(size & 0xffff_0000), at.wrapping_add(size)].into_iter().enumerate() { w.w32(p + 4 + k as u32 * 4, v); }
    done(w);
}
/// Draw a true-colour picture record: x (+2), y, place in video memory (+6, +8), size there (+10, +12), size on screen (+14, +16).
fn picture_part(w: &mut impl Host, s: u32, part: u32) {
    let p = slot(w);
    let (px, py) = (w.i16(s + 6) as u32, w.i16(s + 8) as u32);
    let page = texture_page(2, 0, px, py);
    w.w8(p + 3, 9);
    w.w8(p + 7, 0x2d);
    w.w16(p + 14, 0);
    w.w16(p + 22, page as u16);
    let u = (px & 0x3f) << (2u32.wrapping_sub(page) & 31);
    let (tw, th) = (w.u16(part), w.u16(part + 2));
    let (x, y, sw, sh) = (w.r16(s + 2), w.r16(s + 4), w.r16(s + 14), w.r16(s + 16));
    for k in 0..4u32 {
        let (right, low) = ((k & 1) as u16, (k >> 1) as u16);
        let o = p + 8 + k * 8;
        w.w16(o, x.wrapping_add(right * sw));
        w.w16(o + 2, y.wrapping_add(low * sh));
        w.w8(o + 4, u.wrapping_add(right as u32 * tw) as u8);
        w.w8(o + 5, py.wrapping_add(low as u32 * th) as u8);
    }
    done(w);
}
/// At its own size. (0x80022d94)
pub fn picture(w: &mut impl Host, s: u32) { picture_part(w, s, s + 14) }
/// Stretched. (0x8009c90c in the menus)
pub fn picture_stretched(w: &mut impl Host, s: u32) { picture_part(w, s, s + 10) }
/// Outline of a shape given as for `flat_quad`. (0x80013bac)
pub fn quad_outline(w: &mut impl Host, corners: u32, colour: u32) {
    let p = slot(w);
    w.w8(p + 3, 7);
    w.w32(p + 4, colour | 0x4c00_0000);
    w.w32(p + 0x1c, 0x5555_5555);
    for k in 0..5 {
        let c = corners + (k & 3) * 8;
        let v = w.u16(c) | w.u16(c + 4) << 16;
        w.w32(p + 8 + k * 4, v);
    }
    done(w);
}
