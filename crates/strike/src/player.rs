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

const LOAD_BITS: u32 = 0x8008_378c;
const ARMOUR: u32 = 0x8008_3680;
const FUEL: u32 = 0x8008_3786;
const TANK: u32 = 0x8008_3784;
const TICKS: u32 = 0x8007_e694;
const PASSENGERS: u32 = 0x8008_3728;
const PASSENGER_COUNT: u32 = 0x8008_3744;

/// Reverse the winch, or finish with it. (0x8002f308)
pub fn turn_winch(w: &mut impl Host) {
    let s = w.r32(STATE);
    let time = 0x8007_e09c + (w.r32(LOAD_BITS) >> 4 & 4);
    let t = match s & 7 {
        1 => { w.w32(STATE, s & !7); return; }
        3 => { w.w32(STATE, s & !7 | 4); return; }
        2 => { let m = w.r32(0x8008_36b0); w.r32(time).wrapping_mul((w.r32(m + 0x40) & 0x7f_ffff) >> 14) >> 8 }
        7 => w.r32(time) >> 1,
        _ => return,
    };
    w.w32(STATE, s & !7 | 5);
    let now = w.r32(TICKS);
    w.w32(0x8008_3750, now.wrapping_add(t));
}
/// (0x8002c6fc)
pub fn speed(w: &mut impl Host, _: u32, _: u32, out: u32) -> u32 { let v = [w.i32(ME + 0x60), 0, w.i32(ME + 0x64)]; w.set_vec(out, v); 0 }
/// Whether the landing place is right below. (0x80031384)
pub fn over_pad(w: &mut impl Host) -> bool {
    let p = w.r32(0x8008_377c);
    p != 0 && { let (a, b) = (w.vec(p + 0x2c), w.vec(ME + 0x2c)); crate::motion::rough(a, b) < 0xe000 }
}
/// The hanging load hits something: the helicopter is thrown back. (0x80031990)
pub fn load_hits(w: &mut impl Host, o: u32, _: u32, other: u32) -> u32 {
    let (c, id) = (w.r32(o + 0x1c), w.r32(o + 0x20));
    let me = w.r32(0x8007_e170);
    if c == id || c != w.r32(me + 0x20) { return 0; }
    w.call(SOUND, &[0x14, 8, 10, 0]);
    let (p, q) = (w.vec(ME + 0x2c), w.vec(other + 0x2c));
    let r = w.push(0x30);
    let v = r + 0x18;
    w.set(v, p[0].wrapping_sub(q[0]));
    w.set(v + 4, p[2].wrapping_sub(q[2]));
    crate::view::set_length(w, 0x2_0000, v);
    let (x, z) = (w.i32(v), w.i32(v + 4));
    w.pop(0x30);
    let yaw = w.i32(ME + 0x38).wrapping_sub(0x200_0000) & 0xfff_ffff;
    for (k, v) in [x.wrapping_add(p[0]), z.wrapping_add(p[2]), yaw, 0, 0].into_iter().enumerate() { w.set(0x8008_370c + k as u32 * 4, v); }
    w.bits(STATE, 0, 0x8000);
    w.bits(LOAD_BITS, 0, 0x80_0000);
    let harm = w.r32(o + 0xa8);
    crate::vehicle::damage(w, other, id, harm);
    0
}
/// Fly by itself to a place and heading. (0x8002d440)
pub fn fly_to_place(w: &mut impl Host, steps: i32) {
    use crate::motion::{move_towards, turn_towards};
    if w.r32(STATE) & 0x8000 == 0 { return; }
    let goal = [0u32, 1, 2, 3, 4].map(|k| w.r32(0x8008_370c + k * 4));
    let at = [0x2c, 0x34, 0x38, 0x3c, 0x40].map(|k| ME + k);
    for k in 0..2 { move_towards(w, goal[k] as i32, at[k], 32, 0xccc, 0x1000_0000, steps); }
    let (share, least) = if w.r32(LOAD_BITS) & 0x80_0000 == 0 { (30, 0xc000) } else { (10, 0x4_0000) };
    turn_towards(w, goal[2], at[2], share, least, 0x1000_0000, steps);
    for k in 3..5 { turn_towards(w, goal[k], at[k], 10, 0x4_0000, 0x1000_0000, steps); }
    if (0..5).all(|k| w.r32(at[k]) == goal[k]) { w.set_vec(ME + 0x60, [0; 3]); w.bits(STATE, 0x8000, 0); }
}
/// Smoke and flames from both engines, more often the less armour is left. (0x8002c104)
pub fn damage_smoke(w: &mut impl Host) {
    use crate::{effect, list, matrix, object};
    for (k, next) in [(7, 0x8008_3768), (8, 0x8008_376c)] {
        if w.r32(next) > w.r32(TICKS) { continue; }
        let r = w.push(0xb0);
        let (from, down, at, way) = (r + 0x38, r + 0x44, r + 0x50, r + 0x5c);
        object::attach_point_3(w, ME, k, from, 0, 0);
        w.set_vec(down, [0, -0x800, 0]);
        let m = w.r32(ME + 0x58) + 4;
        matrix::transform_point(w, m, from, at);
        matrix::rotate_point(w, m, down, way);
        let armour = w.i16(ARMOUR);
        let flame = list::random(w) % 100 < ((0x96 - armour) / 15 + 5) as u32;
        let (scale, look, sound, number) = if flame { (0x3333, 11, 0x14, 13) } else { (0xcccc, 0, 0, 0) };
        effect::start(w, at, way, scale, look, 30, 0, sound, number, 0, 0, 0);
        w.pop(0xb0);
        let v = list::random(w);
        let armour = w.i16(ARMOUR);
        let wait = if k == 7 { v % (armour.max(5) / 5) as u32 } else if armour > 4 { v % (armour / 5) as u32 } else { 0 };
        let now = w.r32(TICKS);
        w.w32(next, now.wrapping_add(wait + 10));
    }
}
/// Take a passenger on board. (0x80031550)
pub fn board(w: &mut impl Host, o: u32) {
    let n = w.r32(PASSENGER_COUNT);
    if n < 7 { w.w32(PASSENGER_COUNT, n + 1); w.w32(PASSENGERS + n * 4, o); count_passengers(w); }
}
/// (0x8003159c)
pub fn leave_board(w: &mut impl Host, o: u32) {
    let n = w.r32(PASSENGER_COUNT);
    let Some(k) = (0..n).find(|k| w.r32(PASSENGERS + k * 4) == o) else { return };
    for k in k..n - 1 { let v = w.r32(PASSENGERS + 4 + k * 4); w.w32(PASSENGERS + k * 4, v); }
    w.w32(PASSENGER_COUNT, n - 1);
    count_passengers(w);
}
/// Seats taken, and what special passengers can do. (0x80031414)
pub fn count_passengers(w: &mut impl Host) {
    let mut v = w.r32(LOAD_BITS) & 0xff_f87f;
    for k in 0..w.r32(PASSENGER_COUNT) {
        let p = w.r32(PASSENGERS + k * 4);
        let d = w.r32(p + 0x10);
        let f = w.r32(d + 0x20);
        let skill = f >> 25 & 15;
        let seats = ((v >> 8 & 7) + 1 & 7) << 8;
        let all = (v >> 24 & 15 | skill) << 24;
        v = if skill == 0 { v & 0xffff_f8ff | seats | 0x80 } else if f & 0x100_0000 == 0 { v & 0xf0ff_f8ff | all | seats } else { v & 0xff_ffff | all | (v >> 28 | skill) << 28 };
    }
    w.w32(LOAD_BITS, v);
}
/// The player's helicopter is told something. (0x8002b93c)
pub fn message(w: &mut impl Host, o: u32, way: u32, m: u32, by: u32) -> u32 {
    use crate::{list, object, spawn, timer, weapon};
    const ENDING: u32 = 0x8008_375c;
    let what = w.u8(m) & 0x7f;
    let v = w.u16(m + 2);
    let count = { let d = w.r32(o + 0x10); w.i16(d + 8) as u32 };
    let mission = w.r32(0x8007_e6ec);
    match what {
        8 => {
            let r = object::usual(w, o, way, m, by);
            if w.r32(LOAD_BITS) >> 11 & 1 == 0 && w.i16(ARMOUR) < 0x97 { w.call(SAY, &[5, 0xd1]); w.bits(LOAD_BITS, 0, 0x800); }
            return r;
        }
        10 => if w.r32(mission + 12) & 1 == 0 {
            if w.r32(STATE) & 0x7800 == 0 { w.bits(STATE, 0x7800, 0x800); let t = w.r32(TICKS); w.w32(ENDING, t); }
        } else {
            let d = w.r32(ME + 0x10);
            let (look, part) = (w.r32(d), w.i16(ME + 0x2a));
            let full = spawn::model_number(w, look, part);
            w.w16(ARMOUR, full as u16);
            w.bits(LOAD_BITS, 0x800, 0);
        },
        12 => object::retire(w, o),
        // Fuel; the fourth time ends the mission if it can be lost.
        15 => {
            if w.i32(mission + 0x14) > 0 {
                let s = w.r32(STATE);
                let n = (s >> 25 & 7) + 1 & 7;
                w.w32(STATE, s & 0xf1ff_ffff | n << 25);
                if n == 4 { w.bits(STATE, 0x0e00_7800, 0x800_0800); let t = w.r32(TICKS); w.w32(ENDING, t.wrapping_add(300)); w.w8(mission, 0); }
            }
            let (fuel, tank) = (w.u16(FUEL), w.u16(TANK));
            let sum = fuel + v * 0x100;
            let fuel = if tank < sum { tank } else { sum } as u16;
            w.w16(FUEL, fuel);
            w.w16(0x8008_378a, if fuel < 0xe00 { 0 } else { 0xe00 });
        }
        16 => { let n = w.r8(mission) as i8; if n < 0x7f { w.w8(mission, (n + 1) as u8); } }
        17 | 19 => {
            let p = list::by_id(w, v * 0x2000 + 0xc00);
            if p != 0 {
                if what == 17 { object::retire(w, p); board(w, p); w.bits(p + 0x14, 0, 0x4_0000); } else { leave_board(w, p); w.bits(p + 0x14, 0x4_0000, 0); }
            }
        }
        30 => {
            let k = w.u8(m + 1);
            if w.r32(0x8008_3794) & 8 != 0 && k == 0xfe {
                w.w16(TANK, 0xc800);
                let f = w.r16(FUEL).wrapping_add(0x6400);
                w.w16(FUEL, f.min(0xc800));
                w.bits(LOAD_BITS, 0, 0x20);
            }
            let guns = w.r32(0x8008_3724);
            weapon::refill_matching(w, guns, k, v as i16 as u32);
        }
        0x2c => { let (guns, how) = (w.r32(0x8008_3724), w.u8(m + 1)); weapon::exchange(w, guns, v & 0xff, v >> 8, how); }
        0x3e => w.bits(LOAD_BITS, 0, 0x40),
        _ => { if what == 22 { w.bits(LOAD_BITS, 0x800, 0); } return object::usual(w, o, way, m, by); }
    }
    let d = w.r32(o + 0x10);
    if count != 0 && w.r32(d + 4) >> (what & 31) & 1 != 0 { let (id, first) = (w.r32(o + 0x20), w.u16(d + 10)); timer::run_events(w, by, id, first, count, what); }
    0
}
/// Take a passenger of one of these kinds off the list, or one of no such kind if none is given. (0x80031670)
pub fn take_passenger(w: &mut impl Host, kinds: u32) -> u32 {
    const KINDS: u32 = 0x1e00_0000;
    let (list, count, kinds) = (ME + 0xd0, ME + 0xec, kinds & KINDS);
    let n = w.r32(count);
    for k in 0..n {
        let o = w.r32(list + k * 4);
        let d = w.r32(o + 0x10);
        let v = w.r32(d + 0x20) & KINDS;
        if if kinds == 0 { v != 0 } else { v & kinds == 0 } { continue; }
        for i in k + 1..n { let v = w.r32(list + i * 4); w.w32(list + i * 4 - 4, v); }
        w.w32(count, n - 1);
        count_passengers(w);
        return o;
    }
    0
}
/// (0x80030b64)
pub fn show_parts(w: &mut impl Host) { let mut p = ME; while p != 0 { w.bits(p + 0x14, 0x4000_0000, 0); p = w.r32(p + 8); } }
/// (0x80030ba4)
pub fn hide_parts(w: &mut impl Host) { let mut p = ME; while p != 0 { w.bits(p + 0x14, 0, 0x4000_0000); p = w.r32(p + 8); } }
/// Leave a copy of the helicopter where it is, and put the real one beside it, turned to one side. (0x8002d89c)
pub fn step_aside(w: &mut impl Host) {
    const COPY: u32 = ME + 0x140;
    let m = w.r32(ME + 0x58);
    w.bits(ME + 0x14, 0x1000_0000, 0);
    for a in (0..0x140).step_by(4) { let v = w.r32(ME + a); w.w32(COPY + a, v); }
    crate::create::swap_player(w, COPY);
    w.w32(ME + 0xb0, 0x3_0000); w.w32(ME + 0xc0, 0); w.w32(ME + 0xc4, 0);
    w.bits(ME + 0x14, 0, 0x1000_0000);
    let (x, z, turn) = (w.i32(ME + 0x2c), w.i32(ME + 0x34), w.r32(ME + 0x38));
    w.set(ME + 0xb4, x); w.set(ME + 0xb8, z); w.w32(ME + 0xbc, turn);
    let odd = crate::list::random(w) & 1 != 0;
    let (dx, dz) = (w.i32(m + 4) << 4, w.i32(m + 12) << 4);
    let (x, z, turn) = if odd { (x.wrapping_sub(dx), z.wrapping_sub(dz), turn.wrapping_add(0x600_0000)) } else { (x.wrapping_add(dx), z.wrapping_add(dz), turn.wrapping_sub(0x600_0000)) };
    w.w32(ME + 0x38, turn & 0xfff_ffff);
    w.set(ME + 0x2c, x); w.set(ME + 0x34, z);
    let h = w.call(0x8009_accc, &[x as u32, z as u32]) as i32;
    w.set(ME + 0x30, h.wrapping_add(0x3_0000));
}
