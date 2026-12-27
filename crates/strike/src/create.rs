//! Setting up the player's helicopter, vehicles and the weapons that objects carry.
use crate::{host::Host, level, object::{self, ANGLE, DATA, FLAGS, ID, MODEL, POS, TIME}, player::{self, SOUND}};

const PLAYER: u32 = 0x8007_e170;
const SETTINGS: u32 = 0x8007_e6ec;
/// Weapon types, 0x2c bytes each.
const WEAPON: u32 = 0x8007_e6bc;
/// Pool of carried weapons.
const POOL: u32 = 0x8007_e480;
const LOOK: u32 = 0x8008_36c4;

/// Room for a number of records that are never given back one by one: words per record, used, total. (0x8003ec50)
pub fn new_pool(w: &mut impl Host, count: u32, size: u32) -> u32 {
    let words = size.wrapping_add(3) >> 2;
    let p = w.call(0x8001_f210, &[(words * 4).wrapping_mul(count).wrapping_add(8), 0]);
    w.w16(p, words as u16);
    w.w16(p + 2, 0);
    w.w32(p + 4, count);
    p
}
/// (0x8003ecac)
pub fn free_pool(w: &mut impl Host, p: u32) { if p != 0 { w.call(0x8001_f334, &[p]); } }
/// (0x8003ecd0)
pub fn from_pool(w: &mut impl Host, p: u32) -> u32 { let k = w.u16(p + 2); w.w16(p + 2, k as u16 + 1); p + 8 + k * w.u16(p) * 4 }

/// (0x8004b8d4)
pub fn open_weapons(w: &mut impl Host) {
    let t = level::weapons(w);
    if t == 0 { for a in [WEAPON, 0x8007_e47c, POOL] { w.w32(a, 0); } return; }
    let n = level::carried(w, 0x7765_6170);
    let count = w.r32(t);
    w.w32(0x8007_e47c, count);
    w.w32(WEAPON, t + 4);
    let p = w.call(0x8003_ec50, &[if n > 0 { n + 4 } else { 400 } as u32, 0x18]);
    w.w32(POOL, p);
}
/// (0x8004b94c)
pub fn close_weapons(w: &mut impl Host) { let p = w.r32(POOL); if p != 0 { free_pool(w, p); w.w32(POOL, 0); } }
/// First weapon mount of an object's model. (0x8003b0e8)
pub fn first_mount(w: &mut impl Host, o: u32) -> u32 { mounts(w, o).map_or(0, |m| m[0]) }
fn mounts(w: &mut impl Host, o: u32) -> Option<[u32; 3]> {
    let m = object::model(w, o);
    if m == 0 { return None; }
    let t = w.r32(m + 0x3c);
    if t == 0 { return None; }
    Some([w.u8(t + 1), w.u8(t + 2), w.u8(t + 3)])
}
/// (0x8003b194)
pub fn mount_count(w: &mut impl Host, o: u32) -> i32 { mounts(w, o).map_or(0, |m| m[1] as i32 - m[0] as i32) }
/// (0x8003b244)
pub fn exit_count(w: &mut impl Host, o: u32) -> i32 { mounts(w, o).map_or(0, |m| m[2] as i32 - m[1] as i32) }
/// (0x8003b2f4)
pub fn first_point(w: &mut impl Host, o: u32, out: u32) -> u32 {
    let m = object::model(w, o);
    if m == 0 { w.set_vec(out, [0; 3]); return 0; }
    for k in 0..3 { let t = w.r32(m + 0x28); let v = w.i16(t + 4 + k * 2) << 8; w.set(out + k * 4, v); }
    1
}
/// Arm an object with a weapon on some of its mounts. The order: weapon, number of mounts (0 = all
/// from the first), first mount, how it is aimed. (0x8004b9f0)
pub fn arm(w: &mut impl Host, o: u32, list: u32, order: u32) {
    if order == 0 { return; }
    let (mut n, mut first) = (w.u8(order + 1) as i32, w.u8(order + 2) as i32);
    let kind = w.r32(o + object::KIND);
    if n == 0 {
        let all = mount_count(w, o);
        n = all - first;
        if n < 1 { first = 0; n = 1; }
    } else {
        let all = if w.r32(kind + 0x14) & object::NO_MODEL != 0 || object::model(w, o) != 0 { mount_count(w, o) } else { first + n };
        if all == 0 { let (k, how) = (w.u8(order), w.u8(order + 3)); w.call(0x8004_bb7c, &[o, list, k, 0, how]); return; }
        if all <= first { first = all - 1; }
        n = n.min(all - first);
    }
    for j in 0..n { let (k, how) = (w.u8(order), w.u8(order + 3)); w.call(0x8004_bb7c, &[o, list, k, (first + j) as u32 & 0xff, how]); }
}
/// (0x8004b978)
pub fn arm_all(w: &mut impl Host, o: u32, orders: u32, list: u32) { let mut p = orders; while w.r8(p) != 0xff { w.call(0x8004_b9f0, &[o, list, p]); p += 4; } }
/// Add a weapon to an object's list, or one more mount to a weapon it has. (0x8004bb7c)
pub fn add_weapon(w: &mut impl Host, o: u32, list: u32, kind: u32, mount: u32, how: u32) {
    let mut link = list;
    loop {
        let p = w.r32(link);
        if p == 0 { break; }
        if w.u8(p + 4) == kind & 0xff { w.call(0x8004_bd00, &[p, mount & 0xff]); return; }
        link = p + 0x14;
    }
    let pool = w.r32(POOL);
    let p = w.call(0x8003_ecd0, &[pool]);
    w.w32(link, p);
    if p != 0 { w.call(0x8004_bc44, &[o, p, kind & 0xff, mount & 0xff, how & 0xff]); }
}
/// A carried weapon: owner, kind, shots per mount, mounts, ammunition, flags, aim, kind and
/// ammunition it began with, next one. (0x8004bc44)
pub fn set_up_weapon(w: &mut impl Host, o: u32, p: u32, kind: u32, mount: u32, how: u32) {
    w.w8(p + 4, kind as u8);
    w.w32(p, o);
    w.w8(p + 13, kind as u8);
    w.w8(p + 12, 0);
    w.w16(p + 8, 0);
    w.w16(p + 14, 0);
    w.w32(p + 16, 0);
    w.w8(p + 10, 0);
    w.w32(p + 20, 0);
    w.w8(p + 11, how as u8);
    for a in 5..8 { w.w8(p + a, 0); }
    let t = w.r32(WEAPON);
    if w.r16(t + (kind & 0xff) * 0x2c + 0x20) == 0 { w.w8(p + 10, 8); }
    w.call(0x8004_bd00, &[p, mount & 0xff]);
}
/// (0x8004bd00)
pub fn add_mount(w: &mut impl Host, p: u32, mount: u32) {
    let t = w.r32(WEAPON);
    let kind = w.u8(p + 4);
    let m = w.r8(p + 6);
    w.w8(p + 6, m | (1u32 << (mount & 31)) as u8);
    let v = w.r32(p + 4);
    w.w32(p + 4, v & 0xffff_f0ff | ((v >> 8 & 15) + 1 & 15) << 8);
    let n = w.r16(p + 8).wrapping_add(w.r16(t + kind * 0x2c + 0x20));
    w.w16(p + 8, n);
    w.w16(p + 14, n);
}
/// Give back what a weapon began with, for one kind or all (ff). (0x8004bf44)
pub fn refill(w: &mut impl Host, list: u32, kind: u32) {
    let mut p = list;
    while p != 0 {
        if w.u8(p + 13) == kind & 0xff || kind as u8 == 0xff { w.call(0x8004_bfa0, &[p]); return; }
        p = w.r32(p + 0x14);
    }
}
/// (0x8004bfa0)
pub fn refill_one(w: &mut impl Host, p: u32) {
    let f = w.r8(p + 10);
    if f & 6 != 2 { return; }
    let (k, n) = (w.r8(p + 13), w.r16(p + 14));
    w.w8(p + 4, k);
    w.w16(p + 8, n);
    w.w8(p + 10, f & 0xf9);
}

/// (0x8002b2a8)
pub fn me(_: &mut impl Host) -> u32 { player::ME }
/// (0x800497b4)
pub fn set_player(w: &mut impl Host, o: u32) { if o != 0 { w.w32(PLAYER, o); } }
/// Follow something else for a while. (0x800497c8)
pub fn swap_player(w: &mut impl Host, o: u32) { let v = w.r32(PLAYER); w.w32(0x8007_e5a0, v); w.w32(PLAYER, o); }
/// (0x800497dc)
pub fn restore_player(w: &mut impl Host) { let v = w.r32(0x8007_e5a0); w.w32(PLAYER, v); }
/// Make the player's helicopter. (0x8002b2b8)
pub fn helicopter(w: &mut impl Host, o: u32, a: u32, d: u32, b: u32) -> u32 {
    set_player(w, o);
    let armour = w.r16(d + 0x34);
    w.w16(o + 0x5c, armour);
    w.add(o + TIME, -1);
    w.add(o + POS + 4, 0x1_0000);
    let turn = w.r32(d + 12);
    w.w32(o + MODEL, LOOK);
    for (k, v) in [turn, 0, 0].into_iter().enumerate() { w.w32(o + ANGLE + k as u32 * 4, v); }
    w.bits(o + FLAGS, 0, 0x1000_0200);
    let m = w.r32(d + 0x2c);
    w.call(0x8001_4fc8, &[LOOK, m]);
    w.w8(0x8008_36b6, 0);
    w.w8(0x8008_36b7, 0xaf);
    let (x, y, z) = (w.r32(d + 0x18), w.r32(d + 0x20), w.r32(o + POS + 4));
    for (a, v) in [(0x8008_36b8u32, x), (0x8008_36bc, y), (0x8008_36c0, 0), (0x8008_3708, 0x1_0000), (0x8008_3720, z), (0x8008_3724, 0), (0x8008_3744, 0)] { w.w32(a, v); }
    // The rotor is a part of the model that is drawn see-through.
    let parts = w.r32(m + 0x30);
    for k in 0..w.i32(parts).max(0) as u32 {
        let p = parts + 4 + k * 8;
        if w.r32(p) >> 10 & 0x3f != 14 { continue; }
        let face = w.r32(m + 0x34) + w.u8(p + 2) * 16 + 4;
        let joint = w.r32(m + 0x38) + w.u8(p + 7) * 8;
        let v = w.r32(joint + 8);
        w.w32(0x8008_3748, v);
        let point = w.r32(m + 0x28) + w.u8(p + 4) * 8 + 4;
        w.w32(0x8008_374c, point);
        let t = w.r32(face + 4);
        let v = w.r8(t + 4);
        w.w8(face + 2, v);
        let v = w.r8(t + 8);
        w.w8(face, 8);
        w.w8(face + 3, v);
        break;
    }
    for a in (0x8008_3750..0x8008_3784).step_by(4) { w.w32(a, 0); }
    w.w16(0x8008_3784, 0x6400);
    let fuel = w.r16(d + 0x3c);
    w.w16(0x8008_3786, if fuel == 0 { 0x6400 } else { fuel << 8 });
    let mut attempts = w.u16(d + 0x3e) & 15;
    if w.r16(d + 0x3e) == 0 { attempts = 7; }
    let s = w.r32(SETTINGS);
    if w.r32(s + 12) & 0x100 != 0 { attempts = (attempts & 7) << 1; }
    let v = w.r32(player::STATUS);
    w.w16(0x8008_378a, 0xe00);
    w.w32(player::STATUS, v & 0x80_2000 | attempts);
    w.bits(player::STATE, !0x6080_0000, 0x8_0500);
    w.bits(0x8008_3794, 13, 0);
    w.w16(0x8008_3788, (0x300 / attempts) as u16);
    w.bits(LOOK + 0x40, 0x7f_c000, 0);
    w.call(0x8002_cb74, &[o, a, 1, b]);
    w.call(0x8002_b818, &[o, a, d, b]);
    if w.r32(0x800a_18dc) == 0 && w.r32(0x800a_18e4) == 0 { let p = w.vec(o + POS); w.set_vec(0x800a_18dc, p); }
    let turn = w.r32(o + ANGLE);
    w.call(0x8004_41f4, &[o + POS, turn]);
    0
}
/// Rotor sound up. (0x8002b818)
pub fn louder(w: &mut impl Host, o: u32) -> u32 { if w.r32(o + FLAGS) & 0x400 != 0 { w.call(SOUND, &[0x1b, 0x19, 0x7f, 0]); w.bits(player::STATE, 0x40_0000, 0); } 0 }
/// Rotor sound down, gun quiet. (0x8002b870)
pub fn quieter(w: &mut impl Host, o: u32) -> u32 {
    w.call(0x8002_d2a8, &[o]);
    if w.r32(o + FLAGS) & 0x400 != 0 { w.call(SOUND, &[0x1b, 0x19, 0x1f, 0]); w.bits(player::STATE, 0, 0x40_0000); }
    0
}
/// (0x8002b8d8)
pub fn end_helicopter(w: &mut impl Host, o: u32, a: u32, _: u32, b: u32) -> u32 {
    w.call(0x8002_b870, &[o]);
    w.call(0x8002_cb74, &[o, a, 0, b]);
    let p = w.r32(o + 0xcc);
    w.call(0x8001_fe8c, &[p]);
    0
}
/// A crash tells what was hit that something landed on it. (0x8002c6a0)
pub fn crashed_on(w: &mut impl Host, o: u32, _: u32, other: u32) -> u32 {
    if matches!(w.r32(player::STATE) & 0x7800, 0x800 | 0x1000) && w.i16(other + 0x28) != 0x7fff { let id = w.r32(o + ID); w.call(0x8003_aa20, &[other, id, 0]); }
    0
}
/// Give the helicopter a weapon; without one the list is done and goes to the display. (0x8002c9e8)
pub fn arm_helicopter(w: &mut impl Host, o: u32, _: u32, order: u32) -> u32 {
    const LIST: u32 = 0x8008_3724;
    w.call(0x8004_b9f0, &[o, LIST, order]);
    if order == 0 { let l = w.r32(LIST); w.call(0x8003_726c, &[o, l]); return 0; }
    let t = w.r32(WEAPON);
    let k = w.u8(order);
    if w.r8(order + 3) == 4 && w.r8(t + k * 0x2c + 6) & 0x7f == 7 {
        // Extra fuel tanks.
        w.w16(0x8008_3784, 0xc800);
        w.w16(0x8008_3786, 0xc800);
        w.bits(player::STATUS, 0, 0x20);
        w.bits(0x8008_3794, 0, 8);
    }
    let s = w.r32(SETTINGS);
    if w.r32(s + 12) & 2 != 0 { let l = w.r32(LIST); let v = w.r8(l + 10); w.w8(l + 10, v | 8); }
    0
}
/// (0x8002cb58)
pub fn attempts_left(w: &mut impl Host, _: u32, _: u32, out: u32) -> u32 { let v = w.r32(player::STATUS) >> 28; w.w32(out, v); 0 }
/// Rotor sound on or off. (0x8002cb74)
pub fn rotor(w: &mut impl Host, o: u32, _: u32, on: u32) -> u32 {
    if on == 0 { w.call(SOUND, &[0x1a, 0]); w.bits(o + FLAGS, 0x400, 0); return 0; }
    let quiet = w.r32(player::STATE) & 0x40_0000 != 0;
    let (x, y) = (w.u8(o + 0x5f), w.u8(o + 0x5e));
    if quiet { w.call(SOUND, &[0x19, 0x19, 0x1f, 0xc, x, 0xd, y, 0]); } else { w.call(SOUND, &[0x19, 0xc, x, 0xd, y, 0]); }
    w.bits(o + FLAGS, 0, 0x400);
    0
}
/// Weapon list of the panel: one entry with its place for each kind. (0x8003726c)
pub fn weapon_panel(w: &mut impl Host, o: u32, list: u32) {
    const ENTRY: u32 = 0x8007_5b30;
    let mut n = 0;
    let mut kind = 0xff;
    let mut p = list;
    w.w32(ENTRY - 8, ENTRY);
    w.w32(ENTRY - 12, o);
    while p != 0 {
        let k = w.r8(p + 13);
        if k != kind {
            let e = ENTRY + n * 8;
            w.w32(e, p);
            w.w16(e + 6, (0x3c + n * 0x21) as u16);
            w.w16(e + 4, 0x16);
            n += 1;
            kind = k;
        }
        p = w.r32(p + 0x14);
    }
    w.w32(ENTRY - 4, n);
}

/// What all moving objects start with. (0x8003dcbc)
pub fn set_up_motion(w: &mut impl Host, o: u32) {
    for (a, v) in [(0x64, 0xffff), (0x70, 0x4000), (0x72, 0x4000), (0x66, 0), (0x7a, 0)] { w.w16(o + a, v); }
    for a in [0x60, 0x68, 0x6c, 0x76, 0x7c, 0x80, 0xa0] { if a != 0x76 { w.w32(o + a, 0); } }
    for (a, v) in [(0x74, 3), (0x75, 3), (0x76, 0), (0x77, 0), (0x78, 0), (0x79, 0)] { w.w8(o + a, v); }
    let turn = w.r32(o + ANGLE);
    w.w32(o + 0x9c, turn);
}
/// Make a vehicle. (0x800497f0)
pub fn vehicle(w: &mut impl Host, o: u32, _: u32, d: u32) -> u32 {
    let (model, armour) = (w.r32(d + 0x2c), w.r16(d + 0x34));
    for a in (0x90..0x98).step_by(2) { w.w16(o + a, 0); }
    w.w16(o + 0x5c, armour);
    for k in 0..3 { let v = w.r32(d + 0x18 + k * 4); w.w32(o + 0x84 + k * 4, v); }
    w.w32(o + 0x98, 0x8007_690c);
    set_up_motion(w, o);
    w.w32(o + MODEL, model);
    let p = w.r32(o + DATA);
    let f = w.r32(p + 0x20);
    let volume = w.r32(0x8007_670c + (f & 3) * 4);
    w.call(0x8002_3fa4, &[(f & 0xe0) >> 5, o + 0xa8, o + POS, volume]);
    0
}
/// (0x80049b48)
pub fn arm_vehicle(w: &mut impl Host, o: u32, _: u32, order: u32) -> u32 { w.call(0x8004_b9f0, &[o, o + 0xa4, order]); 0 }
/// Dust or wake of a vehicle: shape, last two places, colour. (0x80023fa4)
pub fn set_up_track(w: &mut impl Host, kind: u32, t: u32, at: u32, colour: u32) {
    let shape = w.r32(0x8007_511c + kind * 4);
    let p = w.vec(at);
    w.w32(t, shape);
    w.set_vec(t + 4, p);
    w.set_vec(t + 0x10, p);
    for a in [0x1c, 0x20] { w.w32(t + a, 0); }
    w.w32(t + 0x24, colour);
    for (a, v) in [(0x28, 0x8000), (0x2a, 0), (0x2c, 0), (0x2e, 0)] { w.w16(t + a, v); }
    w.w8(t + 0x30, 0);
}
/// Note in each track shape which flags its points use. (0x80023f28)
pub fn track_shapes(w: &mut impl Host) {
    let mut a = 0x8007_511c;
    loop {
        let s = w.r32(a);
        if s == 0 { return; }
        let mut p = w.r32(s + 4);
        loop { let v = w.r16(p + 2); if v == 0x8000 { break; } let f = w.r16(s + 8); w.w16(s + 8, f | v); p += 6; }
        a += 4;
    }
}
/// (0x80048340)
pub fn call_method(w: &mut impl Host, o: u32) {
    let (at, a, b) = (w.r32(0x8007_e440), w.r32(0x8007_e444), w.r32(0x8007_e448));
    let k = w.r32(o + object::KIND);
    let f = w.r32(k.wrapping_add(at) + 0x2c);
    w.call(f, &[o, at, a, b]);
}
/// Call a method of every object. (0x8004837c)
pub fn call_method_of_all(w: &mut impl Host, at: u32, a: u32, b: u32) { for (p, v) in [(0x8007_e440u32, at), (0x8007_e444, a), (0x8007_e448, b)] { w.w32(p, v); } w.call(0x8004_65d8, &[0x8004_8340]); }
/// Messages waiting for objects. (0x800483b0)
pub fn open_messages(w: &mut impl Host) -> u32 {
    if w.r32(0x8007_e71c) != 0 { return 0; }
    w.w32(0x8007_e44c, 0);
    w.w32(0x8007_e730, 0);
    let p = w.call(0x8001_f210, &[1000, 1]);
    w.w32(0x8007_e71c, p);
    if p == 0 { 0xffff_fc1c } else { 0 }
}
/// (0x80048404)
pub fn close_messages(w: &mut impl Host) { let p = w.r32(0x8007_e71c); if p != 0 { w.call(0x8001_f334, &[p]); w.w32(0x8007_e71c, 0); } }
/// (0x8003a080)
pub fn no_sounds_playing(w: &mut impl Host) {
    for (a, v) in [(0u32, 0x8008_3e4cu32), (8, 3), (12, 0x8008_3eb8), (4, 0), (16, 0), (20, 6)] { w.w32(0x8008_3e34 + a, v); }
    w.w32(0x8007_e3a8, 0);
}
/// (0x8003ee94)
pub fn copy_speed(w: &mut impl Host, o: u32, _: u32, out: u32) -> u32 { let v = w.vec(o + 0x68); w.set_vec(out, v); 0 }
/// Start the view at a place and read the map round it. (0x800441f4)
pub fn start_view(w: &mut impl Host, at: u32, turn: u32) {
    w.call(0x8004_44c0, &[at, turn]);
    w.call(0x8009_831c, &[]);
    while w.call(0x8004_40a8, &[at, turn, 1]) != u32::MAX {}
    w.call(0x8009_a04c, &[]);
    w.w32(0x8007_e3dc, 2);
    w.w32(0x8007_e5b0, 1);
}
/// (0x800443a8)
pub fn reset_view(w: &mut impl Host) {
    for a in [0x8007_e54cu32, 0x8007_e3ec, 0x8007_e3f0] { w.w32(a, 0); }
    w.call(0x8001_6c88, &[]);
    for (a, v) in [(0x8009_20c0u32, 0xfeab_0000u32), (0x8007_e6d0, 0x1_0000), (0x8009_20bc, 0), (0x8009_20c4, 0), (0x8007_e3f4, 0xffd0_b000), (0x8007_e674, 0xffd0_b000), (0x8007_e3f8, 1), (0x8007_e3fc, 0)] { w.w32(a, v); }
    for a in (0x8008_42a0..0x8008_42b8).step_by(4) { w.w32(a, 0); }
}
/// (0x80044464)
pub fn next_view(w: &mut impl Host) { let v = w.r32(0x8007_e54c) + 1; w.w32(0x8007_e54c, if v > 1 { 0 } else { v }); }
/// (0x8004448c)
pub fn keep_view(w: &mut impl Host) { let v = w.r32(0x8007_e54c); w.w32(0x8007_e3f0, v); }
/// (0x800444a0)
pub fn restore_view(w: &mut impl Host) { let v = w.r32(0x8007_e3f0); w.w32(0x8007_e54c, v); }
