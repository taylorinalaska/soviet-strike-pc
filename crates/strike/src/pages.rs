//! The front end's pages: passwords, weapons, controls, volume, and the story files.
use crate::{pilot, wording, draw::*, host::Host, list, math, menu::{self, *}, panel, strings};

fn copy(w: &mut impl Host, to: u32, from: u32, n: u32) { for k in 0..n { let v = w.r8(from + k); w.w8(to + k, v); } }
fn editing(w: &mut impl Host, p: u32) -> bool { w.r32(p + 20) == 1 }
fn set_editing(w: &mut impl Host, p: u32, v: bool) { w.w32(p + 20, v as u32); }
fn labels(w: &mut impl Host, table: u32, k: u32) -> u32 { w.r32(table.wrapping_add(k.wrapping_mul(4))) }
/// One step along `n` things, going round.
fn turn(w: &mut impl Host, a: u32, n: i32, forward: bool) {
    let v = w.i32(a);
    w.set(a, if forward { if v >= n - 1 { 0 } else { v + 1 } } else if v < 1 { n - 1 } else { v - 1 });
}

// Passwords. The table has 52 bytes each: ten letters, then what it gives as (kind, value) ended by kind 3.
const PASSWORDS: u32 = 0x800a_44b0;
const PASSWORD: u32 = 0x800a_5410;
const PLACE: u32 = 0x800a_4a6c;
const LETTER: u32 = 0x800a_4a70;
const ACCEPTED: u32 = 0x800a_4a74;
const LETTERS: u32 = 0x800a_49f8;
const PASSWORD_BOX: u32 = 0x800a_4a64;
const BOX_COLOUR: u32 = 0x12_d731;

/// Read a hidden password. (0x8009bce4)
pub fn reveal(w: &mut impl Host, from: u32, to: u32) { for k in 0..10 { let c = w.r8(from + k); w.w8(to + k, (c ^ 0xc).wrapping_sub(0x3c)); } w.w8(to + 10, 0); }
/// Try a password on a copy of the settings; true if it is one. (0x8009bd18)
pub fn try_password(w: &mut impl Host, word: u32, from: u32, to: u32) -> bool {
    let s = w.push(16);
    let mut found = None;
    let mut k = 0;
    while w.r8(PASSWORDS + k * 52) != 0 {
        reveal(w, PASSWORDS + k * 52, s);
        if (0..).map(|i| (Host::r8(w, s + i), Host::r8(w, word + i))).find(|(a, b)| a != b || *a == 0).is_some_and(|(a, b)| a == b) { found = Some(k); break; }
        k += 1;
    }
    w.pop(16);
    let Some(k) = found else { return false };
    list::copy(w, from, to, 6);
    let mut p = PASSWORDS + k * 52 + 12;
    loop {
        let (kind, v) = (w.r32(p), w.r32(p + 4));
        match kind { 3 => break, 1 => w.bits(to + 12, 0, v), 0 => w.w8(to, v as u8), 2 => w.w8(to + 1, v as u8), _ => {} }
        p += 8;
    }
    // The first five are for the missions, the others are cheats.
    if k > 4 { for s in [4, 5, 9] { blip(w, s); } }
    true
}
/// The hidden password of a mission. (0x8009bf04)
pub fn mission_password(w: &mut impl Host, to: u32, game: u32) { let k = w.u8(game + 1); if k < 5 { copy_text(w, to, PASSWORDS + k * 52); } }
/// Put this letter at the mark; it is written when the mark moves. The last of them, the full stop, also wipes the letter before.
pub fn type_letter(w: &mut impl Host, n: u32) {
    w.w32(LETTER, n);
    let at = w.r32(PLACE);
    if at == 9 { let s = labels(w, LETTERS, n); let c = w.r8(s); w.w8(PASSWORD + 9, c); }
    if n == 26 && at > 0 { w.w8(PASSWORD + at - 1, b'.'); }
}
/// (0x8009bf54)
pub fn letter_number(w: &mut impl Host, c: u32) -> u32 {
    let c = c as u8;
    (0..27).find(|k| { let s = w.r32(LETTERS + k * 4); w.r8(s) == c && (c == 0 || w.r8(s + 1) == 0) }).unwrap_or(0)
}
/// (0x8009bfc8)
pub fn open_view(w: &mut impl Host) { let g = w.r32(GAME); mission_password(w, PASSWORD, g); reveal(w, PASSWORD, PASSWORD); }
fn letter(w: &mut impl Host, c: u8, k: u32) { let s = w.push(8); w.w8(s, c); w.w8(s + 1, 0); text_centred(w, s, 0x3a + k as i32 * 15, 100); w.pop(8); }
fn mission_line(w: &mut impl Host) {
    strings::at(w, 0x8e, 0x34, 0x7a);
    let s = strings::by_number(w, 0x8e);
    let x = width(w, s) + 0x46;
    let k = setting(w, 1) as u32;
    let s = labels(w, 0x800a_4a78, k);
    strings::at(w, s, x, 0x7a);
}
/// Show the password of this mission. (0x8009c00c)
pub fn draw_view(w: &mut impl Host) {
    strings::font(w, FONT);
    text_colour(w, PLAIN);
    strings::at(w, 0x8d, 0x34, 0x52);
    let n = text_length(w, PASSWORD);
    text_colour(w, CHOSEN);
    for k in 0..n { let c = w.r8(PASSWORD + k); letter(w, c, k); }
    text_colour(w, PLAIN);
    mission_line(w);
    outline(w, BOX_COLOUR, PASSWORD_BOX);
}
/// (0x8009c12c)
pub fn draw_enter(w: &mut impl Host) {
    const SEEN: u32 = 0x800a_4a90;
    strings::font(w, FONT);
    let place = w.r32(PLACE);
    if w.r32(0x800a_4a8c) != 0 { w.w32(0x800a_4a8c, 0); w.w32(SEEN, place); }
    if w.r32(SEEN) != place { blink_now(w); w.w32(SEEN, place); }
    let p = page(w);
    text_colour(w, PLAIN);
    strings::at(w, 0x8f, 0x34, 0x52);
    if editing(w, p) {
        for k in 0..text_length(w, PASSWORD) {
            let (c, colour) = if k == w.r32(PLACE) {
                let n = w.r32(LETTER);
                let s = labels(w, LETTERS, n);
                (w.r8(s), if w.r32(BLINK) != 0 { CHOSEN } else { PLAIN })
            } else { (w.r8(PASSWORD + k), PLAIN) };
            text_colour(w, colour);
            letter(w, c, k);
        }
    } else if w.r32(ACCEPTED) != 0 {
        for k in 0..text_length(w, PASSWORD) {
            let c = w.r8(PASSWORD + k);
            text_colour(w, PLAIN);
            letter(w, c, k);
            mission_line(w);
        }
    }
    outline(w, BOX_COLOUR, PASSWORD_BOX);
}
/// (0x8009c3a4)
pub fn enter_event(w: &mut impl Host, event: u32) -> bool {
    let p = page(w);
    let on = editing(w, p);
    fn put(w: &mut impl Host) { let (at, n) = (w.r32(PLACE), w.r32(LETTER)); let s = labels(w, LETTERS, n); let c = w.r8(s); w.w8(PASSWORD.wrapping_add(at), c); }
    match w.u8(event) {
        k @ (LEFT | RIGHT) => {
            if !on { return false; }
            let at = w.i32(PLACE);
            if if k == LEFT { at > 0 } else { at < 9 } {
                blip(w, 6);
                put(w);
                let at = w.add(PLACE, if k == LEFT { -1 } else { 1 });
                let c = w.u8(PASSWORD + at as u32);
                let n = letter_number(w, c);
                w.w32(LETTER, n);
            }
            true
        }
        YES if w.r32(p + 20) != 0 => {
            put(w);
            let s = w.push(24);
            let g = w.r32(GAME);
            if try_password(w, PASSWORD, g, s) {
                blip(w, 0);
                let g = w.r32(GAME);
                list::copy(w, s, g, 6);
                set_editing(w, p, false);
                w.w32(ACCEPTED, 1);
            } else {
                blip(w, 7);
                w.w32(PLACE, 0);
                w.w32(LETTER, 0);
                set_editing(w, p, true);
                w.w32(ACCEPTED, 0);
            }
            w.pop(24);
            true
        }
        YES => { copy(w, PASSWORD, 0x8009_81d0, 11); w.w32(LETTER, 0); w.w32(PLACE, 0); set_editing(w, p, true); true }
        BACK => { w.w32(PLACE, 0); set_editing(w, p, false); set_state(w, PICK_MENU as u32); true }
        k @ (NEXT_LETTER | LAST_LETTER) => { if !on { return false; } blip(w, 6); turn(w, LETTER, 27, k == NEXT_LETTER); true }
        _ => false,
    }
}
/// (0x8009c738)
pub fn open_enter(w: &mut impl Host) { copy(w, PASSWORD, 0x8009_8204, 11); w.w32(PLACE, 0); w.w32(ACCEPTED, 0); }
/// (0x8009c79c)
pub fn close_enter(w: &mut impl Host) { if w.r32(ACCEPTED) == 0 { blip(w, 7); } w.w32(ACCEPTED, 0); }

// Weapons: a package and what the wingtips carry.
const PACKAGE: u32 = 0x800a_4adc;
const WINGTIPS: u32 = 0x800a_4ae0;
const ROW: u32 = 0x800a_4ae4;
const LOAD: u32 = 0x800a_4ae8;
const CLIPS_BEFORE: u32 = 0x800a_4aec;
const PACKAGE_NAMES: u32 = 0x800a_4aa4;
const WINGTIP_NAMES: u32 = 0x800a_4a94;
fn set_load(w: &mut impl Host, v: u32) { w.w32(PACKAGE, v >> 2 & 3); w.w32(LOAD, v); w.w32(WINGTIPS, v & 3); }
fn show_package(w: &mut impl Host) { let v = w.i32(PACKAGE); show_clip(w, 0, if v < 4 { v + 1 } else { 4 } as u32); }
fn show_wingtips(w: &mut impl Host) { let v = w.i32(WINGTIPS); show_clip(w, 1, if v < 3 { v + 5 } else { 1 } as u32); }
/// (0x8009c7dc)
pub fn open_weapons(w: &mut impl Host) {
    let v = setting(w, 2) as u32;
    set_load(w, v);
    w.w16(HELICOPTER, v as u16);
    let f = w.r32(WEAPON_PICTURES);
    load_picture(w, f, HELICOPTER);
    for k in 0..2 { let c = w.r32(CLIP + k * 4); w.w32(CLIPS_BEFORE + k * 4, c); }
    show_package(w);
    show_wingtips(w);
    w.w32(FILM_READY, 1);
    step_clips(w);
    w.w32(FILM_READY, 1);
}
/// (0x8009c8c4)
pub fn close_weapons(w: &mut impl Host) { for k in 0..2 { let c = w.r32(CLIPS_BEFORE + k * 4); show_clip(w, k, c); } let v = w.r32(LOAD); set_setting(w, 2, v); }
/// (0x8009ca5c)
pub fn draw_weapons(w: &mut impl Host) {
    const CURSOR: u32 = 0x800a_4b00;
    const PICTURE_BOX: u32 = 0x800a_4af8;
    let p = page(w);
    strings::font(w, FONT);
    let on = editing(w, p);
    let row = w.r32(ROW);
    let colour = |k: u32| if on && row == k { CHOSEN } else { PLAIN };
    text_colour(w, colour(0));
    let s = w.r32(0x800a_4ad4);
    strings::at(w, s, 0x2e, 0x3f);
    let (package, tips) = (w.r32(PACKAGE), w.r32(WINGTIPS));
    let names = [labels(w, PACKAGE_NAMES, package), labels(w, WINGTIP_NAMES, tips)];
    strings::at(w, names[0], 0x9d, 0x3f);
    text_colour(w, colour(1));
    strings::at(w, names[1], 0x9d, 0x4b);
    let s = w.r32(0x800a_4ad8);
    strings::at(w, s, 0x2e, 0x4b);
    text_colour(w, CHOSEN);
    let load = package << 2 | tips;
    w.w32(LOAD, load);
    // The pictures are not in the order of the packages.
    let shown = if load & 4 != 0 { load ^ 8 } else { load };
    let s = labels(w, 0x800a_4ac4, package);
    panel::named_text(w, s, 0x7f, 0xae);
    let s = labels(w, 0x800a_4ab4, tips);
    panel::named_text(w, s, 0x7f, 0xba);
    w.w16(CURSOR, 0x2c);
    w.w16(CURSOR + 2, if row == 0 { 0x40 } else { 0x4c });
    let s = strings::by_number(w, names[(row != 0) as usize]);
    let wide = width(w, s) + 0x72;
    w.w16(CURSOR + 4, wide as u16);
    w.w16(CURSOR + 6, 12);
    if on { outline(w, 0x50_ff50, CURSOR); }
    w.w16(PICTURE_BOX, 0x2e);
    w.w16(PICTURE_BOX + 2, 0x5e);
    rect(w, 0, PICTURE_BOX);
    let r = w.push(8);
    for (o, v) in [(0, shown as u16), (14, 0x74), (16, 0x4d), (2, 0x2e), (4, 0x5e)] { w.w16(HELICOPTER + o, v); }
    let size = w.r32(PICTURE_BOX + 4);
    w.w16(r, 0x2e + 3);
    w.w16(r + 2, 0x5e + 3);
    w.w32(r + 4, size);
    blend_rect(w, 0, r);
    w.pop(8);
    let f = w.r32(WEAPON_PICTURES);
    load_picture(w, f, HELICOPTER);
    picture_stretched(w, HELICOPTER);
}
/// (0x8009cd68)
pub fn weapons_event(w: &mut impl Host, event: u32) -> bool {
    let p = page(w);
    let on = editing(w, p);
    match w.u8(event) {
        k @ (LEFT | RIGHT) => {
            if !on { return false; }
            blip(w, 0);
            if w.r32(ROW) == 0 { turn(w, PACKAGE, 4, k == RIGHT); show_package(w); } else { turn(w, WINGTIPS, 4, k == RIGHT); show_wingtips(w); }
            true
        }
        UP | DOWN => { blip(w, 0); if !on { return false; } let v = w.r32(ROW); w.w32(ROW, (v == 0) as u32); true }
        YES => {
            if on { set_editing(w, p, false); blip(w, 0); } else if w.r32(p + 20) == 0 { set_editing(w, p, true); let v = w.r32(LOAD); w.w32(BEFORE, v); }
            true
        }
        BACK => {
            if on { let v = w.r32(BEFORE); set_editing(w, p, false); set_load(w, v); } else if w.r32(p + 20) != 0 { return false; }
            set_state(w, PICK_MENU as u32);
            true
        }
        _ => false,
    }
}

// Controls: four layouts.
const LAYOUT: u32 = 0x800a_4b08;
/// (0x8009d05c)
pub fn draw_controls(w: &mut impl Host) {
    const LINES: u32 = 0x800a_4b6c;
    let own = w.key_name(wording::CROSS).is_some();
    let r = w.push(8);
    for (k, o) in [2, 4, 14, 16].into_iter().enumerate() { let v = w.r16(CONTROLLER + o); w.w16(r + k as u32 * 2, v); }
    if !own { rect(w, 0, r); picture(w, CONTROLLER); }
    for (k, v) in [0x68, 0x44, 0x72, 0x11].into_iter().enumerate() { w.w16(r + k as u32 * 2, v); }
    outline(w, 0x16_8191, r);
    w.pop(8);
    let mut p = LINES + 2;
    for _ in 0..if own { 0 } else { w.u16(LINES) } {
        let n = w.u16(p);
        p += 2;
        for _ in 1..n {
            let [x, y, x2, y2] = [0, 2, 4, 6].map(|o| w.u16(p + o) as i32);
            draw_line(w, x, y, x2, y2, GREEN);
            p += 4;
        }
        p += 4;
    }
    if w.modern() { strings::font(w, FONT); return pilot::controls_page(w); }
    strings::font(w, LARGE_FONT);
    text_colour(w, CHOSEN);
    let layout = w.r32(LAYOUT);
    let title = match layout { 1 => 0x3d, 2 => 0x3e, 3 => 0x3f, 4 => 0x41, _ => 0x3c };
    panel::named_text(w, title, 0xa0, 0x43);
    strings::font(w, FONT);
    if own { return wording::controls(w, layout); }
    if layout == 4 { return; }
    let (up, down) = if matches!(layout, 2 | 3) { (0x45, 0x46) } else { (0x47, 0x48) };
    let fire = if matches!(layout, 1 | 3) { [0x4b, 0x44, 0x4a, 0x49] } else { [0x49, 0x4b, 0x44, 0x4a] };
    for (k, s) in [up, 0x4d, 0x50, 0x4f, 0x4e, down, 0x4c].into_iter().chain(fire).enumerate() {
        let a = 0x800a_4b0c + k as u32 * 8;
        let (x, y) = (w.i32(a), w.i32(a + 4));
        strings::at(w, s, x, y);
    }
}
/// (0x8009d5e8)
pub fn controls_event(w: &mut impl Host, event: u32) -> bool {
    // There are no layouts to choose from; the keys are chosen in the PC's own menu.
    if w.modern() { return w.u8(event) == YES; }
    let p = page(w);
    let on = editing(w, p);
    match w.u8(event) {
        k @ (LEFT | RIGHT) => { if on { blip(w, 0); turn(w, LAYOUT, 4, k == RIGHT); } on }
        UP | DOWN => on,
        YES => {
            if on { set_editing(w, p, false); blip(w, 0); } else if w.r32(p + 20) == 0 { set_editing(w, p, true); let v = w.r32(LAYOUT); w.w32(BEFORE, v); }
            true
        }
        BACK => {
            if !on { return false; }
            set_editing(w, p, false);
            let v = w.r32(BEFORE);
            w.w32(LAYOUT, v);
            set_state(w, PICK_MENU as u32);
            set_editing(w, p, false);
            true
        }
        _ => false,
    }
}
/// (0x8009d794)
pub fn open_controls(w: &mut impl Host) { let v = setting(w, 3); w.set(LAYOUT, v); let f = w.r32(PICTURES); load_picture(w, f, CONTROLLER); }
/// (0x8009d7d8)
pub fn close_controls(w: &mut impl Host) { let v = w.r32(LAYOUT); set_setting(w, 3, v); }

// Volume: ten steps each for music and sounds.
const LEVELS: u32 = 0x800a_4c5c;
const VOLUME_ROW: u32 = 0x800a_4c64;
/// Volume of one step, 16.16. (0x8009d918)
pub fn volume_step(_: &mut impl Host, which: u32) -> i32 { math::div(if which == 0 { 0x7f_0000 } else { 0x5f_0000 }, 0xa_0000) }
/// (0x8009d7f0)
pub fn volume(w: &mut impl Host, which: u32) -> i32 {
    let step = volume_step(w, which) as i64;
    let level = w.i32(LEVELS + (which != 0) as u32 * 4) << 16;
    (((level as i64 * step) >> 16) as i32).wrapping_add(0x1000).wrapping_shr(16).min(0x7f)
}
/// (0x8009d89c)
pub fn volume_level(w: &mut impl Host, which: u32) -> i32 {
    let step = volume_step(w, which);
    let v = setting(w, if which == 0 { 4 } else { 5 });
    ((math::div(v << 16, step) + 0x1000) >> 16).min(10)
}
/// (0x8009d948)
pub fn draw_level(w: &mut impl Host, level: i32, y: i32) {
    for k in 0..10 {
        let high = w.i32(0x800a_4c68 + k as u32 * 4);
        for x in 0..3 { let x = 0xaf + k * 8 + x; draw_line(w, x, y, x, y - high, if k < level { 0x91_8116 } else { 0x16_9191 }); }
    }
}
/// (0x8009da74)
pub fn draw_volume(w: &mut impl Host) {
    const CURSOR: u32 = 0x800a_4c90;
    let p = page(w);
    strings::font(w, FONT);
    text_colour(w, PLAIN);
    strings::at(w, 1, 0x34, 0x4f);
    for (k, s, y) in [(0u32, 2, 0x60), (1, 3, 0x7b)] {
        w.w16(CURSOR + 2, y);
        if k == 1 { text_colour(w, PLAIN); }
        if editing(w, p) && w.r32(VOLUME_ROW) == k { text_colour(w, CHOSEN); outline(w, BOX_COLOUR, CURSOR); }
        strings::at(w, s, 0x39, y as i32 + 5);
        let (level, low) = (w.i32(LEVELS + k * 4), w.i16(CURSOR + 2) + w.i16(CURSOR + 6) - 5);
        draw_level(w, level, low);
    }
}
fn use_volume(w: &mut impl Host, which: u32) { let v = volume(w, which); w.call(SOUND, &[2 + which, 0x19, v as u32, 0]); }
/// Set the volume of the music or the sounds to a level, 0 to 10.
pub fn set_level(w: &mut impl Host, which: u32, level: i32) { w.set(LEVELS + which * 4, level.clamp(0, 10)); use_volume(w, which); blip(w, 9); }
/// (0x8009dbcc)
pub fn volume_event(w: &mut impl Host, event: u32) -> bool {
    let p = page(w);
    let on = editing(w, p);
    match w.u8(event) {
        k @ (LEFT | RIGHT) => {
            if !on { return false; }
            let which = (w.r32(VOLUME_ROW) != 0) as u32;
            let v = w.i32(LEVELS + which * 4);
            if if k == LEFT { v < 1 } else { v > 9 } { blip(w, 8); } else {
                w.set(LEVELS + which * 4, if k == LEFT { v - 1 } else { v + 1 });
                use_volume(w, which);
                blip(w, 9);
            }
            true
        }
        UP | DOWN => { if !on { return false; } let v = w.r32(VOLUME_ROW); w.w32(VOLUME_ROW, (v == 0) as u32); blip(w, 1); use_volume(w, 0); true }
        YES => {
            if on { set_editing(w, p, false); blip(w, 0); } else if w.r32(p + 20) == 0 {
                set_editing(w, p, true);
                let v = w.r32(LEVELS) << 16 | w.r32(LEVELS + 4);
                w.w32(BEFORE, v);
                w.w32(VOLUME_ROW, 0);
            }
            true
        }
        BACK => {
            if !on { return false; }
            let v = w.i32(BEFORE);
            set_editing(w, p, false);
            w.set(LEVELS, v >> 16);
            w.set(LEVELS + 4, v & 0xffff);
            set_state(w, PICK_MENU as u32);
            true
        }
        _ => false,
    }
}
/// (0x8009df30)
pub fn open_volume(w: &mut impl Host) { for k in 0..2 { let v = volume_level(w, k); w.set(LEVELS + k * 4, v); } }
/// (0x8009df68)
pub fn close_volume(w: &mut impl Host) {
    for k in 0..2 { let v = volume(w, k); set_setting(w, 4 + k, v as u32); }
    w.call(SOUND, &[2, 0x19, 0x7f, 0]);
    let v = setting(w, 5);
    w.call(SOUND, &[3, 0x19, v as u32, 0]);
}

// Story files: a list of recordings with a title of three lines, shown left and right in turn.
const STORY: u32 = 0x800a_4ee8;
const ITEM: u32 = 0x800a_4eec;
const SIDE: u32 = 0x800a_4ef0;
const TITLES: [u32; 3] = [0x800a_541c, 0x800a_5498, 0x800a_5514];
fn title(w: &mut impl Host) {
    let side = w.r32(SIDE);
    for (k, t) in TITLES.into_iter().enumerate() {
        let (item, k) = (w.r32(ITEM), k as u32);
        let (s, x, y) = (w.r32(item + k * 4), labels(w, 0x800a_4f04, side), labels(w, 0x800a_4f0c, side));
        new_typed_by_number(w, t, s, x, y.wrapping_add(k * 12), (side != 0) as u32 * 2, 0);
    }
}
/// (0x8009dfd8)
pub fn next_item(w: &mut impl Host) {
    let s = w.r32(STORY);
    if s == 0 || w.i32(s) - 1 <= w.i32(s + 4) { w.w32(STORY, 0); w.w32(ITEM, 0); set_state(w, PICK_MENU as u32); return; }
    let k = w.r32(s + 4) + 1;
    let item = s + 8 + k * 28;
    w.w32(ITEM, item);
    w.w32(s + 4, k);
    play(w, item + 12);
    let side = w.r32(SIDE) ^ 1;
    w.w32(SIDE, side);
    for k in 0..2 {
        let (x, y) = (labels(w, 0x800a_4ef4, side), labels(w, 0x800a_4efc, side));
        w.w16(WINDOWS + k * WINDOW + 2, x as u16);
        w.w16(WINDOWS + k * WINDOW + 4, y as u16);
        let c = list::random(w) & 15;
        show_clip(w, k, c);
    }
    title(w);
}
/// Play a file, as a film or as sound by its name. (0x8009e1dc)
pub fn play(w: &mut impl Host, name: u32) {
    let end = name + text_length(w, name) - 3;
    if [0x8009_8270, 0x8009_8274, 0x8009_8278, 0x8009_827c].into_iter().any(|s| same_text(w, end, s)) {
        w.call(CLOSE_FILM, &[]);
        w.call(PLAY_FILM, &[name, 0x168, 12, 1, 1, 0x100, 0x3fc]);
        load_pictures(w);
        w.call(OPEN_FILM, &[]);
    } else {
        w.call(0x8005_6884, &[name, 0x8007_e1cc]);
        w.w32(PLAYING, 1);
    }
}
/// (0x8009e2f4)
pub fn open_story(w: &mut impl Host) {
    w.call(SOUND, &[0x10, 0]);
    for _ in 0..3 { w.call(VSYNC, &[0]); }
    w.w32(SIDE, 0);
    w.w32(0x800a_4184, 0);
    for k in 0..2 {
        let p = WINDOWS + k * WINDOW;
        let (x, y, clip) = (w.i16(p + 2), w.i16(p + 4), w.r32(CLIP + k * 4));
        w.set(0x800a_5158 + k * 4, x);
        w.set(0x800a_5164 + k * 4, y);
        let (x, y) = (w.r32(0x800a_4ef4), w.r32(0x800a_4efc));
        w.w16(p + 2, x as u16);
        w.w16(p + 4, y as u16);
        w.w32(CLIPS_BEFORE + k * 4, clip);
    }
    let m = menu::menu(w);
    let s = 0x800a_4c04u32.wrapping_add(w.r32(m + 4).wrapping_mul(0x94));
    w.w32(STORY, s);
    w.w32(s + 4, 0);
    w.w32(ITEM, s + 8);
    play(w, s + 20);
    let e = w.push(8);
    while next_event(w, e) {}
    w.pop(8);
    w.w32(0x800a_44ac, 0);
    pressed(w);
    title(w);
}
/// (0x8009e5f8)
pub fn draw_story(w: &mut impl Host) {
    if w.r32(STORY) == 0 || w.r32(ITEM) == 0 || w.r32(PLAYING) == 0 { return; }
    w.w32(0x8007_e1b0, !0);
    let now = w.r32(CLOCK);
    w.w32(IDLE_SINCE, now);
    strings::font(w, FONT);
    text_colour(w, CHOSEN);
    draw_typed_lines(w, &TITLES);
}

// Credits.
/// How a line of the credits is written: 0 a heading, ending in a colon; 1 all in one kind of letter; 2 neither. (0x8009e980)
pub fn credit_kind(w: &mut impl Host, s: u32) -> u32 {
    let n = text_length(w, s);
    if n == 0 { return 2; }
    if w.r8(s + n - 1) == b':' { return 0; }
    let mut kind = |k: u32| { let c = w.u8(s + k); w.r8(0x8007_dd05 + c) };
    if kind(0) & 1 == 0 { return 2; }
    if (1..n).any(|k| { let v = kind(k); v & 3 != 0 && v & 1 == 0 }) { 2 } else { 1 }
}
/// Add a group of lines to a screen: its title's line number and its first line. Gives the group. (0x8009ea50)
pub fn add_credit(w: &mut impl Host, title: u32, first: u32, screen: u32) -> u32 {
    let e = 0x800a_5df4 + w.r32(0x800a_4f38) * 12;
    w.w32(e, title);
    w.w32(e + 4, first);
    w.add(0x800a_4f38, 1);
    let step = w.i32(0x800a_4f18);
    w.add(screen + 12, step.wrapping_add(5));
    w.add(screen + 8, 1);
    e
}
/// Begin a screen of credits with this title. (0x8009eaac)
pub fn new_credit_group(w: &mut impl Host, title: u32) -> u32 {
    let g = 0x800a_5974 + w.r32(0x800a_4f34) * 16;
    w.w32(g, title);
    w.add(0x800a_4f34, 1);
    let high = w.i32(0x800a_4f14).wrapping_add(1);
    w.set(g + 12, high);
    let first = 0x800a_5df4 + w.r32(0x800a_4f38) * 12;
    w.w32(g + 4, first);
    g
}
