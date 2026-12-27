//! The displays over the game picture: weapons, fuel, armour, load, attempts, compass and messages.
use crate::{pilot, draw::*, host::Host, object::{self, ANGLE}};

const CALLER: u32 = 0x8007_e0c4;
const HIDE_AT: u32 = 0x8007_e0c0;
const EDGE: u32 = 0x22_450f;
const BRIGHT: u32 = 5;
/// The player's object, as the displays know it.
const WHO: u32 = 0x8007_5b24;

/// Number of the person whose picture is shown, if any. (0x80038240)
pub fn face(w: &mut impl Host, out: u32) -> bool {
    let v = w.r32(CALLER);
    let shown = v != !0 && v.wrapping_sub(0x80) > 0x55 && v != 0xe0;
    w.w32(out, if shown { v } else { !0 });
    shown
}
/// Write a number as text and return its end. (0x80050720)
pub fn number(w: &mut impl Host, v: u32, out: u32, base: u32) -> u32 {
    let minus = base == 10 && (v as i32) < 0;
    let mut v = if minus { v.wrapping_neg() } else { v };
    let mut text = vec![0];
    loop {
        text.push(w.r8(0x8001_0d24 + v % base));
        v /= base;
        if v == 0 { break; }
    }
    if minus { text.push(b'-'); }
    text.reverse();
    for (k, c) in text.iter().enumerate() { w.w8(out + k as u32, *c); }
    out + text.len() as u32 - 1
}
/// Text ending at a position. (0x80050638)
pub fn text_right(w: &mut impl Host, s: u32, x: i32, y: i32) { let n = width(w, s); text_at(w, s, x.wrapping_sub(n), y); }
/// Centred text by number. (0x80051438)
pub fn named_text(w: &mut impl Host, k: u32, x: i32, y: i32) { let s = w.call(0x8005_1368, &[k]); text_centred(w, s, x, y); }

fn boxed(w: &mut impl Host, r: u32) { blend_rect(w, 0, r); outline(w, EDGE, r); }
/// (0x80037470)
pub fn compass_box(w: &mut impl Host) { boxed(w, 0x8007_e0e8) }
/// Five compass points around the heading. (0x800374ac)
pub fn compass(w: &mut impl Host) {
    compass_box(w);
    let heading = { let o = w.r32(0x8007_e170); (w.i16(o + ANGLE + 2) + 0x80) & 0xfff };
    let (point, off) = (heading >> 8, ((heading & 0xff) >> 4) - 8);
    for (d, colour) in [(0, BRIGHT), (-1, 0), (-2, 0), (1, 0), (2, 0)] {
        if d == 0 { text_colour(w, BRIGHT); } else if d == -1 { text_colour(w, 0); }
        let k = object::wrap16(w, (point + d) as u32);
        let at = |t: u32| t.wrapping_add((k * 4) as u32);
        let (s, wide) = (w.r32(at(0x8008_3da8)), w.i32(at(0x8008_3d68)));
        text_shadowed(w, s, 0xa0 + d * 16 - off, if k & 1 != 0 { 9 } else { 13 }, wide, colour);
    }
}
/// A number on a dark box. `cache` holds the last value and its text; the colour changes below the limits.
fn readout(w: &mut impl Host, cache: u32, v: i32, x: i32, y: i32, limits: Option<(i32, i32)>) {
    if w.i32(cache) != v { w.set(cache, v); number(w, v as u32, cache + 4, 10); }
    let wide = width(w, cache + 4) as i16;
    let r = w.push(8);
    for (o, v) in [(0, x as i16 - (wide >> 1)), (2, y as i16 + 2), (4, wide), (6, 11)] { w.w16(r + o, v as u16); }
    blend_rect(w, 0, r);
    w.pop(8);
    let colour = match limits { Some((low, critical)) => gauge_colour(w, v, low, critical), None => { text_colour(w, 0); 0 } };
    text_shadowed(w, cache + 4, x, y, -1, colour);
}
/// (0x800376b0)
pub fn draw(w: &mut impl Host) {
    const BLINK: u32 = 0x8007_e0f0;
    const BLINK_AT: u32 = 0x8007_e344;
    const MODE: u32 = 0x8007_e0e4;
    let mission = w.r32(0x8007_e6ec);
    if w.r32(mission + 12) & 0x10 != 0 { boxed(w, 0x8007_e0d8); named_text(w, 0x126, 0xa0, 0x19); }
    let r = w.push(8);
    let caller = w.r32(CALLER);
    // Messages from headquarters have no face, and sit on the left.
    let base = caller.wrapping_sub(0x80) < 0x56 || caller == 0xe0;
    let talking = face(w, r) || base;
    if talking {
        let clock = w.i32(0x8007_e694);
        if w.r32(0x8007_e0f4) == 0 { w.w32(BLINK, 1); w.set(BLINK_AT, clock + 45); }
        if w.i32(BLINK_AT) <= clock { let v = w.r32(BLINK); w.w32(BLINK, (v == 0) as u32); w.set(BLINK_AT, clock + 45); }
    }
    let paused = w.r32(0x8007_df94) != 0;
    if w.r32(MODE) == 1 { gauges(w, r, !paused); }
    if w.r32(MODE) != 0 && !paused { compass(w); }
    if !paused { pilot::draw(w); }
    if talking && !paused {
        w.side(if base { -1 } else { 1 });
        const TEXT: u32 = 0x8008_3de8;
        if w.r8(TEXT) != 0 {
            let until = w.i32(HIDE_AT);
            if w.i32(0x8007_e78c) < until || until == i32::MAX {
                boxed(w, 0x8007_e0d0);
                text_colour(w, BRIGHT);
                if base { text_at(w, TEXT, 0x16, 0xcb); } else { text_right(w, TEXT, 0x117, 0xcb); }
            } else { next_caller(w); }
        }
        let v = w.r32(CALLER);
        if v != !0 && w.r32(BLINK) != 0 && v.wrapping_sub(0x80) > 0x55 && v != 0xe0 { sprite(w, 0x8007_5bd4, 0, 0); }
        w.side(0);
    }
    let v = face(w, r);
    w.w32(0x8007_e0f4, v as u32);
    w.pop(8);
}
/// `apart`: at the edges of a wide picture.
fn gauges(w: &mut impl Host, r: u32, apart: bool) {
    if apart { w.side(-1); }
    text_colour(w, BRIGHT);
    let mut k = 0;
    while k < w.i16(0x8007_5b2c) {
        let e = w.r32(0x8007_5b28) + k as u32 * 8;
        let (weapon, x, y) = (w.r32(e), w.i16(e + 4), w.i16(e + 6));
        let store = pilot::store(w, weapon);
        if let Some((false, _)) = store { k += 1; continue; }
        let kind = w.u8(weapon + 13) * 4;
        let (s, wide) = (w.r32(0x8008_3d38 + kind), w.i32(0x8008_3d08 + kind));
        text_shadowed(w, s, x, y, wide, BRIGHT);
        // The other side's store counts too if it is the same weapon.
        let other = w.r32(weapon + 0x14);
        let mut left = w.r16(weapon + 8);
        if w.r8(other + 13) == w.r8(weapon + 13) { left = left.wrapping_add(w.r16(other + 8)); }
        let cache = 0x8008_3ca4 + k as u32 * 0x14;
        let v = store.map_or(left as i16 as i32, |s| s.1);
        if w.i32(cache) != v { w.set(cache, v); number(w, v as u32, cache + 4, 10); }
        let wide = width(w, cache + 4) as i16;
        for (o, v) in [(0, 0x16 - (wide >> 1)), (2, y as i16 + 14), (4, wide), (6, 11)] { w.w16(r + o, v as u16); }
        blend_rect(w, 0, r);
        text_shadowed(w, cache + 4, x, y + 12, -1, 0);
        pilot::mark_chosen(w, weapon, x, y);
        k += 1;
    }
    text_colour(w, BRIGHT);
    const X: i32 = 0x12a;
    if apart { w.side(1); }
    for k in 0..4 {
        let (s, wide) = (w.r32(0x8008_3d58 + k * 4), w.i32(0x8008_3d28 + k * 4));
        text_shadowed(w, s, X, 0x3c + k as i32 * 0x21, wide, BRIGHT);
    }
    let me = w.r32(WHO);
    object::method(w, me, 0x68, r, 0);
    let fuel = w.i32(r).max(0);
    readout(w, 0x8007_5d54, fuel, X, 0x48, Some((20, 10)));
    let armour = { let o = w.r32(WHO); w.i16(o + 0x28).max(0) };
    readout(w, 0x8007_5d68, armour, X, 0x69, Some((200, 100)));
    let me = w.r32(WHO);
    object::method(w, me, 0x6c, r, 0);
    let load = w.i32(r);
    readout(w, 0x8007_5d7c, load, X, 0x8a, None);
    let attempts = { let m = w.r32(0x8007_e6ec); w.i8(m) };
    readout(w, 0x8007_5d90, attempts, X, 0xab, None);
    w.side(0);
}
/// Move on to the next waiting message when one has been shown long enough. (0x80038170)
pub fn next_caller(w: &mut impl Host) {
    const NEXT: u32 = 0x8007_e0c8;
    const NEXT_TIME: u32 = 0x8007_e0cc;
    const FOREVER: u32 = 0x7fff_ffff;
    if w.r32(HIDE_AT) == FOREVER { return; }
    let next = w.r32(NEXT);
    if next == !0 {
        let m = w.r32(0x8007_e6ec);
        if w.i32(m + 0x14) > 0 { w.w32(CALLER, 0xe0); w.w32(HIDE_AT, FOREVER); w.call(0x8003_7ef0, &[0xe0]); return; }
        w.w32(HIDE_AT, 0);
        w.w32(CALLER, next);
        w.w32(NEXT, next);
    } else {
        let t = w.r32(NEXT_TIME);
        let until = if t == FOREVER { FOREVER } else { w.r32(0x8007_e78c).wrapping_add(t) };
        w.w32(HIDE_AT, until);
        w.w32(CALLER, next);
        w.call(0x8003_7ef0, &[next]);
        w.w32(NEXT, !0);
    }
    w.w32(NEXT_TIME, 0);
}
/// Draw a sprite record, optionally see-through or mirrored. (0x80038284)
pub fn sprite(w: &mut impl Host, s: u32, see_through: u32, mirrored: u32) {
    let p = slot(w);
    w.w8(p + 3, 9);
    w.w32(p + 4, if see_through != 0 { 0x2f80_8080 } else { 0x2d80_8080 });
    let palette = w.r32(s + 0x28);
    let id = if palette == 0 { 0 } else { palette_id(w.u16(palette + 16), w.u16(palette + 8)) };
    w.w16(p + 14, id as u16);
    let page = w.r32(s + 0x24);
    let (px, py) = (w.u16(page + 16), w.u16(page + 8));
    // Colour depth: 4, 8 or 16 bits a pixel.
    let depth = match w.r32(s + 8) & 3 { 0 => 0, 1 => 1, _ => 2 };
    w.w16(p + 0x16, texture_page(depth, 0, px, py) as u16);
    let wide = w.u16(s + 16) << (2 - depth);
    let high = w.u16(s + 18);
    let u = (px & 0x3f) << (2 - depth);
    let (u2, v2) = (u.wrapping_add(wide).wrapping_sub(1), py.wrapping_add(high).wrapping_sub(1));
    for (o, v) in [(0xc, u), (0xd, py), (0x14, u2), (0x15, py), (0x1c, u), (0x1d, v2), (0x24, u2), (0x25, v2)] { w.w8(p + o, v as u8); }
    let [x, y, wide, high] = [0, 2, 4, 6].map(|k| w.r16(s + k));
    let (mut left, mut right) = (x, x.wrapping_add(wide));
    if mirrored != 0 { (left, right) = (right, left); }
    let low = y.wrapping_add(high);
    for (o, v) in [(8, left), (10, y), (16, right), (18, y), (0x18, left), (0x1a, low), (0x20, right), (0x22, low)] { w.w16(p + o, v); }
    done(w);
}
