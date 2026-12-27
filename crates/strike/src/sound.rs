//! Commands to the sound code. Those that need an answer run at once; the rest are queued.
use crate::{host::Host, list};

/// Banks and voices.
const LOAD_BANK: u32 = 0x8002_5d58;
const PLAYING: u32 = 0x8008_88a8;

fn option(w: &mut impl Host, table: u32, key: u32) -> Option<u32> {
    let mut p = table;
    loop { let k = w.r32(p); if k == 0 { return None; } if k == key { return Some(w.r32(p + 4)); } p += 8; }
}
/// Carry out a command. Its options are (key, value) pairs ended by a zero key. (0x80024dcc)
pub fn command(w: &mut impl Host, what: u32, options: u32) -> u32 {
    let mut get = |k: u32| option(w, options, k).unwrap_or(0);
    let short = |v: u32| v as i16 as i32 as u32;
    match what {
        1 => { let v = get(0x19); w.call(0x8004_e2dc, &[v]); }
        2 => { let v = get(0x19); w.call(0x8002_74a4, &[v]); w.w32(0x8007_e788, v); }
        3 => { let v = get(0x19); let v = w.call(0x8002_7414, &[v]); w.w32(0x8007_e658, v); }
        5 => { let bank = option(w, options, 1).unwrap_or(1); return w.call(LOAD_BANK, &[bank]); }
        6 | 8 => { w.call(0x8002_5e54, &[]); }
        7 => return w.call(LOAD_BANK, &[0]),
        9 => {
            let (k, at, size) = (get(2) & 0xffff, get(5), get(6));
            return if k < 2 && at != 0 { w.call(0x8004_ee7c, &[k, at, size]) } else { !0 };
        }
        10 => { let (a, b) = (get(2), get(3)); w.call(0x8004_ef8c, &[short(a), short(b)]); }
        11 => { let (a, b) = (get(2), get(3)); return w.call(0x8004_effc, &[short(a), short(b)]); }
        12 | 13 => {
            if w.call(0x8004_e304, &[1]) == 0 { return 0; }
            let [a, b, c, after] = [2, 3, 4, 7].map(|k| option(w, options, k).unwrap_or(0));
            let r = w.call(0x8004_f03c, &[(what == 12) as u32, short(a), short(b), short(c)]);
            if r as i32 >= 0 { w.w32(0x8007_e724, after); }
            return r;
        }
        14 => { w.call(0x8004_ed6c, &[]); }
        0x1c => return play(w, options),
        0x1d => {
            let id = get(10);
            let s = playing(w, id);
            if s != 0 {
                let voice = w.r32(s + 8);
                w.call(0x8004_ea18, &[voice]);
                w.w32(s + 4, 0);
                let voice = w.r32(s + 8);
                send(w, 0x26, &[10, voice, 0]);
            }
        }
        0x23 => w.w32(0x8007_e5f0, 1),
        0x24 => w.w32(0x8007_e5f0, 0),
        _ => return list::send_message(w, what, options) as u32,
    }
    0
}
fn send(w: &mut impl Host, what: u32, words: &[u32]) -> i32 {
    let size = (words.len() as u32 * 4 + 7) & !7;
    let t = w.push(size);
    for (k, v) in words.iter().enumerate() { w.w32(t + k as u32 * 4, *v); }
    let r = list::send_message(w, what, t);
    w.pop(size);
    r
}
/// Start a sound that can be changed or stopped later, and return its id.
fn play(w: &mut impl Host, options: u32) -> u32 {
    let placed = option(w, options, 14).unwrap_or(1);
    let r = w.push(0x20);
    let heard = w.call(0x8002_59a4, &[options, r + 0x10, r + 0x14, r + 0x18, placed]);
    let (volume, pan, pitch) = (w.r32(r + 0x10), w.r32(r + 0x14), w.r32(r + 0x18));
    w.pop(0x20);
    if placed != 0 && heard == 0 { return 0; }
    let s = new_playing(w);
    if s == 0 { return 0; }
    let number = option(w, options, 8).unwrap_or(0);
    let group = option(w, options, 11).unwrap_or(0);
    let mut sample = w.call(0x8004_ffd4, &[number, group]);
    if pitch != 0x1_0000 { sample = w.call(0x8004_f58c, &[sample, pitch]); }
    let voice = w.call(0x8004_e9ec, &[]);
    w.w32(s + 8, voice);
    if (voice as i32) < 0 { w.w32(s + 4, 0); return 0; }
    let id = w.r32(s + 4);
    w.w32(s, number);
    if send(w, 0x25, &[10, id, 0x18, sample, 0x19, volume, 0x1a, pan, 0]) < 0 {
        let voice = w.r32(s + 8);
        w.call(0x8004_ea18, &[voice]);
        w.w32(s + 4, 0);
        return 0;
    }
    id
}
/// Record of a playing sound: number, id, voice. (0x800266a0)
pub fn playing(w: &mut impl Host, id: u32) -> u32 { (0..5).map(|k| PLAYING + k * 12).find(|s| w.r32(s + 4) == id).unwrap_or(0) }
/// (0x80026658)
pub fn new_playing(w: &mut impl Host) -> u32 {
    const NEXT_ID: u32 = 0x8007_e700;
    let s = playing(w, 0);
    if s != 0 { let id = w.r32(NEXT_ID); w.w32(s + 4, id); w.w32(NEXT_ID, id.wrapping_add(1)); }
    s
}
/// Left and right volume of a voice, packed. (0x8004e0d8)
pub fn volumes(w: &mut impl Host, group: u32, v: i32, pan: i32) -> u32 {
    let master = w.i32(0x8009_06dcu32.wrapping_add(group.wrapping_mul(0x84)));
    let v = if master == 0x7f { v } else { v.wrapping_mul(master) + 0x40 >> 7 };
    let (right, left) = if pan < 0x3f { (0x7f - (0x3f - pan) * 2, 0x7f) } else { (0x7f, 0x7f - (pan - 0x3f) * 2) };
    let scale = |x: i32| if v == 0x7f { x } else { let n = x.wrapping_mul(v); (n >> 7) + (n & 0x7f > 0x3f) as i32 };
    (scale(left) << 16 | scale(right)) as u32
}

/// Settings of a group's channels: 8 bytes each, level first, then volume and pan.
fn channel(group: u32, k: u32) -> u32 { 0x8009_06e1u32.wrapping_add(k.wrapping_mul(8)).wrapping_add(group.wrapping_mul(0x84)) }
/// (0x8004dbe4)
pub fn level(w: &mut impl Host, group: u32, k: u32) -> u32 { w.u8(channel(group, k)) }
/// (0x8004dc0c)
pub fn set_level(w: &mut impl Host, group: u32, k: u32, v: u32) { w.w8(channel(group, k), v as u8); }
/// (0x8004dc34)
pub fn fixed(_: &mut impl Host, _: u32, _: u32, v: u32) -> u32 { v << 8 }
/// (0x8004dc3c)
pub fn channel_volumes(w: &mut impl Host, group: u32, k: u32, v: u32) -> u32 {
    let p = channel(group, k);
    let (volume, pan) = (w.u8(p + 1), w.u8(p + 2));
    let v = scaled(w, v, volume);
    volumes(w, group, v as i32, pan as i32)
}
/// One volume scaled by another, 127 being full. (0x8004dca8)
pub fn scaled(_: &mut impl Host, a: u32, b: u32) -> u32 {
    let (a, b) = (a & 0xff, b & 0xff);
    if a == 0x7f { b } else if b == 0x7f { a } else { (a * b >> 7) + (a * b & 0x7f > 0x3f) as u32 & 0xff }
}
