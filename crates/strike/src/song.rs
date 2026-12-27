//! Music script player.
use crate::host::Host;

/// Time of the next step: a big-endian delay at the read position. (0x8005a254)
pub fn next_time(w: &mut impl Host, p: u32, now: u32) -> u32 { let s = w.r32(p + 0x44); (w.u8(s) << 8 | w.u8(s + 1)).wrapping_add(now) }
/// Move past one step and its variable-length commands. (0x8005a5b0)
pub fn skip_step(w: &mut impl Host, p: u32) {
    let mut s = w.r32(p + 0x44);
    let n = w.u8(s + 4);
    s += 5;
    w.add(p + 0x40, 1);
    for _ in 0..n { s += if w.u8(s + 7) & 0x80 == 0 { 11 } else { 8 }; }
    w.w32(p + 0x44, s);
}
/// Whether the current section plays, worked out again when the section changes. (0x80059ba8)
pub fn section_on(w: &mut impl Host, p: u32) -> u32 {
    let s = w.r32(p + 0x10);
    let now = w.i8(s + 0x21);
    if w.u8(p + 0x34) as i32 != now {
        let t = w.r32(p + 0x1c);
        w.w8(p + 0x34, now as u8);
        let key = (0..4).fold(0, |k, i| k << 8 | w.u8(t + 8 + i));
        let v = w.call(0x8005_9db0, &[p, now as u32 & 0xff, key]);
        w.w8(p + 0x35, v as u8);
    }
    w.u8(p + 0x35)
}
/// Play everything due by `now`; returns when to come back. (0x8005a130)
pub fn play(w: &mut impl Host, s: u32, now: u32) -> u32 {
    let f = w.push(0x38);
    let note = f + 0x10;
    if w.r32(s + 0x20) <= now {
        loop {
            if w.r32(s + 0x28) != 0 && w.r32(s + 0x24) == 0 { w.w32(s + 0x20, now.wrapping_add(0x8a6_d800)); break; }
            let step = w.r32(s + 0x44);
            if w.r8(step + 2) == 0xff {
                w.w32(s + 0x28, 1);
                if w.r32(s + 0x24) == 0 { break; }
                w.call(0x8005_a59c, &[s]);
                let t = w.r32(s + 0x20);
                let t = next_time(w, s, t);
                if now < t { w.w32(s + 0x20, t); break; }
            }
            if section_on(w, s) as u8 != 0 && w.call(0x8005_a274, &[s, note, now]) != 0 { w.call(0x8005_9a60, &[s, note]); }
            skip_step(w, s);
            let t = w.r32(s + 0x20);
            let t = next_time(w, s, t);
            w.w32(s + 0x20, t);
            if t > now { break; }
        }
    }
    w.pop(0x38);
    w.r32(s + 0x20)
}
