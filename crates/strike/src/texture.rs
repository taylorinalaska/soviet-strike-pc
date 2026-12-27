//! Textures kept in video memory. Pages are recycled, least recently used first.
//!
//! A page record: next, previous, y, own number (+12), state bits (+13), size class (+14),
//! x (+16), frame last used (+18), owner (+20).
use crate::{draw::texture_page, host::Host, list};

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
