//! The player's helicopter. There is one, at a fixed address.
use crate::{host::Host, land, list, object::{self, method, ANGLE, CARRIER, DATA, FLAGS, ID, KIND, POS, TIME}, spawn};

pub const ME: u32 = 0x8008_3658;
pub const CLOCK: u32 = 0x8007_e694;
/// State: landing (7), hooking (0x38), winch (0x700), crash (0x7800) and others.
pub const STATE: u32 = 0x8008_3790;
pub const STATUS: u32 = 0x8008_378c;
const HOVER: u32 = 0x8008_3708;
const VOLUME: u32 = 0x8008_36b7;
pub const SOUND: u32 = 0x8002_4dcc;
pub const SAY: u32 = 0x8003_8000;
const fn name(b: &[u8; 4]) -> u32 { u32::from_be_bytes(*b) }
fn send(w: &mut impl Host, o: u32, what: u32, by: u32) { let f = w.push(0x20); w.w32(f + 0x10, what); method(w, o, 0x40, f + 0x10, by); w.pop(0x20); }

/// Armour or fuel for the display, rounded up. (0x8002cb1c)
pub fn gauge(w: &mut impl Host, o: u32, _: u32, out: u32) -> u32 { let v = (w.u16(o + 0x12e) + 0xff) >> 8; w.w32(out, v); 0 }
/// (0x8002cb38)
pub fn status_field(w: &mut impl Host, _: u32, _: u32, out: u32) -> u32 { let v = w.r32(STATUS) >> 8 & 7; w.w32(out, v); 0 }
/// Hover height, higher at speed. (0x8003056c)
pub fn set_hover(w: &mut impl Host) {
    let s = w.r32(STATE);
    if !(s & 7 == 0 || s & 7 == 7) || s & 0x738 != 0 { return; }
    let mut h = 0x3_0000;
    if s & 0xc0 != 0 { let m = w.r32(0x8008_36b0); let k = (w.r32(m + 0x40) & 0x7f_ffff) >> 14; h += w.i32(0x8008_3748).wrapping_mul(k as i32) >> 8; }
    w.set(HOVER, h);
}
/// Put down what hangs on the winch. (0x800305ec)
pub fn release_load(w: &mut impl Host) {
    if w.r32(STATUS) & 0x1000 == 0 { return; }
    let load = crate::flight::take_last_part(w, ME);
    w.w16(load + 0x2a, 0xffff);
    let (t, id) = (w.r32(CLOCK), w.r32(load + ID));
    w.w32(load + CARRIER, id);
    w.w32(load + TIME, t.wrapping_sub(1));
    let k = w.r32(load + KIND);
    let me = w.r32(ME + ID);
    if w.r32(k) == name(b"CRGO") {
        let m = w.r32(load + object::MODEL);
        let p = w.vec(m + 0x28);
        w.set_vec(load + POS, p);
        spawn::enter(w, load);
        let (x, z) = (w.i32(0x8008_36b8), w.i32(0x8008_36bc));
        let f = w.push(0x30);
        w.set_vec(f + 0x10, [x, 0, z]);
        method(w, load, 0x68, f + 0x10, me);
        w.pop(0x30);
    } else { spawn::enter(w, load); }
    send(w, load, 0x13, me);
    w.bits(STATE, 0xc0, 0);
    w.bits(STATUS, 0x1000, 0);
    w.call(0x8002_f308, &[]);
}
/// Rotor pitch and volume from how far the helicopter leans. (0x8002d300)
pub fn engine_sound(w: &mut impl Host) {
    let lean = |v: u32| { let v = v & 0xfff_ffff; if v > 0x7ff_ffff { 0x1000_0000 - v } else { v } };
    let (pitch, roll) = (lean(w.r32(ME + ANGLE + 4)), lean(w.r32(ME + ANGLE + 8)));
    let v = (pitch >> 16) + (roll >> 18);
    let louder = w.r32(ME + FLAGS) & 0x800 != 0;
    if v == w.u8(0x8008_36b6) {
        if !louder { return; }
        let n = w.u8(VOLUME);
        w.call(SOUND, &[0x1b, 0xc, n, 0]);
    } else {
        w.w8(0x8008_36b6, v as u8);
        if !louder { w.call(SOUND, &[0x1b, 0xd, v & 0xff, 0]); return; }
        let n = w.u8(VOLUME);
        w.call(SOUND, &[0x1b, 0xc, n, 0xd, v & 0xff, 0]);
    }
    w.bits(ME + FLAGS, 0x800, 0);
}
/// Quieter while the winch works. (0x8002f280)
pub fn engine_volume(w: &mut impl Host) {
    let v = w.u8(VOLUME);
    let winching = matches!(w.r32(STATE) & 0x700, 0x400 | 0x500);
    if if winching { v < 0xb0 } else { v > 0xfe } { return; }
    w.w8(VOLUME, (if winching { v - 2 } else { v + 2 }) as u8);
    w.bits(ME + FLAGS, 0, 0x800);
}
/// (0x8002d610)
pub fn finish_message(w: &mut impl Host) {
    if w.r32(STATUS) & 0x8000 == 0 { return; }
    w.call(0x8005_68c0, &[]);
    if w.r32(0x8007_e1cc) != 0 { return; }
    w.call(0x8004_4ff4, &[]);
    w.call(0x8004_3ed8, &[]);
    w.bits(STATUS, 0xc000, 0);
    w.call(SOUND, &[0x24, 0]);
}
/// Burn fuel, warn when low, fall when empty. (0x8002d6a0)
pub fn burn_fuel(w: &mut impl Host) {
    const FUEL: u32 = 0x8008_3786;
    let s = w.r32(STATE);
    if s & 0x700 == 0x500 || s & 0x7800 != 0 || w.r32(STATUS) & 0x10 != 0 { return; }
    let (fuel, low, warn) = (w.u16(FUEL), w.u16(0x8008_3788), w.u16(0x8008_378a));
    if fuel < low {
        let mission = w.r32(0x8007_e6ec);
        if w.r32(mission + 12) & 8 != 0 { let full = w.r16(0x8008_3784); w.w16(FUEL, full); }
        let (next, t) = (w.r32(0x8008_3754), w.r32(CLOCK));
        if next == 0 || next < t {
            let r = list::random(w) & 0x3f;
            w.w32(0x8008_3754, t.wrapping_add(r + 0x14));
            w.call(SOUND, &[0x14, 8, 0x25, 0]);
        }
    } else if fuel < warn {
        w.call(SAY, &[5, 0xd0]);
        let v = w.u16(0x8008_378a);
        w.w16(0x8008_378a, v.wrapping_sub(0x200) as u16);
    }
    let rate = (w.r32(STATUS) & 0xf) * 0x3c;
    let dt = w.r32(CLOCK).wrapping_sub(w.r32(ME + TIME));
    let old = w.u16(FUEL);
    let left = old.wrapping_sub((dt << 8).checked_div(rate).unwrap_or(!0));
    w.w16(FUEL, left as u16);
    if old < 0x8000 && left & 0x8000 != 0 {
        w.bits(STATUS, 0, 0x10);
        w.w16(FUEL, 0);
        send(w, ME, 10, 0);
    }
}
/// (0x8002f194)
pub fn rescue_steps(w: &mut impl Host) {
    match w.r32(STATE) & 0x38_0000 {
        0x8_0000 => { w.call(0x8003_0ba4, &[]); w.bits(STATE, 0x38_0000, 0x10_0000); }
        0x18_0000 => { w.bits(STATE, 0x38_0000, 0x20_0000); let t = w.r32(CLOCK); w.w32(0x8008_3774, t.wrapping_add(0xb4)); }
        0x20_0000 if w.r32(0x8008_3774) <= w.r32(CLOCK) => { w.call(0x8003_0b64, &[]); w.bits(STATE, 0x38_0000, 0); }
        _ => {}
    }
}
/// Look at one object under the helicopter: something to clear, pick up, hook or land on. (0x80030e28)
pub fn look_at(w: &mut impl Host, o: u32) -> u32 {
    let kind = w.r32(o + KIND);
    let what = w.r32(kind);
    let data = w.r32(o + DATA);
    if w.r32(o + CARRIER) != w.r32(ME + CARRIER) {
        let s = w.r32(STATE);
        if !matches!(s & 0x700, 0x300..=0x500) && w.r32(kind + 0x14) & 0xc == 0 && s & 0x38 == 0 {
            let top = object::size(w, o, 2).wrapping_add(w.i32(o + POS + 4));
            if w.r32(o + FLAGS) & 0x10 == 0 { let v = w.i32(0x8008_3720).max(top.min(0x20_0000)); w.set(0x8008_3720, v); }
        }
        let m = w.i16(o + 0x28);
        if m == 0x7fff || m == 32000 || data != 0 && w.r8(data + 0x1e) != 0xff { w.bits(STATE, 0, 0x80_0000); }
    }
    if !object::near_mark(w, o) { return 0; }
    let d = w.r32(data + 0x20);
    let use_ = d >> 29;
    let (s, status) = (w.r32(STATE), w.r32(STATUS));
    let place = what == name(b"STAT") || what == name(b"ZONE");
    if s & 0x78ff == 0 && w.r32(o + FLAGS) & 0x4_0000 == 0 {
        match use_ {
            1..=3 => {
                if s & 0x700 != 0 { return 0; }
                if what == name(b"DUDE") && d & 0x80_0000 != 0 && status & 0xf000_0000 == 0 { w.call(SAY, &[5, 0xd2]); return 0; }
                if what != name(b"CRGO") && what != name(b"DUDE") { return 0; }
                w.bits(STATE, 0x38, 8);
            }
            4 => {
                if !place || status & 0x2000 != 0 { return 0; }
                let wants = d >> 25 & 0xf;
                if d & 0x80_0000 == 0 && (wants != 0 || status & 0x80 == 0) && wants & status >> 24 == 0 { return 0; }
                if matches!(s & 0x700, 0 | 0x600 | 0x700) {
                    w.bits(STATE, 0x700, 0x100);
                    let t = w.r32(CLOCK);
                    w.w32(0x8008_3758, t.wrapping_add(0x1e));
                }
            }
            _ => return 0,
        }
    } else {
        if !place || use_ != 5 || status & 0x2000 != 0 || s as u8 != 0x87 || status >> 16 & 0x3f != d >> 23 & 0x3f { return 0; }
        // Lower the load onto its place.
        let load = crate::flight::last_part(w, ME);
        w.bits(STATE, 7, 0x8001);
        let p = w.vec(o + POS);
        let ground = land::height(w, p[0], p[2]);
        let tall = object::size(w, load, 2);
        let h = w.i32(0x8008_3748).wrapping_add(0x1_0000).wrapping_add(tall).wrapping_add(p[1]).wrapping_sub(ground);
        let turn = w.i32(o + ANGLE);
        for (k, v) in [h, p[0], p[2], turn, 0, 0].into_iter().enumerate() { w.set(HOVER + k as u32 * 4, v); }
        w.bits(STATUS, 0x80_0000, 0);
    }
    let id = w.r32(o + ID);
    w.w32(0x8008_3780, id);
    w.w32(0x8008_377c, o);
    0
}
