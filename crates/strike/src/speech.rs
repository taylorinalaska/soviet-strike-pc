//! Radio messages: which one is playing and what goes with it.
use crate::host::Host;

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
