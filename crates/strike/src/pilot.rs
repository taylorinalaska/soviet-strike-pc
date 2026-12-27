//! Controls for mouse and keyboard, which the original did not have: the mouse turns the helicopter, one trigger fires the chosen
//! weapon, and the displays show which that is and what it would hit.
//!
//! `Host::pilot` gives what the player does. A host without one (the reference machine, or the classic controls) plays as the original.
use crate::{draw::{self, *}, host::Host, land, list, matrix, object::{self, method}, panel, player::{self, ME, SAY, SOUND}, weapon};

const GUNS: u32 = 0x8008_3724;
const CLOCK: u32 = 0x8007_e694;
const TYPES: u32 = 0x8007_e6bc;
/// The view: from the world to the camera.
const VIEW: u32 = 0x8009_2f18;
const LENS: u32 = 0x8007_e570;
const SPEED: u32 = 0x8008_36b8;
/// Turning by mouse: fastest speed (the original's is 0x12_0000), how fast it changes, and the share of the way made in one tick.
const FASTEST: i32 = 0x1c_0000;
const SWIFT: i32 = 0x6_0000;
const SHARE: i32 = 5;
/// The mouse can be this far ahead of the helicopter.
pub const FURTHEST: i32 = 0x400_0000;
pub const FIRST_TEXT: u32 = 460;

/// What the player holds down and wants, and what was made of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pilot {
    /// -1, 0 or 1: back and forward, left and right, turning by key.
    pub ahead: i32,
    pub side: i32,
    pub turn: i32,
    /// Angle still to turn because of the mouse, 0x1000_0000 for a full turn.
    pub swing: i32,
    pub fire: bool,
    /// The chaingun, whatever is chosen.
    pub guns: bool,
    /// Weapons to move on by, one to choose (1 to 4, 0 for none), and going back to the one before.
    pub step: i32,
    pub choose: u32,
    pub last: bool,
    /// The chosen weapon and the one before: 1 chaingun, 2 rockets, 3 missiles, 4 wingtips.
    pub weapon: u32,
    before: u32,
    /// The trigger must be let go first.
    spent: bool,
    /// Show the weapon's name until then.
    until: u32,
    /// Id of what the next shot would hit.
    target: u32,
}
impl Default for Pilot {
    fn default() -> Pilot { Pilot { ahead: 0, side: 0, turn: 0, swing: 0, fire: false, guns: false, step: 0, choose: 0, last: false, weapon: 1, before: 2, spent: false, until: 0, target: 0 } }
}
/// Something done with the mouse in a menu, in the picture's 320 x 240 pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pointer { Move(i32, i32), Click(i32, i32), Wheel(i32), Back }

fn change(w: &mut impl Host, f: impl FnOnce(&mut Pilot)) { if let Some(p) = w.pilot() { f(p); } }
fn gun(w: &mut impl Host, kind: u32) -> u32 { let g = w.r32(GUNS); if g == 0 { 0 } else { weapon::gun_of_kind(w, g, kind) } }
fn left(w: &mut impl Host, gun: u32) -> i32 { if w.u8(gun + 10) & 8 != 0 { i32::MAX } else { w.i16(gun + 8) } }
/// Do two weapons fire the same? The wingtips can carry more of what is under the wings.
fn alike(w: &mut impl Host, a: u32, b: u32) -> bool {
    let what = |w: &mut _, g: u32| { let t = Host::r32(w, TYPES) + Host::u8(w, g + 13) * 0x2c; (Host::u8(w, t + 6), Host::u16(w, t + 0x1c)) };
    a != 0 && b != 0 && what(w, a) == what(w, b)
}
/// Mounts can carry the same: rockets on all four under the wings, say. For the player that is one weapon, known by the first of them.
fn first_of(w: &mut impl Host, kind: u32) -> u32 {
    let g = gun(w, kind);
    (2..kind).find(|k| { let other = gun(w, *k); alike(w, other, g) }).unwrap_or(kind)
}
fn tank(w: &mut impl Host) -> bool { w.r32(player::STATUS) & 0x20 != 0 }
/// The mount that this weapon fires from now: the first that is not empty.
fn gun_for(w: &mut impl Host, kind: u32) -> (u32, u32) {
    let of = (kind..5).find(|k| { let g = gun(w, *k); g != 0 && left(w, g) != 0 && first_of(w, *k) == kind }).unwrap_or(kind);
    (of, gun(w, of))
}
fn loaded(w: &mut impl Host, kind: u32) -> bool { let (_, g) = gun_for(w, kind); g != 0 && left(w, g) != 0 }
/// A tank is there to be used up, so the wheel passes it by.
fn on_wheel(w: &mut impl Host, kind: u32) -> bool { loaded(w, kind) && first_of(w, kind) == kind && !(kind == 4 && tank(w)) }
fn take(w: &mut impl Host, kind: u32) {
    let until = w.r32(CLOCK).wrapping_add(80);
    let mut new = false;
    change(w, |p| { new = p.weapon != kind; if new { p.before = p.weapon; p.weapon = kind; } p.until = until; });
    if new { w.call(SOUND, &[0x14, 8, 0x35, 0]); }
}
/// Once a step: choose weapons, and say whether the player is moving and firing.
pub fn read(w: &mut impl Host) -> Option<(bool, bool)> {
    let p = *w.pilot()?;
    change(w, |p| { p.step = 0; p.choose = 0; p.last = false; if !p.fire { p.spent = false; } });
    if p.step != 0 {
        let mut kind = p.weapon;
        for _ in 0..p.step.unsigned_abs().min(8) {
            let next = |k: u32| if p.step > 0 { k % 4 + 1 } else { (k + 2) % 4 + 1 };
            let mut k = next(kind);
            while k != kind && !on_wheel(w, k) { k = next(k); }
            kind = k;
        }
        take(w, kind);
    }
    let wanted = if p.choose != 0 { p.choose } else if p.last { p.before } else { 0 };
    if wanted != 0 {
        let kind = first_of(w, wanted);
        if gun(w, kind) != 0 { take(w, kind); }
    }
    let p = *w.pilot()?;
    if p.fire && !p.spent && !loaded(w, p.weapon) {
        // Empty: say so, and take what is left once the trigger is pulled again.
        if let Some(k) = [2, 3, 1, 4].into_iter().find(|k| *k != p.weapon && on_wheel(w, *k)) {
            w.call(SAY, &[5, 0x24]);
            take(w, k);
            change(w, |p| p.spent = true);
        }
    }
    let weapon = w.pilot()?.weapon;
    let (_, g) = gun_for(w, weapon);
    let target = if g == 0 { 0 } else { weapon::target_of(w, g) };
    change(w, |p| p.target = target);
    let p = *w.pilot()?;
    Some((p.ahead != 0 || p.side != 0 || p.turn != 0, p.fire && !p.spent || p.guns))
}
/// Which of the four weapons to fire. Without a pilot, by the original's buttons.
pub fn triggers(w: &mut impl Host) -> [bool; 5] {
    let mut on = [false; 5];
    let Some(p) = w.pilot().copied() else {
        for (k, a) in [(1, 0x8007_e680), (2, 0x8007_e678), (3, 0x8007_e784), (4, 0x8007_e630)] { on[k] = w.r8(a) != 0; }
        return on;
    };
    if p.guns { on[1] = true; }
    if p.fire && !p.spent { let (k, _) = gun_for(w, p.weapon); on[k as usize] = true; }
    on
}
/// Speed of turning that follows the mouse, or None if a key turns or nothing does.
pub fn swing(w: &mut impl Host, steady: bool) -> Option<i32> {
    let p = *w.pilot()?;
    if p.swing == 0 { return None; }
    // Taking off, the turn is made as soon as there is room for it; landing, it is forgotten.
    if p.turn != 0 || !steady { if p.turn != 0 || p.ahead == 0 && p.side == 0 { change(w, |p| p.swing = 0); } return None; }
    let dt = w.i32(CLOCK).wrapping_sub(w.i32(ME + object::TIME)).clamp(1, 8);
    let old = w.i32(SPEED + 8);
    let want = (p.swing / SHARE.max(dt)).clamp(-FASTEST, FASTEST);
    let mut v = old + (want - old).clamp(-SWIFT * dt, SWIFT * dt);
    // Not past the place, and no crawling at the end.
    if v.signum() == p.swing.signum() && (v * dt).abs() > p.swing.abs() || p.swing.abs() < 0x2000 { v = p.swing / dt; }
    let rest = if p.swing.abs() < 0x2000 { 0 } else { p.swing - v * dt };
    change(w, |p| p.swing = rest);
    Some(v)
}
/// Can the mouse turn the helicopter? As for the keys the ground must be far enough below; near a pad it does so only while a key moves
/// the helicopter, so that a nudge does not disturb the landing.
pub fn steady(w: &mut impl Host) -> bool {
    let moving = w.pilot().is_some_and(|p| p.ahead != 0 || p.side != 0);
    let s = w.r32(player::STATE);
    s & 0x8000 == 0 && (s & 0x700 == 0 || moving && s & 0x700 != 0x500) && land::clearance(w, ME + object::POS) >= 0x2_0000
}

fn frame(w: &mut impl Host, x: i32, y: i32, wide: i32, high: i32, colour: u32) {
    let r = w.push(8);
    for (o, v) in [(0, x), (2, y), (4, wide), (6, high)] { w.w16(r + o, v as u16); }
    outline(w, colour, r);
    w.pop(8);
}
const GREEN: u32 = 0x20_f040;
/// A mount's readout: whether to show it, and how much is left with what the others like it add.
pub fn store(w: &mut impl Host, weapon: u32) -> Option<(bool, i32)> {
    w.pilot()?;
    let kind = w.u8(weapon + 11);
    let mut n = w.i16(weapon + 8);
    for k in kind + 1..5 { let g = gun(w, k); if kind > 1 && g != 0 && first_of(w, k) == kind { n += w.i16(g + 8); } }
    Some((first_of(w, kind) == kind, n))
}
/// A frame around the chosen weapon's readout.
pub fn mark_chosen(w: &mut impl Host, weapon: u32, x: i32, y: i32) {
    let Some(p) = w.pilot().copied() else { return };
    if w.u8(weapon + 11) == p.weapon { frame(w, x - 17, y - 2, 35, 29, GREEN); }
}
/// The name of a weapon just chosen, and brackets around what it would hit.
pub fn draw(w: &mut impl Host) {
    let Some(p) = w.pilot().copied() else { return };
    brackets(w, p.target);
    if (p.until.wrapping_sub(w.r32(CLOCK)) as i32) <= 0 { return; }
    let g = gun(w, p.weapon);
    if g == 0 { return; }
    let name = match w.r8(g + 13) { 0 => "Chaingun", 1 | 2 => "Hydra Rockets", 3 | 4 => "Hellfire Missiles", 5 => "Sidewinder Missiles", 6 => "Fuel Tanks", 7 => "Decoys", _ => "Wingtips" };
    let s = w.keep_text(FIRST_TEXT, name);
    let wide = width(w, s);
    let r = w.push(8);
    for (o, v) in [(0, 160 - wide / 2 - 4), (2, 0xbb), (4, wide + 8), (6, 14)] { w.w16(r + o, v as u16); }
    blend_rect(w, 0, r);
    w.pop(8);
    text_colour(w, 5);
    text_at(w, s, 160 - wide / 2, 0xbc);
}
fn brackets(w: &mut impl Host, id: u32) {
    if id == 0 { return; }
    let o = list::by_id(w, id);
    if o == 0 { return; }
    let r = w.push(0x20);
    method(w, o, 0x5c, r, 0);
    let at = w.r32(r);
    matrix::transform_point(w, VIEW, at, r + 4);
    let v = w.vec(r + 4);
    w.pop(0x20);
    if v[2] < 0x1_0000 { return; }
    let lens = w.i32(LENS) as i64;
    let on = |c: i32| (c as i64 * lens / v[2] as i64) as i32;
    let (x, y) = (160 + on(v[0]), 120 - on(v[1]));
    let size = object::size(w, o, 0);
    let n = on(size).clamp(6, 16);
    let edge = 150 + w.margin();
    if (x - 160).abs() > edge || !(20..220).contains(&y) { return; }
    for (sx, sy) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
        let (cx, cy) = (x + sx * n, y + sy * n);
        let r = w.push(16);
        for (ex, ey) in [(cx - sx * 3, cy), (cx, cy - sy * 3)] {
            for (k, v) in [cx, cy, ex, ey].into_iter().enumerate() { w.set(r + k as u32 * 4, v); }
            draw::line(w, r, r + 8, GREEN);
        }
        w.pop(16);
    }
}

/// The front end's list of controls. Names and keys come from the host.
pub fn controls_page(w: &mut impl Host) {
    let title = w.keep_text(FIRST_TEXT + 1, "Mouse and Keyboard");
    text_colour(w, 4);
    text_centred(w, title, 160, 0x43);
    let mut k = 0;
    while let Some((name, key)) = w.action(k as usize) {
        let (x, y) = (48 + k as i32 / 9 * 120, 88 + k as i32 % 9 * 11);
        let (n, s) = (w.keep_text(FIRST_TEXT + 2, &name), w.keep_text(FIRST_TEXT + 3, &key));
        text_colour(w, 5);
        text_at(w, n, x, y);
        text_colour(w, 4);
        panel::text_right(w, s, x + 104, y);
        k += 1;
    }
}
