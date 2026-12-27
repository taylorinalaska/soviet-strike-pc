//! Once-a-second mission work: countdowns, areas the player enters or leaves, and event lists.
use crate::{host::Host, list, object::{self, FLAGS, POS}, player::SOUND, sequence};

const PLAYER: u32 = 0x8007_e170;
/// Level events: 8-byte actions, some of which hold a condition and the number of actions under it.
const EVENTS: u32 = 0x8008_8810;
const ACT: u32 = 0x8002_af3c;
const DEPTH: u32 = 0x8007_e090;

/// (0x80028d68)
pub fn tick(w: &mut impl Host) {
    const LAST: u32 = 0x8007_e2b0;
    const SECONDS: u32 = 0x8007_e2bc;
    sequence::run_all(w);
    let clock = w.r32(0x8007_e694);
    let last = w.r32(LAST);
    if clock.wrapping_sub(last) > 0x3b {
        w.w32(LAST, if last == 0 { clock } else { last + 60 });
        w.add(SECONDS, 1);
        count_down(w);
        check_areas(w);
    }
    if w.r32(SECONDS).wrapping_sub(w.r32(0x8007_e2b4)) > 3 {
        if w.r32(0x8007_e2a8) == 0 { calm_music(w); }
        let s = w.r32(SECONDS);
        w.w32(0x8007_e2b4, s);
    }
    if w.r32(SECONDS).wrapping_sub(w.r32(0x8007_e2b8)) > 2 {
        clear_highlights(w);
        let s = w.r32(SECONDS);
        w.w32(0x8007_e2b8, s);
    }
    check_zones(w);
    w.add(0x8007_e2a4, 1);
}
/// (0x80028e68)
pub fn calm_music(w: &mut impl Host) { if w.r32(0x8007_e2ac) != 4 { w.call(SOUND, &[0x13, 0x14, 4, 0]); } }
/// Mission countdowns. (0x80028ec0)
pub fn count_down(w: &mut impl Host) {
    let (n, list) = (w.r32(0x8008_8848), w.r32(0x8008_884c));
    for k in 0..n {
        let e = list + k * 8;
        let was = w.i32(e);
        if was == 0 { continue; }
        w.set(e, was - 1);
        let (who, first, count) = (0x1c00 + k * 0x2000, w.u16(e + 6), w.u8(e + 5));
        if was == 1 { w.call(0x8002_b148, &[0, who, first, count, 3]); } else { w.call(0x8002_af60, &[(was - 1) as u32, was as u32, 0, who, first, count]); }
    }
}
/// Run the actions meant for an occasion. (0x8002b148)
pub fn run_events(w: &mut impl Host, o: u32, who: u32, first: u32, count: u32, occasion: u32) -> u32 {
    let mut result = 0;
    if count & 0xffff == 0 { return 0; }
    w.add(DEPTH, 1);
    let mut e = w.r32(EVENTS) + (first & 0xffff) * 8;
    for _ in 0..count & 0xffff {
        let (when, n) = (w.r8(e + 1), w.u8(e + 3));
        if when == 0 {
            if w.r8(e + 2) == occasion as u8 { for k in 0..n { w.call(ACT, &[o, who, e + 8 + k * 8]); } }
            e += n * 8;
        } else if when == occasion as u8 { result = w.call(ACT, &[o, who, e]); }
        e += 8;
    }
    w.add(DEPTH, -1);
    result
}
/// Run the actions whose condition a changing number has just met. (0x8002af60)
pub fn run_events_at(w: &mut impl Host, now: i32, was: i32, how: u32, who: u32, first: u32, count: u32) -> u32 {
    if count & 0xffff == 0 { return 0; }
    w.add(DEPTH, 1);
    let mut e = w.r32(EVENTS) + (first & 0xffff) * 8;
    for _ in 0..count & 0xffff {
        if w.r8(e + 1) == 0 {
            let (test, n, v) = (w.r8(e + 2), w.u8(e + 3), w.u16(e + 4) as i32);
            let met = match test {
                // Fell to or below a value, reached it exactly, or any.
                5 => how == 2 && now < v && v <= was,
                0 => how < 2 && v == now,
                0x12 => how == 3 && (v == now || v == 0xff),
                _ => false,
            };
            if met { for k in 0..n { w.call(ACT, &[0, who, e + 8 + k * 8]); } }
            e += n * 8;
        }
        e += 8;
    }
    w.add(DEPTH, -1);
    0
}

const AREAS: u32 = 0x8008_8858;
/// (0x8004d3cc)
pub fn check_areas(w: &mut impl Host) {
    let mut p = w.r32(AREAS + 4);
    let mut k = 0;
    while k < w.r32(AREAS) {
        if w.r32(p + 12) & 0x5000 == 0x1000 { w.call(0x8004_d86c, &[p]); }
        k += 1;
        p += 16;
    }
}
/// Run an area's actions when the player crosses its edge the right way. An area: object it
/// moves with, x and z, radius, first event, event count, flags. (0x8004d86c)
pub fn check_area(w: &mut impl Host, p: u32) {
    let id = w.r32(p);
    let reach = w.u16(p + 8);
    let mut at = [w.u16(p + 4) as i32, w.u16(p + 6) as i32];
    let spot = |v: [i32; 3]| [v[0] >> 12, 0x1ff_ffffi32.wrapping_sub(v[2]) >> 12];
    if id != 0 {
        let o = list::by_id(w, id);
        if o == 0 || w.r32(o + FLAGS) & 0x20_0000 == 0 { return; }
        let v = spot(w.vec(o + POS));
        at = [at[0].wrapping_add(v[0]), at[1].wrapping_add(v[1])];
    }
    let me = { let o = w.r32(PLAYER); spot(w.vec(o + POS)) };
    let d = [at[0].wrapping_sub(me[0]), at[1].wrapping_sub(me[1])];
    if !crossed(w, d[0].wrapping_mul(d[0]).wrapping_add(d[1].wrapping_mul(d[1])) as u32, reach.wrapping_mul(reach), p) { return; }
    let flags = w.r8(p + 13);
    if flags & 1 != 0 { w.w8(p + 13, flags | 0x40); }
    let (n, first) = (w.u8(p + 12), w.u16(p + 10));
    let list = w.r32(0x8008_8864);
    if n == 0 || first + n > w.r32(0x8008_8860) || list == 0 { return; }
    let who = p.wrapping_sub(w.r32(AREAS + 4)).wrapping_mul(0x200) | 0x1e00;
    let mut k = 0;
    while k < w.u8(p + 12) { k += 1; w.call(ACT, &[0, who, list + (first + k - 1) * 8]); }
}
/// Whether a distance has just crossed an area's edge in the direction it watches: 4 = leaving,
/// 2 = every tick, not only when crossing. The top flag remembers being inside. (0x8004da40)
pub fn crossed(w: &mut impl Host, d: u32, reach: u32, p: u32) -> bool {
    let f = w.r8(p + 13);
    let (out, was_in) = (reach < d, f & 0x80 != 0);
    w.w8(p + 13, if out { f & 0x7f } else { f | 0x80 });
    (f & 4 != 0) == out && (was_in == out || f & 2 != 0)
}
/// Alert zones, a few each frame. (0x8004d314)
pub fn check_zones(w: &mut impl Host) {
    const NEXT: u32 = 0x8007_e488;
    if w.r32(0x8007_e49c) == 0 || w.r32(0x8008_8838) == 0 { return; }
    let mut p = w.r32(0x8008_883c).wrapping_add(w.r32(NEXT) << 4);
    let mut k = 0;
    while k < w.r32(0x8007_e484) {
        if w.r8(p + 12) & 0x10 != 0 { w.call(0x8004_d520, &[p]); }
        p += 16;
        let n = w.add(NEXT, 1);
        if w.r32(0x8007_e48c) < n as u32 { w.w32(NEXT, 0); p = w.r32(0x8008_883c); }
        k += 1;
    }
}
/// (0x800465b0)
pub fn clear_highlights(w: &mut impl Host) { visit_all(w, 0x8004_655c) }
/// Call a function for every object on the map. (0x800465d8)
pub fn visit_all(w: &mut impl Host, f: u32) {
    for list in (0..0x400).map(|k| 0x8008_9cb8 + k * 24).chain([0x8009_06d0]) {
        let mut o = w.r32(list);
        loop {
            let next = w.r32(o);
            if next == 0 { break; }
            if f == 0x8004_655c { object::clear_highlight(w, o); } else { w.call(f, &[o]); }
            o = next;
        }
    }
}

/// Warn the player on entering an alert zone, and rouse everything in it. A zone is laid out
/// like an area, with its count of roused objects at +13 and flags at +12. (0x8004d520)
pub fn check_zone(w: &mut impl Host, p: u32) {
    use crate::{player::SAY, sweep};
    let id = w.r32(p);
    let reach = w.i16(p + 8);
    let (x, z) = (w.i16(p + 4), w.i16(p + 6));
    let flip = |v: i32| 0x1ff_ffffi32.wrapping_sub(v) >> 12;
    let (mut cx, mut cz, mut at) = (x, z, [0, 0, 0x1ff_ffff]);
    if id != 0 {
        let o = list::by_id(w, id);
        if o == 0 || w.r32(o + FLAGS) & 0x20_0000 == 0 { return; }
        at = w.vec(o + POS);
        cx = (at[0] >> 12).wrapping_add(x);
        cz = flip(at[2]).wrapping_add(z);
    }
    let me = { let o = w.r32(PLAYER); w.vec(o + POS) };
    let (dx, dz) = (cx.wrapping_sub(me[0] >> 12), cz.wrapping_sub(flip(me[2])));
    let out = (reach.wrapping_mul(reach) as u32) < dx.wrapping_mul(dx).wrapping_add(dz.wrapping_mul(dz)) as u32;
    let f = w.r8(p + 12);
    if out { if f & 0x80 != 0 { w.w8(p + 12, f & 0x7f); } } else if f & 0x80 == 0 {
        w.call(SAY, &[5, 0xd3]);
        let f = w.r8(p + 12);
        w.w8(p + 12, f | 0x80);
    }
    if w.r8(p + 12) & 0x20 == 0 && out { return; }
    let (n, first) = (w.u8(p + 13), w.u16(p + 10));
    if n != 0 {
        if w.r32(0x8008_8840) < first + n { return; }
        let list = w.r32(0x8008_8844);
        if list != 0 {
            for k in 0..n {
                let id = w.u16(list + (first + k) * 2) << 13 | 0xc00;
                let o = list::by_id(w, id);
                if o != 0 && w.r32(o + FLAGS) & 0x20_0000 != 0 { rouse(w, o); }
            }
        }
    }
    sweep::visit_near(w, at[0].wrapping_add(x << 12), at[2].wrapping_sub(z << 12), reach << 12, 0, 0, 0x8004_d4dc, 0, 0);
}
/// (0x8004d4dc)
pub fn rouse(w: &mut impl Host, o: u32) -> u32 {
    w.bits(o + FLAGS, 0, 0x8_0000);
    let k = w.r32(o + object::KIND);
    if w.r32(k) == u32::from_be_bytes(*b"VEHI") { let v = w.r16(o + 0xd0); w.w16(o + 0xd0, v | 1); }
    0
}
