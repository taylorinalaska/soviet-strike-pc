//! Controller state and input events.
use crate::host::Host;

/// Record new buttons: now, pressed, released, previous, time, time step. (0x800179f4)
pub fn update(w: &mut impl Host, p: u32, now: u32, time: u32) {
    let (old, then) = (w.r32(p), w.r32(p + 16));
    w.w32(p + 16, time);
    w.w32(p, now);
    w.w32(p + 12, old);
    w.w32(p + 20, time.wrapping_sub(then));
    w.w32(p + 4, (now ^ old) & now);
    w.w32(p + 8, (now ^ old) & old);
}
/// Queue an event, dropping the oldest of 16 when full. (0x8001744c)
pub fn queue(w: &mut impl Host, p: u32, event: u32) -> u32 {
    let k = w.u8(p + 0xa0);
    let (a, b) = (w.r32(event), w.r32(event + 4));
    w.w32(p + 0x20 + k * 8, a);
    w.w32(p + 0x24 + k * 8, b);
    let next = |k: u32| { let n = k + 1 & 0xff; if n > 15 { 0 } else { n } };
    w.w8(p + 0xa0, next(k) as u8);
    let tail = w.u8(p + 0xa1);
    if next(k) == tail { w.w8(p + 0xa1, next(tail) as u8); }
    0
}
/// Take the oldest event if it is due. (0x80017b20)
pub fn dequeue(w: &mut impl Host, p: u32, time: u32, out: u32) -> bool {
    w.w8(out, 0);
    let tail = w.u8(p + 0xa1);
    if tail != w.u8(p + 0xa0) {
        let e = p + 0x20 + tail * 8;
        let when = w.r32(e + 4);
        if when <= time {
            let v = w.r32(e);
            w.w32(out, v);
            w.w32(out + 4, when);
            w.w8(p + 0xa1, if tail + 1 & 0xff > 15 { 0 } else { tail as u8 + 1 });
        }
    }
    w.r8(out) != 0
}
