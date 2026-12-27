//! The front end as a whole: start, main loop, films, title picture, and the way into a mission.
use crate::{draw::*, host::Host, menu::*, pad, pages, strings};

const NEW: u32 = 1;
const ALLOC: u32 = 0x8001_f210;
const FREE: u32 = 0x8001_f334;
const FORMAT: u32 = 0x8001_fea4;
const LOAD_FILE: u32 = 0x8001_ece0;
/// The game's function for giving a loaded file back.
const RELEASE: u32 = 0x8007_df2c;
const FILES: u32 = 0x8007_df38;
const OPEN_IMAGES: u32 = 0x8004_2624;
const CLOSE_IMAGES: u32 = 0x8004_27f0;
const STEP_SOUND: u32 = 0x8005_68c0;
const STOP_SOUND: u32 = 0x8005_660c;
/// Not zero while a recording plays.
const SOUNDING: u32 = 0x8007_e1cc;
/// Idle time before a film starts; -1 for never.
const IDLE: u32 = 0x8007_e1b0;
const FILM_NAME: u32 = 0x800a_5184;
const DEFAULT_FILM: u32 = 0x8009_800c;
/// Set when the save page chose the next film.
const CHOSEN_FILM: u32 = 0x800a_419c;
/// Set when it is time for a new picture, and while one is begun.
const DUE: u32 = 0x800a_43bc;
const BEGUN: u32 = 0x800a_43b8;
const MUSIC: u32 = 0x800a_4188;
const CREDITS: u32 = 0x800a_415c;
const FILM_BUFFERS: [u32; 4] = [0x800a_5170, 0x800a_5174, 0x800a_5178, 0x800a_517c];
const TITLE: u32 = 0x8009_80f8;

fn play_film(w: &mut impl Host, name: u32) { w.call(PLAY_FILM, &[name, 0x168, 12, 1, 1, 0x100, 0x3fc]); }
fn start_music(w: &mut impl Host) { let k = w.u8(MUSIC); w.call(SOUND, &[0xf, 0x14, 0, 0x15, k, 0]); }
fn frames(w: &mut impl Host) -> u32 { w.call(VSYNC, &[!0]) }

/// Two film files at the start of the game. (0x80098fec)
pub fn intro(w: &mut impl Host) {
    set_state(w, 0);
    w.call(0x8005_d780, &[0x8007_df14, 0, 0, 0]);
    w.call(PLAY_FILM, &[0x8009_8018, 0x168, 12, 1, 1, 200, 0x6a4]);
    w.call(PLAY_FILM, &[DEFAULT_FILM, 0x168, 12, 1, 1, 0x100, 0x6a4]);
    set_state(w, 9);
}
/// Show a picture file on its own for some seconds. (0x800a1574)
pub fn title_picture(w: &mut impl Host, name: u32, wide: u32, high: i32, dither: u32, seconds: i32) {
    let r = w.push(16);
    w.w32(r + 8, 0);
    w.w16(r, 0); w.w16(r + 2, 0); w.w16(r + 4, wide as u16); w.w16(r + 6, high as u16);
    w.w32(SHOWN, 0);
    let files = w.r32(FILES);
    if (w.call(LOAD_FILE, &[name, files, r + 8, 0, 1]) as i32) < 0 { w.pop(16); return; }
    if w.r32(0x8007_e62c) != !0 { let v = w.r32(DRAWN); w.w32(0x8007_e62c, v); }
    // The third display setting: the whole picture at the top left of video memory.
    let d = DISPLAYS + 2 * 20;
    for k in 0..8 { w.w16(d + k * 2, 0); }
    w.w16(d + 4, wide as u16); w.w16(d + 6, high as u16);
    w.w8(d + 16, (high > 0x100) as u8); w.w8(d + 17, (dither != 0) as u8); w.w16(d + 18, 0);
    w.w32(DRAWN, 2);
    w.call(0x8005_d550, &[0]);
    let p = w.r32(r + 8);
    w.call(0x8005_d814, &[r, p + 0x14]);
    let f = w.r32(RELEASE);
    w.call(f, &[p]);
    w.call(DRAW_SYNC, &[0]);
    w.call(VSYNC, &[0]);
    let v = w.r32(SHOWN);
    w.w32(DRAWN, v);
    set_drawing(w);
    sync(w);
    w.call(DRAW_SYNC, &[0]);
    w.w32(FLIP, 0);
    let v = w.r32(DRAWN);
    w.call(0x8005_dcc0, &[DISPLAYS + v * 20]);
    w.call(0x8005_d550, &[1]);
    w.call(0x8005_d550, &[1]);
    for _ in 0..seconds.wrapping_mul(60) { w.call(VSYNC, &[0]); }
    w.pop(16);
}

/// Stop the films in the windows and free their memory. (0x80098a18)
pub fn close_film(w: &mut impl Host) {
    if w.r32(FILM) == 0 { return; }
    w.call(0x8005_2644, &[]);
    for a in [FILM_DATA, FILM_BUFFERS[0], FILM_BUFFERS[1], FILM_BUFFERS[2], FILM_BUFFERS[3]] { let p = w.r32(a); if p != 0 { w.call(FREE, &[p]); } }
    for a in [FILM_DATA, FILM_BUFFERS[0], FILM_BUFFERS[1], FILM_BUFFERS[2], FILM_BUFFERS[3]] { w.w32(a, 0); }
    if w.r32(FILM) & 1 != 0 { w.call(0x8009_f5f0, &[]); }
    w.w32(FILM, 0);
}
/// Load one of five sets of short films for the windows, and make room for saved games. (0x80098b1c)
pub fn open_film(w: &mut impl Host) {
    if w.r32(FILM) == 0 {
        w.w32(FILM, 2);
        for a in FILM_BUFFERS { w.w32(a, 0); }
        w.w32(FILM_DATA, 0);
        if !load_clips(w) { close_film(w); }
        w.call(0x8009_f53c, &[]);
        w.bits(FILM, 0, 1);
    }
    for k in 0..9 { let c = w.r8(DEFAULT_FILM + k); w.w8(FILM_NAME + k, c); }
}
fn load_clips(w: &mut impl Host) -> bool {
    let d = w.call(ALLOC, &[0x7d000, NEW]);
    w.w32(FILM_DATA, d);
    let mut all = d != 0;
    for k in 0..4 {
        let n = match k { 0 | 1 => 0x2000, 2 => w.call(0x8005_263c, &[]), _ => 0x2400 };
        let p = w.call(ALLOC, &[n, NEW]);
        w.w32(FILM_BUFFERS[k], p);
        all &= p != 0;
    }
    if !all { return false; }
    let name = w.push(0x24);
    w.w32(name + 0x20, 0x7d000);
    let t = w.call(0x8005_c350, &[0xf200_0002]) as i32;
    w.call(FORMAT, &[name, 0x8009_7ffc, ((t >> 2) % 5 + 1) as u32]);
    let files = w.r32(FILES);
    let got = w.call(0x8001_ec00, &[name, files, d, name + 0x20]) as i32;
    w.pop(0x24);
    if got < 0 { return false; }
    let [a, b, c, e] = FILM_BUFFERS.map(|a| w.r32(a));
    if w.call(0x8005_26c0, &[c, a, b, e, 0, 0, 0, 0]) == 0 { return false; }
    w.call(0x8005_2628, &[]);
    let d = w.r32(FILM_DATA);
    let mut k = 0;
    while k < w.r32(d) { let at = w.r32(d + 4 + k * 4); w.w32(CLIPS + k * 4, at.wrapping_add(d)); k += 1; }
    for k in 0..3 {
        w.w16(CLIP_SHOWN + k * 2, 0);
        let c = w.r32(CLIP + k * 4);
        let at = w.r32(CLIPS.wrapping_add(c.wrapping_mul(4)));
        w.w32(CLIP_AT + k * 4, at);
        let n = clip_length(w, c);
        w.w16(CLIP_LENGTH + k * 2, n);
    }
    let at = w.r32(CLIP_AT);
    w.call(0x8005_24b0, &[at, 0, 0]);
    w.w32(FILM_READY, 1);
    step_clips(w);
    w.w32(FILM_READY, 1);
    true
}

/// (0x8009b6bc)
pub fn load_fonts(w: &mut impl Host) {
    w.call(0x8003_5418, &[0x800a_40e4]);
    strings::start(w, 0xaa_0000);
    strings::clear(w);
    let size = w.push(8);
    for (name, font) in [(0x8009_8104, FONT), (0x8009_8110, LARGE_FONT)] {
        let files = w.r32(FILES);
        w.call(LOAD_FILE, &[name, files, font + 4, size, 1]);
        strings::load_font(w, font);
    }
    w.pop(8);
    strings::font(w, FONT);
    text_colour(w, 0);
}
/// What the game says after a mission, as a recording with two lines of text or as a film. (0x8009ab38)
pub fn message(w: &mut impl Host) {
    let g = w.r32(GAME);
    let s = w.push(0x40);
    let mut k = !0u32;
    match w.r32(g + 8) {
        2 => {
            w.w32(s + 0x20, !0); w.w32(s + 0x24, !0);
            let v = w.u16(g + 0x10);
            w.call(0x8005_6904, &[v, s + 0x20, s + 0x24]);
            k = w.i16(g + 0x12) as u32;
            if k >= 12 { k = 0; }
            let (a, b) = (w.r32(s + 0x24), w.r32(s + 0x20));
            w.call(0x8005_67f4, &[a, b, SOUNDING]);
            w.w32(PLAYING, 1);
        }
        3 => {
            let v = w.r32(g + 0x14);
            k = ((v & 0xf00) >> 8).wrapping_sub(1);
            let film = v & 0x80 != 0;
            w.call(FORMAT, &[s, if film { 0x8009_80c8 } else { 0x8009_80dc }, (v & 0x70) >> 4, v & 15]);
            if film { play_film(w, s); } else { w.call(0x8005_6884, &[s, SOUNDING]); w.w32(PLAYING, 1); }
        }
        _ => {}
    }
    w.pop(0x40);
    while w.r32(SOUNDING) != 0 {
        if w.r32(PLAYING) != 0 {
            w.call(STEP_SOUND, &[]);
            if pad::raw_buttons(w, 0) & 0x4008_0000 != 0 { w.call(STOP_SOUND, &[]); }
            if w.r32(SOUNDING) == 0 { w.call(STOP_SOUND, &[]); w.w32(PLAYING, 0); }
        }
        text_colour(w, 4);
        flat_quad(w, 0x800a_3e14, 0);
        strings::font(w, FONT);
        let lines = match w.r32(g + 8) {
            2 => Some((0x800a_4444u32.wrapping_add(k.wrapping_mul(8)), 0x800a_4448u32.wrapping_add(k.wrapping_mul(8)))),
            3 => Some((0x800a_4410, 0x800a_4414u32.wrapping_add(k.wrapping_mul(4)))),
            _ => None,
        };
        if let Some((a, b)) = lines { let a = w.r32(a); strings::at(w, a, 0x14, 0xb4); let b = w.r32(b); strings::at(w, b, 0x14, 0xbe); }
        flush(w);
        sync(w);
        show(w);
        sync(w);
        begin(w);
    }
}
/// Load everything the menus need and go to the first page. (0x8009b81c)
pub fn start(w: &mut impl Host) {
    load_fonts(w);
    w.call(SOUND, &[7, 0]);
    let g = w.r32(GAME);
    if w.r32(g + 12) & 0x10 == 0 {
        if matches!(w.r32(g + 8), 2 | 3) { message(w); }
        set_state(w, 1);
        set_state(w, 9);
        w.w32(MENUS + 0x38, 4);
        if w.r32(g + 8) == 1 {
            let k = setting(w, 1) + 1;
            set_setting(w, 1, k as u32);
            if setting(w, 1) > 4 { set_setting(w, 1, 0); w.w32(MENUS + 0x38, 5); }
        }
    }
    let k = setting(w, 1);
    let name = w.r32(0x800a_3e34u32.wrapping_add((k as u32).wrapping_mul(4)));
    for (to, name) in [(PICTURES, name), (WEAPON_PICTURES, 0x8009_811c), (CREDITS, 0x8009_812c)] { let f = w.call(OPEN_IMAGES, &[name, NEW]); w.w32(to, f); }
    w.call(0x8003_9740, &[0, 0]);
    w.call(0x8003_97fc, &[]);
    load_pictures(w);
    open_film(w);
    set_state(w, PICK_MENU as u32);
    if w.r32(g + 8) != 0 { pick(w, 0, 1); set_state(w, ON_PAGE as u32); }
    let p = page(w);
    let f = w.r32(p + 12);
    if f != 0 { w.call(f, &[]); }
    w.w8(MUSIC, 0x3f);
    w.bits(g + 12, !0x3600, 0);
}
/// (0x8009b9f4)
pub fn stop(w: &mut impl Host) {
    w.call(SOUND, &[8, 0]);
    strings::stop(w);
    for a in [PICTURES, WEAPON_PICTURES] { let f = w.r32(a); w.call(CLOSE_IMAGES, &[f]); }
    let f = w.r32(CREDITS);
    if f != 0 { w.call(CLOSE_IMAGES, &[f]); }
    close_film(w);
    for a in [FONT + 4, LARGE_FONT + 4] { let (p, f) = (w.r32(a), w.r32(RELEASE)); w.call(f, &[p]); w.w32(a, 0); }
    strings::no_drawer(w);
    w.call(0x8003_979c, &[]);
    w.call(0x8003_52a4, &[0]);
    w.w32(0x8007_e694, 0);
    w.w32(CLOCK, 0);
}
/// Run the menus until a mission is chosen. (0x8009b088)
pub fn run(w: &mut impl Host) {
    w.w32(IDLE_SINCE, 0);
    w.w32(0x800a_44ac, 0);
    let mut last = frames(w);
    let mut other = false;
    let g = w.r32(GAME);
    if w.r32(g + 8) == 0 { w.call(0x8001_1a30, &[1]); }
    w.w32(CLOCK, 0);
    w.call(0x8001_1a30, &[0]);
    w.w32(g + 0x10, !0);
    w.w32(g + 0x14, !0);
    w.w8(g, 2);
    w.call(SOUND, &[2, 0x19, 0x7f, 0]);
    let v = setting(w, 5);
    w.call(SOUND, &[3, 0x19, v as u32, 0]);
    start_music(w);
    while w.i32(STATE) != 8 {
        if w.r32(DUE) != 0 { sync(w); begin(w); w.w32(BEGUN, 1); }
        events(w);
        if w.r32(PLAYING) != 0 {
            w.call(STEP_SOUND, &[]);
            if pressed(w) & 0x4008_0000 != 0 {
                w.call(STOP_SOUND, &[]);
                w.w32(PLAYING, 0);
                pages::next_item(w);
                let e = w.push(8);
                next_event(w, e);
                w.pop(8);
            }
            if w.r32(SOUNDING) == 0 { w.call(STOP_SOUND, &[]); w.w32(PLAYING, 0); pages::next_item(w); }
        }
        if w.r32(DUE) != 0 {
            draw(w);
            if w.r32(DUE) != 0 { sync(w); w.w32(BEGUN, 0); show(w); }
        }
        // A new picture every third frame while going into a mission, else every fifth.
        let least = if matches!(w.i32(STATE), 7 | 5) { 2 } else { 4 };
        let due = least < frames(w).wrapping_sub(last) as i32;
        w.w32(DUE, due as u32);
        if due { last = frames(w); }
        let idle = w.r32(IDLE);
        if idle == !0 || !matches!(w.i32(STATE), ON_PAGE | PICK_CHOICE | PICK_MENU) { continue; }
        if w.r32(IDLE_SINCE).wrapping_add(idle) >= w.r32(CLOCK) { continue; }
        // Nobody is playing: show a film, then the title.
        w.call(SOUND, &[0x10, 0]);
        for _ in 0..3 { w.call(VSYNC, &[0]); }
        close_film(w);
        if w.r32(CHOSEN_FILM) == 0 {
            play_film(w, if other { 0x8009_80ec } else { DEFAULT_FILM });
            other = !other;
        } else {
            play_film(w, FILM_NAME);
            w.w32(CHOSEN_FILM, 0);
            w.w32(IDLE, !0);
        }
        title_picture(w, TITLE, 0x140, 0xf0, 0, 5);
        load_pictures(w);
        open_film(w);
        let now = w.r32(CLOCK);
        w.w32(IDLE_SINCE, now);
        start_music(w);
    }
}
/// The front end from start to finish. `game` holds the settings and what happens next. (0x800a18d8)
pub fn front_end(w: &mut impl Host, game: u32) {
    w.w32(GAME, game);
    w.call(0x8001_1e88, &[0]);
    w.call(0x8005_d780, &[0x8007_df14, 0, 0, 0]);
    if w.r32(game + 8) == 0 {
        intro(w);
        title_picture(w, TITLE, 0x140, 0xf0, 0, 0);
        w.w32(CLOCK, 0);
        w.call(0x8001_1a30, &[0]);
    }
    w.call(0x8004_288c, &[]);
    start(w);
    run(w);
    // Copy the picture to both buffers and mark the last line of the mission's text with a cursor.
    let s = w.push(0x38);
    w.call(0x8005_e0e4, &[s + 8]);
    let y = w.r16(s + 10);
    for (k, v) in [0, y, 0x140, 0xf0].into_iter().enumerate() { w.w16(s + 2 * k as u32, v); }
    w.call(DRAW_SYNC, &[0]);
    w.call(0x8005_d8dc, &[s, 0, 0xf0 - y as i16 as i32 as u32]);
    w.call(DRAW_SYNC, &[0]);
    let (mut x, mut y) = (0x14, 0xd5);
    let k = setting(w, 1) as u32;
    for line in (0..4).rev() {
        let t = w.r32(0x800a_43c0u32.wrapping_add(k.wrapping_mul(16)) + line * 4);
        let t = strings::by_number(w, t);
        if text_length(w, t) > 1 { x = width(w, t) + 0x17; break; }
        y -= 10;
    }
    let q = s + 0x20;
    w.w8(q + 3, 5);
    w.w32(q + 4, 0x2813_e734);
    for (k, (dx, dy)) in [(0, 0), (6, 0), (0, 9), (6, 9)].into_iter().enumerate() { let a = q + 8 + 4 * k as u32; w.w16(a, (x + dx) as u16); w.w16(a + 2, (y + dy) as u16); }
    w.call(DRAW_SYNC, &[0]);
    w.call(0x8005_daf0, &[q]);
    w.call(DRAW_SYNC, &[0]);
    w.pop(0x38);
    w.w32(0x8007_dee8, 1);
    stop(w);
    for k in [2, 3] { let v = setting(w, k + 2); w.call(SOUND, &[k, 0x19, v as u32, 0]); }
    w.call(0x8001_1f2c, &[0]);
}
