//! Lowest layer of the sound: banks of samples in sound memory, which bank plays which note, and speech.
//!
//! Speech clips live in slots of their own in sound memory. A slot record (0xdc bytes): group (+0), header of
//! the clip in it (+4, zero if free), who it belongs to (+8), size (+0xc), place (+0x10), copy of the header (+0x14).
//! A header: number, start of the samples, their size less one, count, then per clip priority, pitch and place.
use crate::{bank, game, host::Host, level, math, sound, speech, strings};

const GET: u32 = 0x8001_f210;
const FREE: u32 = 0x8001_f334;
/// Zero if all is well.
const STATUS: u32 = 0x8007_e538;
const ENGINE: u32 = 0x8007_e518;
/// Commands waiting, and two buffers for them.
const COMMANDS: u32 = 0x8007_e5a4;
const BUFFERS: [u32; 2] = [0x8007_e5ac, 0x8007_e778];
/// Three groups of sixteen channels: level, then per channel four bytes and a pitch.
const GROUPS: u32 = 0x8009_06dc;
/// 23 voices of 32 bytes.
const VOICES: u32 = 0x8008_7f50;
/// Slots for speech: size of the list, used, list.
const SLOTS: u32 = 0x8008_8884;
const SLOT: u32 = 0xdc;
/// Priority and place of the clip that is playing.
const PRIORITY: u32 = 0x8007_e568;
const PLACE: u32 = 0x8007_e734;
/// Samples of effects and instruments: header and bank number of each.
const EFFECTS: [u32; 2] = [0x8007_e640, 0x8007_e5a8];
const INSTRUMENTS: [u32; 2] = [0x8007_e760, 0x8007_e6c4];
const SPOIL: u32 = 0x8007_e6b4;
/// Notes of the banks, 24 bytes each: program, first control, lowest and highest note, centre, sound that uses it.
const NOTES: u32 = 0x8008_9640;
const SENT: u32 = 0x8007_e6e4;
/// The voice for speech.
const SPEECH_VOICE: u32 = 0x80_0000;
// Sound library.
const VOLUME: u32 = 0x8006_1218;
const CLOSE_BANK: u32 = 0x8006_4ca0;
const SET_KEY: u32 = 0x8006_d854;
const SET_VOICE: u32 = 0x8006_d8cc;
const SET_PLACE: u32 = 0x8006_e0b0;
const SET_MODE: u32 = 0x8006_e104;
const SET_CALLBACK: u32 = 0x8006_e234;

fn clear(w: &mut impl Host, p: u32, n: u32) { for k in 0..n { w.w8(p + k, 0); } }
fn short(v: u32) -> u32 { v as i16 as i32 as u32 }

/// Everything to its state before anything is open. (0x8002483c)
pub fn reset(w: &mut impl Host) {
    for a in [STATUS, 0x8007_e638, 0x8007_e6c0, 0x8007_e5d4, 0x8007_e660, COMMANDS, BUFFERS[0], BUFFERS[1]] { w.w32(a, 0); }
    for k in 0..128 { w.w32(0x8009_2148 + k * 4, 0); }
    w.w32(0x8007_e700, 1);
    clear(w, 0x8008_88a8, 0x3c);
    for a in [0x8007_e748, 0x8007_e74c, 0x8007_e298, 0x8008_8c34, 0x8008_8c38, 0x8008_8c3c, 0x8008_8c44, 0x8008_8c48, 0x8008_8c4c,
        0x8008_8c5c, 0x8008_8c50, 0x8007_e744, 0x8007_e724, 0x8007_e5f0, 0x8007_e528, 0x8007_e658, 0x8007_e788, 0x8007_e790, ENGINE,
        0x8007_e654, 0x8007_e6a8, 0x8007_e59c, 0x8007_e588, 0x8007_e57c, 0x8007_e6e8, 0x8007_e6dc, 0x8007_e5dc, 0x8007_e758, 0x8007_e688,
        0x8007_e53c, 0x8007_e794, 0x8007_e690, 0x8007_e604, 0x8007_e534, 0x8007_e650, 0x8007_e65c] { w.w32(a, 0); }
    for (a, v) in [(0x8008_8c54, !3), (0x8008_8c58, 4), (0x8008_8c70, 0x7f), (0x8008_8c40, 1), (0x8007_e530, 0x40), (0x8007_e5e8, 0x40), (0x8007_e5f4, 0x8002_5d38)] { w.w32(a, v); }
}
/// Start the sound: driver, music player, room for speech, levels. (0x800249b0)
pub fn open(w: &mut impl Host) {
    w.w32(STATUS, 0);
    reset(w);
    let v = step(w);
    w.w32(0x8007_e524, v);
    for a in BUFFERS { let p = w.call(GET, &[0x48, 1]); w.w32(a, p); }
    let r = game::new_ring(w, 0x400);
    w.w32(COMMANDS, r);
    let v = start(w);
    w.w32(STATUS, v);
    let note = w.r32(0x8007_e5f4);
    let e = w.call(0x8005_69d4, &[3, 0x100_2011, 1, 0x8002_5cf8, 2, 0x8002_5d18, 6, note, 4, 0x3c, 7, 0x20, 8, 0x10, 9, 0x20, 0]);
    w.w32(ENGINE, e);
    w.w32(STATUS, if e == 0 { !0 } else { 0 });
    open_slots(w, 5);
    for (group, size) in [(0, 0x4000), (0, 0x4000), (0, 0x4000), (0, 0x4000), (1, 0x1_0000)] { w.call(0x8004_edac, &[group, size, 0]); }
    set_volume(w, 0x65);
    w.call(0x8002_74a4, &[0x7f]);
    sound::set_master(w, 2, 0);
    w.call(0x8002_7414, &[0x5f]);
    speech::forget_tension(w);
    if w.i32(STATUS) < 0 { close(w); } else { w.w32(0x8007_e5d4, 0); w.w32(0x8007_e638, 1); }
}
/// (0x80024b54)
pub fn close(w: &mut impl Host) {
    w.w32(0x8007_e638, 0);
    bank::close(w);
    let e = w.r32(ENGINE);
    if e != 0 { w.call(0x8005_6b70, &[e]); }
    w.w32(ENGINE, 0);
    w.call(0x8004_e268, &[]);
    let r = w.r32(COMMANDS);
    game::free_ring(w, r);
    w.w32(COMMANDS, 0);
    for a in [BUFFERS[1], BUFFERS[0]] { let p = w.r32(a); if p != 0 { w.call(FREE, &[p]); } w.w32(a, 0); }
    close_slots(w);
    w.w32(STATUS, 0);
}
/// How far the music moves per frame. (0x800265bc)
pub fn step(_: &mut impl Host) -> u32 { math::mul(0x3c_0000, math::div(0x3c0_0000, 0x58c_0000)) as u32 }

/// (0x8004dac0)
pub fn clear_state(w: &mut impl Host) {
    clear(w, GROUPS, 0x18c);
    clear(w, 0x8009_2348, 0xac);
    for a in [EFFECTS[1], INSTRUMENTS[1], 0x8007_e75c] { w.w32(a, !0); }
    for a in [0x8007_e564, 0x8007_e6d4] { w.w32(a, 0x7f); }
    for a in [EFFECTS[0], INSTRUMENTS[0], 0x8007_e544, PLACE, 0x8007_e5c4, 0x8007_e5c8] { w.w32(a, 0); }
    w.w16(PRIORITY, 0);
    w.w32(SENT, 1);
    clear(w, VOICES, 0x2e0);
    clear(w, SLOTS, 12);
}
/// (0x8004db58)
pub fn reset_channels(w: &mut impl Host) {
    for g in 0..3 {
        let g = GROUPS + g * 0x84;
        w.w32(g, 0x7f);
        for k in 0..16 { let c = g + 4 + k * 8; for (i, v) in [0, k as u8, 0x7f, 0x40].into_iter().enumerate() { w.w8(c + i as u32, v); } w.w32(c + 4, 0x4000); }
    }
}
/// Called when samples have been sent. (0x8004dce8)
pub fn sent(w: &mut impl Host) { w.w32(SENT, 1); }
/// Read sound memory. (0x8004dcf8)
pub fn read_back(w: &mut impl Host, from: u32, to: u32, n: u32) {
    let mode = w.call(0x8006_e138, &[]);
    let place = w.call(0x8006_e0ec, &[]);
    w.call(SET_MODE, &[0]);
    w.call(SET_PLACE, &[from]);
    w.call(0x8006_dff0, &[to, n]);
    w.call(0x8006_e17c, &[1]);
    w.call(SET_PLACE, &[place]);
    w.call(SET_MODE, &[mode]);
}
/// Whether a bank's samples arrived, by its first, middle and last 64 bytes. (0x8004dd88)
pub fn arrived(w: &mut impl Host, bank: u32, samples: u32, size: i32) -> u32 {
    const BACK: u32 = 0x8009_0690;
    let start = w.r32(0x8009_74bc_u32.wrapping_add(short(bank) << 2));
    for at in [0, size >> 1, size - 0x40] {
        w.call(0x8004_dcf8, &[start.wrapping_add(at as u32), BACK, 0x40]);
        if w.r32(SPOIL) != 0 { w.w32(BACK, 0xdead_beef); }
        for k in 0..0x40 { if w.r8(samples.wrapping_add(at as u32) + k) != w.r8(BACK + k) { return 0; } }
    }
    1
}
/// Load a bank: header (.VH) and samples (.VB) of that name. Up to three attempts. (0x8004dedc)
pub fn load_bank(w: &mut impl Host, name: u32, header: u32, number: u32, _part: u32, headers: u32, bodies: u32) -> i32 {
    let t = w.push(0x28);
    let size = t + 0x20;
    let find = |w: &mut _, end: u32, files: u32| { strings::copy(w, t, name); strings::append(w, t, end); level::named_resource(w, files, t, size) };
    let mut h = find(w, 0x8007_e180, headers);
    let mut bank = -1;
    let r = 'load: {
        if h == 0 || w.r8(h) != b'p' || w.r8(h + 1) != b'B' || w.r8(h + 2) != b'A' || w.r8(h + 3) != b'V' { break 'load -2; }
        let body = find(w, 0x8007_e184, bodies);
        if body == 0 { break 'load -3; }
        for _ in 0..3 {
            bank = w.call(0x8006_4d8c, &[h, !0]) as i16 as i32;
            if bank < 0 { break 'load bank; }
            let r = w.call(0x8006_5270, &[body, bank as u32]) as i16 as i32;
            if r < 0 { break 'load r; }
            let r = w.call(0x8006_5340, &[1]) as i16 as i32;
            if r < 0 { break 'load r; }
            let n = w.r32(size);
            if w.call(0x8004_dd88, &[bank as u32, body, n]) == 1 { break 'load r; }
            w.call(CLOSE_BANK, &[bank as u32]);
            bank = -1;
        }
        -4
    };
    w.pop(0x28);
    if r < 0 { if bank >= 0 { w.call(CLOSE_BANK, &[bank as u32]); bank = -1; } h = 0; }
    w.w32(header, h);
    w.set(number, bank);
    r
}
/// (0x8004e194)
pub fn reset_voices(w: &mut impl Host) { for k in 0..0x17 { let v = VOICES + k * 32; w.w32(v, k); w.w32(v + 4, 0); w.w16(v + 0x12, 0xffff); } }
/// (0x8004e20c)
pub fn start(w: &mut impl Host) -> u32 {
    clear_state(w);
    w.call(0x8006_4158, &[0x8009_2348, 1, 1]);
    w.call(0x8006_4748, &[]);
    set_volume(w, 0x65);
    w.call(0x8006_4c68, &[0x17]);
    reset_channels(w);
    reset_voices(w);
    0
}
/// (0x8004e268)
pub fn stop(w: &mut impl Host) -> u32 { w.call(0x8006_4788, &[]); close_banks(w); close_slots(w); 0 }
/// (0x8004e2dc)
pub fn set_volume(w: &mut impl Host, v: u32) { w.call(VOLUME, &[short(v), short(v)]); }
/// Load both banks of a part; 0 is the menus. (0x8004e344)
pub fn open_banks(w: &mut impl Host, part: u32, headers: u32, bodies: u32) -> i32 {
    let (effects, instruments) = if part == 0 { (0x8001_0cc8, 0x8001_0cd4) } else { (0x8001_0ce0, 0x8001_0cec) };
    let t = w.push(8);
    w.call(0x8006_1158, &[t]);
    w.call(VOLUME, &[0, 0]);
    w.call(0x8006_57d0, &[]);
    let (l, r) = (w.i16(t), w.i16(t + 2));
    w.pop(8);
    w.call(VOLUME, &[l as u32, r as u32]);
    let mut result = 0;
    for (name, to, ok) in [(instruments, INSTRUMENTS, 0x8007_e5c4), (effects, EFFECTS, 0x8007_e5c8)] {
        w.w32(SPOIL, 0);
        result = w.call(0x8004_dedc, &[name, to[0], to[1], part, headers, bodies]) as i32;
        w.w32(ok, (result >= 0) as u32);
    }
    w.w32(SPOIL, 0);
    set_notes(w, part);
    name_sounds(w);
    result
}
/// (0x8004e4bc)
pub fn close_banks(w: &mut impl Host) -> u32 {
    silence_speech(w);
    empty_slots(w);
    for [header, number] in [EFFECTS, INSTRUMENTS] {
        let n = w.i32(number);
        if n >= 0 { w.call(CLOSE_BANK, &[short(n as u32)]); w.w32(number, !0); }
        w.w32(header, 0);
    }
    w.w32(0x8007_e5c4, 0); w.w32(0x8007_e5c8, 0);
    0
}
/// Sound `k` is made with note record `note`. (0x8004e704)
pub fn name_sound(w: &mut impl Host, k: u32, note: u32) {
    let s = 0x8008_8994 + k * 0x18;
    for (i, v) in [note, 0, !0, 0, !0, 0].into_iter().enumerate() { w.w32(s + i as u32 * 4, v); }
    w.w32(NOTES + 0x14 + note * 0x18, k);
}
/// (0x8004e77c)
pub fn name_sounds(w: &mut impl Host) {
    for (k, n) in [0xb, 0xc, 0xd, 0x20, 0x21, 0x22, 0x2e, 0x2f, 0x30, 0x31, 0x32, 0x26, 0x27, 0x28, 0x2b, 0x2c, 0x2d, 0x10].into_iter().enumerate() { name_sound(w, k as u32, n); }
}
/// (0x8004eca0)
pub fn open_slots(w: &mut impl Host, n: u32) {
    clear(w, SLOTS, 12);
    let p = w.call(GET, &[n * SLOT, 1]);
    w.w32(SLOTS + 8, p); w.w32(SLOTS + 4, 0); w.w32(SLOTS, n);
    set_up_voice(w);
}
/// (0x8004ed18)
pub fn close_slots(w: &mut impl Host) {
    silence_speech(w);
    let p = w.r32(SLOTS + 8);
    if p != 0 { w.call(FREE, &[p]); }
    clear(w, SLOTS, 12);
}
/// (0x8004ed6c)
pub fn silence_speech(w: &mut impl Host) { w.call(SET_KEY, &[0, SPEECH_VOICE]); }
/// Another slot, at a given place or wherever there is room. (0x8004edac)
pub fn add_slot(w: &mut impl Host, group: u32, size: u32, place: u32) {
    let (n, list) = (w.r32(SLOTS + 4), w.r32(SLOTS + 8));
    w.w32(SLOTS + 4, n + 1);
    let s = list + n * SLOT;
    w.w16(s, group as u16); w.w32(s + 4, 0); w.w32(s + 12, size);
    let place = if place == 0 { w.call(0x8006_c1f4, &[size]) } else { place };
    w.w32(s + 16, place);
}
/// Put a speech clip into a slot of a group. (0x8004ee7c)
pub fn load_speech(w: &mut impl Host, group: u32, clip: u32, owner: u32) -> u32 {
    let s = w.call(0x8004_f268, &[short(group)]);
    if s == 0 || clip == 0 { return 0; }
    let (samples, size, n) = (clip + w.u16(clip + 2), w.u16(clip + 4) + 1, w.u16(clip + 6) * 6 + 8);
    w.w32(s + 4, s + 0x14);
    for k in 0..n { let v = w.r8(clip + k); w.w8(s + 0x14 + k, v); }
    w.w32(s + 8, owner);
    let before = w.call(SET_CALLBACK, &[0x8004_dce8]);
    let mode = w.call(0x8006_e138, &[]);
    w.call(SET_MODE, &[0]);
    let place = w.r32(s + 16);
    w.call(SET_PLACE, &[place]);
    w.w32(SENT, 0);
    w.call(0x8006_e050, &[samples, size]);
    while w.r32(SENT) == 0 { w.call(0x8005_c430, &[!0]); }
    w.call(SET_CALLBACK, &[before]);
    w.call(SET_MODE, &[mode]);
    1
}
/// (0x8004ef8c)
pub fn forget_speech(w: &mut impl Host, group: u32, number: u32) { let s = find_slot(w, group, number); if s != 0 { w.w32(s + 4, 0); } }
/// (0x8004efc4)
pub fn empty_slots(w: &mut impl Host) { let (n, p) = (w.r32(SLOTS + 4), w.r32(SLOTS + 8)); for k in 0..n { w.w32(p + k * SLOT + 4, 0); } }
/// (0x8004effc)
pub fn has_speech(w: &mut impl Host, group: u32, number: u32) -> bool { let s = find_slot(w, group, number); s != 0 && w.r32(s + 4) != 0 }
/// (0x8004f03c)
pub fn play_speech(w: &mut impl Host, on: u32, group: u32, number: u32, k: u32) -> i32 {
    let s = find_slot(w, group, number);
    if s == 0 { return -1; }
    let (h, place) = (w.r32(s + 4), w.r32(s + 16));
    if h == 0 { return -1; }
    w.call(0x8004_f170, &[on, h.wrapping_add(8).wrapping_add(short(k).wrapping_mul(6)), place]);
    0
}
fn voice(w: &mut impl Host, volume: u16, pitch: u16, place: u32) {
    let t = w.push(0x40);
    for (a, v) in [(0, SPEECH_VOICE), (4, 0xff93), (0x1c, place), (0x24, 1), (0x28, 1), (0x2c, 3)] { w.w32(t + a, v); }
    for (a, v) in [(8, volume), (10, volume), (0x14, pitch), (0x30, 0), (0x32, 0), (0x34, 0), (0x36, 0), (0x38, 15)] { w.w16(t + a, v); }
    w.call(SET_VOICE, &[t]);
    w.pop(0x40);
}
/// (0x8004f0dc)
pub fn set_up_voice(w: &mut impl Host) { voice(w, 0x3fff, 0x1000, 0); }
/// Start or stop the speech voice; a clip that is playing gives way only to one of higher priority. (0x8004f170)
pub fn speak(w: &mut impl Host, on: u32, clip: u32, place: u32) {
    if on != 0 {
        let playing = w.call(0x8006_df5c, &[SPEECH_VOICE]);
        let priority = w.r16(clip);
        if playing == 1 && priority <= w.r16(PRIORITY) { return; }
        w.w16(PRIORITY, priority);
        w.w32(PLACE, place);
    }
    let (level, pitch, at) = (w.r32(0x8009_0760), w.r16(clip + 2), w.u16(clip + 4));
    voice(w, (level << 7) as u16, pitch, place.wrapping_add(at));
    w.call(SET_KEY, &[(on != 0) as u32, SPEECH_VOICE]);
}
/// A free slot of a group, or else the one whose place on the map is farthest away; it is emptied. (0x8004f268)
pub fn take_slot(w: &mut impl Host, group: u32) -> u32 {
    let me = w.r32(0x8007_e170);
    let (x, z) = (w.i32(me + 0x2c), w.i32(me + 0x34));
    let (n, list) = (w.r32(SLOTS + 4), w.r32(SLOTS + 8));
    let mut own = vec![];
    for k in 0..n { let s = list + k * SLOT; if w.r16(s) == group as u16 { own.push((s, w.r32(s + 4))); } }
    let mut found = own.iter().find(|s| s.1 == 0).map_or(0, |s| s.0);
    if found == 0 {
        let mut far = 0;
        for (s, h) in own {
            let v = w.u16(h);
            let dx = x.wrapping_sub((((v & 15) * 0x200 + 0x100) << 12) as i32).wrapping_abs();
            let dz = z.wrapping_sub((0x1ff_ffffu32.wrapping_sub(((v & 0xf0) * 0x20 + 0x100) << 12)) as i32).wrapping_abs();
            let d = dx.wrapping_add(dz).wrapping_sub(dx.min(dz) >> 1);
            if found == 0 || far < d { far = d; found = s; }
        }
    }
    if found != 0 {
        w.w32(found + 4, 0);
        if w.r32(found + 16) == w.r32(PLACE) { silence_speech(w); }
    }
    found
}
/// (0x8004f448)
pub fn find_slot(w: &mut impl Host, group: u32, number: u32) -> u32 {
    let (n, list) = (w.r32(SLOTS + 4), w.r32(SLOTS + 8));
    for k in 0..n {
        let s = list + k * SLOT;
        if w.r16(s) != group as u16 { continue; }
        let h = w.r32(s + 4);
        if h != 0 && w.u16(h) == short(number) { return s; }
    }
    0
}
/// Which program and notes make each sound of a part. (0x8004f630)
pub fn set_notes(w: &mut impl Host, part: u32) {
    for k in 0..0x42 { let n = NOTES + k * 0x18; for (a, v) in [(0, 0), (8, 0x3c), (12, 0x3c), (16, 0), (20, !0)] { w.w32(n + a, v); } }
    if part == 0 { for k in 0..10 { set_note(w, k, 0, 0x3c + k, 0x3c + k, 0, 0); } return; }
    // Program, lowest note, highest note, and the first control if the pitch follows a range.
    const MISSION: [(u8, u8, u8, i8); 0x42] = [
        (0, 0x2a, 0x3c, 0), (1, 0x2a, 0x3c, 0), (2, 0x18, 0x1d, 0), (2, 0x23, 0x28, 1), (2, 0x2e, 0x33, 2), (2, 0x39, 0x3f, 3), (2, 0x48, 0x4e, 4),
        (2, 0x4f, 0x59, 5), (2, 100, 0x6b, 7), (3, 0x18, 0x26, -1), (3, 0x27, 0x37, -1), (3, 0x38, 0x46, -1), (3, 0x49, 0x52, -1), (3, 0x58, 0x62, -1),
        (3, 99, 0x67, -1), (3, 0x68, 0x6c, -1), (4, 0x16, 0x17, -1), (4, 0x1e, 0x24, -1), (4, 0x26, 0x2e, -1), (4, 0x2f, 0x35, -1), (4, 0x36, 0x3d, -1),
        (4, 0x3e, 0x3f, -1), (4, 0x45, 0x4f, -1), (4, 0x50, 0x56, -1), (4, 0x57, 0x5c, -1), (4, 0x5e, 0x62, -1), (4, 100, 0x67, -1), (4, 0x68, 0x6c, -1),
        (5, 0x18, 0x18, -1), (5, 0x19, 0x19, 1), (5, 0x1a, 0x1a, 2), (5, 0x1b, 0x1b, -1), (5, 0x1c, 0x1c, -1), (5, 0x1d, 0x1d, -1), (5, 0x1e, 0x1e, -1),
        (5, 0x1f, 0x1f, -1), (5, 0x20, 0x20, -1), (5, 0x21, 0x21, -1), (6, 0x18, 0x18, -1), (6, 0x19, 0x19, -1), (6, 0x1a, 0x1a, -1), (6, 0x1b, 0x1b, -1),
        (6, 0x1c, 0x1c, -1), (6, 0x1d, 0x1d, -1), (6, 0x1e, 0x1e, -1), (6, 0x1f, 0x1f, -1), (7, 0x18, 0x18, -1), (7, 0x19, 0x19, -1), (7, 0x1a, 0x1a, -1),
        (7, 0x1b, 0x1b, -1), (7, 0x1c, 0x1c, -1), (7, 0x1d, 0x1d, -1), (7, 0x1e, 0x1e, -1), (7, 0x1f, 0x1f, -1), (7, 0x20, 0x20, -1), (7, 0x21, 0x21, -1),
        (7, 0x22, 0x22, -1), (7, 0x23, 0x23, 0xe), (7, 0x24, 0x24, 0xf), (8, 0x3c, 0x3c, -1), (9, 0, 0x7f, -1), (10, 0, 0x7f, -1), (11, 0x3c, 0x3c, -1),
        (12, 0, 0x7f, -1), (13, 0, 0x7f, -1), (14, 0, 0x7f, -1)];
    for (k, (p, low, high, control)) in MISSION.into_iter().enumerate() { set_note(w, k as u32, p as u32, low as u32, high as u32, (control >= 0) as u32, control.max(0) as u32); }
}
/// (0x8004ff34)
pub fn set_note(w: &mut impl Host, k: u32, program: u32, low: u32, high: u32, ranged: u32, control: u32) {
    let n = NOTES.wrapping_add(k.wrapping_mul(0x18));
    let (low, high) = (low & 0xff, high & 0xff);
    w.w32(n, program & 0xff); w.w32(n + 8, low); w.w32(n + 12, high);
    let (centre, control) = if ranged == 0 { (0, 0) } else { ((high as i32 - low as i32) * 0x80 / 256, control & 0xff) };
    w.set(n + 16, centre);
    w.w32(n + 4, control);
}
/// Silence all voices. (0x80050040)
pub fn silence(w: &mut impl Host) { w.call(SET_KEY, &[0, 0xff_ffff]); }
