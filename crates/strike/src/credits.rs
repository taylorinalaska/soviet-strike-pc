//! The credits page: names from a text file, cut into screens.
use crate::{draw::*, host::Host, menu::*, pages::*, recording, strings};

const FILE: u32 = 0x800a_415c;
const LARGE_STEP: u32 = 0x800a_4f14;
const STEP: u32 = 0x800a_4f18;
/// Counts how often the music has to be started again.
const ENDED: u32 = 0x800a_4f24;
const SCREENS: u32 = 0x800a_4f34;
const USED: u32 = 0x800a_4f38;
const SCREEN: u32 = 0x800a_4f3c;
/// 16 bytes each: title's line number, first group, number of groups, height.
const SCREEN_LIST: u32 = 0x800a_5974;
/// 12 bytes each: title's line number (ffff for none), first line, number of lines.
const GROUP_LIST: u32 = 0x800a_5df4;
const START_MUSIC: u32 = 0x8009_e800;
const STOP_MUSIC: u32 = 0x8009_e76c;
const NONE: u32 = 0xffff;

/// Divide the file into screens. (0x8009eb0c in the menus)
pub fn lay_out(w: &mut impl Host) {
    let f = w.r32(FILE);
    if f == 0 { return; }
    for a in [SCREENS, USED, SCREEN] { w.w32(a, 0); }
    for a in (0..0x7f8).step_by(4) { w.w32(GROUP_LIST + a, 0); }
    for a in (0..0x480).step_by(4) { w.w32(SCREEN_LIST + a, 0); }
    let (mut new, mut screen, mut group, mut heading, mut title) = (false, 0, 0, 0, 0);
    let mut k = 0;
    while (k as i32) < w.i32(f + 12) {
        let s = file_entry(w, f, k);
        let step = w.i32(STEP);
        match credit_kind(w, s) {
            1 => { new = true; screen = new_credit_group(w, k); title = NONE; heading = k; }
            0 => {
                if 0x8b < w.i32(screen + 12) + step * 3 { screen = new_credit_group(w, heading); }
                group = add_credit(w, k, k + 1, screen);
                new = false;
                title = k;
            }
            _ => {
                let room = if w.r32(SCREENS) == 4 { 0xa0 } else { 0x8c };
                if room <= w.i32(screen + 12) + step { screen = new_credit_group(w, heading); group = add_credit(w, title, k, screen); }
                if new { group = add_credit(w, title, k, screen); }
                w.add(group + 8, 1);
                new = false;
                w.add(screen + 12, step);
            }
        }
        k += 1;
    }
}
/// (0x8009ed2c in the menus)
pub fn draw_screen(w: &mut impl Host, k: u32) {
    let (f, a) = (w.r32(FILE), SCREEN_LIST + k * 16);
    let r = w.push(8);
    /// Up to two lines of text; how many it took.
    fn title(w: &mut impl Host, r: u32, s: u32, y: i32, step: i32) -> i32 {
        w.w16(r, 0x1e); w.w16(r + 2, y as u16); w.w16(r + 4, 0x104); w.w16(r + 6, (step + (step >> 1)) as u16);
        let rest = strings::boxed(w, s, r, 1, 0);
        if rest == 0 { return 1; }
        w.w16(r + 2, (y + step) as u16);
        strings::boxed(w, rest, r, 1, 0);
        2
    }
    strings::font(w, LARGE_FONT);
    text_colour(w, PLAIN);
    let n = w.i16(a);
    let s = file_entry(w, f, n as u32);
    let high = w.i32(LARGE_STEP);
    let mut y = 0x3b;
    if title(w, r, s, y, high) == 2 { y += high; }
    y += 1 + high;
    strings::font(w, FONT);
    let step = w.i32(STEP);
    let mut g = 0;
    while (g as i32) < w.i32(a + 8) {
        let e = w.r32(a + 4) + g * 12;
        let n = w.r32(e);
        if n != NONE {
            let s = file_entry(w, f, n);
            if g != 0 { y += 5; }
            let c = if credit_kind(w, s) == 0 { PLAIN } else { CHOSEN };
            text_colour(w, c);
            y += title(w, r, s, y, step) * step;
        }
        text_colour(w, CHOSEN);
        let mut line = 0;
        while (line as i32) < w.i32(e + 8) {
            let n = w.r32(e + 4) + line;
            let s = file_entry(w, f, n);
            if k == w.r32(SCREENS).wrapping_sub(1) { text_centred(w, s, 0xa0, y); } else { text_at(w, s, 0x1e, y); }
            line += 1;
            y += step;
        }
        g += 1;
    }
    w.pop(8);
}
/// (0x8009f04c in the menus)
pub fn draw_credits(w: &mut impl Host) {
    if w.r32(FILE) == 0 {
        strings::font(w, FONT);
        text_colour(w, CHOSEN);
        text_centred(w, 0x8009_829c, 0xa0, 0x78);
        return;
    }
    let k = w.r32(SCREEN);
    draw_screen(w, k);
    let now = w.r32(CLOCK);
    if w.r32(IDLE_SINCE).wrapping_add(300) < now {
        if (k as i32) < w.i32(SCREENS) - 1 { w.w32(SCREEN, k + 1); w.w32(IDLE_SINCE, now); } else { set_state(w, PICK_MENU as u32); }
    }
    recording::step_music(w);
    if w.r32(ENDED) != 0 { w.call(STOP_MUSIC, &[]); w.call(START_MUSIC, &[]); }
}
/// (0x8009f144 in the menus)
pub fn open_credits(w: &mut impl Host) {
    w.call(SOUND, &[3, 0x19, 0, 0]);
    w.call(START_MUSIC, &[]);
    let f = w.r32(FILE);
    if f == 0 { return; }
    let s = w.push(16);
    for (font, step) in [(LARGE_FONT, LARGE_STEP), (FONT, STEP)] {
        strings::font(w, font);
        strings::measure(w, 0x8009_82bc, s, s + 4, s + 8, s + 12);
        let v = w.r32(s + 12);
        w.w32(step, v);
    }
    w.pop(16);
    lay_out(w);
    let step = w.r32(STEP);
    for k in 0..8 {
        let line = file_entry(w, f, k);
        let t = 0x800a_5590 + k * 0x7c;
        if k < 4 { new_typed(w, t, line, 0x28, k * step + 0x4d, 0, 2); }
        else { new_typed(w, t, if k & 1 != 0 { 0x8009_82c0 } else { 0x8009_82d8 }, 0x118, (k - 4) * step + 0x4d, 2, 2); }
    }
}
/// (0x8009f330 in the menus)
pub fn credits_event(w: &mut impl Host, event: u32) -> bool {
    let k = w.i32(SCREEN);
    match w.u8(event) {
        0x2a => if k >= 1 { w.set(SCREEN, k - 1); },
        0x29 | YES => if k < w.i32(SCREENS) - 1 { w.set(SCREEN, k + 1); },
        _ => return false,
    }
    true
}
/// (0x8009e944 in the menus)
pub fn close_credits(w: &mut impl Host) { w.call(STOP_MUSIC, &[]); let v = setting(w, 5); w.call(SOUND, &[3, 0x19, v as u32, 0]); }
/// (0x8009e528 in the menus)
pub fn reset_story(w: &mut impl Host) {
    for k in 0..2 {
        let v = w.r32(0x800a_5158 + k * 4); w.w16(WINDOWS + k * WINDOW + 2, v as u16);
        let v = w.r32(0x800a_5164 + k * 4); w.w16(WINDOWS + k * WINDOW + 4, v as u16);
        let v = w.r32(0x800a_4aec + k * 4); w.w32(CLIP + k * 4, v);
    }
    w.w32(0x800a_4184, 1);
    for a in [0x800a_4ee8, 0x800a_4eec, PLAYING] { w.w32(a, 0); }
    let k = w.u8(0x800a_4188);
    w.call(SOUND, &[0xf, 0x14, 0, 0x15, k, 0]);
}
