//! The sound of a mission or of the menus: its samples, sound effects and music.
use crate::{host::Host, level, music};

/// Music player, its sound effects and music, and the files they came from.
const ENGINE: u32 = 0x8007_e518;
const EFFECTS: u32 = 0x8007_e53c;
const MUSIC: u32 = 0x8007_e654;
const EFFECTS_FILE: u32 = 0x8007_e688;
const MUSIC_FILE: u32 = 0x8007_e790;
const EFFECTS_ON: u32 = 0x8007_e650;
const MUSIC_ON: u32 = 0x8007_e65c;
/// The archive with the samples of a part, and whether that part is the menus.
const SAMPLES: u32 = 0x8007_e604;
const MENUS: u32 = 0x8007_e534;
const ADD_SONG: u32 = 0x8005_6c10;
const REMOVE_SONG: u32 = 0x8005_6fc0;

/// (0x80025cf8)
pub fn take(w: &mut impl Host, bytes: u32) -> u32 { w.call(0x8001_f210, &[bytes, 1]) }
/// (0x80025d18)
pub fn give_back(w: &mut impl Host, p: u32) { w.call(0x8001_f334, &[p]); }
/// Load the sound of a part: 0 the menus, 1 to 5 a mission. (0x80025d58)
pub fn open(w: &mut impl Host, part: u32) -> u32 {
    let part = if part > 5 { 1 } else { part };
    let menus = part == 0;
    for a in [0x8007_e5c4, 0x8007_e5c8, EFFECTS_ON, MUSIC_ON] { w.w32(a, 0); }
    w.w32(MENUS, menus as u32);
    let file = level::load_resources(w, if menus { 0x8001_05b8 } else { 0x8001_05c8 }, 4);
    w.w32(SAMPLES, file);
    let extra = if menus { level::load_resources(w, 0x8001_05d8, 4) } else { level::load_resources(w, 0x8001_05e8, 3) };
    let mut r = 0;
    let file = w.r32(SAMPLES);
    if file != 0 {
        if extra == 0 { return 0; }
        w.call(0x8004_e344, &[part, file, extra]);
        let file = w.r32(SAMPLES);
        r = open_songs(w, part, file);
    }
    if extra != 0 { level::free_resources(w, extra); }
    r
}
/// (0x80025e54)
pub fn close(w: &mut impl Host) -> u32 {
    close_songs(w);
    let r = w.call(0x8004_e4bc, &[]);
    w.call(0x8005_0040, &[]);
    let p = w.r32(SAMPLES);
    if p != 0 { level::free_resources(w, p); w.w32(SAMPLES, 0); }
    r
}
/// (0x80025ea8)
pub fn open_songs(w: &mut impl Host, part: u32, file: u32) -> u32 {
    w.w32(MUSIC_ON, 0); w.w32(EFFECTS_ON, 0);
    if w.i32(0x8007_e538) < 0 { return 0; }
    fn song(w: &mut impl Host, file: u32, name: u32, at: u32, song: u32, how: u32) -> u32 {
        let out = w.push(8);
        let p = level::named_resource(w, file, name, out);
        w.pop(8);
        w.w32(at, p);
        if p == 0 { return 0; }
        let e = w.r32(ENGINE);
        let s = w.call(ADD_SONG, &[e, p, how]);
        w.w32(song, s);
        s
    }
    let s = song(w, file, 0x8001_05f8, EFFECTS_FILE, EFFECTS, 0);
    if s == 0 { return !0; }
    w.w32(EFFECTS_ON, 1);
    let e = w.r32(ENGINE);
    music::mix(w, e, s, 0x7f, 0x7f);
    if song(w, file, if part == 0 { 0x8001_0608 } else { 0x8001_0618 }, MUSIC_FILE, MUSIC, 2) == 0 { return !0; }
    w.w32(MUSIC_ON, 1);
    0
}
/// (0x8002600c)
pub fn close_songs(w: &mut impl Host) {
    let (e, effects, song) = (w.r32(ENGINE), w.r32(EFFECTS), w.r32(MUSIC));
    if e != 0 {
        music::leave_all(w, e);
        if w.r32(MUSIC) != 0 {
            loop {
                let (e, s, k) = (w.r32(ENGINE), w.r32(MUSIC), w.r32(0x8007_e6a8));
                if music::state(w, e, s, k) == 1 { break; }
                // The original asks again at once; the player only moves on between pictures.
                w.call(0x8005_c430, &[0]);
            }
        }
        for (a, s) in [(EFFECTS, effects), (MUSIC, song)] { w.w32(a, 0); if s != 0 { let e = w.r32(ENGINE); w.call(REMOVE_SONG, &[e, s]); } }
    }
    for a in [EFFECTS_FILE, MUSIC_FILE] { if w.r32(a) != 0 { w.w32(a, 0); } }
    w.w32(MUSIC_ON, 0); w.w32(EFFECTS_ON, 0);
}
