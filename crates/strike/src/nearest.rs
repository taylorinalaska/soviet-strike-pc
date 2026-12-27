//! The short list of nearest threats shown and heard around the player.
//!
//! Records are 36 bytes: object, sound, kind, loudness, priority, x, z, next refresh, expiry, flags.
//! One table holds candidates, the other those whose sound is playing.
use crate::{host::Host, list, math, object::{KIND, POS}};

const PLAYING: u32 = 0x8008_3e34;
const CANDIDATES: u32 = 0x8008_3e40;
const TICK: u32 = 0x8007_e3a8;
const CLOCK: u32 = 0x8007_e694;
const SOUND: u32 = 0x8002_4dcc;

/// Whether the second record's object is at least as close to the camera. (0x8003a680)
pub fn closer(w: &mut impl Host, p: u32, q: u32) -> bool {
    let (cx, cz) = (w.i32(0x8007_e748), w.i32(0x8007_e74c));
    let mut d = |p: u32| { let o = w.r32(p); let v = w.vec(o + POS); math::rough_distance(v[0], v[2], cx, cz) };
    let (first, second) = (d(p), d(q));
    second <= first
}
/// Add an object, in order of distance, or first of all when `urgent`. (0x8003a0d4)
///
/// The original leaves the refresh time and spare flag bits unset; here they are zero.
pub fn offer(w: &mut impl Host, o: u32, kind: u32, loud: u32, urgent: u32) {
    let find = |w: &mut _| { let (t, n) = (Host::r32(w, CANDIDATES), Host::i32(w, CANDIDATES + 4)); (0..n).find(|k| Host::r32(w, t + *k as u32 * 36) == o) };
    if let Some(k) = find(w) { list::delete_record(w, CANDIDATES, k); }
    let (pos, tick) = (w.vec(o + POS), w.r32(TICK));
    let f = w.push(0x60);
    let rec = f + 0x10;
    let life = if urgent == 0 { 0x16 } else { 1 };
    for (k, v) in [o, 0, kind, loud, pos[0] as u32, pos[2] as u32, 0, tick.wrapping_add(life), (urgent != 0) as u32].into_iter().enumerate() { w.w32(rec + k as u32 * 4, v); }
    let mut k = 0;
    while k < w.i32(CANDIDATES + 4) {
        let t = w.r32(CANDIDATES);
        if urgent != 0 || closer(w, t + k as u32 * 36, rec) {
            let n = w.i32(CANDIDATES + 4);
            if n == w.i32(CANDIDATES + 8) { list::delete_record(w, CANDIDATES, n - 1); }
            break;
        }
        k += 1;
    }
    list::insert_record(w, CANDIDATES, rec, k);
    w.pop(0x60);
}
/// An enemy offers itself by its class. (0x800498a0)
pub fn offer_enemy(w: &mut impl Host, o: u32) -> u32 {
    let d = w.r32(o + 0x10);
    let k = (w.r32(d + 0x20) & 0x1c) >> 2;
    if k != 0 { offer(w, o, k + 1, 200, 0); }
    0
}
/// Work out loudness from distance. (0x8003a92c)
pub fn set_loudness(w: &mut impl Host, rec: u32) {
    let f = w.push(0x28);
    let o = w.r32(rec);
    let m = { let k = w.r32(o + KIND); w.r32(k + 0x58) };
    w.call(m, &[o, 0x2c, f + 0x10, 0]);
    let v = w.vec(f + 0x10);
    w.pop(0x28);
    w.set(rec + 12, (math::rough_distance(v[0], v[2], 0, 0) >> 4).clamp(0, 0xff));
}
/// Drop old candidates, then stop, refresh and start sounds to match the list. (0x8003a268)
pub fn update(w: &mut impl Host) {
    let mut k = 0;
    while k < w.i32(CANDIDATES + 4) {
        let r = w.r32(CANDIDATES) + k as u32 * 36;
        if w.r32(r + 0x1c) <= w.r32(TICK) { list::delete_record(w, CANDIDATES, k); } else { k += 1; }
    }
    let mut k = 0;
    while k < w.i32(PLAYING + 4) {
        let p = w.r32(PLAYING) + k as u32 * 36;
        let n = w.i32(CANDIDATES + 4).min(w.i32(PLAYING + 8));
        let base = w.r32(CANDIDATES);
        let (o, kind) = (w.r32(p), w.r32(p + 8));
        let found = (0..n).map(|i| base + i as u32 * 36).find(|c| w.r32(*c) == o && w.r32(*c + 8) == kind);
        let voice = w.r32(p + 4);
        let Some(c) = found else {
            w.call(SOUND, &[0x1d, 10, voice, 0]);
            list::delete_record(w, PLAYING, k);
            continue;
        };
        w.w32(c + 4, voice);
        let (x, z) = (w.r32(c + 16), w.r32(c + 20));
        if w.r32(p + 0x20) & 1 == 0 && (w.r32(p + 16) != x || w.r32(p + 20) != z || w.r32(p + 24) < w.r32(CLOCK)) {
            set_loudness(w, p);
            let (x, z) = (w.r32(c + 16), w.r32(c + 20));
            w.w32(p + 16, x);
            w.w32(p + 20, z);
            let loud = w.r32(p + 12);
            w.call(SOUND, &[0x1e, 0xe, 0, 10, voice, 0xf, x, 0x10, z, 0xb, loud, 0]);
            let t = w.r32(CLOCK);
            w.w32(p + 24, t + 0x1e);
        }
        k += 1;
    }
    let mut k = 0;
    while k < w.i32(CANDIDATES + 4) && w.i32(PLAYING + 4) < w.i32(PLAYING + 8) {
        let c = w.r32(CANDIDATES) + k as u32 * 36;
        if w.r32(c + 4) == 0 {
            set_loudness(w, c);
            let [kind, x, z, loud] = [8, 16, 20, 12].map(|o| w.r32(c + o));
            let voice = w.call(SOUND, &[0x1c, 0xe, 0, 8, kind, 0xf, x, 0x10, z, 0xb, loud, 0]);
            w.w32(c + 4, voice);
            let t = w.r32(CLOCK);
            w.w32(c + 24, t + 0x1e);
            if voice != 0 { let n = w.i32(PLAYING + 4); list::insert_record(w, PLAYING, c, n); }
        }
        k += 1;
    }
    w.add(TICK, 1);
}
