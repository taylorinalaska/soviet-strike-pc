//! Mission actions: what the level's event lists, countdowns, areas and routes can do.
//!
//! An action is 8 bytes: code (top bit set), a byte and a 16-bit argument, then the target's id.
//! Negative targets are names: -2 the player, -4 whoever set it off, others the event's owner.
//! Bits 9 to 12 of an id say what it is: 0 the mission itself, 2 counter, 4 alert zone, 5 and 6
//! objects, 9 route, 10 junction, 12 place, 14 countdown.
use crate::{ground, host::Host, land, list, math, object::{self, method, FLAGS, ID, POS}, player::{SAY, SOUND}};

const PLAYER: u32 = 0x8007_e170;
const MISSION: u32 = 0x8007_e6ec;
const DEPTH: u32 = 0x8007_e090;
/// Placed objects of the level: count, then 0x24-byte records with a group number at +0x1f.
const PLACED_COUNT: u32 = 0x8008_8804;
const PLACED: u32 = 0x8008_8808;
const RUN_AT: u32 = 0x8002_af60;

fn code(w: &mut impl Host, e: u32) -> u32 { w.u8(e) & 0x7f }
fn sort_of(id: u32) -> u32 { id >> 9 & 15 }

/// (0x8002af3c)
pub fn act(w: &mut impl Host, by: u32, owner: u32, e: u32) -> u32 { let r = w.call(0x8002_ae98, &[by, owner, e]); w.w32(0x8007_e2c4, r); r }
/// Find the target and act on it. (0x8002ae98)
pub fn aim(w: &mut impl Host, by: u32, owner: u32, e: u32) -> u32 {
    w.add(DEPTH, 1);
    let target = match w.i32(e + 4) {
        -2 => { let o = w.r32(PLAYER); w.r32(o + ID) }
        -4 => by,
        v if v < 0 => owner,
        v => v as u32,
    };
    let r = if target == 0 && w.i32(e + 4) < 0 { 0 } else { w.call(0x8002_ac74, &[owner, target, e]) };
    w.add(DEPTH, -1);
    r
}
/// (0x8002ac74)
pub fn act_on(w: &mut impl Host, owner: u32, target: u32, e: u32) -> u32 {
    let temporary = target & 0x1ff != 0;
    match if temporary { 6 } else { sort_of(target) } {
        0 => return w.call(0x8002_a74c, &[owner, e]),
        2 => { w.call(0x8002_90a8, &[target, e]); }
        4 => { w.call(0x8004_d454, &[target, e]); }
        5 | 6 => {
            let o = list::by_id(w, target);
            if o == 0 { return 0; }
            let f = w.r32(o + FLAGS);
            // Sleeping objects only take the actions that make sense for them.
            if f & object::DYING != 0 || f & 0x20_0000 == 0 && 0x2600_1080u32 >> (w.r8(e) & 0x1f) & 1 == 0 { return 0; }
            return method(w, o, 0x40, e, owner);
        }
        9 => return w.call(0x8002_97e0, &[owner, target, e]),
        10 => return w.call(0x8002_a0a0, &[owner, target, e]),
        12 => {
            let k = if temporary { target & 0x1ff } else { (target as i32 >> 13) as u32 };
            if k & 15 != 1 || code(w, e) != 14 { return 0; }
            // Start an effect sequence at a place packed into the action.
            let v = w.u8(e + 1) << 16 | w.u16(e + 2);
            let (x, z) = (((v >> 12) << 13) as i32, 0x1ff_ffff - ((v & 0xfff) << 13) as i32);
            let y = land::height(w, x, z);
            let r = w.push(0x10);
            w.set_vec(r, [x, y, z]);
            w.call(0x8004_2210, &[0, r, 0, 0, k >> 4]);
            w.pop(0x10);
        }
        14 => { w.call(0x8002_8f98, &[target, e]); }
        _ => {}
    }
    0
}
/// Add to or set a countdown. (0x80028f98)
pub fn countdown(w: &mut impl Host, id: u32, e: u32) -> u32 {
    if id & 0x1ff != 0 || sort_of(id) != 14 { return 3; }
    let p = w.r32(0x8008_884c).wrapping_add(((id as i32 >> 13) * 8) as u32);
    let v = w.u16(e + 2) as i32;
    let (now, was) = match code(w, e) {
        0x18 => { let old = w.i32(p); (old.wrapping_add(v).clamp(0, 0x7fff), old) }
        0x21 => (v.min(0x7fff), v.min(0x7fff)),
        _ => return 0,
    };
    w.set(p, now);
    let (first, n) = (w.u16(p + 6), w.u8(p + 5));
    w.call(RUN_AT, &[now as u32, was as u32, 0, id, first, n]);
    0
}
/// Add to or set a counter. (0x800290a8)
pub fn counter(w: &mut impl Host, id: u32, e: u32) -> u32 {
    if id & 0x1ff != 0 || sort_of(id) != 2 { return 3; }
    let t = w.r32(0x8008_8854);
    if t == 0 { return 4; }
    let p = t.wrapping_add(((id as i32 >> 13) * 4) as u32);
    let old = w.i8(p);
    let c = code(w, e);
    let v = match c { 0x18 => old + w.i16(e + 2), 0x20 => w.i16(e + 2), _ => old }.clamp(-0x80, 0x7f);
    w.w8(p, v as u8);
    if v != old {
        let (first, n) = (w.u16(p + 2), w.u8(p + 1));
        w.call(RUN_AT, &[v as u32, if c == 0x20 { v } else { old } as u32, 1, id, first, n]);
    }
    0
}
/// Switch an alert zone off, or mark it. (0x8004d454)
pub fn zone(w: &mut impl Host, id: u32, e: u32) -> u32 {
    if id & 15 != 4 { return 3; }
    let k = (id as i32 >> 4) as u32;
    if k >= w.r32(0x8008_8838) { return 4; }
    let p = w.r32(0x8008_883c) + k * 16 + 12;
    let v = w.r8(p);
    match code(w, e) { 9 => w.w8(p, v & 0xef), 0x14 => w.w8(p, v | 0x20), _ => return 5 }
    0
}
/// Actions on the mission itself: speech, music, pictures. (0x8002a74c)
pub fn mission(w: &mut impl Host, owner: u32, e: u32) -> u32 {
    let c = code(w, e);
    let v = w.u16(e + 2);
    let m = w.r32(MISSION);
    match c {
        0x1b => w.w32(0x8007_e510, 8),
        0x23 => match v {
            0x21 => { w.call(SAY, &[3, 0xd4]); let n = w.i8(m + 1) + 1; w.call(SOUND, &[0x21, 1, n as u32, 0]); }
            0x22 => { w.call(SOUND, &[0x22, 0]); w.call(SOUND, &[0x13, 0x17, 0xffff_ffc0, 0]); }
            _ => { w.call(SOUND, &[0x14, 8, v, 0]); }
        },
        0x26 | 0x3c => speech(w, c == 0x3c, v, e),
        0x27 => if w.i32(m + 0x14) < 1 || v & 0x100 != 0 { let (t, who) = (w.u8(e + 2), w.u8(e + 1)); w.call(SAY, &[t, who]); },
        0x28 => { w.w32(0x8007_e094, 1); w.w32(0x8007_e098, v); }
        0x2b => {
            if w.r32(0x8007_e2ac) != v { w.call(SOUND, &[0x13, 0x14, v, 0]); }
            w.call(0x8002_8eac, &[v]);
        }
        0x2e => { w.call(0x8002_8524, &[v]); }
        0x30 | 0x31 => {
            // Music changes only for what happens near the player.
            if owner & 0x1ff != 0 || sort_of(owner) == 6 {
                let o = list::by_id(w, owner);
                if o != 0 {
                    let (p, q) = (w.vec(o + POS), w.vec(ground::CENTRE));
                    if math::rough_distance(p[0], p[2], q[0], q[2]) > 0xf_0000 { return 0; }
                }
            }
            w.call(SOUND, &[0x13, if c == 0x30 { 0x16 } else { 0x17 }, v as i16 as i32 as u32, 0]);
        }
        0x38 => {
            if w.i32(m + 0x14) > 0 { return 0; }
            w.call(SAY, &[0x7fff_ffff, 0xe0]);
            w.call(SOUND, &[0x22, 0]);
            w.call(SOUND, &[0x13, 0x17, 0xffff_ffc0, 0]);
            let t = w.r32(0x8007_52a4 + v * 4);
            w.w32(m + 0x14, t);
        }
        _ => {}
    }
    0
}
/// Play a line of speech, loading it first if need be.
fn speech(w: &mut impl Host, prepare: bool, v: u32, e: u32) {
    let (line, how, who) = (v & 0xff, v >> 8 & 3, w.u8(e + 1));
    if prepare { w.call(SOUND, &[0xd, 2, (how != 0) as u32, 3, line, 4, who, 0]); return; }
    let quiet = (v >> 11 ^ 1) & 1;
    if v >> 12 != 0 {
        // Only for some states of the helicopter.
        let r = w.push(8);
        let me = w.r32(PLAYER);
        method(w, me, 0x70, r, 0);
        let state = w.r32(r);
        w.pop(8);
        if v >> 12 & state == 0 { return; }
    }
    let m = w.r32(MISSION);
    if quiet != 0 && w.i32(m + 0x14) > 0 { return; }
    let ready = match how {
        1 => w.call(SOUND, &[0xb, 2, 1, 3, line, 0]) != 0,
        0 => w.call(SOUND, &[0xb, 2, 0, 3, line, 0]) != 0 || {
            let data = w.call(0x8004_4f38, &[line]);
            data != 0 && w.call(SOUND, &[9, 2, 0, 5, data, 6, 1, 0]) != 0
        },
        _ => false,
    };
    if !ready { return; }
    if quiet != 0 { w.call(SOUND, &[0x14, 8, 0x3e, 0]); }
    w.call(SOUND, &[0xc, 2, how, 3, line, 4, who, 7, quiet, 0]);
}
/// (0x80028eac)
pub fn keep_music(w: &mut impl Host, v: u32) { w.w32(0x8007_e2a8, 1); w.w32(0x8007_e2ac, v); }
/// (0x80028ea0)
pub fn music(w: &mut impl Host) -> u32 { w.r32(0x8007_e2ac) }

/// Id of a placed object from its level record. (0x80028024)
pub fn placed_id(w: &mut impl Host, record: u32) -> u32 {
    let k = record.wrapping_sub(w.r32(PLACED)) as i32 / 0x24;
    if w.i32(PLACED_COUNT) < k { 0 } else { (k as u32) << 13 | 0xc00 }
}
/// Count a group's objects that are there, awake, or gone. (0x800291a8)
pub fn count_group(w: &mut impl Host, group: u32, awake: u32, gone: u32, out: u32) {
    let (mut there, mut up, mut lost) = (0, 0, 0);
    let mut p = w.r32(PLACED);
    let mut k = 0;
    while k < w.r32(PLACED_COUNT) {
        if w.u8(p + 0x1f) == group & 0xff || group & 0xff == 0x7f {
            let id = placed_id(w, p);
            let o = list::by_id(w, id);
            if o == 0 { lost += 1; } else {
                let f = w.r32(o + FLAGS);
                if f & object::ASLEEP != 0 { lost += 1; }
                if f & 0x14_0000 == 0 { there += 1; if f & 0x20_0000 != 0 { up += 1; } }
            }
        }
        k += 1;
        p += 0x24;
    }
    w.w32(out, if gone != 0 { lost } else if awake != 0 { up } else { there });
}
/// (0x80029444)
pub fn named_group(w: &mut impl Host, number: u32) -> u32 {
    let t = w.r32(0x8008_8880);
    let mut p = 0;
    for k in 0..w.i32(t).max(0) as u32 { p = t + 4 + k * 4; if w.u8(p + 3) == number { break; } }
    p
}
fn member(w: &mut impl Host, k: u32) -> (u32, u32) {
    let p = w.r32(0x8008_887c) + k * 4 + 4;
    let id = (w.u16(p) << 13).wrapping_add(0xc00);
    let t = w.r32(0x8007_e158);
    (if id == 0 { 0 } else { list::permanent(w, t, id) }, w.u8(p + 2))
}
/// (0x800294a8)
pub fn count_named(w: &mut impl Host, number: u32, awake: u32, out: u32) {
    let g = named_group(w, number);
    let (mut there, mut up) = (0, 0);
    if g != 0 {
        for k in 0..w.u8(g + 2) {
            let first = w.u16(g);
            let o = member(w, first + k).0;
            if o == 0 { continue; }
            let f = w.r32(o + FLAGS);
            if f & 0x14_0000 == 0 { there += 1; if f & 0x20_0000 != 0 { up += 1; } }
        }
    }
    w.w32(out, if awake != 0 { up } else { there });
}
