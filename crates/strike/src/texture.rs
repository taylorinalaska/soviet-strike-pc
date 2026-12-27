//! Textures kept in video memory. Pages are recycled, least recently used first.
//!
//! A page record: next, previous, y, own number (+12), state bits (+13), size class (+14),
//! x (+16), frame last used (+18), owner (+20).
use crate::{draw::texture_page, host::Host, list, strings};

const FRAME: u32 = 0x8007_e334;
/// Loaded page and reload count for each texture.
pub const LOADED: u32 = 0x8009_23f4;
/// Ground textures: 32 x 32 entries of owner and page number.
const GROUND: u32 = 0x8009_10bc;

/// Move a page to the recently used end of its class.
fn touch(w: &mut impl Host, class: u32, page: u32) {
    list::remove(w, page);
    let last = w.r32(class + 8);
    w.w32(last, page);
    let last = w.r32(class + 8);
    w.w32(page + 4, last);
    w.w32(class + 8, page);
    w.w32(page, class + 4);
}
fn count_used(w: &mut impl Host, class: u32) { let n = w.r8(class + 14); w.w8(class + 14, n.wrapping_sub(1)); }
fn stamp(w: &mut impl Host, page: u32) { let f = w.r16(FRAME); w.w16(page + 18, f); }
/// Tell a page's old owner that it is gone.
fn evict(w: &mut impl Host, page: u32) {
    let state = w.r8(page + 13);
    if state & 1 == 0 { return; }
    let owner = w.r32(page + 20);
    if state & 8 == 0 { w.w32(LOADED + owner * 8, 0); w.add(LOADED + owner * 8 + 4, 1); } else { w.w32(GROUND + (owner & 0x1f | owner >> 3 & 0x3e0) * 4, 0xffff_0000); }
}
/// Page already holding the texture of a map cell, or 0.
pub fn ground_at(w: &mut impl Host, col: u32, row: u32) -> u32 {
    let v = w.r32(GROUND + (col >> 1 & 0x1f | (row >> 1 & 0x1f) << 5) * 4);
    if v >> 16 == 0xffff || v & 0xffff != col >> 1 & 0xff | (row >> 1 & 0xff) << 8 { return 0; }
    w.r32(0x8007_e610) + (v >> 16) * 24 + 20
}
/// Page holding a ground texture; the caller fills it if it is new. (0x80035d0c)
pub fn ground_page(w: &mut impl Host, x: u32, y: u32) -> u32 {
    let class = w.r32(0x8007_e610);
    let e = GROUND + (x >> 1 & 0x1f | (y >> 1 & 0x1f) << 5) * 4;
    let v = w.r32(e);
    let key = x >> 1 & 0xff | (y >> 1 & 0xff) << 8;
    if v >> 16 != 0xffff {
        let page = class + (v >> 16) * 24 + 20;
        if v & 0xffff != key {
            let s = w.r8(page + 13);
            w.w8(page + 13, s & 0x7f);
            let n = w.u8(page + 12);
            w.w32(e, n << 16 | key);
            w.w32(page + 20, key);
        }
        if w.i16(page + 18) == w.i16(FRAME) { return page; }
        touch(w, class, page);
        count_used(w, class);
        stamp(w, page);
        return page;
    }
    if w.u8(class + 14) == 0 { return 0; }
    let page = w.r32(class);
    touch(w, class, page);
    let n = w.u8(page + 12);
    w.w32(e, n << 16 | key);
    evict(w, page);
    w.w32(page + 20, key);
    w.w8(page + 13, 9);
    stamp(w, page);
    let (px, py) = (w.u16(page + 16) & 0xffc0, w.u16(page + 8));
    w.w16(page + 10, texture_page(2, 0, px, py) as u16);
    count_used(w, class);
    page
}
/// Page holding a texture, loading it if there is room. (0x80035954)
///
/// `fresh_only` refuses to fall back to a larger page size.
pub fn page_for(w: &mut impl Host, pixels: u32, k: u32, wide: i32, high: i32, exact: u32) -> u32 {
    let classes = w.r32(0x8007_e330);
    let slot = LOADED + k * 8;
    let page = w.r32(slot);
    if page != 0 {
        if w.i16(page + 18) == w.i16(FRAME) { return page; }
        let state = w.u8(page + 13);
        if state & 2 == 0 {
            if state & 4 != 0 && w.i16(FRAME).wrapping_add(k as i32) & 7 == 0 {
                // Held in a page that is too big: try for a better one now and then.
                w.w32(slot, 0);
                let better = page_for(w, pixels, k, wide, high, 1);
                if better != 0 { w.call(0x8003_5f54, &[page]); w.w32(slot, better); return better; }
                w.w32(slot, page);
            }
            let class = { let c = w.u8(page + 14); w.r32(classes + 4 + c * 4) };
            touch(w, class, page);
            count_used(w, class);
        }
        stamp(w, page);
        return page;
    }
    let n = w.u8(classes);
    let fits = |w: &mut _, k: u32| { let c = Host::r32(w, classes + 4 + k * 4); (c, high <= Host::u16(w, c + 18) as i32 && wide <= Host::u16(w, c + 16) as i32) };
    let Some(first) = (0..n).find(|&k| fits(w, k).1) else { return 0 };
    let best = fits(w, first).0;
    let mut class = best;
    if w.r8(best + 14) == 0 {
        if exact != 0 { return 0; }
        let Some(k) = (first..n).find(|&k| { let (c, ok) = fits(w, k); ok && w.r8(c + 14) != 0 }) else { return 0 };
        class = fits(w, k).0;
    }
    let page = w.call(0x8003_5234, &[class]);
    if page == 0 { return 0; }
    w.w32(slot, page);
    w.add(slot + 4, 1);
    evict(w, page);
    w.w8(page + 13, if best != class { 5 } else { 1 });
    let f = w.r16(FRAME);
    w.w32(page + 20, k);
    w.w16(page + 18, f);
    count_used(w, class);
    if pixels != 0 {
        let r = w.push(0x30);
        let (x, y) = (w.r16(page + 16), w.r16(page + 8));
        for (o, v) in [(0, x), (2, y), (4, wide as u16), (6, high as u16)] { w.w16(r + 0x10 + o, v); }
        w.call(0x8005_d814, &[r + 0x10, pixels]);
        w.pop(0x30);
    }
    page
}

// Ground pictures are kept compressed: DCT blocks as the console's decoder takes them, with the
// codes packed again. Each picture gives four 32 x 32 textures, decoded in two halves of 16 columns.

/// Decoded pixels, and the record of what they are for: pages at +0x18 to +0x24.
const PIXELS: u32 = 0x8007_e388;
const JOB: u32 = 0x8007_e3a4;
const RECT: u32 = 0x8007_e39c;
/// Kind of job: 3 is a ground picture, 1 one in columns, 2 one that wraps around.
const KIND: u32 = 0x8007_e360;
const WAITING: u32 = 0x8007_e354;
const COLUMN_BYTES: u32 = 0x8007_e370;
const COLUMN: u32 = 0x8007_e374;
const LOAD_IMAGE: u32 = 0x8005_d814;

/// Unpack a compressed picture into decoder codes; true if the size is wrong. The packed codes are
/// a tree of up to 17 bits in two tables, entries of length and code; 0x7c1f stands for a plain
/// 16-bit code and 0xfe00 ends a block, which is followed by 10 bits of the next one's average.
/// (0x8004b290)
pub fn unpack(w: &mut impl Host, from: u32, to: u32) -> bool {
    const BLOCKS: u32 = 0x8007_e5e4;
    let (long, short) = (w.r32(0x8007_e178), w.r32(0x8007_e174));
    let mut blocks = 0;
    for k in [0, 2] { let v = w.r16(from + k); w.w16(to + k, v); }
    let scale = (w.u16(from + 4) << 10) as u16;
    let mut p = from + 12;
    let mut bits = (w.u16(from + 8) << 16 | w.u16(from + 10)) << 10;
    let mut used = 10;
    let v = w.r16(from + 8);
    w.w16(to + 4, scale | v >> 6);
    let mut out = to + 6;
    let refill = |w: &mut _, bits: &mut u32, used: &mut u32, p: &mut u32| if *used & 16 != 0 { *used &= 15; *bits |= Host::u16(w, *p) << *used; *p += 2; };
    loop {
        let e = if bits >> 19 < 32 {
            let e = long + (bits >> 15) * 4;
            bits <<= 8;
            used += 8;
            refill(w, &mut bits, &mut used, &mut p);
            e
        } else { short + (bits >> 19) * 4 };
        let n = w.u16(e);
        bits <<= n & 31;
        used += n;
        refill(w, &mut bits, &mut used, &mut p);
        let code = w.r16(e + 2);
        if code == 0x7c1f {
            w.w16(out, (bits >> 16) as u16);
            bits = bits << 16 | w.u16(p) << used;
            p += 2;
            out += 2;
            continue;
        }
        w.w16(out, code);
        out += 2;
        if code != 0xfe00 { continue; }
        blocks += 1;
        used += 10;
        if bits >> 22 == 0x1ff { break; }
        w.w16(out, scale | (bits >> 22) as u16);
        out += 2;
        bits <<= 10;
        refill(w, &mut bits, &mut used, &mut p);
    }
    w.w32(BLOCKS, blocks);
    let mut size = out.wrapping_sub(4).wrapping_sub(to);
    while size & 0x7f != 0 { w.w16(out, 0xfe00); out += 2; size += 2; }
    w.u16(to) << 2 != size
}
/// Start decoding a ground picture. The decoder calls `picture_ready` when it is done. (0x80039988)
pub fn decode(w: &mut impl Host, from: u32, job: u32, pixels: u32, codes: u32) -> bool {
    w.w32(KIND, 3);
    w.add(WAITING, 1);
    unpack(w, from, codes);
    // Wait for the decoder to be free; start it afresh if it does not answer.
    if w.call(0x8003_9c58, &[]) == 0 || w.call(0x8003_9cb4, &[]) == 0 { w.call(0x8007_267c, &[0]); }
    w.w16(RECT + 6, 0x20);
    w.w32(0x8007_e358, 1);
    let wide = w.r16(COLUMN);
    w.w16(RECT + 4, wide);
    w.w32(PIXELS, pixels);
    w.w32(JOB, job);
    let mode = w.r32(0x8007_e364).wrapping_add(w.r32(0x8007_e368));
    w.call(0x8007_27ac, &[codes, mode]);
    w.w32(0x8007_e35c, 1);
    let size = w.r32(0x8007_e37c);
    w.call(0x8007_2828, &[pixels, size]);
    w.call(0x8007_2848, &[0]) != 0
}
/// (0x80039ca8)
pub fn codes_taken(w: &mut impl Host) { w.w32(0x8007_e358, 0); }
/// Send a decoded picture to video memory. (0x80039d04)
pub fn picture_ready(w: &mut impl Host) {
    let mut p = w.r32(PIXELS);
    match w.r32(KIND) {
        3 => for k in 0..4 {
            let job = w.r32(JOB);
            let page = w.r32(job + 0x18 + k * 4);
            if page == 0 { continue; }
            let from = w.r32(PIXELS);
            let step = w.r32(COLUMN_BYTES);
            w.w32(job + 0x18 + k * 4, 0);
            w.w32(job + 8 + k * 4, !0);
            let p = from + if k & 1 != 0 { step * 2 } else { 0 } + if k & 2 != 0 { step >> 1 } else { 0 };
            let (x, y) = (w.r16(page + 16), w.r16(page + 8));
            w.w16(RECT, x);
            w.w16(RECT + 2, y);
            column(w, p);
            w.call(LOAD_IMAGE, &[RECT, p + step]);
        },
        1 => { let step = w.r32(COLUMN_BYTES); for _ in 0..w.r32(0x8007_e398) { column(w, p); p += step; } }
        2 => {
            const LEFT: u32 = 0x8007_e384;
            let (top, high, row) = (w.r32(0x8007_e390), w.r32(0x8007_e394), w.r32(0x8007_e378));
            while w.r32(LEFT) != 0 {
                let room = high.wrapping_sub(w.u16(RECT + 2).wrapping_sub(top)) as u16;
                let left = w.i32(LEFT) << 4;
                let n = if left < room as i16 as i32 { left as u16 } else { room };
                w.w16(RECT + 6, n);
                w.call(LOAD_IMAGE, &[RECT, p]);
                w.add(LEFT, -(n as i16 as i32 >> 4));
                let y = w.r16(RECT + 2).wrapping_add(n);
                w.w16(RECT + 2, y);
                p = p.wrapping_add(row.wrapping_mul(n as i16 as u32));
                if high <= (y as i16 as u32).wrapping_sub(top) { w.w16(RECT + 2, top as u16); next_column(w); }
            }
            w.w32(0x8007_e35c, 0);
            return;
        }
        _ => { w.w32(0x8007_e35c, 0); return; }
    }
    if w.add(WAITING, -1) == 1 { w.w32(KIND, 0); }
    w.w32(0x8007_e35c, 0);
}
fn next_column(w: &mut impl Host) { let x = w.r16(RECT).wrapping_add(w.r16(COLUMN)); w.w16(RECT, x); }
fn column(w: &mut impl Host, p: u32) { w.call(LOAD_IMAGE, &[RECT, p]); next_column(w); }

fn class_of(w: &mut impl Host, page: u32) -> u32 { let t = w.r32(0x8007_e330); let k = w.u8(page + 14); w.r32(t + k * 4 + 4) }
fn count(w: &mut impl Host, a: u32, d: u8) { let v = w.r8(a); w.w8(a, v.wrapping_add(d)); }
/// Keep a page from being recycled. (0x80036204)
pub fn lock(w: &mut impl Host, page: u32) -> u32 {
    let state = w.r8(page + 13);
    if state & 2 == 0 {
        let owner = w.r32(page + 20);
        page_for(w, 0, owner, 0, 0, 0);
        w.w8(page + 13, state | 2);
        let class = class_of(w, page);
        count(w, class + 13, !0);
        list::remove(w, page);
    }
    0
}
/// Allow recycling again, soon or late. (0x80036294)
pub fn unlock(w: &mut impl Host, page: u32, late: u32) -> u32 {
    let state = w.r8(page + 13);
    if state & 2 != 0 {
        w.w8(page + 13, state & !2);
        let class = class_of(w, page);
        if late == 0 { list::push_front(w, class, page); count(w, class + 14, 1); } else { list::push_back(w, class, page); }
        count(w, class + 13, 1);
    }
    0
}
/// Empty a page. (0x80035f54)
pub fn release(w: &mut impl Host, page: u32) {
    let state = w.r8(page + 13);
    if state & 1 == 0 { return; }
    evict(w, page);
    let class = class_of(w, page);
    if state & 2 == 0 { list::remove(w, page); } else { count(w, class + 13, 1); }
    list::push_front(w, class, page);
    if w.r16(page + 18) == w.r16(FRAME) { count(w, class + 14, 1); }
    w.w8(page + 13, 0);
}
/// Release every page that touches a part of video memory. All ones if a locked page is there. (0x80036084)
pub fn release_area(w: &mut impl Host, x: i32, y: i32, wide: i32, high: i32) -> i32 {
    let mut r = 0;
    let mut k = 0;
    loop {
        let sets = w.r32(0x8007_e330);
        if k >= w.u8(sets) { return r; }
        let set = w.r32(sets + 4 + k * 4);
        let (n, pw, ph) = (w.u8(set + 12), w.u16(set + 16) as i32, w.u16(set + 18) as i32);
        for i in 0..n {
            let p = set + 20 + i * 24;
            let (px, py) = (w.u16(p + 16) as i32, w.u16(p + 8) as i32);
            if px < x + wide && x < px + pw && py < y + high && y < py + ph { if w.u8(p + 13) & 2 == 0 { release(w, p); } else { r = -1; } }
        }
        k += 1;
    }
}
/// Move the first record of a ring (+0 first, +8 last) to its end, and return it. (0x80035234)
pub fn take_first(w: &mut impl Host, ring: u32) -> u32 {
    let p = w.r32(ring);
    if p == ring + 4 { return 0; }
    let (next, before) = (w.r32(p), w.r32(p + 4));
    w.w32(before, next);
    w.w32(next + 4, before);
    let last = w.r32(ring + 8);
    w.w32(last, p);
    w.w32(p + 4, last);
    w.w32(ring + 8, p);
    w.w32(p, ring + 4);
    p
}
/// Load a picture file (two headers of 8 bytes, the second with the size at +4, then the points) and keep it in a locked page.
/// The page, or nothing if the file or the room for it is missing.
pub fn load_page(w: &mut impl Host, name: u32, place: u32) -> Option<u32> {
    const READ: u32 = 0x8001_e070;
    let device = w.r32(0x8007_df38);
    let f = w.call(0x8001_db4c, &[name, device]);
    if (f as i32) < 0 { return None; }
    let head = w.push(16);
    w.call(READ, &[f, head + 8, 8, 0]);
    w.call(READ, &[f, head, 8, 0]);
    let (wide, high) = (w.i16(head + 4), w.i16(head + 6));
    w.pop(16);
    let bytes = (wide * high * 2) as u32;
    let pixels = w.call(0x8001_f210, &[bytes, place]);
    if pixels == 0 { return None; }
    w.call(READ, &[f, pixels, bytes, 0]);
    let k = w.call(0x8003_528c, &[1]);
    let page = w.call(0x8003_5954, &[pixels, k, wide as u32, high as u32, 1]);
    if page != 0 { lock(w, page); w.call(0x8001_d828, &[f]); }
    w.call(0x8001_f334, &[pixels]);
    Some(page)
}
const LEVEL_PAGE: u32 = 0x8007_e328;
/// Load the level's own page of small pictures (its name with another ending). (0x80035094)
pub fn load_level_page(w: &mut impl Host) -> u32 {
    let name = w.push(48);
    let level = w.r32(0x8007_e51c);
    strings::copy(w, name, level);
    let n = strings::length(w, name);
    w.w8(name + n - 4, 0);
    strings::append(w, name, 0x8007_e0b8);
    let page = load_page(w, name, 1).unwrap_or(0);
    w.pop(48);
    w.w32(LEVEL_PAGE, page);
    let (x, y) = if page == 0 { (0, 0) } else { (w.u16(page + 16), w.u16(page + 8)) };
    w.w32(0x8007_e0b0, x);
    w.w32(0x8007_e0b4, y);
    0
}
/// (0x80035210)
pub fn free_level_page(w: &mut impl Host) -> u32 { let p = w.r32(LEVEL_PAGE); unlock(w, p, 0); 0 }
/// Classes of pages: their number, then one record each: list (+0), free, used and all (+0xc), page size (+0x10).
const CLASSES: u32 = 0x8007_e330;
const PAGE: u32 = 0x18;
/// Lay out video memory for textures. The layout is a list of page sizes with a list of places each, or the
/// game's own. A place below zero repeats the last one as a grid of so many pages. (0x80035418)
pub fn lay_out(w: &mut impl Host, layout: u32) {
    let layout = if layout == 0 { 0x8007_56cc } else { layout };
    w.w32(FRAME, 0);
    w.w32(0x8007_e32c, 0x140);
    for k in 0..0xaf0 / 4 { w.w32(LOADED + k * 4, 0); }
    for k in 0..0x400 { w.w32(GROUND + k * 4, 0xffff_0000); }
    let mut count = 0;
    while w.r32(layout + count * 8 + 4) != 0 { count += 1; }
    let classes = w.call(0x8001_f210, &[count * 4 + 4, 1]);
    w.w32(CLASSES, classes);
    if classes == 0 { w.call(0x8007_1688, &[!0]); return; }
    w.w8(classes, count as u8);
    for k in 0..count & 0xff {
        let from = layout + k * 8;
        let list = w.r32(from + 4);
        let mut places = vec![];
        loop { let v = (w.i16(list + places.len() as u32 * 4), w.i16(list + places.len() as u32 * 4 + 2)); if v == (0, 0) { break; } places.push(v); }
        let n = places.iter().fold(0u32, |n, v| if v.0 < 0 { n.wrapping_sub(1).wrapping_add((v.0 * v.1) as u32) } else { n + 1 });
        let class = w.call(0x8001_f210, &[n.wrapping_sub(1).wrapping_mul(PAGE).wrapping_add(0x2c), 1]);
        if class == 0 { w.call(0x8007_1688, &[!0]); return; }
        for j in 0..3 { w.w8(class + 0xc + j, n as u8); }
        let (wide, high) = (w.r16(from), w.r16(from + 2));
        w.w16(class + 0x10, wide);
        w.w16(class + 0x12, high);
        crate::bindings::new_list(w, class);
        for j in 0..n { list::push_back(w, class, class + 0x14 + j * PAGE); }
        w.w32(classes + k * 4 + 4, class);
        let mut p = class + 0x14;
        let put = |w: &mut _, p: u32, x: i32, y: i32| {
            Host::w32(w, p + 0x14, 0);
            Host::w16(w, p + 0x10, x as u16);
            Host::w16(w, p + 8, y as u16);
            Host::w8(w, p + 0xd, 0);
            let v = Host::call(w, 0x8005_fff8, &[0, 0, x as u32, y as u32]);
            Host::w16(w, p + 0xa, v as u16);
        };
        let mut last = (0, 0);
        for v in places {
            if v.0 < 0 {
                p -= PAGE;
                for j in 0..-v.1 { for i in 0..-v.0 { put(w, p, last.0 + i * wide as i32, last.1 + j * high as i32); p += PAGE; } }
            } else { put(w, p, v.0, v.1); p += PAGE; }
            last = v;
        }
    }
    // Smallest pages first: by height, then width.
    for i in 0..(count & 0xff).saturating_sub(1) {
        let first = w.r32(classes + i * 4 + 4);
        let (mut best, mut at) = (first, i);
        for j in i + 1..count & 0xff {
            let c = w.r32(classes + j * 4 + 4);
            if (w.u16(c + 0x12), w.u16(c + 0x10)) < (w.u16(best + 0x12), w.u16(best + 0x10)) { (best, at) = (c, j); }
        }
        if best != first { w.w32(classes + at * 4 + 4, first); w.w32(classes + i * 4 + 4, best); }
    }
    for k in (0..count & 0xff).rev() {
        let class = w.r32(classes + k * 4 + 4);
        if w.r32(class + 0x10) == 0x20_0020 { w.w32(0x8007_e610, class); }
        for j in 0..w.u8(class + 0xc) { let p = class + 0x14 + j * PAGE; w.w8(p + 0xc, j as u8); w.w8(p + 0xe, k as u8); }
    }
}
