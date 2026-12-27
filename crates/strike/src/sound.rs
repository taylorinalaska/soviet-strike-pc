//! Commands to the sound code. Those that need an answer run at once; the rest are queued.
use crate::{host::Host, list, music};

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

// The sound library.
const NOTE_ON: u32 = 0x8006_1498;
const NOTE_OFF: u32 = 0x8006_145c;
const VOICE_ON: u32 = 0x8006_9b00;
const VOICE_OFF: u32 = 0x8006_9ef0;
const VOICE_PITCH: u32 = 0x8006_a6b4;
const VOICE_VOLUME: u32 = 0x8006_aa68;
const RUN_LIBRARY: u32 = 0x8006_14e4;
const VOICE_STATUS: u32 = 0x8006_df5c;

/// Ticks since the start.
const TICK: u32 = 0x8007_e5d4;
/// Whether bank 0 (sounds) is loaded, and its number; the same for bank 2 (music).
const BANK: [(u32, u32); 2] = [(0x8007_e5c4, 0x8007_e6c4), (0x8007_e5c8, 0x8007_e5a8)];
const ENGINE: u32 = 0x8007_e518;
/// Song numbers of the music and of background noises, 0 if there is none.
const SONG: u32 = 0x8007_e654;
const NOISE: u32 = 0x8007_e53c;
const MUSIC_ON: u32 = 0x8007_e65c;
const NOISE_ON: u32 = 0x8007_e650;
/// Section of the music that is playing, the one wanted, and when to change over.
const SECTION: u32 = 0x8007_e6a8;
const NEXT_SECTION: u32 = 0x8007_e59c;
const CHANGE_IN: u32 = 0x8007_e588;
/// Section playing out of turn, or 0.
const SPECIAL: u32 = 0x8007_e758;
/// Music volume and pan, now and wanted, and when they last moved.
const VOLUME: u32 = 0x8007_e6e8;
const VOLUME_TO: u32 = 0x8007_e57c;
const VOLUME_AT: u32 = 0x8007_e6dc;
const PAN: u32 = 0x8007_e5e8;
const PAN_TO: u32 = 0x8007_e530;
const PAN_AT: u32 = 0x8007_e5dc;
/// Master volume for each music volume.
const CURVE: u32 = 0x8008_8c74;
const MUSIC_LEVEL: u32 = 0x8007_e794;
const LISTENER: [u32; 3] = [0x8007_e748, 0x8007_e74c, 0x8007_e298];

fn limit(v: i32) -> i32 { v.clamp(0, 0x7f) }
/// Description of a numbered sound: program, tone, lowest and highest key, range, group.
fn sound(k: u32) -> u32 { 0x8008_9640u32.wrapping_add(k.wrapping_mul(24)) }
fn voice(k: u32) -> u32 { 0x8008_7f50u32.wrapping_add(k.wrapping_mul(32)) }
fn half(w: &mut impl Host, p: u32) -> u32 { w.i16(p) as u32 }

/// (0x8004f4c8)
pub fn random(w: &mut impl Host, n: i32) -> i32 { music::random(w, n) }
/// (0x8004f500)
pub fn between(w: &mut impl Host, a: i32, b: i32) -> i32 { music::between(w, a, b) }
/// Pitch for a sound: any within its keys, 128 steps each. (0x8004f534)
pub fn any_pitch(w: &mut impl Host, k: u32) -> i32 { let (a, b) = (w.i32(sound(k) + 8) << 7, w.i32(sound(k) + 12) << 7); if a == b { b } else { between(w, a, b) } }
/// Pitch for a setting such as an engine's speed. (0x8004ffd4)
pub fn pitch(w: &mut impl Host, k: u32, v: i32) -> i32 { let s = sound(k); (w.i32(s + 8) << 7).wrapping_add(v.wrapping_mul(w.i32(s + 16))) }
/// Pitch changed by a factor, for things that move past. (0x8004f58c)
pub fn bend(_: &mut impl Host, p: i32, by: i32) -> i32 {
    let p = if by == 0x1_0000 { p } else {
        let v = ((by.wrapping_sub(0x1_0000) as i64 * 0xc_0000) >> 16) as i32;
        let low = (by.wrapping_sub(0x1_0000) as i64 * 0xc_0000) as u32 >> 16;
        ((p >> 7).wrapping_add(v >> 16) << 7) | (p & 0x7f).wrapping_add((low >> 9) as i32)
    };
    p.clamp(0, 0x3fff)
}
/// (0x8004e304)
pub fn master(w: &mut impl Host, group: u32) -> u32 { w.r32(0x8009_06dcu32.wrapping_add(group.wrapping_mul(0x84))) }
/// (0x8004e324)
pub fn set_master(w: &mut impl Host, group: u32, v: u32) { w.w32(0x8009_06dcu32.wrapping_add(group.wrapping_mul(0x84)), v); }
/// (0x800274a4)
pub fn set_effects_level(w: &mut impl Host, v: u32) {
    w.w8(0x8007_e690, v as u8);
    for (k, by) in [(0, 0x65), (1, 0x7f)] { let v = scaled(w, v, by); set_master(w, k, v); }
}
/// (0x80027498)
pub fn music_level(w: &mut impl Host) -> u32 { w.u8(MUSIC_LEVEL) }
/// (0x80027414)
pub fn set_music_level(w: &mut impl Host, v: u32) -> u32 {
    let old = music_level(w);
    w.w8(MUSIC_LEVEL, v as u8);
    fill_curve(w);
    music_master(w);
    let (e, song, s) = (w.r32(ENGINE), w.r32(SONG), w.i32(SECTION));
    if e != 0 && song != 0 && s >= 0 { music::hush(w, e, song, s as u32); }
    old
}
/// The quietest 20 steps lead up to the full level. (0x8002733c)
pub fn fill_curve(w: &mut impl Host) {
    let full = w.r8(MUSIC_LEVEL);
    let step = crate::math::div((full as i32) << 16, 0x13_0000) as i64;
    for k in 0..0x80u32 {
        let v = step * ((k as i64) << 16);
        let v = if k < 20 { ((v >> 32) as u8).wrapping_add((v >> 28 & 1) as u8) } else { full };
        w.w8(CURVE + k, v);
    }
}
fn music_master(w: &mut impl Host) { let k = w.r32(VOLUME); let v = w.u8(CURVE.wrapping_add(k)); set_master(w, 2, v); }
fn music_mix(w: &mut impl Host, e: u32, song: u32) { let (v, p) = (w.i32(VOLUME), w.i32(PAN)); music::mix(w, e, song, v, p); }

/// Notes from the music engine: 0 for the noises' bank, 2 for the music's. (0x8004e55c, 0x80025d38)
pub fn note(w: &mut impl Host, m: u32, group: u32) -> u32 {
    let (loaded, bank) = match group { 0 => BANK[0], 2 => BANK[1], _ => return 0 };
    if w.r32(loaded) == 0 { return 0; }
    let bank = w.r32(bank) << 8;
    let (status, a) = (w.u8(m), w.u8(m + 1));
    let k = status & 15;
    let program = bank | level(w, group, k) & 0xff;
    match status >> 4 {
        8 => { w.call(NOTE_OFF, &[program, a << 8]); }
        9 => if master(w, group) != 0 {
            let v = w.u8(m + 2);
            let v = channel_volumes(w, group, k, v);
            w.call(NOTE_ON, &[program, a << 8, v >> 16, v & 0xffff]);
        },
        12 => set_level(w, group, k, a),
        10 | 11 | 13 | 14 => {}
        _ => return !0,
    }
    0
}
/// Play a sound once. Sounds of one group cut each other off, two at a time. (0x8004e86c)
pub fn play_once(w: &mut impl Host, k: u32, pitch: u32, volume: u32, pan: u32) {
    if master(w, 0) == 0 { return; }
    let program = w.r32(BANK[0].1) << 8 | w.r32(sound(k));
    let key = (pitch & 0x3f80) << 1 | pitch & 0x7f;
    let v = volumes(w, 0, volume as i32, pan as i32);
    let loaded = w.r32(BANK[0].0) != 0;
    let group = w.i32(sound(k) + 20);
    if group >= 0 {
        let g = 0x8008_8998 + group as u32 * 24;
        let turn = w.i32(g);
        let slot = g + 4 + turn as u32 * 8;
        if w.r32(slot) != !0 && loaded { let a = [half(w, slot), half(w, slot + 4)]; w.call(NOTE_OFF, &a); }
        w.w32(slot, program);
        w.w32(slot + 4, key);
        w.set(g, if turn + 1 > 1 { 0 } else { turn + 1 });
    }
    if loaded { w.call(NOTE_ON, &[program, key, v >> 16, v & 0xffff]); }
}
/// (0x8004e1d0)
pub fn free_voice(w: &mut impl Host) -> u32 { (0..23).map(voice).find(|v| w.r32(v + 4) == 0).unwrap_or(0) }
/// Take a voice; -1 if there is none, where the original wrote to address 4. (0x8004e9ec)
pub fn take_voice(w: &mut impl Host) -> u32 { let v = free_voice(w); if v == 0 { return !0; } w.w32(v + 4, 1); w.r32(v) }
/// (0x8004ea18)
pub fn free(w: &mut impl Host, k: u32) { w.w32(voice(k) + 4, 0); }
/// (0x8004ea30)
pub fn voice_on(w: &mut impl Host, k: u32, number: u32, pitch: u32, volume: u32, pan: u32) {
    let v = voice(k);
    let both = volumes(w, 0, volume as i32, pan as i32);
    let s = sound(number);
    let (bank, program, tone) = (w.r32(BANK[0].1), w.r32(s), w.r32(s + 4));
    for (at, x) in [(8, bank), (10, program), (12, (pitch as i32 >> 7) as u32), (14, 0), (16, tone)] { w.w16(v + at, x as u16); }
    for (at, x) in [(20, pitch), (24, volume), (28, pan)] { w.w32(v + at, x); }
    let own = if w.r32(BANK[0].0) == 0 { 0 } else {
        let a = [half(w, v + 8), half(w, v + 10), half(w, v + 16), half(w, v + 12), half(w, v + 14), (both as i32 >> 16) as u32, both as i16 as u32];
        w.call(VOICE_ON, &a)
    };
    w.w16(v + 18, own as u16);
}
/// (0x8004eb38)
pub fn voice_off(w: &mut impl Host, k: u32) {
    let v = voice(k);
    if w.r32(BANK[0].0) != 0 { let a = [half(w, v + 18), half(w, v + 8), half(w, v + 10), half(w, v + 16), half(w, v + 12)]; w.call(VOICE_OFF, &a); }
    w.w16(v + 18, 0xffff);
}
/// Change pitch, volume and pan; negative values leave them. (0x8004eb94)
pub fn voice_change(w: &mut impl Host, k: u32, pitch: i32, volume: i32, pan: i32) {
    let v = voice(k);
    if pitch >= 0 {
        if w.r32(BANK[0].0) != 0 {
            let a = [half(w, v + 18), half(w, v + 8), half(w, v + 10), half(w, v + 12), half(w, v + 14), (pitch >> 7) as i16 as u32, pitch as u32 & 0x7f];
            w.call(VOICE_PITCH, &a);
        }
        w.set(v + 20, pitch);
    }
    if volume < 0 && pan < 0 { return; }
    if volume >= 0 { w.set(v + 24, volume); }
    if pan >= 0 { w.set(v + 28, pan); }
    let (a, b) = (w.i32(v + 24), w.i32(v + 28));
    let both = volumes(w, 0, a, b);
    if w.r32(BANK[0].0) != 0 { let own = half(w, v + 18); w.call(VOICE_VOLUME, &[own, (both as i32 >> 16) as u32, both as i16 as u32]); }
}

/// Volume, pan and pitch factor from the options: full, if they give no place. (0x800259a4)
pub fn placed(w: &mut impl Host, options: u32, volume: u32, pan: u32, factor: u32, must_hear: u32) -> u32 {
    if let (Some(x), Some(z)) = (option(w, options, 15), option(w, options, 16)) {
        let (dx, dz) = (option(w, options, 18).unwrap_or(0), option(w, options, 19).unwrap_or(0));
        return w.call(0x8002_5ab8, &[x, z, dx, dz, volume, pan, factor, must_hear]);
    }
    for (p, v) in [(volume, 0x7f), (pan, 0x3f), (factor, 0x1_0000)] { if p != 0 { w.w32(p, v); } }
    1
}
fn rough(a: i32, b: i32) -> i32 { let (a, b) = (a.wrapping_abs(), b.wrapping_abs()); a.wrapping_add(b).wrapping_sub(a.min(b) >> 1) }
/// How something at a place, moving at a speed, is heard. (0x80025ab8)
#[allow(clippy::too_many_arguments)]
pub fn heard(w: &mut impl Host, x: i32, z: i32, dx: i32, dz: i32, volume: u32, pan: u32, factor: u32, must_hear: u32) -> u32 {
    let me = [w.i32(LISTENER[0]), w.i32(LISTENER[1])];
    let (rx, rz) = (x.wrapping_sub(me[0]), z.wrapping_sub(me[1]));
    let far = rough(rx, rz);
    if far > 0x40_0000 && must_hear != 0 { if volume != 0 { w.w32(volume, 0); } return 0; }
    let r = w.push(0x40);
    w.set(r + 0x10, rx);
    w.set(r + 0x14, rz);
    let turn = w.i32(LISTENER[2]).wrapping_neg();
    w.call(0x8001_a814, &[turn as u32, r + 0x10, r + 0x14]);
    let side = w.i32(r + 0x10);
    w.pop(0x40);
    let whole = |v: i32| (v >> 16) + (v >> 12 & 1);
    if volume != 0 { w.set(volume, limit(0x7f - whole(far) * 2)); }
    if pan != 0 { w.set(pan, limit((whole(side) + 0x20) * 2)); }
    if factor != 0 {
        let d = rough(x.wrapping_add(dx).wrapping_sub(me[0]), z.wrapping_add(dz).wrapping_sub(me[1]));
        let v = if dz == 0 { 0x1_0000 } else { approach(w, d.wrapping_sub(far)) };
        w.set(factor, v);
    }
    1
}
/// (0x80026624)
pub fn approach(w: &mut impl Host, d: i32) -> i32 { let c = w.i32(0x8007_e524); if d == 0 { 0x1_0000 } else { crate::math::div(c, c.wrapping_add(d)) } }

// The rotor: two looping sounds that fade into each other as it wanders.
const ROTOR_ON: u32 = 0x8008_8c34;
/// Sound number and record of each loop.
const LOOPS: [(u32, u32); 2] = [(0x8008_8c38, 0x8008_8c3c), (0x8008_8c40, 0x8008_8c44)];
const EFFORT: u32 = 0x8008_8c48;
const STRAIN: u32 = 0x8008_8c4c;
const WANDER: u32 = 0x8008_8c50;
const WANDER_FROM: u32 = 0x8008_8c54;
const WANDER_TO: u32 = 0x8008_8c58;
const WANDER_AT: u32 = 0x8008_8c5c;
const ROTOR_PLACE: [u32; 2] = [0x8008_8c60, 0x8008_8c68];
const ROTOR_LEVEL: u32 = 0x8008_8c70;
fn rotor_level(w: &mut impl Host, v: i32) -> i32 { let by = w.r32(ROTOR_LEVEL); if by == 0x7f { v } else { scaled(w, v as u32, by) as i32 } }
fn rotor_mix(w: &mut impl Host, pitch: i32) {
    let v = w.i32(EFFORT).wrapping_add(w.i32(STRAIN)).wrapping_add(w.i32(WANDER));
    for (k, v) in [(0, 0x7f - v), (1, v)] {
        let v = rotor_level(w, limit(v));
        let s = w.r32(LOOPS[k].1);
        let own = w.r32(s + 8);
        voice_change(w, own, pitch, v, -1);
    }
}
/// (0x800266e0)
pub fn rotor_start(w: &mut impl Host, options: u32) {
    let speed = option(w, options, 12).unwrap_or(0);
    let number = w.r32(LOOPS[0].0);
    let p = pitch(w, number, speed as i32);
    w.w32(ROTOR_LEVEL, 0x7f);
    if let Some(v) = option(w, options, 25) { w.w32(ROTOR_LEVEL, v); }
    w.w32(WANDER, 0);
    let effort = option(w, options, 13).map_or(0, |v| v as i32 >> 2);
    for (_, at) in LOOPS { let s = new_playing(w); w.w32(at, s); }
    for (k, v) in [(0, 0x7f - effort), (1, effort)] {
        let v = rotor_level(w, v);
        let own = take_voice(w);
        let (number, s) = (w.r32(LOOPS[k].0), w.r32(LOOPS[k].1));
        w.w32(s + 8, own);
        voice_on(w, own, number, p as u32, v as u32, 0x3f);
    }
    for (number, s) in LOOPS { let (n, s) = (w.r32(number), w.r32(s)); w.w32(s, n); }
    w.set(EFFORT, effort);
    w.w32(ROTOR_ON, 1);
}
/// (0x800268dc)
pub fn rotor_stop(w: &mut impl Host) {
    w.w32(ROTOR_ON, 0);
    for (_, at) in LOOPS { let s = w.r32(at); let own = w.r32(s + 8); voice_off(w, own); free(w, own); w.w32(s + 4, 0); }
}
/// (0x80026970)
pub fn rotor_change(w: &mut impl Host, options: u32) {
    let p = match option(w, options, 12) { Some(v) => { let n = w.r32(LOOPS[0].0); pitch(w, n, v as i32) } None => -1 };
    if let Some(v) = option(w, options, 25) { w.w32(ROTOR_LEVEL, v); }
    if let Some(v) = option(w, options, 13) {
        let (v, old) = (v as i32 >> 2, w.i32(EFFORT));
        if old == 0 && v > 0 { w.w32(STRAIN, 7); } else if old > 0 && v == 0 { w.w32(STRAIN, 0); }
        w.set(EFFORT, v);
    }
    rotor_mix(w, p);
}
/// (0x80026b5c)
pub fn rotor_wander(w: &mut impl Host) {
    if w.r32(ROTOR_ON) == 0 { return; }
    let now = w.r32(TICK);
    if now <= w.r32(WANDER_AT).wrapping_add(6) { return; }
    w.w32(WANDER_AT, now);
    let x = w.i32(WANDER);
    // The original works these out with fractions: 16.125 either side, kept within 15.625 to 47.875.
    let near = |v: f64| if v < 15.625 { 15 } else if v > 47.875 { 47 } else { v as i32 };
    let (mut low, mut high) = (near(x as f64 - 16.125), near(x as f64 + 16.125));
    let place = { let me = w.r32(0x8007_e170); [w.i32(me + 0x2c), w.i32(me + 0x34)] };
    if place == [w.i32(ROTOR_PLACE[0]), w.i32(ROTOR_PLACE[0] + 4)] {
        let from = [w.i32(ROTOR_PLACE[1]), w.i32(ROTOR_PLACE[1] + 4)];
        if rough(place[0].wrapping_sub(from[0]), place[1].wrapping_sub(from[1])) >= 0x6_4000 {
            (low, high) = (0, 0x3f);
            w.set(ROTOR_PLACE[1], place[0]);
            w.set(ROTOR_PLACE[1] + 4, place[1]);
        }
    }
    let from = w.i32(WANDER_FROM) + (x < 32) as i32;
    let to = w.i32(WANDER_TO) - (x >= 32) as i32;
    let x = x + between(w, from, to);
    w.set(WANDER, x);
    let over = if x < low { low - x } else if x > high { high - x } else { 0 };
    if over != 0 { w.add(WANDER_FROM, over); w.add(WANDER_TO, over); w.set(WANDER, near(x as f64)); }
    rotor_mix(w, -1);
}

/// Start or stop a background noise by its sound number. (0x800271f0)
pub fn noise(w: &mut impl Host, number: u32, on: u32, repeat: u32) {
    if w.r32(NOISE_ON) == 0 { return; }
    let k = match number { 0x81 => 4, 0x83 => 1, 0x84 => 2, 0x85 => 3, 0x86 => 0, 0x87 => 8, 0x88 => 9, 0x89 => 6, 0x8a => 7, 0x8b => 10, 0x8c => 11, _ => return };
    let (e, song) = (w.r32(ENGINE), w.r32(NOISE));
    if on != 0 {
        if repeat != 0 { music::follow(w, e, song, k, k, 1); }
        music::start(w, e, song, k, 0, 0);
        music::start_now(w, e);
    } else if music::state(w, e, song, k) != 1 { music::follow_none(w, e, song, k); music::leave(w, e, song, k); }
}
/// (0x800260e4)
pub fn music_start(w: &mut impl Host, options: u32) {
    if w.r32(MUSIC_ON) == 0 { return; }
    let volume = option(w, options, 21).unwrap_or(0);
    w.w32(VOLUME_TO, volume);
    let pan = match option(w, options, 22) { Some(v) => limit(v as i32), None => w.i32(PAN_TO) };
    w.set(PAN, pan);
    let s = option(w, options, 20).unwrap_or(0);
    w.w32(SECTION, s);
    w.w32(NEXT_SECTION, s);
    w.w32(VOLUME, volume);
    music_master(w);
    let (e, song) = (w.r32(ENGINE), w.r32(SONG));
    music::follow(w, e, song, s, s, 2);
    music::start(w, e, song, s, 0, 0);
    music_mix(w, e, song);
    music::start_now(w, e);
}
/// (0x80026238)
pub fn music_change(w: &mut impl Host, options: u32) {
    if w.r32(MUSIC_ON) == 0 { return; }
    if let Some(v) = option(w, options, 21) { w.w32(VOLUME_TO, v); }
    if let Some(v) = option(w, options, 22) {
        let v = v as i32;
        let by = if v > 0 { v.wrapping_add(v >> 1) } else { v }.clamp(-0x40, 0x3f);
        let p = limit(w.i32(PAN).wrapping_add(by));
        w.set(PAN, p);
        let v = limit(w.i32(VOLUME).wrapping_add(by.abs() * 2));
        w.set(VOLUME, v);
    }
    if let Some(v) = option(w, options, 23) { let t = w.r32(TICK).wrapping_sub(15); w.w32(PAN_AT, t); w.w32(PAN_TO, v); w.w32(PAN, v); }
    if let Some(v) = option(w, options, 20) { if w.r32(SPECIAL) == 0 { w.w32(CHANGE_IN, 1); w.w32(NEXT_SECTION, v); } }
}
/// The special section is over. (0x80027500)
pub fn special_over(w: &mut impl Host, _: u32) {
    let v = w.r32(VOLUME_TO);
    w.w32(VOLUME, v);
    music_master(w);
    let (e, song) = (w.r32(ENGINE), w.r32(SONG));
    if e != 0 && song != 0 { music_mix(w, e, song); }
    w.w32(SPECIAL, 0);
}
/// Move the music's volume and pan towards what is wanted. (0x8002703c)
pub fn music_fade(w: &mut impl Host) {
    if w.r32(MUSIC_ON) == 0 || w.r32(SPECIAL) != 0 { return; }
    let song = w.r32(SONG);
    if song == 0 { return; }
    let now = w.r32(TICK);
    let mut changed = false;
    let (v, to) = (w.i32(VOLUME), w.i32(VOLUME_TO));
    if w.r32(VOLUME_AT).wrapping_add(15) < now && v != to {
        w.w32(VOLUME_AT, now);
        changed = true;
        let v = if v < to { (v + 4).max(0).min(to.min(0x7f)) } else { let n = v - if v > 0x3f { 2 } else { 1 }; if to.max(0) <= n { n.min(0x7f) } else { to.max(0) } };
        w.set(VOLUME, v);
    }
    let (p, to) = (w.i32(PAN), w.i32(PAN_TO));
    if w.r32(PAN_AT).wrapping_add(15) < now && p != to {
        w.w32(PAN_AT, now);
        changed = true;
        w.set(PAN, limit(if to < p { p - 1 } else { p + 1 }));
    }
    if changed { music_master(w); let e = w.r32(ENGINE); music_mix(w, e, song); }
}
/// Quieter while someone speaks. (0x80027568)
pub fn duck(w: &mut impl Host) {
    if w.r32(DUCKED) != 0 { return; }
    let v = master(w, 0);
    w.w32(0x8007_e788, v);
    set_master(w, 0, (v >> 1) + (v >> 3));
    let m = music_level(w);
    w.w32(0x8007_e658, m);
    if m >> 1 < v { set_music_level(w, m >> 1); }
    w.w32(DUCKED, 1);
}
const DUCKED: u32 = 0x8007_e528;
/// (0x800275d8)
pub fn unduck(w: &mut impl Host) {
    if w.r32(DUCKED) == 0 { return; }
    let (v, m) = (w.r32(0x8007_e788), w.r32(0x8007_e658));
    set_master(w, 0, v);
    set_music_level(w, m);
    w.w32(DUCKED, 0);
}
/// Is speech playing? (0x8005001c)
pub fn speaking(w: &mut impl Host) -> bool { w.call(VOICE_STATUS, &[0x80_0000]) == 1 }
/// (0x8004e298)
pub fn run_library(w: &mut impl Host) { w.call(RUN_LIBRARY, &[]); }

/// Everything about sound, once a frame. (0x80024bf4)
pub fn update(w: &mut impl Host) {
    const BUSY: u32 = 0x8007_e6c0;
    const MESSAGE: u32 = 0x8009_2148;
    if w.r32(BUSY) != 0 { return; }
    w.w32(BUSY, 1);
    w.add(TICK, 1);
    if w.r32(0x8007_e638) != 0 {
        run_library(w);
        let r = w.push(0x20);
        while w.call(0x8002_650c, &[r + 0x10, MESSAGE]) as i32 > 0 { let what = w.r32(r + 0x10); w.call(0x8002_534c, &[what, MESSAGE]); }
        w.pop(0x20);
        let e = w.r32(ENGINE);
        music::update(w, e);
        let quiet = w.r32(0x8007_e5f0) == 0 && (w.r32(0x8007_e724) == 0 || !speaking(w));
        if w.r32(DUCKED) == 0 { if !quiet { duck(w); } } else if quiet { unduck(w); }
        rotor_wander(w);
        if w.r32(MUSIC_ON) != 0 {
            let (song, now, next) = (w.r32(SONG), w.r32(SECTION), w.r32(NEXT_SECTION));
            if song != 0 && now != next {
                let left = w.i32(CHANGE_IN);
                if left >= 0 { w.set(CHANGE_IN, left - 1); } else {
                    music::follow(w, e, song, next, next, 1);
                    music::follow(w, e, song, now, next, 2);
                    music::leave(w, e, song, now);
                    w.w32(CHANGE_IN, 0);
                    w.w32(SECTION, next);
                }
            }
            music_fade(w);
        }
    }
    w.add(BUSY, -1);
}
/// Carry out a queued command. (0x8002534c)
pub fn queued(w: &mut impl Host, what: u32, options: u32) {
    let get = |w: &mut _, k: u32| option(w, options, k).unwrap_or(0);
    let e = w.r32(ENGINE);
    let song = w.r32(SONG);
    let music_on = w.r32(MUSIC_ON) != 0;
    let noise_on = w.r32(NOISE_ON) != 0;
    match what {
        4 => for (k, at) in [(15, 0), (16, 1), (17, 2)] { if let Some(v) = option(w, options, k) { w.w32(LISTENER[at], v); } },
        15 => music_start(w, options),
        16 if music_on => music::leave_all(w, e),
        17 if music_on => music::pause(w, e, song),
        18 if music_on => music::resume(w, e, song),
        19 => music_change(w, options),
        20 => {
            let k = get(w, 8);
            let r = w.push(0x48);
            if placed(w, options, r + 0x24, r + 0x28, r + 0x2c, 1) != 0 {
                if (k as i32) < 0x42 { let (p, v, pan) = (any_pitch(w, k), w.r32(r + 0x24), w.r32(r + 0x28)); play_once(w, k, p as u32, v, pan); } else { noise(w, k, 1, 0); }
            }
            w.pop(0x48);
        }
        21 | 22 if noise_on => {
            const ALARM: u32 = 0x8007_e744;
            let own = w.r32(NOISE);
            if what == 21 && w.r32(ALARM) == 0 {
                w.w32(ALARM, 1);
                music::follow(w, e, own, 5, 5, 1);
                music::start(w, e, own, 5, 0, 0);
                music::start_now(w, e);
            } else if what == 22 && w.r32(ALARM) != 0 { w.w32(ALARM, 0); music::follow_none(w, e, own, 5); music::leave(w, e, own, 5); }
        }
        23 | 24 => { let (k, repeat) = (get(w, 8), get(w, 9)); noise(w, k, (what == 23) as u32, repeat); }
        25 => rotor_start(w, options),
        26 => rotor_stop(w),
        27 => rotor_change(w, options),
        30 => {
            let id = get(w, 10);
            let must_hear = option(w, options, 14).unwrap_or(1);
            let s = playing(w, id);
            if s == 0 { return; }
            let r = w.push(0x48);
            if placed(w, options, r + 0x24, r + 0x28, r + 0x2c, must_hear) != 0 || must_hear == 0 {
                let (number, speed) = (w.r32(s), get(w, 11));
                let mut p = pitch(w, number, speed as i32);
                let by = w.i32(r + 0x2c);
                if by != 0x1_0000 { p = bend(w, p, by); }
                let (own, v, pan) = (w.r32(s + 8), w.i32(r + 0x24), w.i32(r + 0x28));
                voice_change(w, own, p, v, pan);
            }
            w.pop(0x48);
        }
        33 | 34 if music_on => {
            let now = w.i32(SPECIAL);
            if now == 10 || now > 10 && what == 33 { return; }
            let old = if now < 11 { w.r32(SECTION) } else { now as u32 };
            let mut k = 10;
            if what == 33 { k = 11; if let Some(v) = option(w, options, 1) { let v = v as i32; k += if v > 6 { 0 } else { v - 1 }; } }
            if song == 0 { return; }
            music::follow_none(w, e, song, old);
            music::leave(w, e, song, old);
            music::update(w, e);
            let back = w.r32(SECTION);
            music::start(w, e, song, k as u32, 0x8002_7500, k as u32);
            music::follow(w, e, song, k as u32, back, 1);
            music::start_now(w, e);
            music::follow(w, e, song, back, back, 1);
            w.w32(VOLUME, 0x7f);
            w.set(SPECIAL, k);
            let pan = w.i32(PAN);
            music::mix(w, e, song, 0x7f, pan);
            music_master(w);
        }
        37 => {
            let id = get(w, 10);
            let s = playing(w, id);
            let (p, v, pan) = (get(w, 24), get(w, 25), get(w, 26));
            let (own, number) = (w.r32(s + 8), w.r32(s));
            voice_on(w, own, number, p, v, pan);
        }
        38 => { let k = get(w, 10); voice_off(w, k); }
        _ => {}
    }
}
/// (0x80026698)
pub fn forget(w: &mut impl Host, s: u32) { w.w32(s + 4, 0); }
/// Stop every sound that belongs to an object. (0x8003a5e4)
pub fn stop_all(w: &mut impl Host) {
    const LIST: u32 = 0x8008_3e34;
    loop {
        let n = w.r32(LIST + 4);
        if n == 0 { break; }
        let p = w.r32(LIST);
        let id = w.r32(last_number(p, n));
        w.call(crate::player::SOUND, &[0x1d, 10, id, 0]);
        let n = w.i32(LIST + 4);
        crate::list::delete_record(w, LIST, n - 1);
    }
    w.w32(LIST + 16, 0);
}
/// Number of the sound in the last of `n` records of 36 bytes.
fn last_number(list: u32, n: u32) -> u32 { list.wrapping_add(n * 0x24 - 0x20) }
