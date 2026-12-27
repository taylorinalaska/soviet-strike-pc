//! The sound chip: its registers, its memory, and sharing out that memory. The chip is reached through four functions of `Host`.
//! Sending is done at once, so there is never anything to wait for.
//!
//! Registers are counted in halves: eight for each of 24 voices (volume left, right, pitch, start, two for the envelope, level now,
//! repeat place), then the ones below. Places in sound memory are given to the chip divided by eight.
//!
//! The list of rooms: place and size, with a mark in the place's top bits: free, or the end (what is left after all rooms).
use crate::host::Host;

const VOLUME: u32 = 0xc0;
const ECHO_VOLUME: u32 = 0xc2;
const START: u32 = 0xc4;
const RELEASE: u32 = 0xc6;
const NOISE: u32 = 0xca;
const ECHO: u32 = 0xcc;
const ECHO_PLACE: u32 = 0xd1;
const ALARM: u32 = 0xd2;
const PLACE: u32 = 0xd3;
const DATA: u32 = 0xd4;
const CONTROL: u32 = 0xd5;

const MODE: u32 = 0x8007_d000;
const ECHO_ON: u32 = 0x8007_d004;
const KEEP_ECHO: u32 = 0x8007_d008;
const ECHO_ROOM: u32 = 0x8007_d020;
/// Voices started and not stopped.
const HELD: u32 = 0x8007_d054;
const READY: u32 = 0x8007_d45c;
const NEXT: u32 = 0x8007_d464;
const BY_HAND: u32 = 0x8007_d480;
const IDLE: u32 = 0x8007_d498;
const ON_SENT: u32 = 0x8007_d49c;
const ROOMS: u32 = 0x8007_d4c0;
const LAST: u32 = 0x8007_d4c4;
const LIST: u32 = 0x8007_d4c8;

fn change(w: &mut impl Host, reg: u32, clear: u16, set: u16) { let v = w.sound_read(reg); w.sound_write(reg, v & !clear | set); }

/// The chip as after switching on.
pub fn reset(w: &mut impl Host) {
    for r in [VOLUME, VOLUME + 1, CONTROL] { w.sound_write(r, 0); }
    for (a, v) in [(BY_HAND, 0), (0x8007_d484, 0), (0x8007_d488, 2), (0x8007_d48c, 3), (0x8007_d490, 8), (0x8007_d494, 7)] { w.w32(a, v); }
    for (r, v) in [(0xd6, 4), (ECHO_VOLUME, 0), (ECHO_VOLUME + 1, 0), (RELEASE, 0xffff), (RELEASE + 1, 0xffff), (ECHO, 0), (ECHO + 1, 0)] { w.sound_write(r, v); }
    for r in [0xc8, 0xc9, NOISE, NOISE + 1, 0xd8, 0xd9, 0xda, 0xdb] { w.sound_write(r, 0); }
    // A block that repeats silence, for voices with nothing to play.
    w.w16(NEXT, 0x200);
    w.sound_write(PLACE, 0x200);
    for k in 0..8 { let v = w.r16(0x8007_d4a4 + k * 2); w.sound_write(DATA, v); }
    for v in 0..24 { for (r, x) in [(0, 0), (1, 0), (2, 0x3fff), (3, 0x200), (4, 0), (5, 0)] { w.sound_write(v * 8 + r, x); } }
    for r in [START, RELEASE] { w.sound_write(r, 0xffff); change(w, r + 1, 0, 0xff); }
    w.sound_write(CONTROL, 0xc000);
    w.w32(IDLE, 1);
    w.w32(ON_SENT, 0);
    w.w32(0x8007_d4a0, 0);
    w.w32(READY, 1);
    for a in [ECHO_ON, KEEP_ECHO, 0x8007_d010, 0x8007_d018, 0x8007_d01c, MODE, HELD] { w.w32(a, 0); }
    w.w32(0x8007_d014, 0);
    let place = w.r32(0x8007_d4cc);
    w.w32(ECHO_ROOM, place);
    w.sound_write(ECHO_PLACE, place as u16);
}

/// Share out sound memory in at most `n` rooms, listed at `list`. (0x8006c1a0)
pub fn share(w: &mut impl Host, n: i32, list: u32) -> i32 {
    if n < 1 { return 0; }
    w.w32(list, 0x4000_1010);
    w.w32(LAST, 0);
    w.set(ROOMS, n);
    w.w32(LIST, list);
    w.w32(list + 4, 0x7_eff0);
    n
}
const FREE: u32 = 0x8000_0000;
const END: u32 = 0x4000_0000;
const GONE: u32 = 0x2fff_ffff;
const AT: u32 = 0x0fff_ffff;
/// Join free rooms that touch, drop empty ones and put the list in order.
fn tidy(w: &mut impl Host) {
    let list = w.r32(LIST);
    let room = |k: i32| list.wrapping_add((k * 8) as u32);
    let last = w.i32(LAST);
    let mut k = 0;
    while k <= last {
        let p = room(k);
        if w.r32(p) & FREE != 0 {
            let mut n = k + 1;
            while w.r32(room(n)) == GONE { n += 1; }
            let q = room(n);
            let (a, b, size) = (w.r32(p), w.r32(q), w.r32(p + 4));
            if b & FREE != 0 && b & AT == (a & AT).wrapping_add(size) {
                w.w32(q, GONE);
                let more = w.r32(q + 4);
                w.w32(p + 4, size.wrapping_add(more));
                continue;
            }
        }
        k += 1;
    }
    for k in 0..=last { if w.r32(room(k) + 4) == 0 { w.w32(room(k), GONE); } }
    for k in 0..=last {
        let p = room(k);
        if w.r32(p) & END != 0 { break; }
        for n in k + 1..=last {
            let q = room(n);
            let (a, b) = (w.r32(p), w.r32(q));
            if b & END != 0 { break; }
            if b & AT < a & AT {
                let (x, y) = (w.r32(p + 4), w.r32(q + 4));
                w.w32(p, b); w.w32(p + 4, y); w.w32(q, a); w.w32(q + 4, x);
            }
        }
    }
    for k in 0..=last {
        let p = room(k);
        let a = w.r32(p);
        if a & END != 0 { break; }
        if a == GONE {
            let (x, y) = (w.r32(room(last)), w.r32(room(last) + 4));
            w.w32(p, x); w.w32(p + 4, y);
            w.set(LAST, k);
            break;
        }
    }
    for k in (0..w.i32(LAST)).rev() {
        let p = room(k);
        let a = w.r32(p);
        if a & FREE == 0 { return; }
        w.w32(p, a & AT | END);
        let (size, more) = (w.r32(p + 4), w.i32(LAST));
        let more = w.r32(room(more) + 4);
        w.set(LAST, k);
        w.w32(p + 4, size.wrapping_add(more));
    }
}
/// Room for so many bytes of sound: its place, or -1. (0x8006c1f4)
pub fn take(w: &mut impl Host, size: u32) -> u32 {
    let kept = if w.r32(KEEP_ECHO) == 0 { 0 } else { 0x1_0000u32.wrapping_sub(w.r32(ECHO_ROOM)) << 3 };
    let size = (if size & !7 != 0 { size.wrapping_add(7) } else { size }) >> 3 << 3;
    let list = w.r32(LIST);
    let mut found = 0;
    if w.r32(list) & END == 0 {
        tidy(w);
        let n = w.i32(ROOMS);
        let Some(k) = (0..n).find(|k| { let p = list + *k as u32 * 8; let a = w.r32(p); a & END != 0 || a & FREE != 0 && size <= w.r32(p + 4) }) else { return !0 };
        found = k;
    }
    let p = list + found as u32 * 8;
    let (a, room) = (w.r32(p), w.r32(p + 4));
    if a & END == 0 {
        let (n, last) = (w.i32(ROOMS), w.i32(LAST));
        if size < room && last < n {
            let q = list + last as u32 * 8;
            let old = [w.r32(q), w.r32(q + 4)];
            w.w32(q, size.wrapping_add(a) | FREE); w.w32(q + 4, room - size);
            w.set(LAST, last + 1);
            w.w32(q + 8, old[0]); w.w32(q + 12, old[1]);
        }
        w.w32(p + 4, size);
        let a = w.r32(p);
        w.w32(p, a & AT);
    } else {
        if found >= w.i32(ROOMS) || size > room.wrapping_sub(kept) { return !0; }
        w.set(LAST, found + 1);
        w.w32(p + 8, (a & AT).wrapping_add(size) | END); w.w32(p + 12, room.wrapping_sub(size));
        w.w32(p + 4, size);
        w.w32(p, a & AT);
    }
    tidy(w);
    w.r32(p)
}
/// (0x8006c7bc)
pub fn give_back(w: &mut impl Host, place: u32) {
    let (n, list) = (w.i32(ROOMS), w.r32(LIST));
    for k in 0..n.max(0) as u32 {
        let a = w.r32(list + k * 8);
        if a & END != 0 { break; }
        if a == place { w.w32(list + k * 8, place | FREE); break; }
    }
    tidy(w);
}

fn choose_voices(w: &mut impl Host, on: u32, voices: u32, reg: u32) -> u32 {
    let (lo, hi) = (w.sound_read(reg), w.sound_read(reg + 1));
    let (v, now) = (voices & 0xff_ffff, lo as u32 | (hi as u32 & 0xff) << 16);
    match on {
        0 => { w.sound_write(reg, lo & !(v as u16)); w.sound_write(reg + 1, hi & !((v >> 16) as u16)); now & !v }
        1 => { w.sound_write(reg, lo | v as u16); w.sound_write(reg + 1, hi | (v >> 16) as u16); now | v }
        _ => now,
    }
}
/// Voices that make noise instead of playing samples.
pub fn noise_voices(w: &mut impl Host, on: u32, voices: u32) -> u32 { choose_voices(w, on, voices, NOISE) }
/// Voices that are sent to the echo too. (0x8006d4a8)
pub fn echo_voices(w: &mut impl Host, on: u32, voices: u32) -> u32 { choose_voices(w, on, voices, ECHO) }
/// Switch the echo off; the game never has it on. (0x800657d0)
pub fn no_echo(w: &mut impl Host) { w.w32(ECHO_ON, 0); change(w, CONTROL, 0x80, 0); }

/// Alarm when the chip gets to the chosen place. (0x8006d67c)
pub fn alarm(w: &mut impl Host, on: u32) -> u32 {
    if on == 0 || on == 3 { change(w, CONTROL, 0x40, 0); }
    if on == 1 || on == 3 { change(w, CONTROL, 0, 0x40); }
    on
}
fn round(place: u32) -> u32 { if place % 8 != 0 { (place + 8) & !7 } else { place } }
/// (0x8006d7ac)
pub fn alarm_place(w: &mut impl Host, place: u32) -> u32 {
    if place >= 0x7_fff9 { return 0; }
    let p = round(place);
    w.sound_write(ALARM, (p >> 3) as u16);
    p
}
/// Start or stop voices. (0x8006d854)
pub fn key(w: &mut impl Host, on: u32, voices: u32) {
    let reg = match on { 0 => { w.bits(HELD, voices, 0); RELEASE } 1 => { w.bits(HELD, 0, voices); START } _ => return };
    w.sound_write(reg, voices as u16);
    w.sound_write(reg + 1, (voices >> 16) as u16 & 0xff);
}
/// Of the first of the given voices: 0 silent, 1 playing, 2 fading, 3 ended by itself. (0x8006df5c)
pub fn status(w: &mut impl Host, voices: u32) -> i32 {
    let v = voices.trailing_zeros();
    if v >= 24 { return -1; }
    let loud = w.sound_read(v * 8 + 6) != 0;
    match (w.r32(HELD) >> v & 1 != 0, loud) { (false, l) => (l as i32) << 1, (true, true) => 1, (true, false) => 3 }
}
/// Set up voices: which ones, what of it (+4), volumes (+8, +10), pitch (+20), start (+28), kinds and rates of the envelope.
/// Volumes that slide, pitches given as notes, ready-made envelopes and repeat places are left out: the game has none. (0x8006d8cc)
pub fn set_voice(w: &mut impl Host, t: u32) {
    let (voices, what) = (w.r32(t), w.r32(t + 4));
    for v in (0..24).filter(|v| voices >> v & 1 != 0) {
        let r = v * 8;
        if what & 0x10 != 0 { let x = w.r16(t + 0x14); w.sound_write(r + 2, x); }
        if what & 0x80 != 0 { let x = round(w.r32(t + 0x1c)); w.sound_write(r + 3, (x >> 3) as u16); }
        if what & 0x800 != 0 {
            let slow = if what & 0x100 != 0 && w.r32(t + 0x24) == 5 { 0x80 } else { 0 };
            let x = w.r16(t + 0x30).min(0x7f);
            change(w, r + 4, 0xff00, (x | slow) << 8);
        }
        if what & 0x1000 != 0 { let x = w.r16(t + 0x32).min(15); change(w, r + 4, 0xf0, x << 4); }
        if what & 0x8000 != 0 { let x = w.r16(t + 0x38).min(15); change(w, r + 4, 0xf, x); }
        if what & 0x2000 != 0 {
            let kind = if what & 0x200 == 0 { 0 } else { match w.r32(t + 0x28) { 1 => 0, 5 => 0x200, 7 => 0x300, _ => 0x100 } };
            let x = w.r16(t + 0x34).min(0x7f);
            change(w, r + 5, 0xffc0, (x | kind) << 6);
        }
        if what & 0x4000 != 0 {
            let kind = if what & 0x400 != 0 && w.r32(t + 0x2c) == 7 { 0x20 } else { 0 };
            let x = w.r16(t + 0x36).min(0x1f);
            change(w, r + 5, 0x3f, x | kind);
        }
        for side in 0..2 { if what >> side & 1 != 0 { let x = w.r16(t + 8 + side * 2); w.sound_write(r + side, x & 0x7fff); } }
    }
}
/// Set the volumes named in the first word: of everything (+4, +6), of the disc (+16, +18; then echo and whether it is heard at all)
/// and of the outside input (+28, +30, the same). Volumes that slide are left out: the game has none. (0x8006e294)
pub fn set_volume(w: &mut impl Host, t: u32) {
    let what = w.r32(t);
    for side in 0..2 { if what >> side & 1 != 0 { let x = w.r16(t + 4 + side * 2); w.sound_write(VOLUME + side, x & 0x7fff); } }
    for (bit, from, reg, on) in [(6, 16, 0xd8, 1), (10, 28, 0xda, 2)] {
        for side in 0..2 { if what >> (bit + side) & 1 != 0 { let x = w.r16(t + from + side * 2); w.sound_write(reg + side, x); } }
        for (k, flag) in [(0, on << 2), (1, on)] {
            if what >> (bit + 2 + k) & 1 != 0 { let set = w.r32(t + from + 4 + k * 4) != 0; change(w, CONTROL, flag, if set { flag } else { 0 }); }
        }
    }
}
/// No sound at all. (0x800611d8)
pub fn silence(w: &mut impl Host, on: u32) { match on & 0xff { 0 => change(w, CONTROL, 0, 0x4000), 1 => change(w, CONTROL, 0x4000, 0), _ => {} } }
/// Whether sound from the disc (0) or outside (1) is heard (0) or gets an echo (1). (0x80061268)
pub fn hear(w: &mut impl Host, which: u32, what: u32, on: u32) {
    let flag = match (which & 0xff, what & 0xff) { (0, 0) => 1, (0, 1) => 4, (1, 0) => 2, (1, 1) => 8, _ => return };
    change(w, CONTROL, flag, if on & 0xff != 0 { flag } else { 0 });
}
/// Volume of sound from the disc (0) or outside (1), to 127. (0x800612fc)
pub fn set_disc_loudness(w: &mut impl Host, which: u32, left: u32, right: u32) {
    let reg = match which & 0xff { 0 => 0xd8, 1 => 0xda, _ => return };
    for (side, v) in [left, right].into_iter().enumerate() { w.sound_write(reg + side as u32, ((v as i16 as i32).min(0x7f) * 0x7fff / 0x7f) as u16); }
}
/// Volumes for playing the disc: everything as well, if it was off. The drive's own mixer keeps left and right apart. (0x80070640)
pub fn usual_disc_loudness(w: &mut impl Host) -> u32 {
    if w.sound_read(0xdc) == 0 && w.sound_read(0xdd) == 0 { for r in [VOLUME, VOLUME + 1] { w.sound_write(r, 0x3fff); } }
    for r in [0xd8, 0xd9] { w.sound_write(r, 0x3fff); }
    w.sound_write(CONTROL, 0xc001);
    0
}
/// (0x80061218)
pub fn set_loudness(w: &mut impl Host, left: u32, right: u32) {
    for (side, v) in [left, right].into_iter().enumerate() { w.sound_write(VOLUME + side as u32, v.wrapping_mul(0x81) as u16 & 0x7fff); }
}
/// (0x80061158)
pub fn loudness(w: &mut impl Host, to: u32) {
    for side in 0..2 { let v = (w.sound_read(VOLUME + side) << 1) as i16 as i32 >> 1; w.w16(to + side * 2, (v / 0x81) as u16); }
}

/// Bytes really moved: whole blocks of 64.
fn blocks(n: u32) -> u32 { n.div_ceil(64) * 64 }
fn moved(w: &mut impl Host) { let f = w.r32(ON_SENT); if f == 0 { w.w32(IDLE, 0); } else { w.interrupt(f); } }
/// Send bytes to the chosen place in sound memory. (0x8006e050)
pub fn send(w: &mut impl Host, from: u32, bytes: u32) -> u32 {
    let bytes = bytes.min(0x7_f000);
    let place = w.r16(NEXT);
    w.sound_write(PLACE, place);
    let n = if w.r32(BY_HAND) == 0 { blocks(bytes) } else { bytes };
    let data: Vec<u8> = (0..n).map(|k| w.r8(from + k)).collect();
    w.sound_send(&data);
    moved(w);
    bytes
}
/// Fetch bytes from the chosen place. (0x8006dff0)
pub fn fetch(w: &mut impl Host, to: u32, bytes: u32) -> u32 {
    let bytes = bytes.min(0x7_f000);
    let place = w.r16(NEXT);
    w.sound_write(PLACE, place);
    for (k, v) in w.sound_take(blocks(bytes)).into_iter().enumerate() { w.w8(to + k as u32, v); }
    moved(w);
    bytes
}
/// (0x8006e0b0)
pub fn set_place(w: &mut impl Host, place: u32) -> u32 { w.w16(NEXT, (round(place) >> 3) as u16); place }
/// (0x8006e0ec)
pub fn place(w: &mut impl Host) -> u32 { w.u16(NEXT) << 3 }
/// (0x8006e104)
pub fn set_mode(w: &mut impl Host, mode: u32) -> u32 { let v = (mode == 1) as u32; w.w32(BY_HAND, v); w.w32(MODE, mode); v }
/// (0x8006e138)
pub fn mode(w: &mut impl Host) -> u32 { let v = (w.r32(BY_HAND) == 1) as u32; w.w32(MODE, v); v }
/// Is everything sent? (0x8006e17c)
pub fn sent(w: &mut impl Host, _wait: u32) -> u32 { if w.r32(MODE) != 1 { w.w32(IDLE, 1); } 1 }
/// What to call when something is sent; the one before. (0x8006e234)
pub fn on_sent(w: &mut impl Host, f: u32) -> u32 { let old = w.r32(ON_SENT); w.w32(ON_SENT, f); old }
pub fn set_busy(w: &mut impl Host, on: bool) { w.w32(IDLE, !on as u32); }
pub fn busy(w: &mut impl Host) -> bool { w.r32(IDLE) == 0 }
