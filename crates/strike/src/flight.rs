//! Flying the helicopter: controls, movement, winch, landing, crashing, weapons and drawing.
use crate::{effect, host::{Host, V3}, land, list, matrix, model, motion, nearest, object::{self, method, ANGLE, CARRIER, DATA, FLAGS, ID, KIND, MODEL, PART, POS, TIME}, pad, player::{self, CLOCK, ME, SAY, SOUND, STATE, STATUS}, spawn, sweep, vehicle};

const MISSION: u32 = 0x8007_e6ec;
const HOVER: u32 = 0x8008_3708;
/// The object being hooked, landed on or cleared: address and id.
const TARGET: u32 = 0x8008_377c;
const TARGET_ID: u32 = 0x8008_3780;
const GUNS: u32 = 0x8008_3724;
/// More flags: 1 rolling over, 2 firing, 4 out of control.
const MORE: u32 = 0x8008_3794;
const SPEED: u32 = 0x8008_36b8;
const FUEL: u32 = 0x8008_3786;
const CRASH_TIME: u32 = 0x8008_375c;
const LAND_TIME: u32 = 0x8008_3758;
const WINCH_TIME: u32 = 0x8008_3750;
const HOOK_TIME: u32 = 0x8008_3770;
const BREAK_TIME: u32 = 0x8008_3778;
const BOARD_TIME: u32 = 0x8008_3760;
/// Asks the mission loop to pause, land or end.
const REQUEST: u32 = 0x8007_e510;
const fn name(b: &[u8; 4]) -> u32 { u32::from_be_bytes(*b) }
const PERSON: u32 = name(b"DUDE");
const SHADOW: u32 = name(b"SHDW");

fn what(w: &mut impl Host, o: u32) -> u32 { let k = w.r32(o + KIND); w.r32(k) }
fn data_flags(w: &mut impl Host, o: u32) -> u32 { let d = w.r32(o + DATA); w.r32(d + 0x20) }
fn state(w: &mut impl Host) -> u32 { w.r32(STATE) }
fn status(w: &mut impl Host) -> u32 { w.r32(STATUS) }
fn to(w: &mut impl Host, clear: u32, set: u32) { w.bits(STATE, clear, set) }
fn set_timer(w: &mut impl Host, t: u32, after: u32) { let c = w.r32(CLOCK); w.w32(t, c.wrapping_add(after)); }
fn due(w: &mut impl Host, t: u32) -> bool { w.r32(t) <= w.r32(CLOCK) }
fn say(w: &mut impl Host, n: u32) { w.call(SOUND, &[0x14, 8, n, 0]); }
fn forget(w: &mut impl Host) { w.w32(TARGET, 0); w.w32(TARGET_ID, 0); }
fn send(w: &mut impl Host, o: u32, message: u32, by: u32) { let f = w.push(0x20); w.w32(f + 0x10, message); method(w, o, 0x40, f + 0x10, by); w.pop(0x20); }
fn view(w: &mut impl Host, k: u32) { w.call(0x8004_44b4, &[k]); }
fn cable(w: &mut impl Host) { w.call(0x8002_f308, &[]); }

/// Last part of an object. (0x80046450)
pub fn last_part(w: &mut impl Host, mut o: u32) -> u32 { let mut last = 0; while o != 0 { last = o; o = w.r32(o + PART); } last }
/// Unlink the last part and return it. (0x80046474)
pub fn take_last_part(w: &mut impl Host, mut o: u32) -> u32 {
    let (mut before, mut last) = (0, 0);
    while o != 0 { before = last; last = o; o = w.r32(o + PART); }
    if before == 0 { return 0; }
    w.w32(before + PART, 0);
    last
}
/// Heading and slope from one point to another. (0x8003d100)
pub fn angles_between(w: &mut impl Host, a: u32, b: u32, out: u32) {
    const RATAN2: u32 = 0x8006_0f30;
    let (p, q) = (w.vec(a), w.vec(b));
    let (x, z) = (p[0].wrapping_sub(q[0]), q[2].wrapping_sub(p[2]));
    let yaw = w.call(RATAN2, &[z as u32, x as u32]).wrapping_mul(0x1_0000).wrapping_add(0xfc00_0000) & 0xfff_ffff;
    w.w32(out, yaw);
    let z = w.tables().rotate(((yaw as i32).wrapping_neg() >> 16) as u32, x, z).1;
    let pitch = w.call(RATAN2, &[z as u32, q[1].wrapping_sub(p[1]) as u32]);
    w.w32(out + 4, 0x400_0000u32.wrapping_sub(pitch.wrapping_mul(0x1_0000)) & 0xfff_ffff);
    w.w32(out + 8, 0);
}

/// Everything but movement, once per step. (0x8002be04)
pub fn think(w: &mut impl Host, o: u32) -> u32 {
    if w.r32(CLOCK) == w.r32(o + TIME) { return 0; }
    if state(w) & 0xc0 != 0 { let l = last_part(w, o); if what(w, l) == SHADOW { to(w, 0xc0, 0); cable(w); } }
    read_controls(w);
    player::burn_fuel(w);
    hook(w);
    winch(w);
    crash(w);
    break_up(w);
    landing(w);
    player::rescue_steps(w);
    player::engine_volume(w);
    fire(w);
    player::set_hover(w);
    player::release_load(w);
    player::finish_message(w);
    if status(w) & 0x800 != 0 && state(w) & 0x7800 == 0 && w.i16(ME + 0x28) > 0 { w.call(0x8002_c104, &[]); }
    0
}
/// Take queued button events and note what is held. (0x80030750)
pub fn read_controls(w: &mut impl Host) {
    let f = w.push(0x20);
    loop {
        let (q, t) = (w.r32(0x8007_e5cc), w.r32(CLOCK));
        if !pad::dequeue(w, q, t, f + 0x10) { break; }
        let e = w.r8(f + 0x10);
        if status(w) & 0x4000 == 0 {
            match e {
                0xe => w.w32(REQUEST, 3),
                0xc => if state(w) & 0xc0 == 0x80 { w.bits(STATUS, 0, 0x1000); },
                0xf => { let n = if w.r32(0x8007_e54c) == 0 { 0x8b } else { 0x8c }; say(w, n); w.call(0x8004_4464, &[]); }
                0x12 => { say(w, 0x36); w.w32(0x8007_df98, 1); }
                _ => {}
            }
        }
        if e == 0xb { let v = w.i32(0x8007_e0e4); w.set(0x8007_e0e4, if v > 1 { 0 } else { v + 1 }); }
    }
    w.pop(0x20);
    let free = status(w) & 0x4000 == 0;
    let mut any = |l: &[u32]| l.iter().any(|a| w.r8(*a) != 0);
    let moving = free && any(&[0x8007_e6f4, 0x8007_e6fc, 0x8007_e764, 0x8007_e768, 0x8007_e720, 0x8007_e70c]);
    let firing = free && any(&[0x8007_e678, 0x8007_e784, 0x8007_e630, 0x8007_e680]);
    w.bits(STATUS, 0x2000, if moving { 0x2000 } else { 0 });
    w.bits(MORE, 2, if firing { 2 } else { 0 });
}
/// Turn the held buttons into movement. (0x8002bf44)
pub fn steer(w: &mut impl Host, o: u32) -> u32 {
    if w.r32(CLOCK) == w.r32(o + TIME) { return 0; }
    let still = state(w) & 0x700 == 0x500 || land::clearance(w, ME + POS) < 0x2_0000 || status(w) & 0x2000 == 0;
    let mut push = [0; 3];
    if !still {
        // Each pair of buttons cancels out; the second table entry is for the first button alone.
        for (k, (a, b, power, sign)) in [(0x8007_e764, 0x8007_e768, 0x8007_54a8, 1), (0x8007_e720, 0x8007_e70c, 0x8007_54b8, -1), (0x8007_e6f4, 0x8007_e6fc, 0x8007_54c8, 1)].into_iter().enumerate() {
            let (p, q) = (w.r8(a), w.r8(b));
            if p != q { let v = w.i32(power); push[k] = if (p == 0) == (sign == 1) { v } else { v.wrapping_neg() }; }
        }
    }
    advance(w, push);
    if state(w) & 0xc0 != 0 { let l = last_part(w, o); if what(w, l) == PERSON { w.call(0x8003_0d58, &[l + POS]); } }
    player::engine_sound(w);
    0
}
/// (0x8002ccb4)
pub fn move_by(w: &mut impl Host, push: u32) { let p = w.vec(push); advance(w, p) }
fn advance(w: &mut impl Host, push: V3) {
    let dt = w.i32(CLOCK).wrapping_sub(w.i32(ME + TIME));
    if w.r32(MORE) & 4 != 0 { return; }
    if state(w) & 0x8000 != 0 { w.call(0x8002_d440, &[dt as u32]); } else {
        for k in 0..3 { change_speed(w, k, push[k as usize], dt); }
        glide(w, dt);
    }
    let (x, z) = (w.i32(ME + POS), w.i32(ME + POS + 8));
    let r = object::size(w, ME, 0) << 1;
    let ground = if matches!(state(w) & 0x700, 0x300..=0x500) { land::height(w, x, z) } else { w.call(0x8009_a8b8, &[x as u32, z as u32, r as u32]) as i32 };
    w.set(0x8008_3720, ground);
    to(w, 0x80_0000, 0);
    sweep::visit_near(w, x, z, r, 0x8003_0e00, ME, 0x8003_0e28, ME, 1);
    let want = w.i32(HOVER).wrapping_add(w.i32(0x8008_3720));
    motion::move_towards(w, want, ME + POS + 4, 0x18, 0xccc, 0x1000_0000, dt);
}
/// Speed up while pushed, otherwise slow to a stop. Settings: push, brake, highest, lowest.
fn change_speed(w: &mut impl Host, k: u32, push: i32, dt: i32) {
    let (at, set) = (SPEED + k * 4, 0x8007_54a8 + k * 16);
    let v = w.i32(at);
    let n = if push != 0 {
        let n = v.wrapping_add(push.wrapping_mul(dt));
        let (most, least) = (w.i32(set + 8), w.i32(set + 12));
        if n < least { least } else if n > most { most } else { n }
    } else {
        let brake = w.i32(set + 4).wrapping_mul(dt);
        if v < 1 { v.wrapping_add(brake).min(0) } else { v.wrapping_sub(brake).max(0) }
    };
    if push != 0 || v != 0 { w.set(at, n); }
}
/// Move at the current speed, inside the map, leaning into it.
fn glide(w: &mut impl Host, dt: i32) {
    let v = w.vec(SPEED);
    if v[0] != 0 || v[1] != 0 {
        let d = [v[0].wrapping_mul(dt), 0, v[1].wrapping_mul(dt)];
        let sh = (d[0].wrapping_abs().max(d[2].wrapping_abs()) as u32).leading_zeros() as i32 - 0x1a;
        let sh = sh.max(0) as u32;
        let m = w.r32(ME + MODEL);
        matrix::use_matrix(w, m + 4, 0, 8);
        let d = matrix::transform(w, d.map(|v| v.wrapping_shl(sh))).map(|v| v >> sh);
        let (wide, high) = (w.u16(0x8008_88e6) as i32, w.u16(0x8008_88e8) as i32);
        let x = w.i32(ME + POS).wrapping_add(d[0]);
        let mut z = w.i32(ME + POS + 8).wrapping_add(d[2]);
        let from_top = 0x200_0000i32.wrapping_sub(z);
        if from_top < 0x28_0000 { z = 0x1d8_0000; } else if high * 0x1000 - 0x28_0001 < from_top { z = 0x228_0001 - high * 0x1000; }
        w.set(ME + POS, if x < 0x28_0000 { 0x28_0000 } else { x.min((wide - 0x280) * 0x1000 - 1) });
        w.set(ME + POS + 8, z);
    }
    if v[2] != 0 { let a = w.i32(ME + ANGLE).wrapping_add(v[2].wrapping_mul(dt)); w.set(ME + ANGLE, a & 0xfff_ffff); }
    w.set(ME + ANGLE + 4, v[1].wrapping_mul(-0x200) & 0xfff_ffff);
    w.set(ME + ANGLE + 8, v[2].wrapping_mul(16).wrapping_add(v[0].wrapping_mul(0x800)) & 0xfff_ffff);
}

fn hover_over(w: &mut impl Host, o: u32, turn: i32) {
    let p = w.vec(o + POS);
    for (k, v) in [p[0], p[2], turn, 0, 0].into_iter().enumerate() { w.set(HOVER + 4 + k as u32 * 4, v); }
    w.bits(STATUS, 0x80_0000, 0);
}
/// Low enough for the hook to reach an object.
fn lower_to(w: &mut impl Host, o: u32) {
    let p = w.vec(o + POS);
    let base = w.i32(0x8008_3748).wrapping_add(0x1_0000);
    let ground = land::height(w, p[0], p[2]);
    let tall = if what(w, o) == PERSON { 0 } else { object::size(w, o, 2) };
    w.set(HOVER, base.wrapping_add(tall).wrapping_add(p[1]).wrapping_sub(ground));
}
/// Picking something up. (0x8002fc8c)
pub fn hook(w: &mut impl Host) {
    let id = w.r32(TARGET_ID);
    let o = list::by_id(w, id);
    w.w32(TARGET, o);
    if o == 0 { w.w32(TARGET_ID, 0); to(w, 0x38, 0x30); }
    let s = state(w);
    match s & 0x38 {
        8 => if w.r32(TARGET_ID) == 0 { to(w, 0x38, 0); } else { set_timer(w, HOOK_TIME, 0x2d); to(w, 0x38, 0x10); },
        0x10 => if object::near_mark(w, o) { if due(w, HOOK_TIME) { to(w, 0x3f, 0x19); lower_to(w, o); } } else { to(w, 0x38, 0x30); },
        0x18 => if !object::near_mark(w, o) { to(w, 0x38, 0x30); } else if s & 0xc7 == 3 && w.call(0x8003_1384, &[]) != 0 {
            to(w, 0x38, 0x8020);
            lower_to(w, o);
            let turn = w.i32(ME + ANGLE);
            hover_over(w, o, turn);
        },
        0x20 if s & 0x8000 == 0 => attach(w, o),
        0x28 => { to(w, 0x38, 0); cable(w); }
        0x30 => { cable(w); forget(w); to(w, 0x38, 0); }
        _ => {}
    }
}
fn attach(w: &mut impl Host, o: u32) {
    let d = data_flags(w, o);
    if what(w, o) == PERSON {
        let room = if d & 0x100_0000 == 0 { status(w) >> 8 & 7 < 6 } else { w.i32(0x8008_3744) < 7 };
        if !room { forget(w); to(w, 0x38, 0x30); w.call(SAY, &[5, 0xd5]); return; }
    }
    if w.r32(o + CARRIER) == w.r32(o + ID) { object::retire(w, o); } else { spawn::detach(w, o); let id = w.r32(o + ID); w.w32(o + CARRIER, id); }
    let me = w.r32(ME + ID);
    send(w, o, 0x1_0002, me);
    w.bits(o + FLAGS, 0, 0x4_0000);
    spawn::join(w, ME, o);
    let me = w.r32(ME + ID);
    w.w32(o + CARRIER, me);
    to(w, 0xf8, 0x68);
    let turn = w.i32(ME + ANGLE).wrapping_sub(w.i32(o + ANGLE));
    w.set_vec(o + ANGLE, [turn, 0, 0]);
    if d >> 29 == 2 { w.bits(STATUS, 0x3f_0000, (d >> 23 & 0x3f) << 16); }
}
/// Lowering and raising the winch. The cable's length is in its model's animation. (0x8002f424)
pub fn winch(w: &mut impl Host) {
    let place = { let m = w.r32(ME + MODEL); m + 0x40 };
    let old = w.r32(place);
    let length = |v: u32| old & 0xff80_3fff | v << 14;
    let fast = status(w) >> 4 & 4;
    let (lower, raise) = (w.r32(0x8007_e0a4 + fast), w.r32(0x8007_e09c + fast));
    let s = state(w);
    let o = w.r32(TARGET);
    let per = |n: u32, d: u32| (n << 8).checked_div(d).unwrap_or(!0);
    let end = |w: &mut _, v: u32| { let m = Host::r32(w, ME + MODEL); Host::w32(w, m + 0x40, v); };
    match s & 7 {
        1 => {
            if o != 0 && object::near_mark(w, o) {
                if s & 0xc0 == 0x80 { set_timer(w, WINCH_TIME, lower >> 1); } else { set_timer(w, WINCH_TIME, lower); if w.r32(0x8007_e54c) == 0 { view(w, 3); } }
                say(w, 0x1c);
                to(w, 7, 2);
                return end(w, old);
            }
            to(w, 0x3f, 0x30);
            forget(w);
        }
        2 => {
            if due(w, WINCH_TIME) { to(w, 7, 3); return end(w, length(0x100)); }
            let (now, until) = (w.r32(CLOCK), w.r32(WINCH_TIME));
            let v = if s & 0xc0 == 0x80 { per(now.wrapping_sub(until.wrapping_sub(lower >> 1)), lower) + 0x80 } else { per(now.wrapping_sub(until.wrapping_sub(lower)), lower) };
            nearest::offer(w, ME, 0x1d, 200, 1);
            let o = w.r32(TARGET);
            if o == 0 || !object::near_mark(w, o) { forget(w); to(w, 0x3f, 0x35); return end(w, old); }
            return end(w, length(v));
        }
        3 => {
            if o != 0 && data_flags(w, o) >> 29 == 5 && w.call(0x8003_1384, &[]) != 0 && state(w) & 0x80c0 == 0x80 {
                let load = take_last_part(w, ME);
                put_at(w, load, o);
                let id = w.r32(load + ID);
                send(w, o, 0x13, id);
                send(w, load, 0x13, 0);
                forget(w);
                to(w, 0xff, 0x34);
            }
            return end(w, old);
        }
        4 => {
            let half = s & 0xc0 == 0x40 && data_flags(w, o) >> 29 == 2;
            to(w, 7, 6);
            set_timer(w, WINCH_TIME, if half { raise >> 1 } else { raise });
        }
        5 => {
            // Interrupted: raise from where it is.
            let (now, until) = (w.r32(CLOCK), w.r32(WINCH_TIME));
            let v = if s & 0xc0 == 0x80 { per(now.wrapping_sub(until.wrapping_sub(raise >> 1)), raise) + 0x80 } else { per(now.wrapping_sub(until.wrapping_sub(raise)), raise) };
            let half = s & 0xc0 == 0x40 && data_flags(w, o) >> 29 == 2;
            to(w, 7, 6);
            set_timer(w, WINCH_TIME, v.wrapping_mul(raise) >> if half { 9 } else { 8 });
        }
        6 => {
            if due(w, WINCH_TIME) {
                say(w, 0x1c);
                let v = if s & 0xc0 == 0x40 { bring_in(w, old & 0xff80_3fff) } else { to(w, 7, 0); old & 0xff80_3fff };
                return end(w, v);
            }
            nearest::offer(w, ME, 0x1e, 200, 1);
            let left = w.r32(WINCH_TIME).wrapping_sub(w.r32(CLOCK));
            let v = per(left, raise) + if s & 0xc0 == 0x40 && data_flags(w, o) >> 29 == 2 { 0x80 } else { 0 };
            return end(w, length(v));
        }
        _ => return end(w, old),
    }
    if w.r32(0x8007_e54c) == 3 { view(w, 0); }
    end(w, old);
}
/// What was on the hook has reached the helicopter.
fn bring_in(w: &mut impl Host, mut v: u32) -> u32 {
    let load = last_part(w, ME);
    if data_flags(w, load) >> 29 == 2 { v |= 0x20_0000; to(w, 0xc0, 0x87); } else {
        take_last_part(w, ME);
        w.w16(load + 0x2a, 0xffff);
        let id = w.r32(load + ID);
        w.w32(load + CARRIER, id);
        if what(w, load) == PERSON { w.call(0x8003_1550, &[load]); } else { object::free_later(w, load); }
        to(w, 0xc7, 0);
    }
    let me = w.r32(ME + ID);
    send(w, load, 2, me);
    v
}
/// Return an object to the world where another stands.
fn put_at(w: &mut impl Host, load: u32, o: u32) {
    w.w16(load + 0x2a, 0xffff);
    let id = w.r32(load + ID);
    w.w32(load + CARRIER, id);
    let p = w.vec(o + POS);
    w.set_vec(load + POS, p);
    let t = w.r32(CLOCK);
    w.w32(load + TIME, t.wrapping_sub(1));
    spawn::enter(w, load);
}
/// Can people of this sort get off here?
fn can_unload(w: &mut impl Host, d: u32) -> bool {
    let s = status(w);
    w.r32(0x8008_3744) != 0 && (d >> 25 & 0xf == 0 && s & 0x80 != 0 || d >> 25 & 0xf & s >> 24 != 0)
}
/// Landing at a base or pad and taking off again. (0x8002ea38)
pub fn landing(w: &mut impl Host) {
    const LANDING: u32 = 0x700;
    let s = state(w);
    let o = w.r32(TARGET);
    let leaving = |w: &mut _| status(w) & 0x2000 != 0 || Host::r32(w, MORE) & 2 != 0;
    match s & LANDING {
        0x100 => {
            if !due(w, LAND_TIME) { if o != 0 && object::near_mark(w, o) && !leaving(w) { return; } } else if o != 0 {
                w.set(HOVER, 0x3_0000);
                let turn = w.i32(o + ANGLE);
                hover_over(w, o, turn);
                return to(w, LANDING, 0x8200);
            }
            forget(w);
            to(w, LANDING, 0);
        }
        0x200 => {
            if s & 0x8000 == 0 { return to(w, LANDING, 0x300); }
            if !leaving(w) || s & 0x7800 != 0 { return; }
            to(w, LANDING | 0x8000, 0);
            forget(w);
        }
        0x300 => {
            if leaving(w) && s & 0x7800 == 0 { forget(w); return to(w, LANDING, 0); }
            w.set(HOVER, 0x1_0000);
            to(w, LANDING, 0x400);
            if s & 0x7800 == 0 {
                if o == 0 { forget(w); to(w, LANDING, 0); } else { let turn = w.i32(o + ANGLE); hover_over(w, o, turn); to(w, 0, 0x8000); }
            }
            set_timer(w, LAND_TIME, 0xb4);
        }
        0x400 => {
            let p = w.vec(ME + POS);
            let ground = land::height(w, p[0], p[2]);
            if p[1] <= w.i32(HOVER).wrapping_add(ground) || due(w, LAND_TIME) {
                let m = w.r32(MISSION);
                if s & 0x7800 == 0 && o != 0 && data_flags(w, o) & 0x80_0000 != 0 && (w.i32(m + 0x14) > 0 || w.call(0x8002_8cf4, &[]) != 0) { w.w32(REQUEST, 2); }
                if state(w) & 0x38_0000 == 0x10_0000 { to(w, LANDING, 0x500); } else { to(w, 0x38_0000 | LANDING, 0x8_0500); }
            } else if leaving(w) && s & 0x7800 == 0 { to(w, LANDING, 0); forget(w); }
        }
        0x500 if s & 0x7800 == 0 => {
            if o != 0 && due(w, BOARD_TIME) {
                let d = data_flags(w, o);
                if d & 0x80_0000 == 0 { unload(w, o, d); } else { let m = w.r32(MISSION); if w.i32(m + 0x14) > 0 { w.w32(REQUEST, 2); } }
            }
            if status(w) & 0x2000 != 0 { to(w, LANDING, 0x600); }
        }
        0x600 => {
            if s & 0x38_0000 != 0 { to(w, 0x38_0000 | LANDING, 0x18_0700); } else { to(w, 0, 0x700); }
            w.set(HOVER, 0x3_0000);
            set_timer(w, LAND_TIME, 0xb4);
        }
        0x700 => if due(w, LAND_TIME) { to(w, LANDING, 0); },
        _ => {}
    }
}
/// Let one passenger off.
fn unload(w: &mut impl Host, o: u32, d: u32) {
    let person = w.call(0x8003_1670, &[d]);
    if person == 0 { return; }
    let p = w.vec(o + POS);
    w.set_vec(person + POS, p);
    let t = w.r32(CLOCK);
    w.w32(person + TIME, t.wrapping_sub(1));
    let wait = list::random(w) % 0x3c + 0x78;
    set_timer(w, BOARD_TIME, wait);
    let id = w.r32(person + ID);
    send(w, o, 0x13, id);
    send(w, person, 0x13, 0);
    spawn::enter(w, person);
    if !can_unload(w, d) { w.w32(BOARD_TIME, 0); forget(w); to(w, 0x738, 0x630); }
}

/// From being shot down to flying again, or the end of the game. (0x8002da5c)
pub fn crash(w: &mut impl Host) {
    const CRASH: u32 = 0x7800;
    /// It falls apart in the air rather than coming down to land.
    const DESTROYED: u32 = 0x100_0000;
    const LAST_LIFE: u32 = 0x100;
    let s = state(w);
    match s & CRASH {
        0x800 if due(w, CRASH_TIME) => {
            cable(w);
            if state(w) & 0xc0 != 0 { w.bits(STATUS, 0, 0x1000); }
            w.bits(STATUS, 0, 0x4000);
            w.call(0x8003_8170, &[]);
            if state(w) & 0x38_0000 != 0x10_0000 { to(w, 0x38_0000, 0x8_0000); }
            if state(w) & 0x80_0000 != 0 || !can_land(w) { to(w, 0, DESTROYED); } else { to(w, 0x700, 0x300); }
            w.call(0x8004_448c, &[]);
            view(w, 2);
            let m = w.r32(MISSION);
            let lives = w.r8(m);
            if lives == 0 { w.bits(ME + FLAGS, 0, LAST_LIFE); } else if w.r32(m + 12) & 4 == 0 { w.w8(m, lives - 1); }
            to(w, CRASH, 0x1000);
        }
        0x1000 => {
            let last = w.r32(ME + FLAGS) & LAST_LIFE != 0;
            if s & DESTROYED == 0 {
                say(w, 0x37);
                set_timer(w, CRASH_TIME, 0x5a);
                to(w, CRASH, if last { 6 } else { 3 } << 11);
            } else {
                set_timer(w, CRASH_TIME, 0xb4);
                if last { return to(w, CRASH, 0x3000); }
                w.call(0x8003_8d50, &[ME]);
                let size = object::size(w, ME, 1);
                effect::start(w, ME + POS, 0, size, 10, 0, 0x200, 0x14, 0x3b, 0, 0, 0);
                say(w, 0x3b);
                w.bits(ME + FLAGS, 0, 0x800_0000);
                w.call(0x8002_d89c, &[]);
                to(w, CRASH, 0x1800);
            }
        }
        0x1800 if due(w, CRASH_TIME) && (s & DESTROYED == 0 || w.r32(ME + FLAGS) & 0x1000_0000 != 0) => { w.call(0x8003_0a24, &[]); to(w, CRASH, 0x2000); }
        0x2000 if status(w) & 0x8000 == 0 => {
            if s & DESTROYED != 0 { to(w, 0, 0x8000); w.bits(ME + FLAGS, 0x800_0000, 0); }
            say(w, 0x38);
            to(w, CRASH, 0x2800);
            set_timer(w, CRASH_TIME, 0x5a);
        }
        0x2800 if due(w, CRASH_TIME) && s & 0x8000 == 0 => {
            if status(w) & 0x10 == 0 { if w.u16(FUEL) < 0x1900 { w.w16(FUEL, 0x1900); } } else { w.bits(STATUS, 0x10, 0); let v = w.r16(0x8008_3784); w.w16(FUEL, v); }
            let fuel = w.u16(FUEL);
            w.w16(0x8008_378a, if fuel < 0xe00 { 0 } else { 0xe00 });
            if state(w) & 0x38_0000 != 0 { to(w, 0x38_0000, 0x18_0000); }
            let data = w.r32(ME + DATA);
            let (look, part) = (w.r32(data), w.i16(ME + 0x2a));
            let m = spawn::model_number(w, look, part);
            w.w16(ME + 0x28, m as u16);
            w.bits(STATUS, 0x800, 0);
            let guns = w.r32(GUNS);
            w.call(0x8004_bf44, &[guns, 0xff]);
            if state(w) & DESTROYED == 0 { to(w, 0x7f00, 0x600); } else { to(w, CRASH, 0); w.call(0x8004_97dc, &[]); to(w, DESTROYED, 0); }
            w.call(0x8004_44a0, &[]);
            w.bits(STATUS, 0x4000, 0);
        }
        0x3000 if due(w, CRASH_TIME) => { w.call(0x8003_0a24, &[]); to(w, CRASH, 0x3800); }
        0x3800 if status(w) & 0x8000 == 0 => to(w, 0x7_7800, 0x1_4000),
        0x4000 if s & 0x7_0000 == 0 && w.r32(0x8007_e68c) == 0 => { send(w, ME, 12, 0); w.call(0x8003_0be0, &[]); w.w32(REQUEST, 1); }
        _ => {}
    }
}
/// Is the ground below dry, and flat enough by the angle of the shadow?
fn can_land(w: &mut impl Host) -> bool {
    let (x, z) = (w.r32(ME + POS), w.r32(ME + POS + 8));
    if w.call(0x8009_9f38, &[x, z]) == w.r32(0x8009_c394) { return false; }
    let shadow = object::part_named(w, ME, SHADOW);
    let m = w.r32(shadow + MODEL);
    !(w.i32(m + 0x10).wrapping_abs() > 0x2c74 && w.i32(m + 0x18).wrapping_abs() > 0x2c74)
}
/// The last crash: explosions, rotors off, spinning down. (0x8002e1ac)
pub fn break_up(w: &mut impl Host) {
    const STEP: u32 = 0x7_0000;
    const WRECK: u32 = 0x8008_36f8;
    let s = state(w);
    if s & STEP == 0 { return; }
    let falling = s & 0x100_0000 != 0;
    let f = w.push(0x118);
    let at = f + 0x20;
    let blast = |w: &mut _, p: u32, v: u32, size: i32, look: u32, life: u32, sound: u32| effect::start(w, p, v, size, look, life, 0, if sound != 0 { 0x14 } else { 0 }, sound, 0, 0, 0);
    // Both exhausts, blowing downwards.
    let exhausts = |w: &mut _| {
        Host::call(w, 0x8003_aee8, &[ME, 7, at, 0, 0]);
        Host::call(w, 0x8003_aee8, &[ME, 8, at + 12, 0, 0]);
        Host::set_vec(w, at + 24, [0, -0x800, 0]);
        let m = Host::r32(w, ME + MODEL) + 4;
        matrix::transform_point(w, m, at, at + 0x30);
        matrix::transform_point(w, m, at + 12, at + 0x3c);
        matrix::rotate_point(w, m, at + 24, at + 0x48);
    };
    let hub = |w: &mut _| { object::attach_point(w, ME, 1, at, 0, 0); let m = Host::r32(w, ME + MODEL) + 4; matrix::transform_point(w, m, at, at + 16); at + 16 };
    match s & STEP {
        0x1_0000 => {
            exhausts(w);
            blast(w, at + 0x30, at + 0x48, 0x1_0000, 11, 0x3c, 12);
            blast(w, at + 0x3c, at + 0x48, 0x1_0000, 11, 0x3c, 0);
            view(w, 2);
            to(w, STEP, 0x2_0000);
            set_timer(w, BREAK_TIME, 0x14);
        }
        0x2_0000 if due(w, BREAK_TIME) => {
            to(w, STEP, 0x2003_0000);
            set_timer(w, BREAK_TIME, 10);
            let p = hub(w);
            blast(w, p, 0, 0x1_3333, 11, 0x3c, 11);
            // The rotor, which is the second part.
            let rotor = |w: &mut _| { let p = Host::r32(w, ME + PART); Host::r32(w, p + PART) };
            for _ in 0..4 { let part = rotor(w); w.call(0x8003_8d50, &[part]); }
            let part = rotor(w);
            w.bits(part + FLAGS, 0, 0x800_0000);
            if state(w) & 0x100_0000 != 0 { w.w32(ME + ANGLE + 8, 0x155_0000); w.bits(MORE, 0, 4); }
            to(w, 0, 0x4000_0000);
        }
        0x3_0000 if due(w, BREAK_TIME) => { to(w, STEP, 0x4_0000 | if falling { 0x8000_0000 } else { 0 }); set_timer(w, BREAK_TIME, 0xb4); }
        0x4_0000 if due(w, BREAK_TIME) => { blast(w, WRECK, 0, 0x4_0000, 11, 0x3c, 11); to(w, STEP, 0x5_0000); set_timer(w, BREAK_TIME, 0x1e); w.bits(MORE, 0, 1); }
        0x5_0000 if if falling { w.i32(ME + ANGLE + 8) >= 0x800_0000 } else { due(w, BREAK_TIME) } => { blast(w, WRECK, 0, 0x4_0000, 11, 0x3c, 11); to(w, 0x8000_0000 | STEP, 0x6_0000); set_timer(w, BREAK_TIME, 0x1e); }
        0x6_0000 if if falling { w.i32(ME + ANGLE + 8) <= 0xc00_0000 } else { due(w, BREAK_TIME) } => {
            blast(w, WRECK, 0, 0x3_0000, 11, 0x3c, 0x3b);
            w.call(0x8003_8d50, &[ME]);
            w.call(0x8002_b870, &[ME, 8, 0, 0]);
            w.bits(ME + FLAGS, 0, 0x800_0000);
            to(w, 0x6007_0000, 0);
        }
        _ => {}
    }
    if state(w) & 0x2000_0000 != 0 {
        exhausts(w);
        blast(w, at + 0x30, at + 0x48, 0x8000, 2, 0x1e, 0);
        blast(w, at + 0x3c, at + 0x48, 0x8000, 2, 0x1e, 0);
    }
    if state(w) & 0x4000_0000 != 0 { let p = hub(w); blast(w, p, 0, 0x1_3333, 0, 0x1e, 0); }
    let dt = w.i32(CLOCK).wrapping_sub(w.i32(ME + TIME));
    if state(w) & 0x8000_0000 != 0 {
        const SPIN: u32 = 0x8007_e0ac;
        let v = w.i32(SPIN).wrapping_add(dt.wrapping_mul(0x7_ffff)).min(0x9f_0000);
        w.set(SPIN, v);
        let a = w.i32(ME + ANGLE).wrapping_add(v);
        w.set(ME + ANGLE, a & 0xfff_ffff);
        w.add(ME + POS + 4, -0x800);
    }
    if w.r32(MORE) & 1 != 0 { let a = w.i32(ME + ANGLE + 8).wrapping_add(dt.wrapping_mul(-0x44_0000)); w.set(ME + ANGLE + 8, a & 0xfff_ffff); }
    w.pop(0x118);
}

/// Stop the machine gun's sound. (0x8002d2a8)
pub fn stop_gun(w: &mut impl Host) { if status(w) & 0x40_0000 != 0 { w.call(SOUND, &[0x16, 0]); w.bits(STATUS, 0x40_0000, 0); } }
/// Weapons. (0x80030234)
pub fn fire(w: &mut impl Host) {
    let m = w.r32(MISSION);
    if w.r32(m + 12) & 0x40 != 0 { return; }
    if status(w) & 0x4000 == 0 && state(w) & 0x700 != 0x500 && shoot(w) { return; }
    stop_gun(w);
}
/// Fire what is held down. True if the gun's sound should carry on as it is.
fn shoot(w: &mut impl Host) -> bool {
    let pull = |w: &mut _, k: u32| { let (g, t) = (Host::r32(w, GUNS), Host::r32(w, CLOCK)); vehicle::fire(w, g, k, t) };
    let gun = |w: &mut _, k: u32| { let g = Host::r32(w, GUNS); Host::call(w, 0x8004_c114, &[g, k]) };
    let mut empty = false;
    if w.r8(0x8007_e678) != 0 { empty = pull(w, 2) < 0; }
    if w.r8(0x8007_e784) != 0 { empty |= pull(w, 3) < 0; }
    if w.r8(0x8007_e630) != 0 {
        if status(w) & 0x20 != 0 {
            // An extra tank is on the winch gun's mount: drop it, keeping what does not fit.
            let g = gun(w, 4);
            w.w16(0x8008_3784, 0x6400);
            let full = w.u16(FUEL) >> 8;
            w.bits(STATUS, 0x20, 0);
            let extra = if full < 0x65 { 0 } else { w.w16(FUEL, 0x6400); (full - 100) * 5 };
            let e = w.r32(0x8007_e6bc) + w.u8(g + 4) * 0x2c;
            w.w16(e + 0x1c, extra as u16);
        }
        empty |= pull(w, 4) < 0;
    }
    if empty { say(w, 0x24); }
    if w.r8(0x8007_e680) == 0 { return false; }
    let g = gun(w, 1);
    let e = w.r32(0x8007_e6bc) + w.u8(g + 4) * 0x2c;
    let mode = w.r8(e + 7);
    if mode != 0xff && mode < 0x42 { stop_gun(w); pull(w, 1); return true; }
    if w.r16(g + 8) == 0 { stop_gun(w); if pull(w, 1) != 0 { say(w, 0x24); } return true; }
    pull(w, 1);
    if w.r8(g + 7) == 0 { return false; }
    if status(w) & 0x40_0000 == 0 { w.call(SOUND, &[0x15, 0]); w.bits(STATUS, 0, 0x40_0000); }
    true
}
/// Shadow, load, body, then both rotors. (0x8002c4c4)
pub fn draw(w: &mut impl Host, o: u32) -> u32 {
    let shadow = object::part_named(w, o, SHADOW);
    let mut load = last_part(w, o);
    if what(w, load) == SHADOW { load = 0; }
    let body = object::part_named(w, o, name(b"HELO"));
    let rotor = object::part_named(w, o, name(b"CRTR"));
    let tail = w.r32(rotor + PART);
    let person = load != 0 && what(w, load) == PERSON;
    for (k, p) in [shadow, load, body, rotor, tail].into_iter().enumerate() {
        let m = if p == 0 || k == 1 && person { 0 } else { w.r32(p + MODEL) };
        if m != 0 {
            let d = w.r32(p + DATA);
            let look = if d == 0 { 0 } else { w.r32(d + 0x10) };
            model::place_in_view(w, m, 0, 0);
            model::draw_model(w, m, look);
        } else if k == 1 && person { let id = w.r32(p + ID); method(w, p, 0x50, 0, id); }
    }
    0
}
