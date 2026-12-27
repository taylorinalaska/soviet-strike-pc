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
/// Update one binding (buttons, when to report, options, codes) and queue its event if due.
/// `b` holds the binding, its state byte pair, and when it last fired. (0x80017890)
pub fn binding(w: &mut impl Host, queue_to: u32, b: u32, p: u32, report: u32) -> u32 {
    let (def, state) = (w.r32(b), w.r32(b + 4));
    let old = w.u8(state + 1);
    let mask = w.r32(def);
    let down = w.r32(p) & mask == mask;
    let mut v = old & 0xfd | if down { 2 } else { 0 };
    let code = w.r8(def + if down { 13 } else { 12 });
    w.w8(state, code);
    let changed = (v ^ old) & 2;
    let fires = [v & 2, v & changed, old & changed];
    v = v & 0xfe | (changed != 0) as u32;
    w.w8(state + 1, v as u8);
    if report != 0 && w.r32(def + 8) & 2 != 0 {
        let when = w.r32(def + 4) as usize;
        let now = w.i32(p + 16);
        if fires[when] != 0 && (changed != 0 || w.u8(def + 15) as i32 <= now.wrapping_sub(w.i32(b + 12))) {
            let f = w.push(0x48);
            let k = w.u8(def + 16);
            w.w32(f + 0x18, k);
            w.set(f + 0x1c, now);
            queue(w, queue_to, f + 0x18);
            w.pop(0x48);
            let now = w.r32(p + 16);
            w.w32(b + 12, now);
        }
    }
    changed >> 1
}
/// Read one controller through all its bindings. (0x80017a38)
pub fn poll(w: &mut impl Host, c: u32, time: u32) -> u32 {
    let port = w.r32(c);
    let now = buttons(w, port);
    let mut set = w.r32(c + 0xa4);
    while w.r32(set) != 0 {
        for k in 0..w.u8(set + 10) { update(w, c + 4, now, time); binding(w, c, set + 12 + k * 20, c + 4, 1); }
        set = w.r32(set);
    }
    0
}
/// Buttons down now; a recording can replace the first controller. (0x8001f4e0, 0x8001f764)
pub fn buttons(w: &mut impl Host, port: u32) -> u32 { let v = raw_buttons(w, port); replayed(w, port, v) }
pub fn replayed(w: &mut impl Host, port: u32, v: u32) -> u32 { if port == 0 && w.r32(0x8007_e684) != 0 { w.call(0x8001_f610, &[0]) } else { v } }
/// (0x8001f470)
pub fn raw_buttons(w: &mut impl Host, port: u32) -> u32 {
    let v = w.r32(0x8008_9ca8u32.wrapping_add(port.wrapping_mul(12)));
    if v & 0xffff != 0x4100 { return 0; }
    if !v & 0xfff9_0000 != 0 { let t = w.r32(0x8007_e78c); w.w32(0x8007_e76cu32.wrapping_add(port.wrapping_mul(4)), t); }
    !v
}
