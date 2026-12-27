//! The pause screen: the campaign map with its marks, the lists of missions, enemies, supplies and landing zones,
//! the briefing of each entry with its film, and calls from the crew.
//!
//! Tabs are 12 bytes: +0 entries, +1 entries open to the player, +4 the entries, +8 the chosen one. The fifth is the crew.
//! Entries are 0x60 bytes: +0 shape and +1 colour of the mark, +2 title, +4 title in the list, +6 text at the right,
//! +8 when it is open, +12 group of objects, +16 what moves it to the next stage, +20 stages, +24 the stages.
//! Stages are 0x24 bytes: +0 text, +2 film, +4 picture, +6 lines of facts, +8 the facts (left and right text).
use crate::{wording, action, archive, bindings, draw::{self, DISPLAYS, FLIP}, game, host::Host, level, math, pad, panel, pilot::Pointer, player::SOUND, speech, strings};

const PAUSED: u32 = 0x8007_df94;
pub const TABS: u32 = 0x8009_2fc8;
const TAB: u32 = 0x8007_df9c;
/// 0 map, 1 briefing, 2 list.
const MODE: u32 = 0x8007_df9d;
const LAST_MODE: u32 = 0x8007_e290;
/// Button held down, -1 for none.
const PRESSED: u32 = 0x8007_df9e;
const FILM_SEEN: u32 = 0x8007_dfa4;
/// A crew call: 0 none, 1 playing, 2 to start, 3 over.
const CALL: u32 = 0x8007_dfb8;
const RECORDING: u32 = 0x8007_dfbc;
/// Playing state of the recording player.
const PLAYING: u32 = 0x8007_e1cc;
/// Marks found on the map: how many, where, colours.
const MARKS: u32 = 0x8007_dfc0;
const MARK_AT: u32 = 0x8008_32c0;
const MARK_COLOUR: u32 = 0x8008_3388;
const PAGE: u32 = 0x8007_dfc2;
const PAGES: u32 = 0x8007_dfc4;
const MORE: u32 = 0x8007_dfe0;
/// Marks of the chosen entry blink.
const SHOWN: u32 = 0x8007_dfd0;
const BLINK: u32 = 0x8007_e010;
const CENTRES: u32 = 0x8007_4f10;
/// Ten button pictures, the map behind everything, and the picture of a briefing.
const BUTTONS: u32 = 0x8007_4f20;
const BACKGROUND: u32 = 0x8007_4fd4;
const PICTURE: u32 = 0x8007_4fe6;
const TEXTS: u32 = 0x8007_e018;
const COMMON_PICTURES: u32 = 0x8007_e01c;
const PICTURES: u32 = 0x8007_e020;
const PIXELS: u32 = 0x8007_e02c;
const DECODING: u32 = 0x8007_e030;
const HELICOPTER: u32 = 0x8007_e034;
const PAD: u32 = 0x8007_e5cc;
const CLOCK: u32 = 0x8007_e694;
const PLAYER: u32 = 0x8007_e170;
const GET: u32 = 0x8001_f210;
const FREE: u32 = 0x8001_f334;
const INSIDE: u32 = 0x8007_dfb0;
const LEAVE: i32 = -9;

fn tab(t: i32) -> u32 { TABS.wrapping_add((t * 12) as u32) }
fn chosen(w: &mut impl Host, tab: u32) -> u32 { let (p, k) = (w.r32(tab + 4), w.i8(tab + 8)); p.wrapping_add((k * 0x60) as u32) }
fn current(w: &mut impl Host) -> u32 { let t = w.i8(TAB); chosen(w, tab(t)) }
fn click(w: &mut impl Host, key: u32) { w.call(SOUND, &[0x14, 8, key, 0]); }
fn all_done(w: &mut impl Host) -> i32 {
    let mut all = 1;
    for k in 0..5 { let v = level::counter_done(w, k) as i8 as i32; all = if v == -128 { 0 } else { all & v }; }
    all
}

/// (0x800204b8)
pub fn set_call(w: &mut impl Host, v: u32) { w.w32(CALL, v); }
/// Read the entries of a level: chunks "Item" with the tab's number and the entry. (0x800202ac)
pub fn read_entries(w: &mut impl Host, start: u32, size: u32, tabs: u32) {
    let mut counts = [0u32; 256];
    let end = start.wrapping_add(size);
    for pass in 0..2 {
        let mut p = start;
        while p < end {
            if w.r32(p) == 0x4974_656d {
                let k = w.u8(p + 8);
                let t = tabs + k * 12;
                if pass == 0 { counts[k as usize] += 1; w.w32(t + 4, 0); } else {
                    if w.r32(t + 4) == 0 { let q = w.call(GET, &[counts[k as usize] * 0x60, 1]); w.w32(t + 4, q); }
                    let n = w.u8(t);
                    let to = w.r32(t + 4).wrapping_add(n * 0x60);
                    w.w8(t, n as u8 + 1);
                    for a in (0..0x60).step_by(4) { let v = w.r32(p + 8 + a); w.w32(to + a, v); }
                }
            }
            let n = w.r32(p + 4);
            p = p.wrapping_add(n);
        }
    }
}
/// Get ready for a campaign. (0x800204c4)
pub fn open(w: &mut impl Host) {
    w.w32(PAUSED, 0);
    w.w32(0x8007_df98, 0);
    set_call(w, 0);
    w.w32(FILM_SEEN, 0);
    w.w8(TAB, 0); w.w8(MODE, 0); w.w8(PRESSED, 0xff);
    w.w16(MARKS, 0);
    w.w8(PAGE, 0);
    for a in (0..60).step_by(4) { let v = w.r32(0x8007_4ed4 + a); w.w32(TABS + a, v); }
    w.call(0x8002_3998, &[0x19000]);
}
/// Load the entries, texts and pictures of a level, named by its first four letters. (0x8002056c)
pub fn load(w: &mut impl Host, name: u32) {
    let l = w.push(0x38);
    w.w32(l + 0x30, 0);
    for (k, ending) in [0x8001_047c, 0x8001_0488, 0x8001_0494].into_iter().enumerate() {
        let s = l + k as u32 * 16;
        for a in 0..4 { let c = w.r8(name + a); w.w8(s + a, c); }
        w.w8(s + 4, 0);
        strings::append(w, s, ending);
    }
    let device = w.r32(0x8007_df38);
    w.call(0x8001_ece0, &[l, device, l + 0x30, l + 0x34, 3]);
    let (p, n) = (w.r32(l + 0x30), w.r32(l + 0x34));
    w.call(0x8002_02ac, &[p, n, TABS]);
    w.call(0x8002_3ab4, &[l + 16, l + 32]);
    w.pop(0x38);
}
/// (0x80020664)
pub fn free_entries(w: &mut impl Host) { for t in 0..5 { let a = tab(t) + 4; let p = w.r32(a); w.call(FREE, &[p]); w.w32(a, 0); } }
/// (0x800206b4)
pub fn unload(w: &mut impl Host) { free_entries(w); close_level(w); }
/// (0x800206dc)
pub fn close(w: &mut impl Host) { close_common(w); }
/// Stage an entry has reached. (0x800206fc)
pub fn stage(w: &mut impl Host, entry: u32, k: i32) -> u32 {
    let n = match w.r32(entry + 16) {
        0x3250_4444 => (all_done(w) != 0) as i32,
        0x6d76_7270 => { let v = level::counter_done(w, (k - 1) as i8 as u32) as i8; (v != 0 && v != -128) as i32 }
        _ => 0,
    };
    if n < w.i32(entry + 20) { n as u32 } else { 0 }
}
/// Stage of the entry shown now, as an address, counted from the entry's start.
fn stage_now(w: &mut impl Host) -> u32 {
    let t = w.i8(TAB);
    let (e, k) = (chosen(w, tab(t)), w.i8(tab(t) + 8));
    e + stage(w, e, k) * 0x24
}
/// (0x80020824)
pub fn picture_number(w: &mut impl Host) -> i32 { let s = stage_now(w); (w.u16(s + 0x1c) + 1) as i16 as i32 }
/// (0x800208ac)
pub fn next_page(w: &mut impl Host) {
    let (k, n) = (w.i8(PAGE), w.i32(PAGES));
    w.w8(PAGE, if k < n - 1 { (k + 1) as u8 } else { 0 });
}
/// Choose a tab or an entry, going round at the ends; -9 leaves it. (0x80020928)
pub fn choose(w: &mut impl Host, to_tab: i32, to_entry: i32) {
    let (to_tab, to_entry) = (to_tab as i8 as i32, to_entry as i8 as i32);
    if to_tab != LEAVE { w.w8(TAB, if to_tab >= 4 { 0 } else if to_tab < 0 { 3 } else { to_tab as u8 }); }
    if to_entry != LEAVE {
        let k = w.i8(TAB);
        let t = tab(k);
        let n = w.u8(t + 1);
        w.w8(t + 8, if to_entry >= n as i32 { 0 } else if to_entry < 0 { (n as u8).wrapping_sub(1) } else { to_entry as u8 });
    }
    if to_tab != LEAVE || to_entry != LEAVE { w.w8(PAGE, 0); w.call(0x8002_3b3c, &[]); }
}
/// (0x800209fc)
pub fn random(w: &mut impl Host, n: i32) -> i32 { let v = w.call(0x8007_1758, &[]) & 0x7fff; (v as i32).wrapping_mul(n) >> 15 }
/// Place on the drawn map. (0x80020a34)
pub fn map_point(w: &mut impl Host, x: i32, z: i32, out_x: u32, out_y: u32) {
    let (wide, high) = (w.u16(0x8008_88e6), w.u16(0x8008_88e8));
    let sx = math::div(0x118_0000, (wide.wrapping_sub(0x500) << 16) as i32);
    let sy = math::div(0xa0_0000, (high.wrapping_sub(0x500) << 16) as i32);
    let part = |v: i32, s: i32| (math::mul((v << 4).wrapping_sub(0x280_0000), s) >> 16) as u16;
    w.w16(out_x, part(x, sx).wrapping_add(0x14));
    w.w16(out_y, part(0x1ff_ffff_i32.wrapping_sub(z), sy).wrapping_add(0x28));
}
fn place_mark(w: &mut impl Host, o: u32) -> i32 {
    let (x, z, n) = (w.i32(o + 0x2c), w.i32(o + 0x34), w.i16(MARKS));
    let at = MARK_AT.wrapping_add((n * 4) as u32);
    map_point(w, x, z, at, at + 2);
    n
}
fn count_mark(w: &mut impl Host, n: i32) { if n < 50 { w.w16(MARKS, n as u16 + 1); } }
/// (0x80020b68)
pub fn mark(w: &mut impl Host, o: u32) { if o != 0 { let n = place_mark(w, o); count_mark(w, n); } }
/// Mark objects that belong to the wanted mission. (0x80020bcc)
pub fn mark_of_mission(w: &mut impl Host, o: u32) {
    if o == 0 { return; }
    let d = w.r32(o + 0x10);
    if w.r32(d + 0x10) & 0x10_0000 != 0 { return; }
    let m = w.i8(d + 0x1e);
    if m != -1 && m == w.i8(0x8007_dfd4) { mark(w, o); }
}
/// (0x80020c6c)
pub fn mark_coloured(w: &mut impl Host, o: u32, colour: u32) {
    if o != 0 { let n = place_mark(w, o); w.w32(MARK_COLOUR.wrapping_add((n * 4) as u32), colour); count_mark(w, n); }
}
/// Question marks jumping about, for things not found yet. (0x80020cec)
pub fn unknown(w: &mut impl Host) {
    const AT: u32 = 0x8008_32ac;
    if w.add(0x8007_dfd8, 1) as u32 >= 10 {
        w.w32(0x8007_dfd8, 0);
        for k in 0..5 { let x = random(w, 0x104) + 0x1e; w.w16(AT + k * 4, x as u16); let y = random(w, 0x8c) + 0x32; w.w16(AT + k * 4 + 2, y as u16); }
    }
    for k in 0..5 { let (x, y) = (w.i16(AT + k * 4), w.i16(AT + k * 4 + 2)); draw::text_at(w, 0x8007_dfdc, x, y); }
}
/// Draw the marks found; without a colour each has its own.
fn draw_marks(w: &mut impl Host, entry: u32, own: bool) {
    let mut k = 0;
    while (k as i32) < w.i16(MARKS) {
        let (x, y, shape) = (w.i16(MARK_AT + k * 4), w.i16(MARK_AT + k * 4 + 2), w.i8(entry));
        let colour = if own { w.u8(MARK_COLOUR + k * 4) } else { w.u8(entry + 1) };
        shape_at(w, x, y, shape as u32, colour);
        k += 1;
    }
}
/// Marks of an entry's group of objects. (0x80020da0)
pub fn group_marks(w: &mut impl Host, entry: u32) {
    let g = w.i32(entry + 12);
    if g < 0 { if g == -2 { unknown(w); } return; }
    let out = w.push(8);
    w.w32(out, 0);
    action::count_group(w, g as u32 & 0xff, 1, 0, out);
    let n = w.r32(out);
    w.pop(8);
    if n.wrapping_sub(1) < 0x31 { w.w16(MARKS, 0); level::each_in_group(w, 0x8002_0b68, 1, g as u32 & 0xff); draw_marks(w, entry, false); }
}
/// Marks of a mission. (0x80020e94)
pub fn mission_marks(w: &mut impl Host, entry: u32) {
    let k = w.i8(TABS + 8);
    let s = stage(w, entry, k);
    if w.r32(entry + 20) != 1 && s as i8 != 1 { unknown(w); return; }
    let out = w.push(8);
    w.w32(out, 0);
    action::count_group(w, 0x7f, 0, 0, out);
    let n = w.i32(out);
    w.pop(8);
    if n > 0 {
        w.w16(MARKS, 0);
        let k = w.r8(TABS + 8);
        w.w8(0x8007_dfd4, k);
        level::each_in_group(w, 0x8002_0bcc, 1, 0x7f);
        draw_marks(w, entry, false);
    }
}
/// Marks of what a crew call is about. (0x80020fa0)
pub fn call_marks(w: &mut impl Host, entry: u32) {
    let g = w.i32(entry + 12);
    if g < 0 { if g == -2 { unknown(w); } return; }
    let k = w.i8(tab(4) + 8) as u32;
    let out = w.push(8);
    w.w32(out, 0);
    action::count_named(w, k, 0, out);
    let n = w.i32(out);
    w.pop(8);
    if n > 0 { w.w16(MARKS, 0); level::each_named(w, 0x8002_0c6c, 1, k); draw_marks(w, entry, true); }
}
/// Text `k` of the level. (0x80023920)
pub fn text(w: &mut impl Host, k: i32) -> u32 { let n = if w.r32(PAUSED) != 0 { 0x200 } else { 0x32 }; let a = w.r32(TEXTS); archive::entry(w, a, k as i16 as i32, Some(n)) }
/// (0x8002398c)
pub fn end_text(w: &mut impl Host) { w.w32(0x8007_e028, 0); }
/// Draw an entry's briefing: facts, picture and the text, page by page. (0x800210a0)
pub fn draw_briefing(w: &mut impl Host, entry: u32) {
    const TEXT: u32 = 0x8007_dfec;
    draw::blend_rect(w, 0, INSIDE);
    let t = w.i8(TAB);
    let k = w.i8(tab(t) + 8);
    let s = entry + stage(w, entry, k) * 0x24 + 0x18;
    draw::text_colour(w, 5);
    if w.r8(TAB) != 0 { let n = w.i16(entry + 4); let p = text(w, n); draw::text_at(w, p, 0x8d, 0x32); end_text(w); }
    let top = if w.r8(TAB) == 0 { 0x32 } else { 0x3f };
    let n = w.i16(s + 6);
    for k in 0..n.max(0) {
        let (f, y) = (s + 8 + k as u32 * 4, top + k * 11);
        let v = w.i16(f); let p = text(w, v); draw::text_at(w, p, 0x8d, y); end_text(w);
        draw::text(w, 0x8007_dff4);
        let v = w.i16(f + 2); let p = text(w, v); panel::text_right(w, p, 0x11d, y); end_text(w);
    }
    let v = w.i16(s);
    let mut p = text(w, v);
    let mut pages = vec![];
    w.w32(PAGES, 0);
    while p != 0 { pages.push(p); w.w32(PAGES, pages.len() as u32); p = strings::boxed(w, p, TEXT, 0, 0); }
    let k = w.i8(PAGE);
    let p = pages.get(k as usize).copied().unwrap_or(0);
    strings::boxed(w, p, TEXT, 1, 0);
    let n = pages.len() as i32;
    draw::text_colour(w, if k < n { 6 } else { 5 });
    w.w32(MORE, (k < n - 1) as u32);
    end_text(w);
    draw_picture(w);
    draw::outline(w, 0x2b_5d41, 0x8007_dfe4);
}
/// Title of a tab's chosen entry, under the tab's name. (0x80021340)
pub fn draw_title(w: &mut impl Host, tab: u32) {
    let e = chosen(w, tab);
    let k = w.i16(e + 2);
    let s = text(w, k);
    let column = w.u8(e);
    let x = w.i32(CENTRES + column * 4);
    draw::text_centred(w, s, x, 0x1c);
    end_text(w);
}
/// Draw the screen without the marks, and show it. (0x800213ac)
pub fn show_plain(w: &mut impl Host) {
    draw_background(w);
    draw_frame(w);
    for t in 0..4 { draw_title(w, tab(t)); }
    if w.r32(CALL) == 0 { draw::blend_rect(w, 0, INSIDE); }
    w.call(0x8001_3778, &[]);
    draw::sync(w);
    let k = w.r32(0x8007_e750);
    w.w32(FLIP, DISPLAYS + k * 0x14);
    draw::sync(w);
}
/// Name of the film of the entry shown now.
fn film_name(w: &mut impl Host) -> u32 { let s = stage_now(w); let k = w.i16(s + 0x1a); text(w, k) }
/// Play the film of the entry shown now. (0x800215a0)
pub fn play_film(w: &mut impl Host) {
    w.w32(FILM_SEEN, 1);
    show_plain(w);
    let s = film_name(w);
    let end = s + strings::length(w, s) - 3;
    let small = strings::same(w, end, 0x8007_dff8);
    w.call(0x8003_979c, &[]);
    fn show_player(w: &mut impl Host, on: u32) { let p = w.r32(PLAYER); let c = w.r32(p + 12); let f = w.r32(c + 0x74); w.call(f, &[p, 0x48, on, 0]); }
    show_player(w, 0);
    let (x, y) = if small { (0, 12) } else { (0x30, 0x2c) };
    w.call(0x8005_43a8, &[s, x, y]);
    for _ in 0..3 { w.call(0x8005_c430, &[0]); }
    show_player(w, 1);
    w.call(0x8003_9740, &[0, 0]);
    load_pictures(w);
    // Two drawing areas of 0x5c bytes: texture page +20, dithering +22, background colour +25.
    const AREAS: u32 = 0x8009_0520;
    let k = w.r32(0x8007_e774) ^ 1;
    w.w32(0x8007_e774, k); w.w32(0x8007_e750, k);
    let (c, dither) = (w.r32(0x8007_df24), w.r8(0x8007_e554));
    for b in 0..3 { w.w8(AREAS + 25 + b, (c >> (b * 8)) as u8); }
    for a in [AREAS, AREAS + 0x5c] { w.w8(a + 22, dither); w.w16(a + 20, 5); }
    w.call(0x8005_dbc4, &[AREAS + k * 0x5c]);
    end_text(w);
}
/// (0x80021810)
pub fn stop_recording(w: &mut impl Host) { if w.r32(RECORDING) != 0 { w.call(0x8005_660c, &[]); w.w32(RECORDING, 0); } }
/// Act on the buttons. (0x8002183c)
pub fn buttons(w: &mut impl Host) {
    let t = w.i8(TAB);
    let k = w.i8(tab(t) + 8);
    while let Some(p) = w.pointer() {
        if w.r32(RECORDING) != 0 { continue; }
        if w.r32(CALL) == 1 { set_call(w, 3); continue; }
        point(w, p);
        if w.r32(PAUSED) == 0 { return; }
    }
    let out = w.push(8);
    loop {
        let (p, now) = (w.r32(PAD), w.r32(CLOCK));
        if !pad::dequeue(w, p, now, out) || w.r32(RECORDING) != 0 { break; }
        if w.r32(CALL) == 1 { set_call(w, 3); break; }
        let held = w.i8(PRESSED) != -1;
        let press = |w: &mut _, k: u8| { click(w, 0x36); Host::w8(w, PRESSED, k); };
        match w.u8(out) {
            0x0b => { let v = w.r32(0x8007_e0e4); w.w32(0x8007_e0e4, v ^ 1); }
            0x10 => press(w, 4),
            0x11 if held => w.w8(PRESSED, 0xff),
            0x13 => { click(w, 0x36); leave(w); }
            0x14 => { click(w, 0x34); let t = w.i8(TAB); choose(w, t + 1, LEAVE); }
            0x15 => { click(w, 0x34); let t = w.i8(TAB); choose(w, t - 1, LEAVE); }
            0x16 => { click(w, 0x35); choose(w, LEAVE, k + 1); }
            0x17 => { click(w, 0x35); choose(w, LEAVE, k - 1); }
            0x18 => press(w, 0),
            0x19 if held => { w.w8(PRESSED, 0xff); w.w8(MODE, 0); }
            0x1a => { if w.r8(MODE) != 1 { click(w, 0x36); } w.w8(PRESSED, 1); }
            0x1b if held => { if w.r8(MODE) == 1 { play_film(w); } else { w.w8(MODE, 1); } w.w8(PRESSED, 0xff); }
            0x1c => press(w, 2),
            0x1d if held => { w.w8(PRESSED, 0xff); w.w8(MODE, 2); }
            0x1e if w.r8(MODE) == 1 => press(w, 3),
            0x1f if held => { if w.r8(MODE) == 1 { next_page(w); } w.w8(PRESSED, 0xff); }
            _ => {}
        }
    }
    w.pop(8);
}
/// The mouse on this screen: the names at the top choose a list, its lines an entry, the bottom line what is shown.
fn point(w: &mut impl Host, what: Pointer) {
    let t = w.i8(TAB);
    let k = w.i8(tab(t) + 8);
    let mode = w.r8(MODE);
    let (x, y) = match what { Pointer::Move(x, y) | Pointer::Click(x, y) => (x, y), _ => (0, 0) };
    // The entry of the list at the mouse.
    let mut entry = None;
    if mode == 2 {
        let mut line = 0x3e;
        for i in 0..w.u8(tab(t) + 1) as i32 {
            let e = w.r32(tab(t) + 4).wrapping_add((i * 0x60) as u32);
            let v = w.i16(e + 6);
            let s = text(w, v);
            let empty = s == 0 || strings::length(w, s) == 0;
            end_text(w);
            if empty { continue; }
            if (line..line + 11).contains(&y) && (0x18..0x128).contains(&x) { entry = Some(i); }
            line += 11;
        }
    }
    match what {
        Pointer::Wheel(n) => { click(w, 0x35); choose(w, LEAVE, k + n.signum()); }
        Pointer::Back => { click(w, 0x36); if mode == 0 { leave(w); } else { w.w8(MODE, 0); } }
        Pointer::Move(..) => if let Some(i) = entry { if i != k { click(w, 0x35); choose(w, LEAVE, i); } },
        Pointer::Click(..) => {
            if (8..44).contains(&y) {
                let to = (0..4).min_by_key(|k| (w.i32(CENTRES + k * 4) - x).abs()).unwrap() as i32;
                if to != t { click(w, 0x34); choose(w, to, LEAVE); }
            } else if y >= 0xcc {
                let names: [u32; 4] = std::array::from_fn(|k| { let n = w.r32(0x8007_5038 + k as u32 * 4); strings::by_number(w, n) });
                match wording::pause_key_at(w, names, x) {
                    Some(1) => show_briefing(w, mode),
                    Some(3) => if mode == 1 { click(w, 0x36); next_page(w); },
                    Some(k) => { click(w, 0x36); w.w8(MODE, k as u8); }
                    None => {}
                }
            } else {
                if let Some(i) = entry { choose(w, LEAVE, i); }
                if mode == 1 && w.r32(FILM_SEEN) != 0 { click(w, 0x36); next_page(w); } else { show_briefing(w, mode); }
            }
        }
    }
}
/// Open the briefing, or play its film if it is open.
fn show_briefing(w: &mut impl Host, mode: u8) { if mode == 1 { play_film(w); } else { click(w, 0x36); w.w8(MODE, 1); } }
/// Is an entry open to the player? (0x80021b88)
pub fn is_open(w: &mut impl Host, entry: u32, k: i32) -> i32 {
    let said = match w.r32(entry + 8) {
        0x3630_4344 => return all_done(w),
        0x4d56_5250 => { let v = level::counter_done(w, (k - 1) as i8 as u32) as i8 as i32; return if v == -128 { 0 } else { v }; }
        0x656e_6f4e => return 1,
        0x3130_494d => 0,
        0x3230_494d => 3,
        0x3530_494d => 4,
        0x3630_494d => 10,
        0x3730_494d => 14,
        _ => return 0,
    };
    speech::was_said(w, said) as i32
}
/// (0x80021cf4)
pub fn count_open(w: &mut impl Host, tab: u32) {
    let (mut n, mut k) = (0u8, 0i32);
    while (k as i8 as i32) < w.u8(tab) as i32 {
        let i = k as i8 as i32;
        let e = w.r32(tab + 4).wrapping_add((i * 0x60) as u32);
        if is_open(w, e, i) != 0 { n = n.wrapping_add(1); }
        k += 1;
    }
    w.w8(tab + 1, n);
}
/// (0x80021d88)
pub fn count_all_open(w: &mut impl Host, tabs: u32, n: i32) { for k in 0..(n as i8 as i32).max(0) as u32 { count_open(w, tabs + k * 12); } }
/// Is the button that stops a recording newly down? (0x80021e08)
pub fn stop_pressed(w: &mut impl Host) -> u32 {
    let now = pad::raw_buttons(w, 0) & 0x8_0000;
    let was = w.r32(0x8007_dffc);
    w.w32(0x8007_dffc, now);
    !was & now
}
/// (0x80021e3c)
pub fn enter(w: &mut impl Host) {
    w.call(SOUND, &[0xe, 0]);
    w.call(SOUND, &[0x11, 0]);
    w.call(SOUND, &[0x18, 8, 0x81, 0]);
    w.call(0x8004_837c, &[8, 0, 0]);
    w.call(0x8003_a5e4, &[]);
    let out = w.push(8);
    loop { let (p, now) = (w.r32(PAD), w.r32(CLOCK)); if !pad::dequeue(w, p, now, out) { break; } }
    stop_pressed(w);
    w.w32(0x8007_df98, 0);
    w.call(0x8004_3e4c, &[0]);
    w.call(0x8003_9740, &[0, 0]);
    get_buffers(w);
    w.w32(PAUSED, 1);
    let (p, flying, paused) = (w.r32(PAD), w.r32(0x8007_e52c), w.r32(0x8007_e5bc));
    bindings::detach(w, p, flying);
    bindings::attach(w, p, paused);
    game::stop_clock(w, 1);
    load_pictures(w);
    count_all_open(w, TABS, 4);
    w.w8(PAGE, 0);
    if panel::face(w, out) { w.w8(MODE, 0); set_call(w, 2); }
    w.pop(8);
    let (v, mine) = (w.r32(0x8007_e0e4), w.r32(0x8007_dfcc));
    w.w32(0x8007_dfc8, v);
    w.w32(0x8007_e0e4, mine);
}
/// (0x80021f70)
pub fn leave(w: &mut impl Host) {
    free_buffers(w);
    w.call(0x8003_6084, &[0x200, 0, 0x200, 0x200]);
    w.w32(PAUSED, 0);
    let (p, flying, paused) = (w.r32(PAD), w.r32(0x8007_e52c), w.r32(0x8007_e5bc));
    bindings::detach(w, p, paused);
    bindings::attach(w, p, flying);
    game::stop_clock(w, 0);
    set_call(w, 0);
    panel::next_caller(w);
    w.call(0x8003_979c, &[]);
    let (v, flight) = (w.r32(0x8007_e0e4), w.r32(0x8007_dfc8));
    w.w32(0x8007_dfcc, v);
    w.w32(0x8007_e0e4, flight);
    w.call(0x8004_3ed8, &[]);
    w.call(0x8004_837c, &[4, 0, 0]);
    w.call(SOUND, &[0x12, 0]);
}
/// Cut a text in two at the stroke. (0x80022034)
pub fn cut(w: &mut impl Host, s: u32, first: u32, second: u32) {
    let k = strings::find_char(w, s, '/' as u32);
    w.w32(first, s);
    let p = s.wrapping_add(k as u32);
    w.w8(p, 0);
    w.w32(second, p + 1);
}
/// Right side of a line in a list: open or done, or how many are left. (0x8002208c)
pub fn draw_state(w: &mut impl Host, tab: u32, k: i32, y: i32) {
    let k = k as i8 as i32;
    let l = w.push(0x40);
    let (first, second, count) = (l + 0x20, l + 0x24, l + 0x28);
    w.w32(count, 0);
    draw::text_colour(w, 5);
    let e = w.r32(tab + 4).wrapping_add((k * 0x60) as u32);
    let v = w.i16(e + 6);
    let s = text(w, v);
    let t = w.i8(TAB);
    if t == 0 {
        strings::copy(w, l, s);
        end_text(w);
        cut(w, l, first, second);
        let done = level::counter_done(w, k as u32) & 0xff != 0;
        draw::text_colour(w, if done { 6 } else { 4 });
        let s = w.r32(if done { second } else { first });
        panel::text_right(w, s, 0x126, y);
    } else {
        let star = strings::find_char(w, s, '*' as u32);
        let mut shown = s;
        if star >= 0 {
            let g = w.u8(e + 12);
            action::count_group(w, g, (t != 2) as u32, (t == 1) as u32, count);
            let n = w.r32(count);
            panel::number(w, n, l, 10);
            strings::append(w, l, 0x8007_dff4);
            strings::append(w, l, s + star as u32 + 2);
            shown = l;
        }
        panel::text_right(w, shown, 0x126, y);
        end_text(w);
    }
    w.pop(0x40);
}
/// (0x8002223c)
pub fn draw_list(w: &mut impl Host, tab: u32) {
    draw::text_colour(w, 5);
    draw::blend_rect(w, 0, INSIDE);
    let t = w.i8(TAB);
    let k = w.r32(0x8001_04a0 + t as u32 * 4);
    panel::named_text(w, k, 0xa0, 0x30);
    let (mut y, mut k) = (0x3e, 0i32);
    while (k as i8 as i32) < w.u8(tab + 1) as i32 {
        let i = k as i8 as i32;
        k += 1;
        let e = w.r32(tab + 4).wrapping_add((i * 0x60) as u32);
        let v = w.i16(e + 6);
        let s = text(w, v);
        if s == 0 || strings::length(w, s) == 0 { continue; }
        let v = if w.r8(TAB) == 0 { w.i16(e + 4) } else { w.i16(e + 2) };
        let s = text(w, v);
        draw::text_colour(w, 5);
        draw::text_at(w, s, 0x1e, y);
        end_text(w);
        draw_state(w, tab, i, y);
        y += 11;
    }
    draw::text_colour(w, 5);
    let t = w.i8(TAB) as u32;
    let k = w.r32(0x8001_04b0 + t * 4);
    panel::named_text(w, k, 0xa0, 0xaf);
    let k = w.r32(0x8001_04c4 + t * 4);
    panel::named_text(w, k, 0xa0, 0xbb);
}
/// Draw the marks and the helicopter on the map. (0x8002247c)
pub fn draw_map(w: &mut impl Host) {
    if w.r32(CALL) == 1 {
        let out = w.push(8);
        w.w32(out, 0);
        panel::face(w, out);
        let k = w.r32(out);
        w.pop(8);
        if k < w.u8(tab(4)) && w.r32(SHOWN) != 0 { let p = w.r32(tab(4) + 4).wrapping_add(k * 0x60); call_marks(w, p); }
    } else {
        if w.r8(TAB) != 0 { let e = chosen(w, tab(0)); mission_marks(w, e); }
        if w.r8(TAB) != 1 { let e = chosen(w, tab(1)); group_marks(w, e); }
        if w.r8(TAB) != 2 { let e = chosen(w, tab(2)); group_marks(w, e); }
        if w.r32(SHOWN) != 0 {
            let e = current(w);
            match w.i8(TAB) { 0 => mission_marks(w, e), 4 => call_marks(w, e), _ => group_marks(w, e) }
        }
    }
    draw_helicopter(w);
}
/// Start the crew's recording, or film. (0x80022624)
pub fn start_call(w: &mut impl Host) {
    let s = film_name(w);
    let end = s + strings::length(w, s) - 3;
    let film = [0x8007_e000, 0x8007_e004, 0x8007_e008, 0x8007_dff8].into_iter().any(|t| strings::same(w, end, t));
    if film { end_text(w); play_film(w); return; }
    w.w32(RECORDING, 1);
    w.call(0x8005_6884, &[s, PLAYING]);
    end_text(w);
}
/// (0x80022754)
pub fn update_call(w: &mut impl Host) {
    const TAB_BEFORE: u32 = 0x8007_e00c;
    match w.r32(CALL) {
        1 => if w.r32(RECORDING) != 0 {
            w.call(0x8005_68c0, &[]);
            if stop_pressed(w) != 0 { stop_recording(w); }
            if w.r32(PLAYING) == 0 { stop_recording(w); }
        },
        2 => {
            let t = w.r8(TAB);
            w.w8(TAB, 4);
            w.w8(TAB_BEFORE, t);
            let out = w.push(8);
            w.w32(out, 0);
            panel::face(w, out);
            let k = w.r8(out);
            w.pop(8);
            w.w8(tab(4) + 8, k);
            set_call(w, 1);
            start_call(w);
        }
        3 => { let t = w.r8(TAB_BEFORE); w.w8(TAB, t); load_picture(w); set_call(w, 0); }
        _ => {}
    }
}
/// (0x80022860)
pub fn title_width(w: &mut impl Host) -> i32 { let e = current(w); let k = w.i16(e + 2); let s = text(w, k); let n = draw::width(w, s); end_text(w); n }
/// Draw the pause screen, if it is on. (0x800228d4)
pub fn draw(w: &mut impl Host) {
    if w.r32(PAUSED) == 0 { return; }
    let mode = w.i8(MODE) as u32;
    if mode < 2 {
        if w.r32(LAST_MODE) != mode { w.w32(BLINK, 0); w.w32(SHOWN, 1); }
        if w.add(BLINK, 1) >= 8 { w.w32(BLINK, 0); let v = w.r32(SHOWN); w.w32(SHOWN, (v == 0) as u32); }
    }
    w.w32(MORE, 0);
    update_call(w);
    draw_background(w);
    draw::text_colour(w, 5);
    let t = w.i8(TAB);
    match w.i8(MODE) { 0 => draw_map(w), 1 => { let e = chosen(w, tab(t)); draw_briefing(w, e) } 2 => draw_list(w, tab(t)), _ => {} }
    draw_frame(w);
    for k in 0..4 { let c = if w.i8(TAB) == k { 6 } else { 5 }; draw::text_colour(w, c); draw_title(w, tab(k)); }
    let half = title_width(w) >> 1;
    let t = w.i8(TAB);
    let x = w.i32(CENTRES.wrapping_add((t * 4) as u32));
    let l = w.push(16);
    w.set(l, x - half); w.w32(l + 4, 0x29);
    let half = title_width(w) >> 1;
    w.set(l + 8, x + half); w.w32(l + 12, 0x29);
    draw::line(w, l, l + 8, 0x10_ff47);
    w.w32(l + 4, 0x2a); w.w32(l + 12, 0x2a);
    draw::line(w, l, l + 8, 0x10_ff47);
    w.pop(16);
    let m = w.i8(MODE);
    w.set(LAST_MODE, m);
    if m == 0 { panel::draw(w); }
}
/// Name of what a crew call is about. (0x80022b1c)
pub fn call_name(w: &mut impl Host, k: u32, out: u32) { let p = w.r32(tab(4) + 4).wrapping_add(k.wrapping_mul(0x60)); let v = w.i16(p + 4); copy_text(w, v, out); }
/// (0x80022b58)
pub fn get_buffers(w: &mut impl Host) { for (a, n) in [(PIXELS, 0x8000), (DECODING, 0x4000), (archive::READ_BUFFER, 0x4000)] { let p = w.call(GET, &[n, 3]); w.w32(a, p); } }
/// (0x80022ba0)
pub fn free_buffers(w: &mut impl Host) {
    for a in [DECODING, PIXELS, archive::READ_BUFFER] { let p = w.r32(a); w.call(FREE, &[p]); }
    w.w32(PIXELS, 0);
    w.w32(archive::READ_BUFFER, 0);
}
/// Draw helicopter picture `k` of nine. (0x80022be4)
pub fn helicopter_picture(w: &mut impl Host, x: i32, y: i32, k: i32, mirrored: u32, upside_down: u32) {
    let p = draw::slot(w);
    let px = (k * 6 + 0x3c0) as u32;
    w.w8(p + 3, 9);
    w.w32(p + 4, 0x2d80_8080);
    w.w16(p + 14, draw::palette_id(0x3c0, 0x20) as u16);
    w.w16(p + 22, draw::texture_page(0, 0, px, 0) as u16);
    let u = (px & 0x3f) << 2;
    for k in 0..4u32 {
        let (right, low) = (k & 1, k >> 1);
        let o = p + 8 + k * 8;
        let (a, b) = if upside_down != 0 { (right, 1 - low) } else if mirrored != 0 { (1 - right, low) } else { (right, low) };
        w.w16(o, (x + a as i32 * 24) as u16);
        w.w16(o + 2, (y + b as i32 * 24) as u16);
        w.w8(o + 4, (u + right * 0x17) as u8);
        w.w8(o + 5, (low * 0x17) as u8);
    }
    draw::done(w);
}
/// Remove what is nearly black from a small picture, so that it is see-through there. (0x80023094)
pub fn clear_dark(w: &mut impl Host, s: u32) {
    if w.u16(s + 12) > 0x20 { return; }
    let r = w.push(8);
    for a in (0..8).step_by(2) { let v = w.r16(s + 6 + a); w.w16(r + a, v); }
    let p = w.r32(PIXELS);
    w.call(0x8005_d878, &[r, p]);
    w.call(0x8005_d5ec, &[0]);
    let n = (w.u16(s + 12) * w.u16(s + 10)) as i32 * 2;
    let p = w.r32(PIXELS);
    let mut found = false;
    // Twice as many as the picture has: the count is in bytes.
    for k in 0..n.max(0) as u32 { if w.r16(p + k * 2) & 0x739c == 0 { w.w16(p + k * 2, 0); found = true; } }
    if found { let p = w.r32(PIXELS); w.call(0x8005_d814, &[r, p]); w.call(0x8005_d5ec, &[0]); }
    w.pop(8);
}
/// Read an entry of an archive. (0x80023040)
pub fn read(w: &mut impl Host, a: u32, k: i32) -> u32 { archive::entry(w, a, k as i16 as i32, None) }
/// Decode a picture into video memory: number +0, place +6, size +10. (0x80023180)
pub fn decode(w: &mut impl Host, a: u32, s: u32) {
    let (wide, high) = (w.u16(s + 10) >> 4 & 0xff, w.i16(s + 12) as u32);
    w.call(0x8003_96c0, &[wide, high]);
    let k = w.i16(s);
    let data = read(w, a, k);
    let (x, y, pixels, buffer) = (w.i16(s + 6) as u32, w.i16(s + 8) as u32, w.r32(PIXELS), w.r32(DECODING));
    w.call(0x8003_9a5c, &[data, x, y, pixels, buffer, buffer.wrapping_add(0x2000), 0x1a00]);
    w.call(0x8005_d5ec, &[0]);
    clear_dark(w, s);
}
/// (0x8002320c)
pub fn load_briefing_picture(w: &mut impl Host) { let k = picture_number(w); w.w16(PICTURE, k as u16); let a = w.r32(PICTURES); decode(w, a, PICTURE); }
/// (0x80023240)
pub fn load_pictures(w: &mut impl Host) {
    load_briefing_picture(w);
    let a = w.r32(PICTURES);
    decode(w, a, BACKGROUND);
    for k in 0..10 { let a = w.r32(COMMON_PICTURES); decode(w, a, BUTTONS + k * 18); }
    for (r, a) in [(0x8007_e038, 0x8007_500c), (0x8007_e040, 0x8007_5018)] { let p = w.r32(a); w.call(0x8005_d814, &[r, p]); }
}
/// (0x800232d8)
pub fn draw_helicopter(w: &mut impl Host) {
    let p = w.r32(PLAYER);
    let k = (w.i16(p + 0x3a) + 0x80 & 0xfff) >> 8;
    let (x, z) = (w.i32(p + 0x2c), w.i32(p + 0x34));
    let l = w.push(8);
    map_point(w, x, z, l, l + 2);
    let (x, y) = (w.i16(l) - 12, w.i16(l + 2) - 12);
    w.pop(8);
    let (k, mirrored, upside_down) = if k < 8 { (k, 1, 0) } else if k == 8 { (0, 0, 1) } else { (16 - k, 0, 0) };
    helicopter_picture(w, x as i16 as i32, y as i16 as i32, k, mirrored, upside_down);
}
/// Lines around the map. The original shifts the corners out of reach, so that they all end up at the top left. (0x800233b0)
pub fn draw_edges(w: &mut impl Host) {
    const CORNERS: u32 = 0x8001_0538;
    let l = w.push(16);
    for s in 0..4 { for k in 0..3 {
        for a in 0..4 { let v = w.i16(CORNERS + s * 16 + k * 4 + a * 2); w.set(l + a * 4, v << 16); }
        draw::line(w, l, l + 8, 0x20_6084);
    } }
    w.pop(16);
}
/// Names of the tabs, and the buttons at the bottom. (0x80023548)
pub fn draw_frame(w: &mut impl Host) {
    draw::blend_rect(w, 0, 0x8007_e048);
    draw::blend_rect(w, 0, 0x8007_e050);
    for k in 0..4 {
        let c = if w.i8(TAB) == k as i32 { 6 } else { 5 };
        draw::text_colour(w, c);
        let (x, name) = (w.i32(CENTRES + k * 4), w.r32(0x8007_5028 + k * 4));
        panel::named_text(w, name, x, 0x10);
    }
    let (held, m) = (w.i8(PRESSED), w.i8(MODE));
    let more = w.r32(MORE) != 0;
    let names: [u32; 4] = std::array::from_fn(|k| w.r32(0x8007_5038 + k as u32 * 4));
    let on = |k: i32| m == k || k == 3 && m == 1 && more;
    let film = m == 1 && w.r32(FILM_SEEN) == 0;
    let next = m == 1 && (more && w.r32(SHOWN) != 0 || held == 3);
    let own = w.key_name(wording::CROSS).is_some() && {
        let t = names.map(|n| strings::by_number(w, n));
        wording::pause_keys(w, [(wording::CROSS, t[0], on(0), Some(held == 0)), (wording::SQUARE, t[1], on(1), Some(held == 1 || film)),
            (wording::TRIANGLE, t[2], on(2), Some(held == 2)), (wording::CIRCLE, t[3], on(3), (m == 1).then_some(next))])
    };
    if !own {
        for k in 0..4 {
            let m = w.i8(MODE);
            let on = m == k as i32 || k == 3 && m == 1 && w.r32(MORE) != 0;
            draw::text_colour(w, if on { 6 } else { 5 });
            let (name, x) = (w.r32(0x8007_5038 + k * 4), w.i32(0x8007_5048 + k * 4));
            strings::at(w, name, x, 0xd2);
        }
        let k = if held == 0 { 1 } else { 0 };
        draw::picture(w, BUTTONS + k * 18);
        let k = if held == 1 || m == 1 && w.r32(FILM_SEEN) == 0 { 3 } else { 2 };
        draw::picture(w, BUTTONS + k * 18);
        let k = if held == 2 { 5 } else { 4 };
        draw::picture(w, BUTTONS + k * 18);
        let k = if m != 1 { 8 } else if w.r32(MORE) != 0 && w.r32(SHOWN) != 0 { 7 } else if held == 3 { 7 } else { 6 };
        draw::picture(w, BUTTONS + k * 18);
    }
    draw_edges(w);
}
/// Copy the map into the picture being drawn. (0x80023798)
pub fn draw_background(w: &mut impl Host) {
    let (x, y) = (w.i16(BACKGROUND + 2) as u32, w.u16(BACKGROUND + 4));
    let r = w.push(8);
    for a in (0..8).step_by(2) { let v = w.r16(BACKGROUND + 6 + a); w.w16(r + a, v); }
    draw::sync(w);
    let k = w.r32(0x8007_e774);
    let y = if k & 1 != 0 { y.wrapping_add(0xf0) } else { y } as i16 as u32;
    w.call(0x8005_d8dc, &[r, x, y]);
    w.call(0x8005_d5ec, &[0]);
    w.pop(8);
}
/// Set aside sound memory for the archives, and load what all levels share. (0x80023998)
pub fn open_common(w: &mut impl Host, size: u32) {
    for a in (0..7).map(|k| TEXTS + k * 4) { w.w32(a, 0); }
    let l = w.push(8);
    w.w32(l, 0);
    let p = w.call(0x8006_c1f4, &[size]);
    w.w32(archive::SOUND_ROOM, p);
    let a = w.call(0x8004_2624, &[0x8001_0578, 2]);
    w.w32(COMMON_PICTURES, a);
    w.w32(HELICOPTER, 0);
    let (name, device) = (w.r32(0x8007_5024), w.r32(0x8007_df38));
    w.call(0x8001_ece0, &[name, device, HELICOPTER, l, 1]);
    w.pop(8);
    let p = w.r32(HELICOPTER);
    w.call(0x8006_078c, &[p.wrapping_add(4), 0x8007_5000]);
}
/// (0x80023a38)
pub fn close_common(w: &mut impl Host) {
    w.call(0x8005_17c8, &[]);
    let p = w.r32(archive::SOUND_ROOM);
    if p != 0 { w.call(0x8006_c7bc, &[p]); w.w32(archive::SOUND_ROOM, 0); }
    let a = w.r32(COMMON_PICTURES);
    if a != 0 { w.call(0x8004_27f0, &[a]); }
    let p = w.r32(HELICOPTER);
    if p != 0 { let f = w.r32(0x8007_df2c); w.call(f, &[p]); }
    w.w32(HELICOPTER, 0);
}
/// (0x80023ab4)
pub fn open_level(w: &mut impl Host, texts: u32, pictures: u32) { for (a, s) in [(TEXTS, texts), (PICTURES, pictures)] { let p = w.call(0x8004_2624, &[s, 2]); w.w32(a, p); } }
/// (0x80023af4)
pub fn close_level(w: &mut impl Host) { for a in [TEXTS, PICTURES] { let p = w.r32(a); if p != 0 { w.call(0x8004_27f0, &[p]); w.w32(a, 0); } } }
/// (0x80023b3c)
pub fn load_picture(w: &mut impl Host) { load_briefing_picture(w); w.w32(FILM_SEEN, 0); }
/// (0x80023b64)
pub fn draw_picture(w: &mut impl Host) {
    let k = picture_number(w);
    let r = w.push(8);
    for (a, b) in [(0, 2), (2, 4), (4, 14), (6, 16)] { let v = w.r16(PICTURE + b); w.w16(r + a, v); }
    w.w16(PICTURE, k as u16);
    draw::rect(w, 0, r);
    w.pop(8);
    draw::picture(w, PICTURE);
}
fn outlined(w: &mut impl Host, corners: [(i32, i32); 4], colour: u32) {
    let l = w.push(32);
    for (k, (x, y)) in corners.into_iter().enumerate() { w.set(l + k as u32 * 8, x); w.set(l + k as u32 * 8 + 4, y); }
    draw::flat_quad(w, l, colour);
    draw::quad_outline(w, l, 0);
    w.pop(32);
}
/// (0x80023bd8)
pub fn diamond(w: &mut impl Host, x: i32, y: i32, colour: u32) { outlined(w, [(x, y - 4), (x + 4, y), (x, y + 4), (x - 4, y)], colour) }
/// (0x80023c40)
pub fn square(w: &mut impl Host, x: i32, y: i32, colour: u32) {
    let r = w.push(8);
    for (a, v) in [(0, x - 2), (2, y - 2), (4, 5), (6, 5)] { w.w16(r + a, v as u16); }
    draw::rect(w, colour, r);
    draw::outline(w, 0, r);
    w.pop(8);
}
/// (0x80023c8c)
pub fn triangle(w: &mut impl Host, x: i32, y: i32, colour: u32) { outlined(w, [(x, y - 2), (x + 4, y + 2), (x - 4, y + 2), (x - 4, y + 2)], colour) }
/// Draw a mark. (0x80023cf4)
pub fn shape_at(w: &mut impl Host, x: i32, y: i32, shape: u32, colour: u32) {
    let k = colour & 0xff;
    let (f, k): (fn(&mut _, i32, i32, u32), u32) = match shape as i8 {
        0 => (diamond, 0),
        1 => (triangle, k + 4),
        2 => (square, k + 1),
        4 if k == 0 => (diamond, 0),
        4 if k < 7 => (square, k),
        _ => return,
    };
    let c = w.r32(0x8001_0588 + k * 4);
    f(w, x, y, c);
}
/// (0x80023e10)
pub fn copy_text(w: &mut impl Host, k: i32, out: u32) {
    w.w32(archive::READ_BUFFER, 0x8008_3450);
    let s = text(w, k);
    if s == 0 { w.w8(out, 0); } else { strings::copy(w, out, s); }
    end_text(w);
    w.w32(archive::READ_BUFFER, 0);
}
