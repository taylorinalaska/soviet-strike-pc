//! Radio messages: which one is playing and what goes with it.
use crate::{draw, host::Host, pause, player::SOUND, strings};

/// Message that the picture belongs to, and when it began.
const SHOWN: u32 = 0x8007_e0c8;
const BEGAN: u32 = 0x8007_e0cc;
fn is_radio(n: u32) -> bool { n.wrapping_sub(0x80) <= 0x55 }

/// Follow a change from one message to the next. (0x80037de4)
pub fn changed(w: &mut impl Host, now: u32, was: u32) {
    let start = |w: &mut _, n: u32| { let t = Host::r32(w, 0x8007_e0c0).wrapping_sub(Host::r32(w, 0x8007_e78c)); Host::w32(w, SHOWN, n); Host::w32(w, BEGAN, t); };
    if now == 0xe0 {
        if is_radio(was) { start(w, 0xe0); } else if was < 0x80 { w.w32(SHOWN, 0xe0); w.w32(BEGAN, 0x7fff_ffff); }
        return;
    }
    if !is_radio(now) {
        if now > 0x7f { return; }
        if is_radio(was) { start(w, now); return; }
        if was < 0x80 { return; }
    }
    if was == 0xe0 { w.w32(SHOWN, !0); w.w32(BEGAN, 0); }
}
/// Picture of a speaker. (0x80037e94)
pub fn picture(w: &mut impl Host, who: u32) -> u32 {
    let mut p = 0x8007_5c04;
    while w.r32(p) != who && w.r32(p) != !0 { p += 8; }
    w.r32(p + 4)
}
/// Has message `k` been given? Not zero if so. (0x80038514)
pub fn was_said(w: &mut impl Host, k: i32) -> u32 { let k = k.max(0) as u32; w.r32(0x8008_3e24 + (k >> 5) * 4) & 1 << (k & 31) }
/// Name of who is speaking, and the box it goes in: own crew at the left, others at the right. (0x80037ef0)
pub fn caption(w: &mut impl Host, who: u32) {
    const NAME: u32 = 0x8008_3de8;
    const BOX: u32 = 0x8007_e0d0;
    let radio = is_radio(who) || who == 0xe0;
    let mut s = 0;
    if who == !0 { w.w8(NAME, 0); } else if radio { let k = picture(w, who); s = strings::by_number(w, k); strings::copy(w, NAME, s); } else { pause::call_name(w, who, NAME); }
    let wide = draw::width(w, if radio { s } else { NAME }) + 4;
    let x = if radio { 0x14 } else { 0x119 - wide };
    for (k, v) in [x, 0xcb, wide, 14].into_iter().enumerate() { w.w16(BOX + k as u32 * 2, v as u16); }
}
/// Show message `who` for some seconds. (0x80038000)
pub fn say(w: &mut impl Host, seconds: u32, who: u32) {
    let was = w.r32(0x8007_e0c4);
    changed(w, was, who);
    w.w32(0x8007_e0c4, who);
    let until = |w: &mut _| { let t = Host::r32(w, 0x8007_e78c).wrapping_add(seconds.wrapping_mul(60)); Host::w32(w, 0x8007_e0c0, t); };
    if who == 0xe0 { w.w32(0x8007_e0c0, 0x7fff_ffff); } else if is_radio(who) {
        let sound = match who { 0xd0 => 0x83, 0xd1 => 0x84, 0xd3 => 0x85, _ => 0 };
        if sound != 0 { w.call(SOUND, &[0x14, 8, sound, 0]); }
        until(w);
    } else {
        w.call(SOUND, &[0x17, 8, 0x81, 0]);
        until(w);
        let n = who as i32 / 32;
        w.bits(0x8008_3e24_u32.wrapping_add((n * 4) as u32), 0, 1 << (who & 31));
    }
    let who = w.r32(0x8007_e0c4);
    caption(w, who);
}
/// (0x80038550)
pub fn forget_tension(w: &mut impl Host) { w.w32(0x8007_e348, 0); w.w32(0x8007_e34c, 0x5dc); }
/// (0x800389f0)
pub fn clear_counts(w: &mut impl Host) -> u32 { w.w32(0x8007_e578, 0); w.w32(0x8007_e68c, 0); 0 }
