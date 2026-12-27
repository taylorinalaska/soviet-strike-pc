//! Load and save pages. All eight games are kept in one file on the memory card; the file's layout is in docs/FORMATS.md.
use crate::{draw::*, host::Host, menu::*, pages::letter_number, strings};

/// Points to the pages' memory: five flags (see below), name being typed (+6), slot (+1c), what is shown (+20),
/// card state last seen (+24), place in the name (+28), letter (+2c), the file (+30), the card program's memory (+7b0).
const PAGE: u32 = 0x800a_65ec;
/// Flags: 0 none, 1 there, 2 being looked at.
const CARD: u32 = 0;
const HAS_GAMES: u32 = 1;
const FORMATTED: u32 = 2;
const FULL: u32 = 4;
const ROOM: u32 = 5;
const NAME: u32 = 6;
const SLOT: u32 = 0x1c;
const SHOW: u32 = 0x20;
const SEEN: u32 = 0x24;
const PLACE: u32 = 0x28;
const LETTER: u32 = 0x2c;
const FILE: u32 = 0x30;
const HEADER: u32 = 0x200;
const SLOTS: u32 = FILE + HEADER;
const SLOT_SIZE: u32 = 0x90;
const FILE_SIZE: u32 = 0x700;
const FILE_NAME: u32 = 0x8009_82f4;
/// A state no card has, so the next look starts afresh.
const LOOK_AGAIN: u32 = -42i32 as u32;
const LETTERS: u32 = 0x800a_49f8;
/// The file's header with its icon.
const ICON: u32 = 0x800a_4f40;
/// The player's own control layout.
const OWN_CONTROLS: u32 = 0x800a_4360;
const BLINK_SLOT: u32 = 0x800a_5144;
const IDLE: u32 = 0x8007_e1b0;
/// Which of four hidden films the save page may start.
const HIDDEN: u32 = 0x800a_41a0;
const FORMAT_TEXT: u32 = 0x8001_fea4;
const CIRCLE: u32 = 0x1e;

// What to show: the page's title, then one bit for each message.
const LOADING: u32 = 0x8000_0000;
const SAVING: u32 = 0x4000_0000;
const FORMATTING: u32 = 0x2000_0000;
const LIST: u32 = 0xe;
const TYPING_NAME: u32 = 0x1_0000;
/// Texts and rows for each bit, in the order they are drawn.
const MESSAGES: [(u32, &[(u32, i32)]); 18] = [
    (0x20_0000, &[(0x128, 0x59), (0x129, 0x66), (0x6b, 0x80)]),
    (0x10_0000, &[(0x5a, 0x59)]),
    (0x8_0000, &[(0x58, 0x66), (0x59, 0x73)]),
    (0x10, &[(0x5b, 0x59)]),
    (0x40_0000, &[(0x12a, 0x59)]),
    (0x20, &[(0x5c, 0x59)]),
    (0x40, &[(0x5d, 0x59), (0x5e, 0x66), (0x5f, 0x73), (0x60, 0x80)]),
    (0x80, &[(0x61, 0x59), (0x62, 0x66), (0x63, 0x73)]),
    (0x100, &[(0x64, 0x59), (0x65, 0x66)]),
    (0x200, &[(0x66, 0x8d), (0x67, 0x9a)]),
    (0x400, &[(0x68, 0x59)]),
    (0x1000, &[(0x69, 0x59), (0x6a, 0x66), (0x6b, 0x80)]),
    (0x2000, &[(0x69, 0x59), (0x6c, 0x66), (0x6b, 0x80)]),
    (0x4_0000, &[(0x69, 0x59), (0x6d, 0x66), (0x6b, 0x80)]),
    (0x4000, &[(0x6e, 0x59), (0x6b, 0x73)]),
    (0x800, &[(0x6f, 0x59), (0x6b, 0x73)]),
    (0x80_0000, &[(0x12b, 0x59), (0x6b, 0x73)]),
    (0x8000, &[(0x70, 0x59), (0x71, 0x66), (0x72, 0x73), (0x73, 0x8d), (0x59, 0x9a)]),
];

/// Where the games are kept (card.rs), called by address so that it can be compared with the original's memory card.
mod card {
    use super::Host;
    pub const NONE: i32 = -3;
    pub const LOOKING: i32 = -2;
    pub const NOT_FORMATTED: i32 = -1;
    pub fn open(w: &mut impl Host, memory: u32) { w.call(0x800a_3140, &[0, memory]); }
    pub fn size(w: &mut impl Host) -> u32 { w.call(0x800a_3138, &[]) }
    pub fn close(w: &mut impl Host) { w.call(0x800a_3128, &[]); }
    pub fn start(w: &mut impl Host) { w.call(0x800a_31f8, &[]); }
    pub fn stop(w: &mut impl Host) { w.call(0x800a_32b4, &[]); }
    pub fn state(w: &mut impl Host) -> i32 { w.call(0x800a_32dc, &[0]) as i32 }
    /// True if it could not be started.
    pub fn format(w: &mut impl Host) -> bool { w.call(0x800a_3644, &[]) != 0 }
    pub fn find(w: &mut impl Host, name: u32) -> bool { w.call(0x800a_3760, &[name]) != 0 }
    pub fn has_room(w: &mut impl Host, bytes: u32) -> bool { w.call(0x800a_3938, &[bytes]) != 0 }
    pub fn read(w: &mut impl Host, name: u32, to: u32, bytes: u32) { w.call(0x800a_380c, &[name, to, bytes]); }
    pub fn write(w: &mut impl Host, name: u32, from: u32, bytes: u32) { w.call(0x800a_3d2c, &[name, from, bytes, 0]); }
    pub fn busy(w: &mut impl Host) -> bool { w.call(0x800a_1d8c, &[]) != 0 }
    pub fn failed(w: &mut impl Host) -> bool { w.call(0x800a_1e00, &[]) != 0 }
}

fn copy(w: &mut impl Host, to: u32, from: u32, bytes: u32) { for k in 0..bytes { let c = w.r8(from + k); w.w8(to + k, c); } }
fn field(w: &mut impl Host, o: u32) -> u32 { let p = w.r32(PAGE); w.r32(p + o) }
fn set_field(w: &mut impl Host, o: u32, v: u32) { let p = w.r32(PAGE); w.w32(p + o, v); }
fn slot(w: &mut impl Host, k: u32) -> u32 { w.r32(PAGE).wrapping_add(SLOTS).wrapping_add(k.wrapping_mul(SLOT_SIZE)) }
fn slot_name(w: &mut impl Host) -> u32 { let k = field(w, SLOT); slot(w, k) + 4 }
fn letter(w: &mut impl Host) -> u32 { let k = field(w, LETTER); w.r32(LETTERS + k * 4) }

/// The two check sums of a slot. (0x8009f3c4)
pub fn sums(w: &mut impl Host, k: u32, sum: u32, mix: u32) {
    let p = slot(w, k);
    let (mut a, mut b) = (0u32, 0u32);
    for i in 0..0x88 { let c = w.u8(p + i); a = a.wrapping_add(c + i + k); b = ((c ^ b) << 1).wrapping_add(k); }
    w.w32(sum, a);
    w.w32(mix, b);
}
/// (0x8009f434)
pub fn set_sums(w: &mut impl Host) { for k in 0..8 { let p = slot(w, k); sums(w, k, p + 0x88, p + 0x8c); } }
/// Whether a slot is sound; if not it can be emptied. (0x8009f490)
pub fn check_sums(w: &mut impl Host, k: u32, empty: u32) -> bool {
    let s = w.push(8);
    sums(w, k, s, s + 4);
    let (a, b) = (w.r32(s), w.r32(s + 4));
    w.pop(8);
    let p = slot(w, k);
    if w.r32(p + 0x88) == a && w.r32(p + 0x8c) == b { return true; }
    if empty != 0 { for i in 0..0x88 { w.w8(p + i, 0); } }
    false
}
/// (0x8009f53c)
pub fn open_saves(w: &mut impl Host) {
    let p = w.call(0x8001_f210, &[0x7b4, 1]);
    w.w32(PAGE, p);
    for k in (0..0x7b4).step_by(4) { w.w32(p + k, 0); }
    w.w32(p + SEEN, 3);
    copy(w, p + FILE, ICON, HEADER);
    let n = card::size(w);
    let m = w.call(0x8001_f210, &[n, 1]);
    w.w32(p + 0x7b0, m);
    card::open(w, m);
}
/// (0x8009f5f0)
pub fn close_saves(w: &mut impl Host) {
    card::close(w);
    for o in [0x7b0, !0] { let p = w.r32(PAGE); let p = if o == !0 { p } else { w.r32(p + o) }; w.call(0x8001_f334, &[p]); }
}
/// Draw the page's own picture; it waits for its turn itself. (0x8009f638)
pub fn draw_saves(w: &mut impl Host) {
    let p = w.r32(PAGE);
    let what = w.r32(p + SHOW);
    let (k, l) = (w.r32(p + SLOT), w.r32(p + LETTER));
    if w.u8(0x800a_514a) == k && w.u8(0x800a_514b) == l {
        let n = w.r8(0x800a_5148);
        w.w8(0x800a_5148, n.wrapping_sub(1));
        if n == 0 { w.w8(0x800a_5148, 8); let v = w.r32(BLINK_SLOT); w.w32(BLINK_SLOT, v ^ 1); }
    } else {
        w.w8(0x800a_5148, 8);
        w.w32(BLINK_SLOT, 1);
        w.w8(0x800a_514a, k as u8);
        w.w8(0x800a_514b, l as u8);
    }
    let n = w.r8(0x800a_5149);
    w.w8(0x800a_5149, n.wrapping_sub(1));
    if n == 0 { w.w8(0x800a_5149, 15); let v = w.r32(BLINK); w.w32(BLINK, (v == 0) as u32); }
    let before = w.r32(0x800a_5140);
    while w.call(VSYNC, &[!0]).wrapping_sub(before) < 5 {}
    let now = w.call(VSYNC, &[!0]);
    w.w32(0x800a_5140, now);
    sync(w);
    if w.r32(0x800a_43b8) == 0 { begin(w); } else { w.w32(0x800a_43b8, 0); w.w32(0x800a_43bc, 0); }
    w.w32(FILM_READY, 1);
    step_clips(w);
    draw_back(w, 0);
    let s = w.push(0x60);
    for (k, v) in [0x1b, 200, 0x10a, 13].into_iter().enumerate() { w.w16(s + 2 * k as u32, v); }
    blend_rect(w, 0, s);
    draw_clips(w);
    draw_badge(w);
    draw_menus(w);
    let title = if what & LOADING != 0 { 0x55 } else if what & SAVING != 0 { 0x56 } else if what & FORMATTING != 0 { 0x57 } else { 0 };
    if title != 0 { strings::font(w, LARGE_FONT); text_colour(w, CHOSEN); strings::at(w, title, 0x34, 0x42); }
    for (bit, lines) in MESSAGES {
        if what & bit == 0 { continue; }
        strings::font(w, FONT);
        text_colour(w, PLAIN);
        for &(k, y) in lines { strings::at(w, k, 0x34, y); }
    }
    if what & 8 != 0 { draw_slots(w, s, what & TYPING_NAME != 0); }
    w.pop(0x60);
    flush(w);
    sync(w);
    show(w);
}
/// The eight names, each on its line. `s` is work space.
fn draw_slots(w: &mut impl Host, s: u32, typing: bool) {
    let (line, one, ends) = (s, s + 0x40, s + 0x48);
    strings::font(w, FONT);
    w.w8(one + 1, 0);
    let p = w.r32(PAGE);
    for k in 0..8 {
        let mine = k == w.r32(p + SLOT);
        for i in 0..0x40 { w.w8(line + i, 0); }
        let own = typing && mine;
        let name = if own { p + NAME } else { slot(w, k) + 4 };
        w.call(FORMAT_TEXT, &[line, 0x8009_82ec, k + 1, name]);
        // The number and bracket come before the name.
        let place = if own { w.r32(p + PLACE) + 2 } else { 0xffff };
        let (mut x, y) = (0x34, 0x59 + k as i32 * 13);
        for i in 0..0x13 {
            let c = w.r8(line + i);
            w.w8(one, c);
            text_colour(w, CHOSEN);
            if i == place {
                let l = letter(w);
                copy_text(w, one, l);
                w.w8(one + 1, 0);
                if w.r32(BLINK_SLOT) != 0 { text_colour(w, PLAIN); }
            }
            text_at(w, one, x, y);
            x += width(w, 0x8009_8174);
        }
        let colour = if w.r32(BLINK_SLOT) != 0 && mine { 0xf4_bb6d } else { 0x27_cbf4 };
        for (o, v) in [(0, 0x34), (4, y + 12), (8, 0xce), (12, y + 12)] { w.set(ends + o, v); }
        crate::draw::line(w, ends, ends + 8, colour);
    }
}
/// Draw with other messages; the ones before. (0x800a0240)
pub fn show_saves(w: &mut impl Host, what: u32) -> u32 {
    let before = field(w, SHOW);
    set_field(w, SHOW, what);
    draw_saves(w);
    before
}
fn event(w: &mut impl Host) -> u32 { let e = w.push(8); next_event(w, e); let k = w.u8(e); w.pop(8); k }
/// Is a name being written now?
pub fn naming(w: &mut impl Host) -> bool { let p = w.r32(PAGE); p != 0 && w.r32(p + SHOW) & (SAVING | TYPING_NAME) == SAVING | TYPING_NAME }
/// Put this letter in the name; the full stop also wipes the one before.
pub fn type_letter(w: &mut impl Host, n: u32) {
    let p = w.r32(PAGE);
    w.w32(p + LETTER, n);
    let at = w.r32(p + PLACE);
    if n == 26 && at > 0 { w.w8(p + NAME + at - 1, b'.'); }
}
/// The mouse at this height: None if no list is shown to choose from, else whether it is on a line of it, which is chosen then.
pub fn point(w: &mut impl Host, y: i32, named_only: bool) -> Option<bool> {
    let p = w.r32(PAGE);
    if p == 0 || w.r32(p + SHOW) & !(LOADING | SAVING) != LIST { return None; }
    let k = (y - 0x57).div_euclid(13);
    if !(0..8).contains(&k) { return Some(false); }
    let s = slot(w, k as u32) + 4;
    if named_only && text_length(w, s) == 0 { return Some(false); }
    if w.r32(p + SLOT) != k as u32 { blip(w, 1); set_slot(w, k as u32); }
    Some(true)
}
/// Show a message until it is confirmed. (0x800a0278)
pub fn tell(w: &mut impl Host, what: u32) {
    loop { show_saves(w, what); if event(w) == YES { break; } }
    blip(w, 0);
}
/// Offer to format the card. False if there is no card or the player does not want to. (0x800a02d8)
pub fn offer_format(w: &mut impl Host) -> bool {
    look(w);
    loop {
        if look(w) == 0 { return false; }
        show_saves(w, FORMATTING | 0x8_0000);
        match event(w) { CIRCLE => break, YES if w.modern() => break, BACK => { blip(w, 7); return false; } _ => {} }
    }
    blip(w, 0);
    let mut started = !card::format(w);
    for _ in 0..5 {
        if started { break; }
        w.call(VSYNC, &[0]);
        if card::state(w) != card::NOT_FORMATTED { break; }
        started = !card::format(w);
    }
    while started {
        show_saves(w, FORMATTING | 0x10_0000);
        match card::state(w) { card::NONE => break, -6 | -5 | card::NOT_FORMATTED => {} _ => return true }
    }
    tell(w, FORMATTING | 0x4_0000);
    true
}
/// See what is on the card, and read the file when it changed. Gives the card flag. (0x800a0418)
pub fn look(w: &mut impl Host) -> u32 {
    fn flags(w: &mut impl Host, f: [u8; 6]) { let p = w.r32(PAGE); for (k, v) in f.into_iter().enumerate() { w.w8(p + k as u32, v); } }
    let p = w.r32(PAGE);
    loop {
        let state = card::state(w);
        if state == w.i32(p + SEEN) { break; }
        match state {
            card::LOOKING | -4 | -5 | -6 => flags(w, [2, 0, 0, 0, 0, 0]),
            card::NOT_FORMATTED => {
                flags(w, [1, 0, 0, 0, 0, 0]);
                w.set(p + SEEN, state);
                if offer_format(w) { w.w32(p + SEEN, LOOK_AGAIN); }
                continue;
            }
            ..=-1 => flags(w, [0; 6]),
            _ => {
                flags(w, [1, 0, 1, 0, 0, 0]);
                if !card::find(w, FILE_NAME) { let o = if card::has_room(w, FILE_SIZE) { ROOM } else { FULL }; w.w8(p + o, 1); }
                // It was being read the last time, so it is here now.
                else if w.i32(p + SEEN) == -4 { flags(w, [1, 1, 1, 1, 0, 1]); }
                else { w.w8(p + CARD, 2); read_file(w); }
            }
        }
        w.set(p + SEEN, state);
        break;
    }
    w.u8(p + CARD)
}
/// (0x800a06a4)
pub fn set_slot(w: &mut impl Host, k: u32) { set_field(w, SLOT, k); }
/// Move by `d` among `n` slots, round the ends. (0x800a06b4)
pub fn step_slot(w: &mut impl Host, d: i32, n: i32) {
    let mut v = (field(w, SLOT) as i32).wrapping_add(d);
    while v < 0 { v = v.wrapping_add(n); }
    set_field(w, SLOT, (v % n) as u32);
}
/// Move to the next slot with a name. (0x800a0720)
pub fn next_slot(w: &mut impl Host, d: i32, n: i32) {
    for _ in 0..9 {
        step_slot(w, d, n);
        let s = slot_name(w);
        if (1..0x12).contains(&text_length(w, s)) { return; }
    }
}
/// (0x800a07e0)
pub fn read_file(w: &mut impl Host) -> u32 {
    let p = w.r32(PAGE);
    card::read(w, FILE_NAME, p + FILE, FILE_SIZE);
    let v = w.i32(HIDDEN).wrapping_add(1);
    w.set(HIDDEN, v % 4);
    1
}
fn begin_page(w: &mut impl Host) {
    let k = w.r32(0x8007_e6e0);
    let v = w.r32(0x8007_e704 + k * 4);
    w.w32(0x8007_e58c, v);
    w.w32(0x8007_e6f8, 0);
}
fn check_all(w: &mut impl Host) -> bool { let mut good = true; for k in 0..8 { good &= check_sums(w, k, 1); } good }
/// The load page, from start to finish. (0x800a0844)
pub fn load_page(w: &mut impl Host) {
    begin_page(w);
    card::start(w);
    let p = w.r32(PAGE);
    let mut checked = false;
    let mut what = LOADING | 1;
    'page: loop {
        show_saves(w, what);
        loop {
            if look(w) == 0 { checked = false; }
            let e = event(w);
            if e == BACK { break 'page; }
            if w.r8(p + HAS_GAMES) == 0 { break; }
            if !checked {
                if !check_all(w) { tell(w, LOADING | 0x20_0000); }
                set_slot(w, 7);
                next_slot(w, 1, 8);
                checked = true;
            }
            show_saves(w, LOADING | LIST);
            match e {
                NEXT_LETTER => { blip(w, 1); next_slot(w, -1, 8); }
                LAST_LETTER => { blip(w, 1); next_slot(w, 1, 8); }
                YES => {
                    blip(w, 0);
                    let s = slot_name(w);
                    if text_length(w, s) > 0 {
                        let g = w.r32(GAME);
                        copy(w, g, s + 0x14, 0x18);
                        copy(w, OWN_CONTROLS, s + 0x2c, 0x58);
                        tell(w, LOADING | 0x4000);
                        break 'page;
                    }
                }
                _ => {}
            }
        }
        what = LOADING | 1 | match (w.r8(p + CARD), w.r8(p + FORMATTED)) { (0, _) => 0x20, (2, _) => 0x10, (_, 0) => 0x40, _ => 0x80 };
    }
    set_state(w, PICK_MENU as u32);
    blip(w, 0);
    card::stop(w);
    w.w32(IDLE, !0);
    let now = w.r32(CLOCK);
    w.w32(IDLE_SINCE, now);
}
/// Write the file, with three tries. False if none worked. (0x800a0b78)
pub fn write_file(w: &mut impl Host, what: u32) -> u32 {
    let mut tries = 3;
    show_saves(w, what);
    set_sums(w);
    let p = w.r32(PAGE);
    card::write(w, FILE_NAME, p + FILE, FILE_SIZE);
    loop {
        if card::busy(w) { show_saves(w, what); continue; }
        if !card::failed(w) { break; }
        if look(w) == 0 { tries = 0; break; }
        tries -= 1;
        card::write(w, FILE_NAME, p + FILE, FILE_SIZE);
        if tries == 0 { break; }
    }
    tell(w, SAVING | if tries == 0 { 0x1000 } else if what & 0x40_0000 != 0 { 0x80_0000 } else { 0x800 });
    set_field(w, SEEN, LOOK_AGAIN);
    tries
}
/// Whether to replace a saved game. (0x800a0c88)
pub fn may_replace(w: &mut impl Host) -> bool {
    loop {
        if look(w) == 0 { return false; }
        show_saves(w, SAVING | 0x8000);
        match event(w) { YES => { blip(w, 0); return true; } BACK => { blip(w, 7); return false; } _ => {} }
    }
}
/// Type a name and save. 0: not saved, 1: the player went back, 2: saved. (0x800a0d14)
pub fn save_game(w: &mut impl Host) -> u32 {
    let p = w.r32(PAGE);
    copy(w, p + NAME, 0x8009_830c, 18);
    w.w32(p + PLACE, 0);
    w.w32(p + LETTER, 0);
    let s = slot_name(w);
    if text_length(w, s) >= 1 && !may_replace(w) { return 0; }
    fn put(w: &mut impl Host, p: u32) -> u32 { let (l, at) = (letter(w), w.r32(p + PLACE)); let c = w.r8(l); w.w8(p + NAME + at, c); at }
    fn go(w: &mut impl Host, p: u32, at: u32) { w.w32(p + PLACE, at); let c = w.u8(p + NAME + at); let k = letter_number(w, c); w.w32(p + LETTER, k); }
    loop {
        show_saves(w, SAVING | TYPING_NAME | LIST);
        if look(w) == 0 { return 0; }
        let k = w.i32(p + LETTER);
        match event(w) {
            NEXT_LETTER => { blip(w, 6); w.set(p + LETTER, if k < 0x1a { k + 1 } else { 0 }); }
            LAST_LETTER => { blip(w, 6); w.set(p + LETTER, if k < 1 { 0x1a } else { k - 1 }); }
            LEFT => { blip(w, 6); if w.i32(p + PLACE) > 0 { let at = put(w, p); go(w, p, at - 1); } }
            RIGHT => {
                blip(w, 6);
                if w.i32(p + PLACE) < 0x10 {
                    let at = put(w, p) + 1;
                    if w.r8(p + NAME + at) == 0 { w.w8(p + NAME + at, b'A'); w.w8(p + NAME + at + 1, 0); }
                    go(w, p, at);
                }
            }
            BACK => { blip(w, 7); return 1; }
            YES => break,
            _ => {}
        }
    }
    blip(w, 0);
    put(w, p);
    let s = slot_name(w);
    copy_text(w, s, p + NAME);
    let g = w.r32(GAME);
    copy(w, s + 0x14, g, 0x18);
    copy(w, s + 0x2c, OWN_CONTROLS, 0x58);
    copy(w, p + FILE, ICON, HEADER);
    if write_file(w, SAVING | 0x400) != 0 { 2 } else { 0 }
}
/// The save page, from start to finish. Pressing Start again and again here finds a hidden film. (0x800a11e0)
pub fn save_page(w: &mut impl Host) {
    let (mut checked, mut starts, mut turns) = (false, 0, 0);
    begin_page(w);
    w.w32(IDLE, !0);
    card::start(w);
    show_saves(w, SAVING | 1);
    set_slot(w, 0);
    let p = w.r32(PAGE);
    loop {
        look(w);
        let e = event(w);
        match e { BACK => break, START => starts += 1, 0 => {} _ => starts = 0 }
        if w.r8(p + HAS_GAMES) != 0 {
            if !checked { checked = true; if !check_all(w) { tell(w, SAVING | 0x20_0000); } }
            show_saves(w, SAVING | LIST);
            match e {
                NEXT_LETTER => { blip(w, 1); step_slot(w, -1, 8); }
                LAST_LETTER => { blip(w, 1); step_slot(w, 1, 8); }
                YES => { blip(w, 0); if save_game(w) == 2 { break; } }
                _ => {}
            }
            starts = 0;
        } else {
            let k = match (w.r8(p + CARD), w.r8(p + FORMATTED), w.r8(p + FULL)) { (0, ..) => 0x20, (2, ..) => 0x10, (_, 0, _) => 0x40, (_, _, 0) => 0x280, _ => 0x100 };
            show_saves(w, SAVING | 1 | k);
            if k == 0x280 && e == YES {
                blip(w, 0);
                for k in (0..FILE_SIZE).step_by(4) { w.w32(p + FILE + k, 0); }
                copy(w, p + FILE, ICON, HEADER);
                write_file(w, SAVING | 0x40_0000);
            }
        }
        turns += 1;
    }
    set_state(w, PICK_MENU as u32);
    let k = w.i32(HIDDEN);
    if starts > 5 && k >= 0 && turns < 0x69 && setting(w, 4) == 1 {
        w.call(FORMAT_TEXT, &[0x800a_5184, 0x8009_8320, (k + 0x1fe) as u32]);
        w.w32(IDLE, 0x24);
        w.w32(0x800a_419c, 1);
    }
    blip(w, 0);
    card::stop(w);
    let now = w.r32(CLOCK);
    w.w32(IDLE_SINCE, now);
}
