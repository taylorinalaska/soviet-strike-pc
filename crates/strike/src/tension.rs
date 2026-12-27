//! How tense things are, which steers the music, and where the player is, which steers sounds.
use crate::{ground::{CENTRE, YAW}, host::Host, list, object::{self, *}, player::SOUND, spawn, sweep};

const LEVEL: u32 = 0x8007_e348;
const PLAYER: u32 = 0x8007_e170;
const MISSION: u32 = 0x8007_e6ec;

/// Every fourth frame, add up the threats in range. (0x80013424)
pub fn measure(w: &mut impl Host) {
    const WAIT: u32 = 0x8007_def4;
    if w.r32(0x8007_df94) != 0 { return; }
    let n = w.i32(WAIT);
    w.set(WAIT, n + 1);
    if n <= 3 { return; }
    w.w32(WAIT, 0);
    reset(w);
    let c = w.vec(CENTRE);
    sweep::visit_near(w, c[0], c[2], 0x18_0000, 0, 0, 0x8003_8570, 0, 0);
    report(w);
}
/// (0x80038564)
pub fn reset(w: &mut impl Host) { w.w32(LEVEL, 0); }
/// Whether one object's side is an enemy of the other's, unless the mission has called a truce.
fn hostile(w: &mut impl Host, a: u32, b: u32) -> bool {
    let (a, b, m) = (w.r32(a + DATA), w.r32(b + DATA), w.r32(MISSION));
    w.r32(a + 0x20) >> 15 & w.r32(b + 0x20) >> 19 & 15 != 0 && w.r32(m + 12) & 0x40 == 0
}
/// Add one object's threat, less the further away it is. (0x80038570)
pub fn add_threat(w: &mut impl Host, o: u32) -> u32 {
    let me = w.r32(PLAYER);
    let mut weight = 0;
    if w.r32(o + FLAGS) & 0x800_0000 == 0 {
        let kind = { let k = w.r32(o + KIND); w.r32(k).to_be_bytes() };
        let data = w.r32(o + DATA);
        if data == 0 {
            // A shot or effect: it is as hostile as whoever fired it.
            if kind_flags(w, o) & 1 != 0 {
                let id = w.r32(o + 0xd0);
                let from = list::by_id(w, id);
                let bad = from == 0 || hostile(w, me, from);
                weight = match (&kind == b"BULT", bad) { (true, false) => 2, (true, true) => 4, (false, false) => 4, (false, true) => 8 };
            }
        } else if hostile(w, o, me) {
            weight = match &kind { b"DUDE" => 7, b"TURR" | b"VEHI" => 12, _ => 0 };
        } else if w.r32(data + 0x20) >> 29 == 1 { weight = 10; } else if &kind == b"DUDE" { weight = 2; }
    }
    let p = w.vec(o + POS);
    let d = crate::math::rough_distance(p[0], p[2], w.i32(0x8007_e748), w.i32(0x8007_e74c));
    w.add(LEVEL, 0x40_0000i32.wrapping_sub(d).wrapping_mul(weight) >> 22);
    0
}
/// Add the player's own trouble and tell the music. (0x80038828)
pub fn report(w: &mut impl Host) {
    const WAIT: u32 = 0x8007_e0f8;
    const LAST_ARMOUR: u32 = 0x8007_e34c;
    let me = w.r32(PLAYER);
    let r = w.push(8);
    object::method(w, me, 0x68, r, 0);
    let fuel = w.i32(r);
    w.pop(8);
    let mut change = 0;
    if fuel < 0x15 { change = -2; w.add(LEVEL, 10); } else if fuel < 0x1a { change = -1; w.add(LEVEL, 7); } else if fuel < 0x29 { w.add(LEVEL, 5); }
    let armour = w.i16(me + 0x28);
    let (look, part) = { let d = w.r32(me + DATA); (w.r32(d), w.i16(me + 0x2a)) };
    let full = (spawn::model_number(w, look, part) & 0xffff) as i32;
    if w.add(WAIT, 1) > 4 {
        w.w32(WAIT, 0);
        change -= (w.i32(LAST_ARMOUR) - armour) >> 4;
        w.set(LAST_ARMOUR, armour);
    }
    let percent = armour * 100 / full;
    if percent < 0x15 { change -= 1; w.add(LEVEL, 20); } else if percent < 0x29 { w.add(LEVEL, 10); }
    let v = w.i32(LEVEL).clamp(0, 0x7f);
    w.set(LEVEL, v);
    w.call(SOUND, &[0x13, 0x15, v as u32, 0x16, change as u32, 0]);
}
/// Tell the sound code when the player has moved. (0x800134ac)
pub fn place_listener(w: &mut impl Host) {
    let p = { let o = w.r32(PLAYER); w.vec(o + POS) };
    if w.i32(0x8007_e1f0) == p[0] && w.i32(0x8007_e1f4) == p[2] { return; }
    w.set(0x8007_e1f0, p[0]);
    w.set(0x8007_e1f4, p[2]);
    let yaw = w.r32(YAW);
    w.call(SOUND, &[4, 0xf, p[0] as u32, 0x10, p[2] as u32, 0x11, yaw, 0]);
}
