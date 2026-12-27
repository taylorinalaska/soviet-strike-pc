//! Long recordings: speech clips from the twelve AXA files, and the music of the credits, an audio track of the disc.
//! The original let the drive play them. Here they are decoded to samples at once and handed to the sound output.
//!
//! An AXA file holds 32 clips side by side: of every 32 sectors the first belongs to clip 1, and so on. A sector has
//! 18 groups of 128 bytes with eight units of 28 packed samples.
use crate::{files, host::Host};

/// Decoded sound: left and right, 44100 times a second.
pub type Samples = Vec<[i16; 2]>;

// Sound library: level of recordings, whether they are heard, no sound at all, level of everything.
const LEVEL: u32 = 0x8006_12fc;
const HEARD: u32 = 0x8006_1268;
const SILENT: u32 = 0x8006_11d8;
const VOLUME: u32 = 0x8006_1218;
const GET_VOLUME: u32 = 0x8006_1158;
const USUAL_LEVEL: u32 = 0x8007_0640;
/// Whether the player is in use, and where the game wants to see 1 while a clip plays.
const OPEN: u32 = 0x8007_e4d8;
const STATE: u32 = 0x8007_e4f8;
/// The game's own such place.
const PLAYING: u32 = 0x8007_e1cc;
/// Per file: its name, then for 32 clips a name of 26 bytes and a length in rows of 32 sectors.
const FILES: u32 = 0x8007_b1a0;
const FILE_COUNT: u32 = 12;
const CLIPS: u32 = 32;

/// Weights that make 7 samples at 44100 a second out of 6 at 37800.
const BETWEEN: [[i32; 29]; 7] = [
    [0,0,0,0,0,-0x2,0xa,-0x22,0x41,-0x54,0x34,0x9,-0x10a,0x400,-0xa78,0x234c,0x6794,-0x1780,0xbcd,-0x623,0x350,-0x16d,0x6b,0xa,-0x10,0x11,-0x8,0x3,-0x1],
    [0,0,0,-0x2,0,0x3,-0x13,0x3c,-0x4b,0xa2,-0xe3,0x132,-0x43,-0x267,0xc9d,0x74bb,-0x11b4,0x9b8,-0x5bf,0x372,-0x1a8,0xa6,-0x1b,0x5,0x6,-0x8,0x3,-0x1,0],
    [0,0,-0x1,0x3,-0x2,-0x5,0x1f,-0x4a,0xb3,-0x192,0x2b1,-0x39e,0x4f8,-0x5a6,0x7939,-0x5a6,0x4f8,-0x39e,0x2b1,-0x192,0xb3,-0x4a,0x1f,-0x5,-0x2,0x3,-0x1,0,0],
    [0,-0x1,0x3,-0x8,0x6,0x5,-0x1b,0xa6,-0x1a8,0x372,-0x5bf,0x9b8,-0x11b4,0x74bb,0xc9d,-0x267,-0x43,0x132,-0xe3,0xa2,-0x4b,0x3c,-0x13,0x3,0,-0x2,0,0,0],
    [-0x1,0x3,-0x8,0x11,-0x10,0xa,0x6b,-0x16d,0x350,-0x623,0xbcd,-0x1780,0x6794,0x234c,-0xa78,0x400,-0x10a,0x9,0x34,-0x54,0x41,-0x22,0xa,-0x1,0,0x1,0,0,0],
    [0x2,-0x8,0x10,-0x23,0x2b,0x1a,-0xeb,0x27b,-0x548,0xafa,-0x16fa,0x53e0,0x3c07,-0x1249,0x80e,-0x347,0x15b,-0x44,-0x17,0x46,-0x23,0x11,-0x5,0,0,0,0,0,0],
    [-0x5,0x11,-0x23,0x46,-0x17,-0x44,0x15b,-0x347,0x80e,-0x1249,0x3c07,0x53e0,-0x16fa,0xafa,-0x548,0x27b,-0xeb,0x1a,0x2b,-0x23,0x10,-0x8,0x2,0,0,0,0,0,0],
];

/// Unpack sound from sectors of an audio track with packed samples, given whole.
pub fn unpack(sectors: impl Iterator<Item = [u8; 2352]>) -> Samples {
    let mut out = vec![];
    let mut last = [[0i32; 2]; 2];
    let mut line = [[0i32; 32]; 2];
    let mut at = 0usize;
    for b in sectors {
        // Kind of sound: two sides, half the rate, 8-bit samples. Anything but sound is passed over.
        if b[18] & 0x44 != 0x44 { continue; }
        let (sides, half, wide) = (b[19] & 1 != 0, b[19] & 4 != 0, b[19] & 16 != 0);
        for group in b[24..24 + 18 * 128].chunks(128) {
            let mut got = [vec![], vec![]];
            for unit in 0..if wide { 4 } else { 8 } {
                let head = group[4 + unit];
                let shift = if head & 15 > 12 { 9 } else { head & 15 };
                let (one, two) = [(0, 0), (60, 0), (115, -52), (98, -55)][(head >> 4 & 3) as usize];
                let side = if sides { unit & 1 } else { 0 };
                for k in 0..28 {
                    let v = if wide { group[16 + k * 4 + unit] } else { group[16 + k * 4 + unit / 2] >> (unit % 2 * 4) << 4 };
                    let was = last[side];
                    let v = (((v as i8 as i32) << 8 >> shift) + ((was[0] * one + was[1] * two + 32) >> 6)).clamp(-32768, 32767);
                    last[side] = [v, was[0]];
                    got[side].push(v);
                }
            }
            if !sides { got[1] = got[0].clone(); }
            for k in 0..got[0].len() { for _ in 0..if half { 2 } else { 1 } {
                for c in 0..2 { line[c][at & 31] = got[c][k]; }
                at += 1;
                if at % 6 != 0 { continue; }
                for t in &BETWEEN {
                    out.push([0, 1].map(|c: usize| (1..30).map(|i| (line[c][at.wrapping_sub(i) & 31] * t[i - 1]) >> 15).sum::<i32>().clamp(-32768, 32767) as i16));
                }
            } }
        }
    }
    out
}
fn silence(w: &mut impl Host) {
    w.stop_samples();
    w.call(LEVEL, &[0, 0, 0]);
    w.call(SILENT, &[0]);
    let state = w.r32(STATE);
    if state != 0 && w.r32(state) == 1 { w.w32(state, 0); }
}
/// Play clip `k` (from 1) of a file; `state` becomes 1, and 0 at the end.
fn start(w: &mut impl Host, file: u32, k: u32, rows: u32, state: u32) {
    let f = files::open(w, file, 1);
    if f < 0 { return; }
    let (place, bytes) = files::place(w, f as u32);
    files::close(w, f as u32);
    w.call(HEARD, &[0, 0, 1]);
    w.call(SILENT, &[0]);
    w.call(VOLUME, &[0x7f, 0x7f]);
    silence(w);
    // A clip's sectors carry its number, so they are told by that and not by counting.
    let mut sectors = vec![];
    for n in 0..(rows * CLIPS).min(bytes / 2048) { let b = w.raw_sector(place, n); if b[17] as u32 == k { sectors.push(b); } }
    w.w32(OPEN, 1);
    w.w32(STATE, state);
    w.call(LEVEL, &[0, 0x7fff, 0x7fff]);
    w.call(SILENT, &[0]);
    w.w32(state, 1);
    w.play_samples(unpack(sectors.into_iter()));
}
fn record(w: &mut impl Host, file: u32) -> u32 { w.r32(FILES + file * 4) }
/// Play a clip by its numbers. (0x800567f4)
pub fn play(w: &mut impl Host, k: u32, file: u32, state: u32) {
    if k == 0 || k > CLIPS || file >= FILE_COUNT { return; }
    let r = record(w, file);
    let rows = w.u16(r + 0x34 + (k - 1) * 0x1c);
    start(w, r, k, rows, state);
}
/// Play a clip by its name. (0x80056884)
pub fn play_named(w: &mut impl Host, name: u32, state: u32) {
    for file in 0..FILE_COUNT {
        let r = record(w, file);
        for k in 0..CLIPS {
            let p = r + 0x1a + k * 0x1c;
            let mut n = 0;
            while w.r8(name + n) == w.r8(p + n) { if w.r8(p + n) == 0 { return play(w, k + 1, file, state); } n += 1; }
        }
    }
}
/// See whether the clip is over. (0x800568c0)
pub fn step(w: &mut impl Host) {
    if w.r32(PLAYING) == 1 { let state = w.r32(STATE); if state != 0 && w.r32(state) != 0 && !w.samples_left() { silence(w); } }
    if w.r32(PLAYING) == 0 { stop(w); }
}
/// (0x8005660c)
pub fn stop(w: &mut impl Host) { silence(w); w.w32(OPEN, 0); }

/// The credits' music: whether it plays, and the level from before.
const MUSIC_ON: u32 = 0x800a_4f20;
/// What it says while the music is played from here; the original has 1 there while the drive plays.
const DECODED: u32 = 2;
const MUSIC_VOLUME: u32 = 0x800a_5970;
/// Not zero once it is over; the credits then start it again.
const MUSIC_ENDED: u32 = 0x800a_4f24;
/// Start the credits' music, from the first of two files there is. (0x8009e800 in the menus)
pub fn start_music(w: &mut impl Host) {
    let Some(f) = [0x8009_8280u32, 0x8009_8290].into_iter().map(|name| files::open_in(w, name, 1, 0x8009_828c)).find(|f| *f >= 0) else { return };
    let (place, bytes) = files::place(w, f as u32);
    files::close(w, f as u32);
    w.call(USUAL_LEVEL, &[]);
    w.call(GET_VOLUME, &[MUSIC_VOLUME]);
    w.call(VOLUME, &[0x7f, 0x7f]);
    w.w32(MUSIC_ENDED, 0);
    w.w32(MUSIC_ON, DECODED);
    // The drive's mixer was set to nearly twice the usual level for this. The last second is left out.
    let mut all = vec![];
    let louder = |a: u8, b: u8| (i16::from_le_bytes([a, b]) as i32 * 0xff >> 7).clamp(-32768, 32767) as i16;
    for n in 0..(bytes / 2048).saturating_sub(75) { all.extend(w.raw_sector(place, n).chunks(4).map(|b| [louder(b[0], b[1]), louder(b[2], b[3])])); }
    w.play_samples(all);
}
/// Each frame of the credits.
pub fn step_music(w: &mut impl Host) { if w.r32(MUSIC_ON) == DECODED && !w.samples_left() { w.w32(MUSIC_ENDED, 1); } }
/// (0x8009e76c in the menus)
pub fn stop_music(w: &mut impl Host) {
    if w.r32(MUSIC_ON) == 0 { return; }
    w.stop_samples();
    w.call(USUAL_LEVEL, &[]);
    let (left, right) = (w.i16(MUSIC_VOLUME), w.i16(MUSIC_VOLUME + 2));
    w.call(VOLUME, &[left as u32, right as u32]);
    w.w32(MUSIC_ON, 0);
}
