//! The front end: three menus along the top, the page each choice opens, and text that types itself out.
//!
//! These functions belong to the front end's own program, which shares its addresses with the mission program.
use crate::{mouse, draw::*, host::Host, list, pad, panel, strings};

/// What is happening: 2 picking a menu, 4 picking a choice, 5 to 8 leaving, 10 on a page.
pub const STATE: u32 = 0x800a_5150;
pub const PICK_MENU: i32 = 2;
pub const PICK_CHOICE: i32 = 4;
pub const ON_PAGE: i32 = 10;
/// The player's settings and progress: attempts, mission, weapons, control layout, music and sound volume, how the last mission ended (+8), flags (+12).
pub const GAME: u32 = 0x800a_514c;
/// Menu picked, 0 to 2. Each has a count, the current choice and the pages.
pub const MENU: u32 = 0x800a_4168;
pub const MENUS: u32 = 0x800a_3e84;
/// Pages: number, draw, handle an event, open, close, and whether it is being changed.
pub const PAGES: u32 = 0x800a_3ed8;
pub const NAMES: u32 = 0x800a_3ff8;
pub const CHOICES: u32 = 0x800a_3fbc;
pub const LEFTS: u32 = 0x800a_3fb0;
pub const FONT: u32 = 0x800a_413c;
pub const LARGE_FONT: u32 = 0x800a_4148;
pub const BLINK: u32 = 0x800a_4170;
pub const BLINK_COUNT: u32 = 0x800a_4174;
pub const BLINK_EVERY: u32 = 0x800a_5154;
pub const LEAVING: u32 = 0x800a_44a4;
/// A recording is playing.
pub const PLAYING: u32 = 0x800a_3e10;
/// Moving pictures: 2 when loaded; the clip each window shows, its place in the data, frames shown and length.
pub const FILM: u32 = 0x800a_4198;
pub const FILM_READY: u32 = 0x800a_44a8;
pub const CLIP: u32 = 0x800a_418c;
pub const CLIPS: u32 = 0x800a_41a4;
pub const CLIP_AT: u32 = 0x800a_41e4;
pub const CLIP_SHOWN: u32 = 0x800a_41f0;
pub const CLIP_LENGTH: u32 = 0x800a_41f8;
pub const FILM_DATA: u32 = 0x800a_5180;
pub const WINDOWS: u32 = 0x800a_4028;
pub const WINDOW: u32 = 18;
/// Pictures shown on pages.
pub const PICTURES: u32 = 0x800a_4154;
pub const WEAPON_PICTURES: u32 = 0x800a_4158;
pub const CONTROLLER: u32 = 0x800a_4016;
pub const HELICOPTER: u32 = 0x800a_4060;
pub const PIXELS: u32 = 0x800a_4160;
pub const CODES: u32 = 0x800a_4164;
/// Value to return to if a change is given up.
pub const BEFORE: u32 = 0x800a_417c;
pub const CLOCK: u32 = 0x8007_e78c;
pub const IDLE_SINCE: u32 = 0x800a_4180;
pub const SOUND: u32 = 0x8002_4dcc;
pub const PLAY_FILM: u32 = 0x8005_40b4;
pub const CLOSE_FILM: u32 = 0x8009_8a18;
pub const OPEN_FILM: u32 = 0x8009_8b1c;
pub const VSYNC: u32 = 0x8005_c430;
pub const DRAW_SYNC: u32 = 0x8005_d5ec;
pub const GREEN: u32 = 0x10_ff47;
pub const FRAME: u32 = 0x91_8116;
pub const PLAIN: u32 = 5;
pub const CHOSEN: u32 = 4;

/// Buttons as the menus hear them.
pub const LEFT: u32 = 0x20;
pub const RIGHT: u32 = 0x21;
pub const UP: u32 = 0x22;
pub const DOWN: u32 = 0x23;
pub const YES: u32 = 0x24;
pub const BACK: u32 = 0x25;
pub const START: u32 = 0x26;
pub const START_TOO: u32 = 0x2b;
pub const NEXT_LETTER: u32 = 0x27;
pub const LAST_LETTER: u32 = 0x28;

pub fn blip(w: &mut impl Host, k: u32) { w.call(SOUND, &[0x14, 8, k, 0]); }
pub fn setting(w: &mut impl Host, o: u32) -> i32 { let g = w.r32(GAME); w.i8(g + o) }
pub fn set_setting(w: &mut impl Host, o: u32, v: u32) { let g = w.r32(GAME); w.w8(g + o, v as u8); }
/// Copy text with its end mark.
pub fn copy_text(w: &mut impl Host, to: u32, from: u32) { let mut k = 0; loop { let c = w.r8(from + k); w.w8(to + k, c); if c == 0 { return; } k += 1; } }
pub fn text_length(w: &mut impl Host, s: u32) -> u32 { let mut n = 0; while w.r8(s + n) != 0 { n += 1; } n }
pub fn same_text(w: &mut impl Host, a: u32, b: u32) -> bool { let mut k = 0; loop { let c = w.r8(a + k); if c != w.r8(b + k) { return false; } if c == 0 { return true; } k += 1; } }
pub fn draw_line(w: &mut impl Host, x: i32, y: i32, x2: i32, y2: i32, colour: u32) {
    let p = w.push(16);
    for (k, v) in [x, y, x2, y2].into_iter().enumerate() { w.set(p + k as u32 * 4, v); }
    line(w, p, p + 8, colour);
    w.pop(16);
}

// Text that types itself out. A record: letters shown, 80 bytes of text, x (+0x58), y, phase, letters to type, wait,
// letters to erase, length, how to write it (+0x74), what happens after typing.
pub const TYPING: u32 = 1;
/// (0x800983bc)
pub fn new_typed(w: &mut impl Host, t: u32, s: u32, x: u32, y: u32, side: u32, after: u32) {
    w.w32(t, 0);
    copy_text(w, t + 4, s);
    w.w32(t + 0x58, x);
    w.w32(t + 0x5c, y);
    w.w32(t + 0x60, TYPING);
    let n = text_length(w, s);
    w.w32(t + 0x70, n);
    w.w32(t + 0x74, match side { 1 => 0x8005_06a8, 2 => 0x8005_0638, _ => 0x8005_1768 });
    w.w32(t + 0x78, after);
    match after {
        1 => { w.w32(t + 0x64, n + 1); w.w32(t + 0x68, 5); w.w32(t + 0x6c, n + 1); }
        2 => { w.w32(t + 0x64, n + 1); w.w32(t + 0x6c, n + 1); }
        _ => { w.w32(t + 0x68, 0); w.w32(t + 0x6c, 0); w.w32(t + 0x64, n + 4); }
    }
}
/// The same with a text by number. (0x800984e4)
pub fn new_typed_by_number(w: &mut impl Host, t: u32, k: u32, x: u32, y: u32, side: u32, after: u32) { let s = strings::by_number(w, k); new_typed(w, t, s, x, y, side, after); }
/// (0x8009855c)
pub fn typed_phase(w: &mut impl Host, t: u32) -> u32 { w.r32(t + 0x60) }
/// (0x80098568)
pub fn step_typed(w: &mut impl Host, t: u32) {
    let (shown, phase, after) = (w.i32(t), w.r32(t + 0x60), w.r32(t + 0x78));
    let (typed, wait, erased) = (w.i32(t + 0x64), w.i32(t + 0x68), w.i32(t + 0x6c));
    let next = match phase {
        1 if typed < shown => 2,
        2 if after == 1 && typed + wait < shown => 3,
        3 if typed + wait + erased <= shown => 0,
        _ => phase,
    };
    if next != phase { w.w32(t + 0x60, next); }
    if after != 2 || next != 2 { w.set(t, shown.wrapping_add(1)); }
}
/// Show it with one more letter, or one less. (0x80098650)
pub fn draw_typed(w: &mut impl Host, t: u32) {
    let phase = typed_phase(w, t);
    if phase == TYPING {
        // The letter after the last one shown waits beside the text while its place holds the end mark.
        let n = w.r32(t);
        let c = w.r8(t + 0x54);
        if n != 0 { w.w8(t.wrapping_add(n) + 4, c); }
        let next = w.r8(t.wrapping_add(n) + 5);
        w.w8(t + 0x54, next);
        w.w8(t.wrapping_add(n) + 5, 0);
        if w.r32(0x800a_4184) != 0 && c.is_ascii_alphanumeric() { blip(w, 6); }
    } else if phase == 3 {
        let gone = w.r32(t).wrapping_sub(w.r32(t + 0x64)).wrapping_sub(w.r32(t + 0x68));
        let left = w.r32(t + 0x70).wrapping_sub(gone);
        w.w8(t.wrapping_add(left) + 4, 0);
    }
    let (f, x, y) = (w.r32(t + 0x74), w.r32(t + 0x58), w.r32(t + 0x5c));
    w.call(f, &[t + 4, x, y]);
    step_typed(w, t);
}
/// Lines that type out one after another. Gives the phase of the last.
pub fn draw_typed_lines(w: &mut impl Host, lines: &[u32]) -> u32 {
    let mut phase = 0;
    for t in lines { if phase != TYPING { draw_typed(w, *t); } phase = typed_phase(w, *t); }
    phase
}

pub fn clip_length(w: &mut impl Host, k: u32) -> u16 { let d = w.r32(FILM_DATA); let n = w.r32(d); w.r32(d.wrapping_add(k.wrapping_add(n).wrapping_add(1).wrapping_mul(4))) as u16 }
/// Show a clip in a window. (0x8009875c)
pub fn show_clip(w: &mut impl Host, window: u32, k: u32) {
    if w.r32(FILM) & 2 == 0 || w.r32(CLIP + window * 4) == k { return; }
    w.w32(CLIP + window * 4, k);
    let at = w.r32(CLIPS + k * 4);
    w.w16(CLIP_SHOWN + window * 2, 0);
    w.w32(CLIP_AT + window * 4, at);
    let n = clip_length(w, k);
    w.w16(CLIP_LENGTH + window * 2, n);
}
/// Next frame of the clips. The random ones, from 8 up, change when they end. (0x800987f0)
pub fn step_clips(w: &mut impl Host) {
    if w.r32(FILM) & 2 == 0 || w.r32(FILM_READY) == 0 { return; }
    for k in 0..3u32 {
        let (at, x, y) = (w.r32(CLIP_AT + (k + 1) % 3 * 4), w.i16(WINDOWS + k * WINDOW + 6), w.i16(WINDOWS + k * WINDOW + 8));
        w.call(0x8005_24b0, &[at, x as u32, y as u32]);
        let shown = w.r16(CLIP_SHOWN + k * 2).wrapping_add(1);
        w.w16(CLIP_SHOWN + k * 2, shown);
        if shown < w.r16(CLIP_LENGTH + k * 2) {
            let p = w.r32(CLIP_AT + k * 4);
            let size = w.r32(p + 4).swap_bytes();
            w.w32(CLIP_AT + k * 4, p.wrapping_add(size));
            continue;
        }
        if w.i32(CLIP + k * 4) > 7 {
            let r = list::random(w) & 7;
            let mut clip = r + 8;
            // Not the one the other window shows.
            if w.r32(CLIP.wrapping_add(1u32.wrapping_sub(k).wrapping_mul(4))) == clip { clip = (r + 1) % 8 + 8; }
            w.w32(CLIP + k * 4, clip);
        }
        let clip = w.r32(CLIP + k * 4);
        let n = clip_length(w, clip);
        w.w16(CLIP_LENGTH + k * 2, n);
        w.w16(CLIP_SHOWN + k * 2, 0);
        let at = w.r32(CLIPS + clip * 4);
        w.w32(CLIP_AT + k * 4, at);
    }
}
/// (0x80098e70)
pub fn file_entry(w: &mut impl Host, file: u32, k: u32) -> u32 { strings::entry(w, file, k as i16 as u32) }
/// Decode a picture into its place in video memory. (0x80098ec0)
pub fn load_picture(w: &mut impl Host, file: u32, s: u32) {
    let alone = w.r32(PIXELS) == 0 && w.r32(CODES) == 0;
    if alone { work_space(w); }
    w.call(0x8003_977c, &[]);
    let (cols, rows) = (w.u16(s + 10) >> 4 & 0xff, w.i16(s + 12));
    w.call(0x8003_96c0, &[cols, rows as u32]);
    let k = w.i16(s) as u32;
    let data = file_entry(w, file, k);
    let (x, y, codes, pixels) = (w.i16(s + 6), w.i16(s + 8), w.r32(CODES), w.r32(PIXELS));
    w.call(0x8003_9a5c, &[data, x as u32, y as u32, pixels, codes, codes + 0x2000, 0x1a00]);
    w.call(DRAW_SYNC, &[0]);
    w.call(0x8003_97fc, &[]);
    if alone { free_work_space(w); }
}
pub fn work_space(w: &mut impl Host) { for (a, n) in [(PIXELS, 0x8000), (CODES, 0x4000)] { let p = w.call(0x8001_f210, &[n, 1]); w.w32(a, p); } }
pub fn free_work_space(w: &mut impl Host) { for a in [CODES, PIXELS] { let p = w.r32(a); w.call(0x8001_f334, &[p]); w.w32(a, 0); } }
/// Load the background and the picture of the controller. (0x8009b77c)
pub fn load_pictures(w: &mut impl Host) {
    work_space(w);
    for s in [0x800a_4004, CONTROLLER] { let f = w.r32(PICTURES); load_picture(w, f, s); }
    free_work_space(w);
}

/// (0x80099094)
pub fn menu(w: &mut impl Host) -> u32 { MENUS.wrapping_add(w.r32(MENU).wrapping_mul(0x1c)) }
/// (0x800990bc)
pub fn choice(w: &mut impl Host) -> u32 { let m = menu(w); m.wrapping_add(w.r32(m + 4).wrapping_mul(4)) + 8 }
/// The page of the current choice. (0x800990ec)
pub fn page(w: &mut impl Host) -> u32 {
    let k = { let c = choice(w); w.r32(c) };
    (0..9).map(|i| PAGES + i * 24).find(|p| w.r32(*p) == k).unwrap_or(0)
}
pub fn editing(w: &mut impl Host, page: u32) -> u32 { w.r32(page + 20) }
/// The line of help along the bottom. (0x80099168)
pub fn draw_help(w: &mut impl Host) {
    let p = page(w);
    strings::font(w, FONT);
    let (state, blink) = (w.i32(STATE), w.r32(BLINK) != 0);
    let kind = w.r32(p);
    let k = match (editing(w, p), state) {
        (1, ON_PAGE) => if !matches!(kind, 1 | 2 | 3 | 5) { 1 } else if blink { 3 } else { 2 },
        (0, PICK_CHOICE) => if blink { 3 } else { 0 },
        (0, PICK_MENU | ON_PAGE) => {
            let mission = setting(w, 1);
            if blink && mission < 5 { (mission + 4) as u32 } else if state == ON_PAGE { 3 } else { 0 }
        }
        _ => return,
    };
    help(w, kind, state, k);
}
pub fn help(w: &mut impl Host, kind: u32, state: i32, k: u32) {
    let s = w.r32(0x8009_802c + k * 4);
    strings::by_number(w, s);
    let r = w.push(8);
    for (o, v) in [(0, 0x1b), (2, 200), (4, 0x10a), (6, 13)] { w.w16(r + o, v); }
    blend_rect(w, 0, r);
    w.pop(8);
    if !matches!(kind, 7 | 8) || state != ON_PAGE { text_colour(w, PLAIN); panel::named_text(w, s, 0xa0, 199); }
}
/// The green brackets around a menu, wide enough for its longest choice. (0x800993c4)
pub fn draw_brackets(w: &mut impl Host) {
    fn text_wide(w: &mut impl Host, a: u32) -> i32 { let k = w.r32(a); let s = strings::by_number(w, k); width(w, s) + 1 }
    let m = menu(w);
    let k = w.r32(MENU);
    let x = w.i32(LEFTS + k * 4);
    let mut wide = text_wide(w, NAMES + k * 4);
    let (state, n) = (w.i32(STATE), w.i32(m));
    if matches!(state, PICK_CHOICE | ON_PAGE) { for i in 0..n.max(0) as u32 { wide = wide.max(text_wide(w, CHOICES + k * 0x14 + i * 4)); } }
    let high = match state { PICK_CHOICE => n * 12 + 12, ON_PAGE => 24, PICK_MENU => 12, _ => return };
    let row = w.i32(m + 4);
    let (left, right, low) = (x - 1, x - 1 + wide, high + 30);
    // Every line is two pixels thick: the line, then the same moved a little.
    let mut thick = |[x, y, x2, y2]: [i32; 4], [a, b, c, d]: [i32; 4]| { draw_line(w, x, y, x2, y2, GREEN); draw_line(w, x + a, y + b, x2 + c, y2 + d, GREEN); };
    // Under the current choice.
    let under = |y| [x + 8, y, left + wide - 9, y];
    if state == ON_PAGE { thick(under(low), [0, 1, 0, 1]); }
    if state == PICK_CHOICE { thick(under(row * 12 + 54), [0, 1, 0, 1]); }
    thick([left, 30, x + 2, 30], [-1, -1, 0, -1]);
    thick([right, 30, right - 3, 30], [1, -1, 0, -1]);
    thick([left, low, x + 2, low], [-1, 1, 0, 1]);
    thick([right, low, right - 3, low], [1, 1, 0, 1]);
    thick([left, 30, left, low], [-1, 0, -1, 0]);
    thick([right, 30, right, low], [1, 0, 1, 0]);
    let middle = (high >> 1) + 30;
    thick([x - 5, middle, left, middle], [0, 1, 0, 1]);
    thick([right, middle, right + 4, middle], [0, 1, 0, 1]);
    let centre = left + (wide >> 1);
    thick([centre, 27, centre, 30], [1, 0, 1, 0]);
    thick([centre, high + 33, centre, low], [1, 0, 1, 0]);
}
/// Background, the page's box and the line of help. (0x800999e0)
pub fn draw_back(w: &mut impl Host, with_help: u32) {
    let p = page(w);
    sync(w);
    let r = w.push(8);
    for k in 0..4 { let v = w.r16(0x800a_400a + k * 2); w.w16(r + k * 2, v); }
    // The background is kept beside both screens.
    let (x, y) = (w.i16(0x800a_4006), w.i16(0x800a_4008));
    let screen = w.r32(0x8007_e774);
    w.call(0x8005_d8dc, &[r, x as u32, (if screen == 0 { y } else { (y + 0xf0) as i16 as i32 }) as u32]);
    w.pop(8);
    w.call(DRAW_SYNC, &[0]);
    if w.i32(STATE) == ON_PAGE {
        if w.r32(p) != 8 {
            const BOX: u32 = 0x8009_8050;
            blend_rect(w, 0, BOX);
            let [x, y, wide, high] = [0, 2, 4, 6].map(|o| w.i16(BOX + o));
            draw_line(w, x + wide, y, x + wide, 0xbc, FRAME);
            draw_line(w, x, y, x + wide, y, FRAME);
            draw_line(w, x, y, x, y + high, FRAME);
            draw_line(w, x, y + high, 0x10a, y + high, FRAME);
        } else { blend_rect(w, 0, 0x8009_8058); }
    }
    if with_help != 0 { draw_help(w); }
}
/// (0x80099d34)
pub fn draw_names(w: &mut impl Host) {
    strings::font(w, FONT);
    for k in 0..3 {
        let c = if k == w.r32(MENU) { CHOSEN } else { PLAIN };
        text_colour(w, c);
        let (x, s) = (w.i32(LEFTS + k * 4), w.r32(NAMES + k * 4));
        strings::at(w, s, x, 30);
    }
}
/// (0x80099dc8)
pub fn draw_menus(w: &mut impl Host) {
    let m = menu(w);
    let state = w.i32(STATE);
    if matches!(state, PICK_MENU | PICK_CHOICE | ON_PAGE) { draw_names(w); }
    fn name(w: &mut impl Host, i: u32, row: i32) {
        let k = w.r32(MENU);
        let (s, x) = (w.r32(CHOICES + k * 0x14 + i * 4), w.i32(LEFTS + k * 4));
        strings::at(w, s, x, row * 12 + 42);
    }
    if state == PICK_CHOICE {
        let mut i = 0;
        while (i as i32) < w.i32(m) {
            let c = if i == w.r32(m + 4) { CHOSEN } else { PLAIN };
            text_colour(w, c);
            name(w, i, i as i32);
            i += 1;
        }
    } else if state == ON_PAGE {
        text_colour(w, CHOSEN);
        let i = w.r32(m + 4);
        name(w, i, 0);
    }
    draw_brackets(w);
}
/// (0x80099f4c)
pub fn draw_page(w: &mut impl Host) { let p = page(w); let f = w.r32(p + 4); if f != 0 { w.call(f, &[]); } }
/// The two small moving pictures, with a shadow. (0x80099f84)
pub fn draw_clips(w: &mut impl Host) {
    if w.r32(FILM) < 2 { return; }
    let r = w.push(8);
    let size = w.r32(0x8009_8064);
    w.w32(r + 4, size);
    for k in 0..2 {
        if w.r32(0x800a_416c) != 0 { continue; }
        let p = WINDOWS + k * WINDOW;
        let clip = w.r32(CLIP + k * 4);
        w.w16(p, clip as u16);
        let (x, y) = (w.r16(p + 2), w.r16(p + 4));
        w.w16(r, x.wrapping_add(3));
        w.w16(r + 2, y.wrapping_add(3));
        blend_rect(w, 0, r);
        let (x, y) = (w.r16(p + 2), w.r16(p + 4));
        w.w16(r, x);
        w.w16(r + 2, y);
        rect(w, 0, r);
        picture(w, p);
    }
    w.pop(8);
}
/// The turning badge in the corner. Its film has no clear pixels, so the darkest ones are made clear. (0x8009a0b4)
pub fn draw_badge(w: &mut impl Host) {
    if w.r32(FILM) < 2 { return; }
    let p = w.push(0x88);
    let r = p + 0x80;
    for (o, v) in [(0, 0x340), (4, 0x40), (6, 1)] { w.w16(r + o, v); }
    for y in 0..64 {
        w.w16(r + 2, y);
        w.call(DRAW_SYNC, &[0]);
        w.call(0x8005_d878, &[r, p]);
        w.call(DRAW_SYNC, &[0]);
        for k in 0..64 { if w.r16(p + k * 2) & 0x739c == 0 { w.w16(p + k * 2, 0); } }
        w.call(0x8005_d814, &[r, p]);
    }
    w.call(DRAW_SYNC, &[0]);
    w.pop(0x88);
    picture(w, 0x800a_4074);
}
pub const LEAVING_TEXT: u32 = 0x800a_51a4;
pub const TITLE_TEXTS: [u32; 4] = [0x800a_5220, 0x800a_529c, 0x800a_5318, 0x800a_5394];
/// Draw one frame of the front end. (0x8009a184)
pub fn draw(w: &mut impl Host) {
    step_clips(w);
    if w.r32(0x800a_4178) != 0 { blink_now(w); w.w32(0x800a_4178, 0); }
    if w.add(BLINK_COUNT, 1) >= w.i32(BLINK_EVERY) {
        w.w32(BLINK_EVERY, 15);
        w.w32(BLINK_COUNT, 0);
        let v = w.r32(BLINK);
        w.w32(BLINK, (v == 0) as u32);
    }
    let p = page(w);
    let around = match w.i32(STATE) {
        2 | 4 => { draw_back(w, 1); true }
        5 => {
            let n = w.i32(LEAVING);
            if n > 30 { set_state(w, 6); w.w32(LEAVING, 0); }
            else if n == 0 { let k = setting(w, 1) as u32; let s = w.r32(0x800a_3e70u32.wrapping_add(k.wrapping_mul(4))); new_typed_by_number(w, LEAVING_TEXT, s, 20, 0xbe, 0, 0); w.add(LEAVING, 1); }
            else { black_page(w); if draw_typed_lines(w, &[LEAVING_TEXT]) != TYPING { w.add(LEAVING, 1); } }
            false
        }
        7 => {
            let n = w.i32(LEAVING);
            if n == 0 {
                for (i, t) in TITLE_TEXTS.into_iter().enumerate() {
                    let k = setting(w, 1) as u32;
                    let s = w.r32(0x800a_43c0u32.wrapping_add(k.wrapping_mul(16)) + i as u32 * 4);
                    new_typed_by_number(w, t, s, 20, 0xb4 + i as u32 * 10, 0, 0);
                }
                w.add(LEAVING, 1);
            } else if n > 30 && w.r32(0x8007_e774) != 0 { set_state(w, 8); w.w32(LEAVING, 0); }
            else { black_page(w); if draw_typed_lines(w, &TITLE_TEXTS) != TYPING { w.add(LEAVING, 1); } }
            false
        }
        10 => {
            draw_back(w, 1);
            let kind = w.r32(p);
            if matches!(kind, 0 | 1 | 4) || kind == 7 && w.r32(PLAYING) != 0 { draw_clips(w); }
            draw_page(w);
            !matches!(w.r32(p), 2 | 3)
        }
        _ => false,
    };
    if around { draw_badge(w); draw_menus(w); }
    flush(w);
}
pub fn black_page(w: &mut impl Host) { text_colour(w, 6); flat_quad(w, 0x800a_3e14, 0); strings::font(w, FONT); }
pub fn blink_now(w: &mut impl Host) { w.w32(BLINK_EVERY, 15); w.w32(BLINK_COUNT, 0); w.w32(BLINK, 1); }

pub const KEEP: u32 = 0xf7;
/// Pick a menu and a choice, going round at the ends. (0x8009a5dc)
pub fn pick(w: &mut impl Host, k: u32, row: u32) {
    let m = menu(w);
    let around = |v: u32, n: i32| { let v = v as i8 as i32; if v >= n { 0 } else if v < 0 { (n - 1) as i8 as i32 } else { v } };
    if k & 0xff != KEEP { w.set(MENU, around(k, 3)); }
    if row & 0xff != KEEP { let n = w.i32(m); w.set(m + 4, around(row, n)); }
}
pub fn begin_mission(w: &mut impl Host) { blip(w, 0); let v = setting(w, 4); w.call(SOUND, &[2, 0x19, v as u32, 0]); set_state(w, 5); }
/// Event while picking a menu. (0x8009a6a8)
pub fn menu_event(w: &mut impl Host, event: u32) {
    let p = page(w);
    match w.u8(event) {
        k @ (LEFT | RIGHT) => { blip(w, 1); let m = w.r32(MENU); pick(w, if k == LEFT { m.wrapping_sub(1) } else { m + 1 }, KEEP); }
        YES => {
            let m = menu(w);
            if w.i32(m) >= 2 { set_state(w, PICK_CHOICE as u32); return; }
            set_state(w, ON_PAGE as u32);
            let f = w.r32(p + 8);
            if f != 0 { w.call(f, &[event]); }
        }
        START | START_TOO => begin_mission(w),
        _ => {}
    }
}
/// Event while picking a choice. (0x8009a7f4)
pub fn choice_event(w: &mut impl Host, event: u32) {
    let p = page(w);
    match w.u8(event) {
        k @ (UP | DOWN) => { blip(w, 1); let m = menu(w); let row = w.r32(m + 4); pick(w, KEEP, if k == UP { row.wrapping_sub(1) } else { row + 1 }); }
        YES => {
            set_state(w, ON_PAGE as u32);
            let f = w.r32(p + 8);
            if f != 0 && w.r32(p) != 8 { w.call(f, &[event]); }
        }
        BACK => set_state(w, PICK_MENU as u32),
        _ => {}
    }
}
/// (0x8009a910)
pub fn next_event(w: &mut impl Host, out: u32) -> bool {
    let now = w.r32(CLOCK);
    w.w32(0x8007_e694, now);
    while let Some(c) = w.typed() { let k = mouse::letter(w, c); if k != 0 { w.w32(out, k); return true; } }
    while let Some(p) = w.pointer() { let k = mouse::event(w, p); if k != 0 { w.w32(out, k); return true; } }
    let p = w.r32(0x8007_e5cc);
    pad::poll(w, p, now);
    let (now, p) = (w.r32(0x8007_e694), w.r32(0x8007_e5cc));
    pad::dequeue(w, p, now, out)
}
/// Handle all waiting events. (0x8009a974)
pub fn events(w: &mut impl Host) {
    let e = w.push(8);
    while next_event(w, e) && w.r32(PLAYING) == 0 {
        w.w32(0x8007_e1b0, !0);
        let now = w.r32(CLOCK);
        w.w32(IDLE_SINCE, now);
        let p = page(w);
        match w.i32(STATE) {
            PICK_CHOICE => choice_event(w, e),
            PICK_MENU => menu_event(w, e),
            ON_PAGE => {
                let f = w.r32(p + 8);
                if f != 0 && w.call(f, &[e]) != 0 { continue; }
                let k = w.u8(e);
                if k == START && editing(w, p) == 1 {
                    // Except where the choice made so far can be flown with.
                    if !w.modern() || !matches!(w.r32(p), 4 | 6) { continue; }
                    w.w32(p + 20, 0);
                }
                match k {
                    START | START_TOO => { let f = w.r32(p + 16); if f != 0 { w.call(f, &[]); } begin_mission(w); }
                    BACK => set_state(w, PICK_MENU as u32),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    w.pop(8);
}
/// Buttons newly pressed on the controller itself. (0x8009b04c)
pub fn pressed(w: &mut impl Host) -> u32 {
    let now = pad::raw_buttons(w, 0) & 0xfff9_0000;
    let before = w.r32(0x800a_44ac);
    w.w32(0x800a_44ac, now);
    !before & now
}
/// Move to another state, with its sound, film or page function. (0x8009badc)
pub fn set_state(w: &mut impl Host, state: u32) {
    let before = w.i32(STATE);
    let p = page(w);
    w.w32(STATE, state);
    fn film(w: &mut impl Host, table: u32) { let k = setting(w, 1) as u32; let s = w.r32(table.wrapping_add(k.wrapping_mul(4))); w.call(PLAY_FILM, &[s, 0x168, 8, 1, 1, 0x100, 0x3fc]); }
    let g = w.r32(GAME);
    match state {
        1 => if w.r32(g + 8) == 1 && w.r32(g + 12) & 0x10 == 0 { film(w, 0x800a_3e5c); },
        2 if before == ON_PAGE => { blip(w, 5); if p != 0 { let f = w.r32(p + 16); if f != 0 { w.call(f, &[]); } } }
        2 if before == PICK_CHOICE => blip(w, 3),
        4 => blip(w, 2),
        6 => {
            w.call(SOUND, &[0x10, 0]);
            for _ in 0..3 { w.call(VSYNC, &[0]); }
            w.call(CLOSE_FILM, &[]);
            let g = w.r32(GAME);
            if w.r32(g + 12) & 0x10 == 0 { film(w, 0x800a_3e48); }
            set_state(w, 7);
        }
        10 => { blip(w, 4); if p != 0 { let f = w.r32(p + 12); if f != 0 { w.call(f, &[]); } } }
        _ => {}
    }
}
