//! World objects: placement in the map grid, updates and overlap tests.
//!
//! An object can be a chain of parts. Each part points at its kind, whose first word is a
//! four-letter name and whose words from +0x44 are methods.
use crate::{host::Host, land, list, math::{self, mul}, matrix, model, motion, shot, sweep};

/// Next part of the same object.
pub const PART: u32 = 8;
/// Which part of the whole this is.
pub const NUMBER: u32 = 0x2a;
pub const KIND: u32 = 0xc;
/// Placement data from the level file.
pub const DATA: u32 = 0x10;
pub const FLAGS: u32 = 0x14;
/// Time of the last update.
pub const TIME: u32 = 0x18;
/// Id of the object it rides on, and its own id. Equal when it stands alone.
pub const CARRIER: u32 = 0x1c;
pub const ID: u32 = 0x20;
pub const GRID: u32 = 0x24;
pub const POS: u32 = 0x2c;
pub const ANGLE: u32 = 0x38;
/// Radius, then two more sizes from the model.
pub const SIZE: u32 = 0x44;
pub const MODEL: u32 = 0x58;

// Flag bits.
const FRONT: u32 = 0x8000_0000;
pub const BIG: u32 = 0x4000_0000;
/// MODEL points at a placed copy of the model.
pub const PLACED: u32 = 0x1000_0000;
pub const LISTED: u32 = 0x200_0000;
const IN_GRID: u32 = 0x100_0000;
pub const DYING: u32 = 0x80_0000;
const SIZED: u32 = 0x40_0000;
pub const ASLEEP: u32 = 0x10_0000;
/// Being looked at; adding, removing and freeing wait until it clears.
const BUSY: u32 = 0x1_0000;
const FREE_LATER: u32 = 0x8000;
const REMOVE_LATER: u32 = 0x4000;
/// Kind flag: has no model.
pub const NO_MODEL: u32 = 0x200_0000;

const CLOCK: u32 = 0x8007_e694;
/// 32 x 32 lists of 24 bytes: head, count, flags, largest radius.
const CELLS: u32 = 0x8008_9cb8;
const WIDEST: u32 = 0x8007_e728;

pub fn kind_flags(w: &mut impl Host, o: u32) -> u32 { let k = w.r32(o + KIND); w.r32(k + 0x14) }
/// Call a method of the object's kind. The second argument is always the method's own number.
pub fn method(w: &mut impl Host, o: u32, at: u32, a: u32, b: u32) -> u32 { let k = w.r32(o + KIND); let f = w.r32(k + at); w.call(f, &[o, at - 0x2c, a, b]) }

/// Streamed model by number for a map block. (0x80044cc8)
pub fn block_model(w: &mut impl Host, k: i32, layer: u32) -> u32 {
    if w.u8(layer + 9) & 1 != 0 {
        for i in 0..w.u16(layer + 10) {
            let e = layer + 0x10 + i * 4;
            if w.i16(e) == k { return layer + w.u16(e + 2) * 4 + 0xc; }
        }
    }
    0
}
/// (0x80044d34)
pub fn streamed_model(w: &mut impl Host, k: i32, x: i32, z: i32) -> u32 {
    let l = land::map_layer(w, 0, x >> 12, z >> 12);
    if l == 0 { return 0; }
    if w.u8(l + 9) & 2 == 0 { w.call(0x8004_4c20, &[l]); }
    block_model(w, k, l)
}
/// Look up a streamed model again; it moves when its map block reloads. (0x8003ba70)
pub fn refresh_model(w: &mut impl Host, o: u32) -> u32 {
    let d = w.r32(o + DATA);
    let (k, x, z) = (w.i16(o + 0x5c), w.u16(d + 0x14) << 9, w.u16(d + 0x18) << 9);
    let m = streamed_model(w, k, x as i32, z as i32);
    let p = if w.r32(o + FLAGS) & PLACED == 0 { o + MODEL } else { w.r32(o + MODEL) };
    w.w32(p, m);
    m
}
/// The object's model data, or 0.
pub fn model(w: &mut impl Host, o: u32) -> u32 {
    if kind_flags(w, o) & NO_MODEL != 0 { return 0; }
    if w.i16(o + 0x5c) >= 1 { return refresh_model(w, o); }
    let m = w.r32(o + MODEL);
    if w.r32(o + FLAGS) & PLACED == 0 { m } else { w.r32(m) }
}
/// Copy the sizes from the model and return one of them. (0x8003b3e4)
pub fn load_size(w: &mut impl Host, o: u32, which: i32) -> i32 {
    let m = model(w, o);
    if m == 0 { return 0x1_0000; }
    w.bits(o + FLAGS, 0, SIZED);
    for (k, from) in [(0, 8), (1, 4), (2, 12)] { let s = w.r32(m + 0x24); let v = w.r32(s + from); w.w32(o + SIZE + k * 4, v); }
    if (0..3).contains(&which) { w.i32(o + SIZE + which as u32 * 4) } else { 0x1_0000 }
}
/// A size, loading it on first use.
pub fn size(w: &mut impl Host, o: u32, which: u32) -> i32 { if w.r32(o + FLAGS) & SIZED == 0 { load_size(w, o, which as i32) } else { w.i32(o + SIZE + which * 4) } }
fn radius(w: &mut impl Host, o: u32) -> i32 { size(w, o, 0) }

/// Largest radius in a list. (0x80048030)
pub fn widest(w: &mut impl Host, list: u32) -> i32 {
    let (mut o, mut most) = (w.r32(list), 0);
    while w.r32(o) != 0 { most = most.max(radius(w, o)); o = w.r32(o); }
    most
}
/// Map grid cell of an object: 16 map cells each way.
fn grid_cell(w: &mut impl Host, o: u32) -> (u32, u32) {
    let mut c = |k: u32| (w.i16(o + POS + 2 + k) / 16) as u32 & 0x1f;
    (c(0), c(8))
}
/// Take an object out of the map grid. (0x80047d94)
pub fn grid_remove(w: &mut impl Host, o: u32) {
    let f = w.r32(o + FLAGS);
    if f & BUSY != 0 { w.w32(o + FLAGS, f | REMOVE_LATER); return; }
    if f & LISTED != 0 { list::remove(w, o); w.bits(o + FLAGS, LISTED, 0); return; }
    if f & IN_GRID == 0 { return; }
    list::remove(w, o);
    w.bits(o + FLAGS, IN_GRID, 0);
    if f & BIG != 0 { return; }
    let g = w.r32(o + GRID);
    let cell = CELLS + (g >> 8) * 0x300 + (g & 0xff) * 0x18;
    let n = w.r16(cell + 0x10);
    w.w16(cell + 0x10, n.wrapping_sub(1));
    let old = w.i32(cell + 0x14);
    if radius(w, o) == old { let v = widest(w, cell); w.set(cell + 0x14, v); }
    if radius(w, o) != w.i32(WIDEST) { return; }
    let most = (0..0x400).fold(0, |m, k| m.max(w.i32(CELLS + k * 0x18 + 0x14)));
    w.set(WIDEST, most);
}
/// Put an object into the map grid. (0x80047bc0)
pub fn grid_add(w: &mut impl Host, o: u32) {
    let f = w.r32(o + FLAGS);
    if f & REMOVE_LATER != 0 { w.w32(o + FLAGS, f & !REMOVE_LATER); return; }
    if f & (IN_GRID | DYING) != 0 { return; }
    w.w32(o + FLAGS, f | IN_GRID);
    if f & BIG != 0 { list::push_back(w, 0x8009_06d0, o); prepare(w, o); return; }
    let (x, z) = grid_cell(w, o);
    let cell = CELLS + x * 0x18 + z * 0x300;
    if f & FRONT != 0 { list::push_back(w, cell, o) } else { list::push_front(w, cell, o) }
    let n = w.r16(cell + 0x10);
    w.w16(cell + 0x10, n.wrapping_add(1));
    let r = radius(w, o);
    if w.i32(cell + 0x14) < r { w.set(cell + 0x14, r); }
    if w.u16(cell + 0x12) & 1 != 0 { prepare(w, o); }
    if w.i32(WIDEST) < r { w.set(WIDEST, r); }
    let (x, z) = grid_cell(w, o);
    w.w32(o + GRID, z << 8 | x);
}
/// Move to another grid list after crossing a border. (0x80047fa8)
pub fn grid_move(w: &mut impl Host, o: u32) {
    if w.r32(o + FLAGS) & (LISTED | IN_GRID) == 0 { return; }
    let (x, z) = grid_cell(w, o);
    if z << 8 | x != w.r32(o + GRID) { grid_remove(w, o); grid_add(w, o); }
}
/// Take an object out of play. (0x80047b84)
pub fn retire(w: &mut impl Host, o: u32) { w.bits(o + FLAGS, REMOVE_LATER, 0); grid_remove(w, o); w.add(0x8007_e594, -1); }
/// Queue an object to be freed. (0x800480d4)
pub fn free_later(w: &mut impl Host, o: u32) {
    if w.r32(o + FLAGS) & DYING != 0 { return; }
    list::push_back(w, 0x8008_75c4, o);
    w.add(0x8007_e42c, 1);
    w.bits(o + FLAGS, 0, DYING);
}
/// Remove an object, with all its parts if it stands alone. (0x80046174)
pub fn destroy(w: &mut impl Host, mut o: u32) {
    if w.r32(o + FLAGS) & BUSY != 0 { w.bits(o + FLAGS, 0, FREE_LATER); return; }
    if w.r32(o + CARRIER) != w.r32(o + ID) { return free_later(w, o); }
    retire(w, o);
    while o != 0 { free_later(w, o); let id = w.r32(o + ID); w.w32(o + CARRIER, id); o = w.r32(o + PART); }
}
/// Give every part its placed model. (0x8003b538)
pub fn prepare(w: &mut impl Host, mut o: u32) -> u32 { while o != 0 { prepare_part(w, o); o = w.r32(o + PART); } 0 }
/// (0x8003b574)
pub fn prepare_part(w: &mut impl Host, o: u32) {
    let kf = kind_flags(w, o);
    if w.r32(o + FLAGS) & PLACED != 0 || kf & PLACED == 0 { return; }
    let m = model(w, o);
    if m == 0 { return; }
    let f = w.push(0x28);
    let ok = w.call(0x8002_3ec4, &[f + 0x10]);
    let placed = w.r32(f + 0x10);
    if ok != 0 {
        w.w32(o + MODEL, placed);
        w.call(0x8001_4fc8, &[placed, m]);
        w.bits(o + FLAGS, 0, PLACED);
        let id = w.r32(o + ID);
        method(w, o, 0x4c, 0, id);
    }
    w.pop(0x28);
}
/// Visit a list, then finish any removal that was put off. True if a visit stopped it. (0x800466a4)
pub fn for_each(w: &mut impl Host, list: u32, f: u32, regrid: u32) -> bool {
    let mut o = w.r32(list);
    while w.r32(o) != 0 {
        let stop = w.call(f, &[o]);
        let next = w.r32(o);
        let flags = w.r32(o + FLAGS);
        if flags & FREE_LATER != 0 { destroy(w, o) } else if flags & REMOVE_LATER != 0 { retire(w, o) } else if regrid != 0 { grid_move(w, o) }
        if stop != 0 { return true; }
        o = next;
    }
    false
}
/// Mark as busy while `f` runs, unless it already was.
fn busy<H: Host, R>(w: &mut H, o: u32, f: impl FnOnce(&mut H) -> R) -> R {
    let was = w.r32(o + FLAGS) & BUSY;
    if was == 0 { w.bits(o + FLAGS, 0, BUSY); }
    let r = f(w);
    if was == 0 { w.bits(o + FLAGS, BUSY, 0); }
    r
}
/// Think, move and place every part once per tick, then test for collisions. (0x8003b88c)
pub fn update(w: &mut impl Host, o: u32) {
    if w.r32(CLOCK) <= w.r32(o + TIME) { return; }
    // Called code keeps pointers into this frame, so its layout matches the original.
    let f = w.push(0x38);
    let (old, at) = (f + 0x10, f + 0x20);
    busy(w, o, |w| {
        method(w, o, 0x5c, at, 0);
        let p = w.r32(at);
        let v = w.vec(p);
        w.set_vec(old, v);
        let mut part = o;
        while part != 0 {
            for m in [0x44, 0x48, 0x4c] { let k = w.i16(part + 0x2a); method(w, part, m, k as u32, 0); }
            part = w.r32(part + PART);
        }
        method(w, o, 0x5c, at, 0);
        if w.r32(o + FLAGS) & DYING == 0 {
            let p = w.r32(at);
            if w.vec(old) != w.vec(p) { sweep(w, o, old, p); }
        }
        let mut part = o;
        while part != 0 { let t = w.r32(CLOCK); w.w32(part + TIME, t); part = w.r32(part + PART); }
    });
    w.pop(0x38);
}
/// List visitors that update awake objects. (0x80046774, 0x800467bc)
pub fn update_awake(w: &mut impl Host, o: u32) -> bool { visit(w, o, ASLEEP) }
pub fn update_awake_near(w: &mut impl Host, o: u32) -> bool { visit(w, o, 0x2000_0000 | ASLEEP) }
fn visit(w: &mut impl Host, o: u32, skip: u32) -> bool {
    let f = w.r32(o + FLAGS);
    if f & FRONT != 0 { return true; }
    if f & skip == 0 { update(w, o); }
    false
}

/// Test a move from one point to another against everything near its path. (0x80031eec)
pub fn sweep(w: &mut impl Host, o: u32, from: u32, to: u32) {
    const G: u32 = 0x8007_e2c8;
    let kf = kind_flags(w, o);
    w.w32(0x8007_e310, kf);
    if kf & 0x400_0000 != 0 { return; }
    let r = radius(w, o);
    w.set(0x8007_e2d4, r);
    let tall = size(w, o, 1);
    w.set(0x8007_e2d8, tall);
    w.w32(G, kf & 0x7f);
    w.w32(G + 4, (kf & 0x3f80) >> 7);
    let (a, b) = (w.vec(from), w.vec(to));
    let d = [0, 1, 2].map(|k| b[k].wrapping_sub(a[k]));
    w.set(0x8007_e60c, b[2].wrapping_add(a[2]) >> 1);
    w.set(0x8007_e600, b[0].wrapping_add(a[0]) >> 1);
    w.set_vec(0x8007_e2ec, d);
    let flat = math::rough_distance(d[0], d[2], 0, 0);
    w.set(0x8007_e63c, (flat >> 1).wrapping_add(r));
    let up = d[1].wrapping_abs();
    let far = up.wrapping_add(flat).wrapping_sub(if up < flat { up >> 1 } else { flat >> 1 });
    w.w32(0x8007_e2d0, o);
    w.w32(0x8007_e2dc, from);
    if far == 0 { return; }
    let k = matrix::reciprocal(w, far);
    w.set_vec(0x8007_e2e0, d.map(|v| mul(v, k)));
    let mut hit = 0;
    if kf & 1 == 0 { w.w32(0x8007_e2f8, 0); } else {
        let id = w.r32(o + 0xd0);
        let owner = list::by_id(w, id);
        w.w32(0x8007_e2f8, owner);
        hit = shot::hit_ground(w, o) as u32;
    }
    w.w32(0x8007_e300, 0);
    w.w32(0x8007_e580, 0x8003_22b8);
    sweep::search(w, 1);
    let other = w.r32(0x8007_e300);
    if other == 0 {
        if hit != 0 { shot::land_hit(w, o); }
        return;
    }
    let id = w.r32(other + ID);
    let m = w.r32(0x8007_e30c);
    if m != 0 { matrix::transform_point(w, m + 4, 0x8008_8b44, 0x8008_8b44); }
    if w.r32(G + 4) & w.r32(0x8007_e304) != 0 { method(w, o, 0x54, other, 0); }
    if w.r32(0x8007_e308) & w.r32(G) != 0 { w.call(0x8004_8294, &[id, 0x28, o, 0]); }
}
/// Test the moving object against each part of another. (0x800322b8)
pub fn sweep_against(w: &mut impl Host, o: u32) -> bool {
    busy(w, o, |w| {
        let mover = w.r32(0x8007_e2d0);
        if w.r32(mover + CARRIER) == w.r32(o + CARRIER) { return false; }
        let mut part = o;
        while part != 0 { if sweep::hit_test(w, part) != 0 { return true; } part = w.r32(part + PART); }
        false
    })
}
/// Offer each awake part near the search centre to the search's own tests. (0x80033620)
pub fn search_visit(w: &mut impl Host, o: u32) -> bool {
    let f = w.push(0x30);
    let at = f + 0x18;
    let found = busy(w, o, |w| {
        let mut part = o;
        while part != 0 {
            if w.r32(part + FLAGS) & (BIG | ASLEEP) == 0 && near_search(w, part, at) { return true; }
            part = w.r32(part + PART);
        }
        false
    });
    w.pop(0x30);
    found
}
fn near_search(w: &mut impl Host, o: u32, at: u32) -> bool {
    let (first, last) = (w.r32(0x8007_e318), w.r32(0x8007_e320));
    if first != 0 { let x = w.r32(0x8007_e31c); if w.call(first, &[o, x]) == 0 { return false; } }
    method(w, o, 0x5c, at, 0);
    let p = w.r32(at);
    let v = w.vec(p);
    let d = math::rough_distance(v[0], v[2], w.i32(0x8007_e600), w.i32(0x8007_e60c));
    if d > w.i32(0x8007_e63c) || last == 0 { return false; }
    let x = w.r32(0x8007_e324);
    w.call(last, &[o, x]) != 0
}
/// Draw the objects waiting behind a given depth. (0x8004857c)
pub fn draw_behind(w: &mut impl Host, depth: i32) {
    loop {
        let n = w.r32(0x8007_e44c);
        if n == 0 { return; }
        let o = { let t = w.r32(0x8007_e71c); w.r32(t + n * 4 - 4) };
        let far = w.i32(o + 0x50);
        let near = far.wrapping_sub(radius(w, o));
        w.set(0x8007_e450, near);
        if near <= depth { return; }
        w.add(0x8007_e44c, -1);
        method(w, o, 0x50, 0, 0);
    }
}

// Methods that say where an object is, by returning a pointer.
/// (0x8003aa64)
pub fn locate_model(w: &mut impl Host, o: u32, _: u32, out: u32) -> u32 { let p = if w.r32(o + FLAGS) & PLACED == 0 { o + POS } else { w.r32(o + MODEL) + 0x34 }; w.w32(out, p); 0 }
/// (0x8003ca6c)
pub fn locate(w: &mut impl Host, o: u32, _: u32, out: u32) -> u32 { w.w32(out, o + POS); 0 }
/// Halfway up the object. (0x80034d0c)
pub fn locate_middle(w: &mut impl Host, o: u32, _: u32, out: u32) -> u32 {
    const AT: u32 = 0x8008_38d8;
    w.w32(out, AT);
    let (p, h) = (w.vec(o + POS), w.i32(o + SIZE + 8));
    w.set_vec(AT, [p[0], p[1].wrapping_add(h / 2), p[2]]);
    0
}
/// A method that does nothing. (0x80031edc)
pub fn nothing(_: &mut impl Host) -> u32 { 0 }

/// (0x8004655c)
pub fn clear_highlight(w: &mut impl Host, o: u32) {
    if w.r32(o + FLAGS) & 0x8_0000 == 0 { return; }
    let k = w.r32(o + KIND);
    if w.r32(k) == u32::from_be_bytes(*b"VEHI") { let v = w.r16(o + 0xd0); w.w16(o + 0xd0, v & !1); }
    w.bits(o + FLAGS, 0x8_0000, 0);
}
/// Part whose kind has this name. (0x80046418)
pub fn part_named(w: &mut impl Host, mut o: u32, name: u32) -> u32 {
    while o != 0 { let k = w.r32(o + KIND); if w.r32(k) == name { break; } o = w.r32(o + PART); }
    o
}
/// Search test: any solid object but this one. (0x80030e00)
pub fn other_solid(w: &mut impl Host, o: u32, me: u32) -> u32 { if o == me { 0 } else { kind_flags(w, o) & 1 ^ 1 } }
/// Search test: near the marked point. (0x800312d0)
pub fn near_mark(w: &mut impl Host, o: u32) -> bool {
    let (p, q) = (w.vec(o + POS), w.vec(0x8008_3684));
    motion::rough(p, q) < radius(w, o).wrapping_add(0x1_8000)
}
/// Whether two sides may fight. (0x80024564)
pub fn can_target(w: &mut impl Host, o: u32, other: u32) -> bool {
    let d = w.r32(o + DATA);
    let v = w.r32(d + 0x20);
    if v & 0x7800 == 0 || w.i16(other + 0x28) <= 0 { return false; }
    let d = w.r32(other + DATA);
    if w.r32(d + 0x20) >> 15 & v >> 19 & 0xf == 0 { return false; }
    let m = w.r32(0x8007_e6ec);
    w.r32(m + 0xc) & 0x40 == 0
}
/// Tell the mission when a passenger or crate leaves. (0x80034c64)
pub fn report_pickup(w: &mut impl Host, o: u32, how: u32) {
    if w.r32(o + 0xb0) != 0x29a && !(how == 0 && w.r32(o + 0xb4) == 0x29a) { return; }
    w.bits(o + FLAGS, 0, ASLEEP);
    let id = w.r32(o + ID);
    let f = w.push(0x20);
    w.w16(f + 0x12, 0);
    w.w8(f + 0x11, 0);
    w.w8(f + 0x10, 0xc);
    w.w32(f + 0x14, id);
    w.call(0x8002_af3c, &[0, id, f + 0x10]);
    w.pop(0x20);
}
/// Spin a rotor, slower when its helicopter's engine is. (0x80031870)
pub fn spin(w: &mut impl Host, o: u32) -> u32 {
    let mut power = 0x1_0000;
    let c = w.r32(o + CARRIER);
    if c != w.r32(o + ID) {
        let h = list::by_id(w, c);
        let k = w.r32(h + KIND);
        if w.r32(k) == u32::from_be_bytes(*b"HELO") { power = (w.u8(h + 0x5f) as i32) << 8; }
    }
    let dt = w.i32(CLOCK).wrapping_sub(w.i32(o + TIME));
    let by = mul(power, w.i32(o + 0xa4).wrapping_mul(dt));
    let a = w.i32(o + ANGLE).wrapping_sub(by) & 0xfff_ffff;
    w.set(o + ANGLE, a);
    0
}
/// Next frame of an animation; one frame shows for a random time. (0x80040934)
pub fn animate(w: &mut impl Host, frame: u32, timer: u32, by: u32) -> u32 {
    let t = w.u8(timer).wrapping_add(by);
    w.w8(timer, t as u8);
    if frame == w.r32(0x8007_e3b0) + 0x30 { let r = list::random(w) & 1; let t = w.u8(timer) + r; w.w8(timer, t as u8); }
    let (t, long) = (w.u8(timer), w.r32(frame + 8));
    if long > t { return frame; }
    w.w8(timer, t.wrapping_sub(long) as u8);
    w.r32(frame)
}
/// Wrap to 0..15. (0x8003736c)
pub fn wrap16(_: &mut impl Host, v: u32) -> i32 { let v = v as i8; (if v < 0 { v.wrapping_add(16) } else if v > 15 { v - 16 } else { v }) as i32 }

/// Attachment point `k` of an object's model, with two directions. (0x8003aa9c)
///
/// Points come in groups; only the first has the second direction. (0x8003ace8)
pub fn attach_point(w: &mut impl Host, o: u32, k: u32, at: u32, way: u32, side: u32) -> bool { attach(w, o, k, [at, way, side], 0) }
pub fn attach_point_2(w: &mut impl Host, o: u32, k: u32, at: u32, way: u32, side: u32) -> bool { attach(w, o, k, [at, way, side], 1) }
/// A third group, used by effects. (0x8003aee8)
pub fn attach_point_3(w: &mut impl Host, o: u32, k: u32, at: u32, way: u32, side: u32) -> bool { attach(w, o, k, [at, way, side], 2) }
fn attach(w: &mut impl Host, o: u32, k: u32, out: [u32; 3], group: u32) -> bool {
    let m = model(w, o);
    let t = if m == 0 { 0 } else { w.r32(m + 0x3c) };
    let mut v = [[0; 3]; 3];
    let mut found = false;
    if t != 0 {
        let first = if group == 0 { 0 } else { w.u8(t + group) };
        let n = w.u8(t + group + 1).wrapping_sub(first);
        if k < n {
            found = true;
            let e = t + 4 + (k + first) * 4;
            for i in 0..if group == 0 { 3 } else { 2 } {
                let (list, shift) = if i == 0 { (0x28, 8) } else { (0x2c, 2) };
                let p = w.r32(m + list) + w.u8(e + i) * 8 + 4;
                v[i as usize] = [0, 2, 4].map(|c| w.i16(p + c) << shift);
            }
        }
    }
    for i in 0..3 { if i == 0 || out[i] != 0 { w.set_vec(out[i], v[i]); } }
    found
}
/// Draw an object with its parts, furthest first: parts behind it, itself, then the rest. (0x8003638c)
pub fn draw_with_parts(w: &mut impl Host, o: u32) -> u32 {
    const PLACED_AT: u32 = 0x8008_38e4;
    const VIEWS: u32 = 0x8008_3914;
    const CENTRES: u32 = 0x8008_3b54;
    /// Two groups of (parts, numbers).
    const GROUPS: [(u32, u32); 2] = [(0x8008_3be4, 0x8008_3c44), (0x8008_3c14, 0x8008_3c74)];
    const HIDDEN: u32 = 0x800_0000;
    let d = w.r32(o + DATA);
    let look = if d == 0 { 0 } else { w.r32(d + 0x10) };
    let mut count = [0u32; 2];
    let mut k = 0;
    let mut part = w.r32(o + PART);
    while part != 0 {
        if w.r32(part + FLAGS) & HIDDEN == 0 {
            let p = placed_model(w, part);
            w.w32(PLACED_AT + k * 4, p);
            if p != 0 && model(w, part) != 0 {
                model::place_in_view(w, p, VIEWS + k * 0x30, CENTRES + k * 12);
                let kind = w.r32(part + KIND);
                let rotor = w.r32(kind) == u32::from_be_bytes(*b"ROTR");
                let axis = if rotor { 1 } else { 2 };
                let mut front = w.i32(VIEWS + k * 0x30 + axis * 12 + 8) < 0;
                if !front && !rotor {
                    let (y, high) = (w.i32(o + POS + 4), size(w, o, 2));
                    front = y.wrapping_add(high) < w.i32(p + 0x2c);
                }
                let g = front as usize;
                w.w32(GROUPS[g].0 + count[g] * 4, part);
                w.w32(GROUPS[g].1 + count[g] * 4, k);
                count[g] += 1;
                k += 1;
            }
        }
        part = w.r32(part + PART);
    }
    draw_group(w, GROUPS[0], count[0], look);
    if w.r32(o + FLAGS) & HIDDEN == 0 {
        let p = placed_model(w, o);
        if p != 0 && model(w, o) != 0 { model::place_in_view(w, p, 0, 0); model::draw_model(w, p, look); }
    }
    draw_group(w, GROUPS[1], count[1], look);
    return 0;

    fn draw_group(w: &mut impl Host, g: (u32, u32), n: u32, look: u32) {
        if n == 0 { return; }
        w.call(0x8004_9690, &[g.0, g.1, n]); // sort by depth
        for i in (0..n).rev() {
            let k = w.r32(g.1 + i * 4);
            w.call(0x8001_5330, &[VIEWS + k * 0x30, CENTRES + k * 12]);
            let p = w.r32(PLACED_AT + k * 4);
            model::draw_model(w, p, look);
        }
    }
}
/// The placed copy of an object's model, or 0.
pub fn placed_model(w: &mut impl Host, o: u32) -> u32 { if kind_flags(w, o) & NO_MODEL == 0 && w.r32(o + FLAGS) & PLACED != 0 { w.r32(o + MODEL) } else { 0 } }

/// Call an object's method by its id. (0x80048294)
pub fn tell(w: &mut impl Host, id: u32, at: u32, a: u32, b: u32) -> u32 {
    if id == 0 { return -999i32 as u32; }
    let o = crate::list::by_id(w, id);
    if o == 0 { -1000i32 as u32 } else { method(w, o, at.wrapping_add(0x2c), a, b) }
}
/// Tell an object it has come to rest. (0x8003aa20)
pub fn landed(w: &mut impl Host, o: u32, by: u32, how: u32) {
    let r = w.push(0x20);
    w.w8(r + 0x10, 10);
    w.w8(r + 0x11, 0);
    w.w16(r + 0x12, how as u16);
    method(w, o, 0x40, r + 0x10, by);
    w.pop(0x20);
}
/// Things dropped from the air, which hurt what they land on. (0x800369d8)
pub fn drop(w: &mut impl Host, o: u32) -> u32 {
    if w.r32(o + FLAGS) & 0x800 == 0 { return 0; }
    let v = w.i32(o + 0x64);
    w.set(o + 0x64, if v == 0 { -0x800 } else { v.wrapping_add(v >> 1) });
    for k in 0..3 { let v = w.i32(o + 0x60 + k * 4); w.add(o + POS + k * 4, v); }
    let p = w.vec(o + POS);
    let ground = crate::land::height(w, p[0], p[2]);
    if p[1] >= ground { return 0; }
    w.set(o + POS + 4, ground);
    let wide = size(w, o, 1);
    let (power, id) = (w.r32(o + 0x6c), w.r32(o + ID));
    w.call(0x8003_f438, &[p[0] as u32, p[2] as u32, wide.wrapping_mul(-6) as u32, power, id]);
    let wet = ground == w.i32(0x8009_c394) && w.r32(o + FLAGS) & 0x400 != 0;
    w.call(0x8003_aa20, &[o, 0, wet as u32]);
    0
}
/// Swing to and fro, like a radar dish. (0x8003689c)
pub fn swing(w: &mut impl Host, o: u32) -> u32 {
    const TURN: i32 = 0xfff_ffff;
    let step = w.i32(0x8007_e694).wrapping_sub(w.i32(o + TIME)).wrapping_mul(0xf_0000);
    let step = if w.r32(o + FLAGS) & 0x800 != 0 { step.wrapping_neg() } else { step };
    let v = w.i32(o + ANGLE).wrapping_add(step) & TURN;
    let range = w.i32(o + 0x60);
    let past = range <= v.wrapping_add(range / 2) & TURN;
    w.set(o + ANGLE, if past { v.wrapping_sub(step) & TURN } else { v });
    if past { let f = w.r32(o + FLAGS); w.w32(o + FLAGS, f ^ 0x800); }
    0
}

/// What most kinds do with a message; `way` is the method's place in the table.
pub fn usual(w: &mut impl Host, o: u32, way: u32, a: u32, b: u32) -> u32 { let f = w.r32(0x8007_5e70u32.wrapping_add(way)); w.call(f, &[o, way, a, b]) }
/// Pass a message to the next part, if there is one.
pub fn next_part(w: &mut impl Host, o: u32, way: u32, a: u32, b: u32) -> u32 {
    let n = w.r32(o + 8);
    if n == 0 { return 0; }
    let k = w.r32(n + KIND);
    let f = w.r32(way.wrapping_add(k) + 0x2c);
    w.call(f, &[n, way, a, b])
}
/// Place what hangs on the helicopter: its shadow lies on the ground, a load swings below. (0x8002c724)
pub fn place_hanging(w: &mut impl Host, o: u32, way: u32, a: u32, id: u32) -> u32 {
    use crate::{land, matrix};
    let c = crate::list::by_id(w, id);
    if c == 0 || w.r32(o + CARRIER) != w.r32(c + CARRIER) || w.r32(c + ID) == w.r32(o + ID) { return 0; }
    match w.i16(c + NUMBER) {
        2 => {
            let own = w.r32(o + MODEL);
            let m = w.r32(c + MODEL);
            let p = w.vec(o + POS);
            let y = land::height(w, p[0], p[2]);
            w.set_vec(m + 0x28, [p[0], y, p[2]]);
            let r = w.push(0x58);
            let slope = |w: &mut _, axis: u32, out: u32| {
                let (x, z) = (Host::i32(w, own + axis), Host::i32(w, own + axis + 8));
                let h = land::height(w, p[0].wrapping_add(x), p[2].wrapping_add(z));
                Host::set_vec(w, out, [x, h.wrapping_sub(y), z]);
                matrix::normalize(w, out);
            };
            slope(w, 0x1c, m + 0x1c);
            slope(w, 4, r + 0x18);
            matrix::cross(w, m + 0x1c, r + 0x18, m + 0x10);
            w.pop(0x58);
            matrix::cross(w, m + 0x10, m + 0x1c, m + 4);
        }
        3 => {
            let m = w.r32(c + MODEL);
            let turn = w.i32(o + ANGLE).wrapping_sub(w.i32(c + ANGLE)) >> 16;
            hook(w, m + 0x28);
            let r = w.push(0x58);
            let at = r + 0x28;
            if attach_point(w, c, 0, at, 0, 0) {
                let v = w.vec(at);
                let (x, z) = w.tables().rotate(turn.wrapping_neg() as u32, v[0], v[2]);
                for (k, d) in [(0, x), (4, v[1].wrapping_neg()), (8, z)] { w.add(m + 0x28 + k, d); }
            }
            w.pop(0x58);
            let (s, c) = w.tables().sin_cos(turn as u32);
            w.set_vec(m + 0x1c, [s, 0, c]);
            w.set_vec(m + 0x10, [0, 0x1_0000, 0]);
            matrix::cross(w, m + 0x1c, m + 0x10, m + 4);
        }
        _ => return usual(w, o, way, a, id),
    }
    2
}
/// Where the end of the winch is. (0x80030d58)
pub fn hook(w: &mut impl Host, out: u32) {
    use crate::matrix;
    let m = w.r32(0x8008_36b0);
    matrix::use_matrix(w, m + 4, m + 0x28, 8);
    let p = w.r32(0x8008_374c);
    let v = matrix::transform_packed(w, p);
    let down = w.i32(0x8008_3748).wrapping_mul((w.r32(m + 0x40) << 9 >> 23) as i32) as u32 >> 8;
    w.set_vec(out, [v[0], v[1].wrapping_sub(down as i32), v[2]]);
}
/// Call a function for each part of what an object belongs to, until one returns something. (0x8003b70c)
pub fn each_part(w: &mut impl Host, o: u32, f: u32, arg: u32) {
    let id = w.r32(o + CARRIER);
    let mut p = crate::list::by_id(w, id);
    while w.call(f, &[p, arg]) == 0 { p = w.r32(p + 8); if p == 0 { break; } }
}
/// Make a part proof against damage for a moment, or undo it. (0x8003f408)
pub fn protect(w: &mut impl Host, o: u32, on: u32) -> u32 {
    if on == 0 { let v = w.r16(o + 0x50); w.w16(o + 0x28, v); } else { let v = w.i16(o + 0x28); w.w16(o + 0x28, 0x7fff); w.set(o + 0x50, v); }
    0
}
/// Whether a kind can be a target. (0x8002473c)
pub fn may_be_hit(w: &mut impl Host, o: u32) -> bool { kind_flags(w, o) & 1 == 0 }
/// Whether an object is inside the space a sight covers. (0x80024758)
pub fn in_sight_box(w: &mut impl Host, o: u32, space: u32) -> bool {
    let r = w.push(0x30);
    method(w, o, 0x5c, r + 0x10, 0);
    let p = w.r32(r + 0x10);
    w.pop(0x30);
    let d = matrix::turned_distance(w, space + 0x18, space, p);
    let reach = w.i32(space + 0x24);
    let hit = d.wrapping_sub(reach) < size(w, o, 1);
    if hit { w.w32(space + 0x28, 0); }
    hit
}
/// (0x80024340)
pub fn always(_: &mut impl Host) -> u32 { 1 }
/// (0x8004bcf8, 0x8001fe8c)
pub fn idle(_: &mut impl Host) {}
/// Speed of something that does not move. (0x8003ca7c)
pub fn no_speed(w: &mut impl Host, _: u32, _: u32, out: u32) -> u32 { w.set_vec(out, [0; 3]); 0 }
/// Repair: 0 is completely, above that by an amount, below to an amount. (0x8003bb04)
pub fn repair(w: &mut impl Host, o: u32, n: i32) {
    let d = w.r32(o + DATA);
    let (look, part) = (w.r32(d), w.i16(o + NUMBER));
    let full = (crate::spawn::model_number(w, look, part) & 0xffff) as i32;
    let v = match n { 0 => full, 1.. => (w.i16(o + 0x28) + n).min(full), _ => n.wrapping_neg().min(0x7fff) };
    w.w16(o + 0x28, v as u16);
}
/// Object with a number in the level file.
fn numbered(w: &mut impl Host, n: u32) -> u32 { list::by_id(w, n * 0x2000 + 0xc00) }
/// What an object does when told something; kinds handle their own messages first. (0x8003bb90)
pub fn message(w: &mut impl Host, o: u32, _: u32, m: u32, by: u32) -> u32 {
    use crate::{action, effect, person, sequence, spawn, timer, vehicle, wreck};
    const EXPLOSION: u32 = 0x8008_3f90;
    const IN_PLAY: u32 = 0x20_0000;
    const DEAD: u32 = 0x10_0000;
    let d = w.r32(o + DATA);
    if d == 0 { return 0xffff_fc1e; }
    let what = w.u8(m) & 0x7f;
    let (first, count, occasions) = (w.u16(d + 10), w.i16(d + 8) as u32, w.r32(d + 4));
    let id = w.r32(o + ID);
    let events = |w: &mut _| if count != 0 && occasions >> (what & 31) & 1 != 0 { timer::run_events(w, by, id, first, count, what); };
    let whole = |w: &mut _| Host::r32(w, o + CARRIER) == Host::r32(w, o + ID);
    let parts = |w: &mut _, clear: u32, set: u32| { let mut p = o; while p != 0 { Host::bits(w, p + FLAGS, clear, set); p = Host::r32(w, p + PART); } };
    let act = |w: &mut _, by: u32, code: u8| {
        let r = Host::push(w, 0x68);
        let e = r + 0x20;
        Host::w32(w, e, code as u32);
        Host::w32(w, e + 4, id);
        action::act(w, by, id, e);
        Host::pop(w, 0x68);
    };
    let amount = w.i16(m + 2);
    let mut report = false;
    match what {
        2 => report = amount == 0,
        0x11 | 0x13 => report = true,
        // Enter play.
        7 => if w.r32(o + FLAGS) & IN_PLAY == 0 {
            parts(w, 0, IN_PLAY);
            report = w.r32(o + FLAGS) & 0x2_0000 == 0;
            w.bits(o + FLAGS, 0, 0x2_0000);
            spawn::enter(w, o);
            let t = w.r32(CLOCK);
            w.w32(o + TIME, t);
        },
        // Damage.
        8 => {
            let was = w.i16(o + 0x28);
            if was < 0x7fff {
                w.w16(o + 0x28, (was - (amount & 0xffff)) as u16);
                let f = w.r32(o + FLAGS);
                let first_time = f & 0x400_0000 == 0;
                let now = w.i16(o + 0x28);
                let levels = |w: &mut _| if count != 0 && occasions & 0x20 != 0 { let now = Host::i16(w, o + 0x28); timer::run_events_at(w, now, was, 2, id, first, count); };
                if now < 1 && f & DEAD == 0 {
                    w.bits(o + FLAGS, 0, 0x400_0000);
                    if first_time { events(w); }
                    levels(w);
                    act(w, by, 10);
                } else {
                    levels(w);
                    if first_time { report = true; w.bits(o + FLAGS, 0, 0x400_0000); }
                }
            }
            if !whole(w) && w.r32(o + FLAGS) & 8 != 0 {
                let c = w.r32(o + CARRIER);
                let c = list::by_id(w, c);
                if c != 0 { vehicle::damage(w, c, by, amount as u32 & 0xffff); }
            }
        }
        // Leave play.
        9 => if w.r32(o + FLAGS) & IN_PLAY != 0 { parts(w, IN_PLAY, 0); report = true; retire(w, o); },
        // Destroyed.
        10 => if w.r32(o + FLAGS) & DEAD == 0 {
            if whole(w) { parts(w, 0, 0x4410_0000); } else { w.bits(o + FLAGS, 0, 0x4410_0000); }
            if whole(w) { events(w); } else if count != 0 && w.r32(o + FLAGS) & 0x2000 == 0 && occasions & 0x4_0000 != 0 {
                let (k, c) = (w.i16(o + NUMBER), w.r32(o + CARRIER));
                timer::run_events_at(w, k, k, 3, c, first, count);
            }
            let part = if whole(w) || w.r32(o + FLAGS) & 0x2000 != 0 { -1 } else { w.i16(o + NUMBER) };
            let look = w.r32(o + DATA);
            let k = person::last_sequence(w, look, part) & 0xff;
            if k != 0 { sequence::begin(w, id, o + POS, 0, 0, k - 1); } else {
                let mut pieces = true;
                if w.r32(o + FLAGS) & 1 == 0 {
                    let r = w.push(0x68);
                    method(w, o, 0x5c, r + 0x28, 0);
                    let at = w.r32(r + 0x28);
                    w.pop(0x68);
                    let place = |w: &mut _| { let p = Host::vec(w, at); [p[0], land::height(w, p[0], p[2]).wrapping_add(1), p[2]] };
                    let p = place(w);
                    let scale = (size(w, o, 1) << 1).min(0x1_8000);
                    wreck::describe(w, EXPLOSION, if amount == 1 { 7 } else { 13 }, 5, 0x3c, p, scale, 0);
                    effect::create(w, EXPLOSION);
                    pieces = amount == 0;
                    if pieces {
                        let p = place(w);
                        let scale = size(w, o, 1);
                        wreck::describe(w, EXPLOSION, 10, 9, 0, p, scale, 0x14);
                        w.w32(EXPLOSION + 0x38, if scale > 0x1_8000 { 11 } else if scale > 0x8000 { 12 } else { 13 });
                        effect::create(w, EXPLOSION);
                    }
                }
                if pieces && amount == 0 && w.r32(o + FLAGS) & 2 == 0 { wreck::burst(w, o); }
                act(w, 0, 12);
            }
        },
        // Remove.
        12 => { report = whole(w); destroy(w, o); }
        // Start a sequence here.
        14 => {
            let at = if whole(w) { o + POS } else { match placed_model(w, o) { 0 => 0, p => p + 0x28 } };
            if at != 0 { sequence::begin(w, id, at, 0, 0, amount as u32 & 0xffff); }
        }
        0x16 => if whole(w) { let mut p = o; while p != 0 { repair(w, p, amount); p = w.r32(p + PART); } } else { repair(w, o, amount) },
        // Appear near another object.
        0x1d => {
            let t = numbered(w, amount as u32 & 0xffff);
            if t != 0 && w.r32(o + FLAGS) & IN_PLAY == 0 {
                let (p, k) = (w.vec(t + POS), w.u8(m + 1));
                let (x, z) = (p[0].wrapping_add(((k & 0xf0) << 24) as i32 >> 14), p[2].wrapping_add((k << 28) as i32 >> 14));
                w.set(o + POS, x);
                w.set(o + POS + 8, z);
                let y = land::height(w, x, z);
                w.set(o + POS + 4, y);
                act(w, 0, 7);
            }
        }
        0x3a => { wreck::burst(w, o); }
        0x3b => if amount == 0 { w.bits(o + FLAGS, 0, 0x4_0000) } else { w.bits(o + FLAGS, 0x4_0000, 0) },
        0x3d => { let v = amount as u32; let d = w.r32(o + DATA); w.bits(d + 16, 0xf000_0000, (v >> 6 & 12 | v & 3) << 28); }
        // Become part of another object.
        0x3f => {
            let t = numbered(w, amount as u32 & 0xffff);
            if t != 0 {
                retire(w, o);
                spawn::join(w, t, o);
                w.w32(o + CARRIER, (amount as u32 & 0xffff) * 0x2000 + 0xc00);
                let k = w.u8(m + 1);
                w.w16(o + NUMBER, k as u16);
            }
        }
        0x41 => {
            let t = numbered(w, amount as u32 & 0xffff);
            if t != 0 {
                let y = w.i32(t + POS + 4).wrapping_add(w.i8(m + 1) << 12);
                w.set(o + POS + 4, y);
                if w.r32(o + FLAGS) & IN_PLAY == 0 { act(w, 0, 7); }
            }
        }
        _ => {}
    }
    if report { events(w); }
    0
}
