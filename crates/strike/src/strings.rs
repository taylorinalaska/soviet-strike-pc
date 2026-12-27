//! The game's texts by number, breaking them into lines, and fonts and palettes in video memory.
use crate::{draw::{self, *}, host::Host, panel, texture, wording};

/// Text file and the palettes for text: page, and its place.
const TEXTS: u32 = 0x8007_e19c;
const COLOURS: u32 = 0x8007_e198;
const COLOURS_X: u32 = 0x8007_e188;
const COLOURS_Y: u32 = 0x8007_e18c;
/// Pixels are being sent.
const SENDING: u32 = 0x8007_e190;
/// One palette being built: an image block of 16 colours.
const PALETTE: u32 = 0x8008_8d24;
const SYNC: u32 = 0x8005_d5ec;

/// Read an entry of an indexed file; the file knows how. (0x80098e70 in the menus)
pub fn entry(w: &mut impl Host, file: u32, k: u32) -> u32 {
    let e = w.r32(file + 16).wrapping_add(k.wrapping_mul(8));
    let p = w.push(8);
    w.w32(p, 0);
    let (base, at, size, read) = (w.r32(file), w.r32(e), w.r32(e + 4), w.r32(file + 8));
    let r = w.call(read, &[base.wrapping_add(at), size, p]);
    w.pop(8);
    r
}
/// A text by number. (0x80051368)
pub fn by_number(w: &mut impl Host, k: u32) -> u32 { let f = w.r32(TEXTS); let s = entry(w, f, k); wording::shown(w, k, s) }
/// (0x800513b0)
pub fn at(w: &mut impl Host, k: u32, x: i32, y: i32) { let s = by_number(w, k); text_at(w, s, x, y); }
/// (0x80051954)
pub fn measure(w: &mut impl Host, s: u32, x: u32, y: u32, wide: u32, high: u32) { draw::measure(w, s, 0x200, x, y, wide, high) }
/// Forget the font. (0x800517a0)
pub fn clear(w: &mut impl Host) { for k in 0..0xa0 { w.w8(0x8008_8d54 + k, 0); } }
/// Use a font file. (0x80050e54)
pub fn font(w: &mut impl Host, f: u32) { let p = w.r32(f + 4); use_font(w, p); }
/// Function that draws each character. (0x80050e78)
pub fn drawer(w: &mut impl Host, f: u32) { w.w32(0x8008_8de4, if f == 0 { 0x8005_0dbc } else { f }); }
/// (0x80051020)
pub fn no_drawer(w: &mut impl Host) { w.w32(0x8008_8de4, 0); }

/// Find how much text fits a line: writes its length and width, true if the text ends there. (0x80051030)
pub fn line(w: &mut impl Host, mut s: u32, limit: i32, length: u32, wide_out: u32, space: u32) -> bool {
    let space = space as u8;
    let (mut wide, mut n) = (0, 0);
    w.w32(length, 0);
    loop {
        let mut p = s;
        let mut c = w.r8(p);
        while c != 0 && c != space && c != b'\n' { p += 1; c = w.r8(p); }
        w.w8(p, 0);
        let mut word = width(w, s);
        w.w8(p, c);
        if wide + word >= limit { return false; }
        if c == space { word += width(w, 0x8007_e1a0); }
        wide += word;
        n += p - s + 1;
        w.w32(length, n);
        w.set(wide_out, wide);
        if c == 0 || c == b'\n' { return c == 0; }
        s = p + 1;
    }
}
/// Write text into a box, line by line; gives the rest that did not fit. (0x800511c4)
pub fn boxed(w: &mut impl Host, mut s: u32, r: u32, show: u32, right: u32) -> u32 {
    let step = w.i32(0x8008_8d6c) + w.i32(0x8008_8d70);
    let mut y = w.i16(r + 2);
    let last = y + w.i16(r + 6) - step;
    let out = w.push(8);
    let mut ended = false;
    while !ended && y < last {
        let wide = w.i16(r + 4);
        ended = line(w, s, wide, out, out + 4, 0x20);
        let end = s + w.r32(out);
        let c = w.r8(end);
        w.w8(end, 0);
        if show != 0 {
            let x = w.i16(r);
            if right == 0 { text_at(w, s, x, y); } else { panel::text_right(w, s, x + wide, y); }
        }
        w.w8(end, c);
        y += step;
        s = end;
    }
    w.pop(8);
    if ended { 0 } else { s }
}

/// Load the texts, and palettes that fade between two colours. (0x8005053c)
pub fn start(w: &mut impl Host, edge: u32) {
    const INK: u32 = 0x8007_8300;
    let page = texture::page_for(w, INK, 0x15b, 16, 8, 1);
    w.w32(COLOURS, page);
    texture::lock(w, page);
    let (x, y) = (w.u16(page + 16), w.u16(page + 8));
    w.w32(COLOURS_X, x);
    w.w32(COLOURS_Y, y);
    for k in 0..8 { let ink = w.r32(INK + k * 4); palette(w, k, ink, edge); }
    let f = w.call(0x8004_2624, &[0x8001_0d14, 3]);
    w.w32(TEXTS, f);
}
/// (0x800505f4)
pub fn stop(w: &mut impl Host) {
    let page = w.r32(COLOURS);
    texture::unlock(w, page, 0);
    let page = w.r32(COLOURS);
    texture::release(w, page);
    w.w32(COLOURS, 0);
    let f = w.r32(TEXTS);
    w.call(0x8004_27f0, &[f]);
    w.w32(TEXTS, 0);
}
/// One text palette: four clear entries, then edge to ink. The first glow, until one is too bright. (0x800507c4)
pub fn palette(w: &mut impl Host, row: u32, ink: u32, edge: u32) {
    let (x, y) = (w.r32(COLOURS_X), w.r32(COLOURS_Y));
    w.w16(PALETTE + 4, 16);
    w.w16(PALETTE + 6, 1);
    w.w16(PALETTE + 8, 0);
    w.w16(PALETTE + 10, 0);
    w.w32(PALETTE, 0x23);
    w.w16(PALETTE + 12, x as u16);
    w.w16(PALETTE + 14, y as u16);
    let part = |c: u32, shift: u32, k: i32| (c >> shift & 0xff) as i32 * k / 15 * 31 / 255;
    let mut bright = false;
    for k in 0..16 {
        let mut v = 0;
        if k > 3 {
            let to = [0, 8, 16].map(|s| part(ink, s, k));
            let from = [0, 8, 16].map(|s| part(edge, s, 15 - k));
            let glow: [i32; 3] = std::array::from_fn(|i| to[i] * 2 + from[i]);
            let pack = |c: [i32; 3]| c[0] as u16 | (c[1] as u16) << 5 | (c[2] as u16) << 10;
            bright |= k < 12 && glow.iter().any(|c| *c > 31);
            v = if k < 12 && !bright { pack(glow) | 0x8000 } else { pack(std::array::from_fn(|i| to[i] + from[i])) };
        }
        w.w16(PALETTE + 16 + k as u32 * 2, v);
    }
    images_to(w, PALETTE, 0, 0, x, y.wrapping_add(row));
}
/// Pixels of a font's image are stored with the two in each byte the other way round.
fn swap_pixels(w: &mut impl Host, image: u32, n: i32) { for k in 0..n.max(0) as u32 { let v = w.r8(image + 16 + k); w.w8(image + 16 + k, v.rotate_left(4)); } }
/// Put a font's image into video memory. (0x80050ea8)
pub fn load_font(w: &mut impl Host, f: u32) {
    font(w, f);
    drawer(w, 0);
    let image = w.r32(0x8008_8dd8);
    let (wide, high) = (w.i16(image + 4), w.i16(image + 6));
    let n = wide * high / 2;
    swap_pixels(w, image, n);
    let units = (wide * pixels_per_unit(w, image) as i32 + 15) / 16;
    let k = w.u16(f);
    let page = texture::page_for(w, image + 16, k, units, high, 1);
    w.w32(f + 8, page);
    texture::lock(w, page);
    let (x, y) = (w.u16(page + 16), w.u16(page + 8));
    images_to(w, image, x, y, 0, 0);
    finish_sending(w);
    let kind = w.u8(image);
    w.w32(image, kind | PALETTE.wrapping_sub(image) << 8);
    swap_pixels(w, image, n);
}
/// Odd widths need an odd height. (0x80051b48)
pub fn fix_size(w: &mut impl Host, r: u32) { if w.r16(r + 4) & 1 != 0 { let v = w.r16(r + 6); w.w16(r + 6, v | 1); } }
/// (0x80051b74)
pub fn finish_sending(w: &mut impl Host) { if w.r32(SENDING) != 0 { w.call(SYNC, &[0]); w.w32(SENDING, 0); } }
/// (0x80051ba8)
pub fn send(w: &mut impl Host, r: u32, pixels: u32) {
    fix_size(w, r);
    w.call(0x8005_d814, &[r, pixels]);
    w.call(SYNC, &[0]);
    w.w32(SENDING, 1);
}
/// Send a chain of image blocks: pictures to one place, palettes to another. (0x80051bfc)
pub fn images_to(w: &mut impl Host, mut p: u32, x: u32, y: u32, px: u32, py: u32) {
    let r = w.push(8);
    while p != 0 {
        let kind = w.r8(p) & 0xf7;
        let place = match kind {
            0x23 => { let n = w.r16(p + 4); Some((px as u16, px as u16, py as u16, n, 1)) }
            0x40..=0x43 => {
                let units = (w.i16(p + 4) * pixels_per_unit(w, p) as i32 + 15) / 16;
                let keep = w.r16(p + 12) & 0xc000;
                Some((x as u16 | keep, x as u16, y as u16, units as u16, w.r16(p + 6)))
            }
            _ => None,
        };
        if let Some((mark, x, y, wide, high)) = place {
            w.w16(p + 12, mark);
            w.w16(p + 14, y);
            let v = w.r8(p);
            w.w8(p, v | 8);
            for (k, v) in [x, y, wide, high].into_iter().enumerate() { w.w16(r + k as u32 * 2, v); }
            send(w, r, p + 16);
        }
        let next = w.i32(p);
        p = if next as u32 & 0xffff_ff00 == 0 { 0 } else { p.wrapping_add((next >> 8) as u32) };
    }
    w.pop(8);
}
/// Where a letter is in a text, -1 if it is not there. (0x80051310)
pub fn find_char(w: &mut impl Host, s: u32, c: u32) -> i32 {
    let mut k = 0;
    loop { let v = w.u8(s.wrapping_add(k)); if v == 0 { return -1; } if v == c & 0xff { return k as i32; } k += 1; }
}
pub fn length(w: &mut impl Host, s: u32) -> u32 { let mut n = 0; while w.r8(s.wrapping_add(n)) != 0 { n += 1; } n }
pub fn copy(w: &mut impl Host, to: u32, s: u32) { let mut k = 0; loop { let c = w.r8(s + k); w.w8(to + k, c); if c == 0 { return; } k += 1; } }
pub fn append(w: &mut impl Host, to: u32, s: u32) { let n = length(w, to); copy(w, to + n, s); }
pub fn same(w: &mut impl Host, a: u32, b: u32) -> bool { let mut k = 0; loop { let (x, y) = (w.r8(a + k), w.r8(b + k)); if x != y { return false; } if x == 0 { return true; } k += 1; } }
/// Write text by a pattern: %d %i %u %o %x %X %b %c %s %p, and %f for 16.16 numbers, with the usual flags. Line ends
/// get a carriage return. The values stand in a row from `values`; the result is the length. (0x8001f79c)
pub fn format(w: &mut impl Host, to: u32, pattern: u32, values: u32) -> i32 {
    let (mut p, mut v, mut out) = (pattern, values, Vec::<u8>::new());
    loop {
        let c = w.r8(p);
        p += 1;
        match c { 0 => break, b'%' => {} 10 => { out.extend([10, 13]); continue; } _ => { out.push(c); continue; } }
        let (mut left, mut zeros, mut mark, mut sign) = (false, false, false, 0u8);
        let (mut wide, mut exact) = (0i32, -1i32);
        let mut next = |w: &mut _| { let r = Host::r32(w, v); v += 4; r };
        let kind = loop {
            let c = w.r8(p);
            p += 1;
            match c {
                b' ' => if sign == 0 { sign = b' ' },
                b'+' => sign = b'+',
                b'#' => mark = true,
                b'-' => left = true,
                b'0' => zeros = true,
                b'*' => { wide = next(w) as i32; if wide < 0 { wide = -wide; left = true; } }
                b'.' => if w.r8(p) == b'*' { p += 1; exact = (next(w) as i32).max(-1); } else {
                    exact = 0;
                    while w.r8(p).is_ascii_digit() { exact = exact * 10 + (w.r8(p) - b'0') as i32; p += 1; }
                },
                b'1'..=b'9' => { wide = (c - b'0') as i32; while w.r8(p).is_ascii_digit() { wide = wide * 10 + (w.r8(p) - b'0') as i32; p += 1; } }
                b'h' | b'l' => {}
                _ => break c,
            }
        };
        let mut text = Vec::<u8>::new();
        // Fewest digits of a number.
        let mut least = 0;
        let mut prefix = false;
        let mut number = |mut n: u32, base: u32| {
            if exact >= 0 { zeros = false; }
            least = exact;
            if n == 0 && exact == 0 { return; }
            loop { text.push(if kind == b'X' { b"0123456789ABCDEF" } else { b"0123456789abcdef" }[(n % base) as usize]); n /= base; if n == 0 { break; } }
            if mark && base == 8 && text.last() != Some(&b'0') { text.push(b'0'); }
            text.reverse();
        };
        match kind {
            0 => break,
            b'd' | b'D' | b'i' => { let n = next(w) as i32; if n < 0 { sign = b'-'; } number(n.unsigned_abs(), 10); }
            b'u' | b'U' => { sign = 0; let n = next(w); number(n, 10); }
            b'o' | b'O' => { sign = 0; let n = next(w); number(n, 8); }
            b'x' | b'X' | b'p' => { sign = 0; let n = next(w); prefix = kind != b'p' && mark && n != 0; number(n, 16); }
            b'b' => { sign = 0; let n = next(w); number(n, 2); }
            b'c' => { sign = 0; let mut n = next(w); while if exact < 0 { n != 0 } else { (text.len() as i32) < exact } { text.insert(0, n as u8); n >>= 8; } }
            b's' => {
                sign = 0;
                let mut s = next(w);
                if s == 0 { s = 0x8007_df78; }
                while (exact < 0 || (text.len() as i32) < exact) && w.r8(s) != 0 { text.push(w.r8(s)); s += 1; }
            }
            b'f' => {
                let mut n = next(w);
                if (n as i32) < 0 { n = n.wrapping_neg(); sign = b'-'; }
                text = (n >> 16).to_string().into_bytes();
                let mut rest = n & 0xffff;
                if rest != 0 || exact > 0 {
                    text.push(b'.');
                    for k in 0..5 { if if exact < 0 { rest == 0 } else { exact <= k } { break; } rest *= 10; text.push((rest >> 16) as u8 + b'0'); rest &= 0xffff; }
                }
            }
            _ => { out.push(kind); continue; }
        }
        let size = text.len() as i32 + (sign != 0) as i32 + prefix as i32 * 2;
        let full = size.max(least);
        let pad = (wide - full).max(0) as usize;
        if !left && !zeros { out.extend(vec![b' '; pad]); }
        if sign != 0 { out.push(sign); }
        if prefix { out.extend([b'0', kind]); }
        if zeros && !left { out.extend(vec![b'0'; pad]); }
        out.extend(vec![b'0'; (least - size).max(0) as usize]);
        out.extend(text);
        if left { out.extend(vec![b' '; pad]); }
    }
    for (k, c) in out.iter().enumerate() { w.w8(to + k as u32, *c); }
    w.w8(to + out.len() as u32, 0);
    out.len() as i32
}
/// (0x800517c8)
pub fn forget_all(w: &mut impl Host) { w.call(0x8005_1020, &[]); for k in 0..0xa0 { w.w8(0x8008_8d54 + k, 0); } }
