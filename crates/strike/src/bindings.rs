//! Button bindings: tables that say which buttons raise which event, attached to a controller.
//!
//! A binding is 24 bytes: buttons, ..., first state at +0xc, event number at +0x10, state address at +0x14.
//! A set holds lowest and highest event (+8, +9), a count (+10) and 20-byte slots from +0xc.
use crate::{host::Host, list, pad};

const ALLOC: u32 = 0x8001_f210;
const FREE: u32 = 0x8001_f334;
const HELD: u32 = 0x8007_df0c;
/// First controller, second controller, and the binding sets in use.
const PAD: u32 = 0x8007_e5cc;
const PAD2: u32 = 0x8007_e67c;
const LAYOUT: u32 = 0x8007_e52c;
const FIXED: u32 = 0x8007_e584;
const SPARE: u32 = 0x8007_e5bc;
const MENU: u32 = 0x8007_e5b8;
const SECOND: u32 = 0x8007_e6b0;

fn slot(set: u32, k: u32) -> u32 { set + 12 + k * 20 }

/// Stop reading controllers while they change. (0x80017390)
pub fn hold(w: &mut impl Host) -> bool { w.w32(HELD, 1); true }
/// (0x800173a0)
pub fn resume(w: &mut impl Host) -> bool { let was = w.r32(HELD) != 0; if was { w.w32(HELD, 0); } was }
/// Make an empty list, on the heap if no place is given. (0x80018b24)
pub fn new_list(w: &mut impl Host, p: u32) -> u32 {
    let p = if p == 0 { w.call(ALLOC, &[12, 0]) } else { p };
    if p != 0 { w.w32(p, p + 4); w.w32(p + 4, 0); w.w32(p + 8, p); }
    p
}
/// Start listening to a controller. (0x800173c4)
pub fn controller(w: &mut impl Host, port: u32, user: u32) -> u32 {
    let p = w.call(ALLOC, &[0xb0, 1]);
    if p == 0 { return 0; }
    w.w32(p, port);
    let v = pad::buttons(w, port);
    for (k, v) in [(4, v), (12, 0), (8, 0), (20, user), (24, 0)] { w.w32(p + k, v); }
    w.w8(p + 0xa0, 0);
    w.w8(p + 0xa1, 0);
    w.w32(p + 16, v);
    new_list(w, p + 0xa4);
    p
}
/// The slot of an event in a set. (0x800174cc)
pub fn find(w: &mut impl Host, set: u32, event: u32) -> u32 {
    let event = event & 0xff;
    let (low, high, n) = (w.u8(set + 8), w.u8(set + 9), w.u8(set + 10));
    if event < low { return 0; }
    let mut is = |k: u32| { let b = w.r32(slot(set, k)); w.u8(b + 16) == event };
    if event - low < n && is(event - low) { return slot(set, event - low); }
    if event > high { return 0; }
    (0..n).find(|k| is(*k)).map_or(0, |k| slot(set, k))
}
/// Keep an event's state at a given address, or in the slot itself. (0x800175ac)
pub fn state_at(w: &mut impl Host, set: u32, event: u32, p: u32) -> bool {
    let s = find(w, set, event);
    if s == 0 { return false; }
    let p = if p == 0 { s + 8 } else { p };
    w.w32(s + 4, p);
    reset_slot(w, s);
    true
}
fn reset_slot(w: &mut impl Host, s: u32) {
    let (b, p) = (w.r32(s), w.r32(s + 4));
    let v = w.r8(b + 12);
    w.w8(p, v);
    w.w8(p + 1, 0);
}
/// Build a set from a table that ends with a zero word. (0x8001761c)
pub fn new_set(w: &mut impl Host, table: u32) -> u32 {
    let (mut low, mut high, mut n) = (0xfe, 1, 0);
    while n < 0xfe && w.r32(table + n * 24) != 0 {
        let e = w.r8(table + n * 24 + 16);
        (low, high, n) = (low.min(e), high.max(e), n + 1);
    }
    let set = w.call(ALLOC, &[n.wrapping_sub(1).wrapping_mul(20).wrapping_add(32), 1]);
    if set == 0 { return 0; }
    w.w8(set + 8, low);
    w.w8(set + 9, high);
    w.w8(set + 10, n as u8);
    for k in 0..n {
        let (s, b) = (slot(set, k), table + k * 24);
        w.w32(s, b);
        let p = w.r32(b + 20);
        w.w32(s + 4, if p == 0 { s + 8 } else { p });
    }
    reset(w, set);
    set
}
/// (0x80017744)
pub fn reset(w: &mut impl Host, set: u32) { for k in 0..w.u8(set + 10) { reset_slot(w, slot(set, k)); } }
/// The set itself if the controller uses it. (0x80017788)
pub fn attached(w: &mut impl Host, pad: u32, set: u32) -> u32 {
    let mut p = w.r32(pad + 0xa4);
    loop {
        let next = w.r32(p);
        if next == 0 { return 0; }
        if p == set { return p; }
        p = next;
    }
}
/// (0x800177c8)
pub fn attach(w: &mut impl Host, pad: u32, set: u32) -> u32 {
    if attached(w, pad, set) == 0 {
        list::push_front(w, pad + 0xa4, set);
        for k in 0..w.u8(set + 10) { pad::binding(w, pad, slot(set, k), pad + 4, 0); }
    }
    0
}
/// (0x8001784c)
pub fn detach(w: &mut impl Host, pad: u32, set: u32) -> u32 {
    if attached(w, pad, set) != 0 { list::remove(w, set); reset(w, set); }
    0
}

/// Use one of the control layouts: eleven pairs of (how it acts and which event, buttons). (0x80050068)
pub fn use_layout(w: &mut impl Host, layout: u32) -> u32 {
    const TABLE: u32 = 0x8007_7414;
    let old = w.r32(LAYOUT);
    if old != 0 { let p = w.r32(PAD); detach(w, p, old); w.call(FREE, &[old]); w.w32(LAYOUT, 0); }
    for k in 0..0x108 { w.w8(TABLE + k, 0); }
    for k in 0..11 {
        let (what, buttons, b) = (w.r32(layout + k * 8), w.r32(layout + k * 8 + 4), TABLE + k * 24);
        let (once, rule, all) = match what >> 28 { 0 => (0, 0, 0), 1 => (0, 2, 1), 2 => (1, 2, 0), _ => continue };
        w.w32(b, buttons);
        w.w32(b + 4, once);
        w.w32(b + 8, rule);
        w.w8(b + 13, 1);
        w.w8(b + 14, all);
        w.w8(b + 15, all);
        w.w8(b + 16, what as u8);
        w.w32(b + 20, 0);
    }
    let set = new_set(w, TABLE);
    w.w32(LAYOUT, set);
    let p = w.r32(PAD);
    attach(w, p, set);
    for (event, p) in [(1, 0x8007_e6f4), (2, 0x8007_e6fc), (3, 0x8007_e720), (4, 0x8007_e70c), (5, 0x8007_e764), (6, 0x8007_e768), (7, 0x8007_e678), (8, 0x8007_e680), (10, 0x8007_e630), (9, 0x8007_e784)] {
        state_at(w, set, event, p);
    }
    set
}
/// Set up both controllers, for the menus or for a mission. (0x800502a4)
pub fn start(w: &mut impl Host, user: u32, mission: u32) -> bool {
    let fresh = !hold(w);
    let p = controller(w, 0, user);
    w.w32(PAD, p);
    if mission == 0 {
        let s = new_set(w, 0x8007_71d4);
        w.w32(MENU, s);
        attach(w, p, s);
    } else {
        let layout = { let m = w.r32(0x8007_e6ec); w.i8(m + 3) };
        use_layout(w, 0x800a_4200u32.wrapping_add((layout * 0x58) as u32));
        let s = new_set(w, 0x8007_739c);
        w.w32(FIXED, s);
        let s2 = new_set(w, 0x8007_703c);
        w.w32(SPARE, s2);
        let l = w.r32(LAYOUT);
        attach(w, p, l);
        attach(w, p, s);
    }
    let p = controller(w, 1, user);
    w.w32(PAD2, p);
    let s = new_set(w, 0x8007_733c);
    w.w32(SECOND, s);
    attach(w, p, s);
    fresh
}
/// (0x800503d8)
pub fn stop(w: &mut impl Host, mission: u32) {
    let mut free = |a: u32| { let p = Host::r32(w, a); w.call(FREE, &[p]); };
    free(PAD);
    if mission == 0 { free(MENU); } else { for a in [LAYOUT, FIXED, SPARE] { free(a); } }
    if mission == 0 { w.w32(MENU, 0); } else { for a in [SPARE, FIXED, LAYOUT] { w.w32(a, 0); } }
    for a in [PAD2, SECOND] { let p = w.r32(a); w.call(FREE, &[p]); }
    resume(w);
}
