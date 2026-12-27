//! Creating and removing objects: memory, ids and links between parts.
use crate::{host::Host, list, object::{self, method, CARRIER, DATA, DYING, FLAGS, ID, KIND, LISTED, MODEL, PART, PLACED, POS, TIME}};

const PERMANENT: u32 = 0x8007_e158;
const TEMPORARY: u32 = 0x8007_e15c;
const WAITING: u32 = 0x8008_75c4;

/// Take a block from a pool, or 0. (0x800196b0)
pub fn take(w: &mut impl Host, pool: u32) -> u32 {
    let b = w.r32(pool + 16);
    if b == 0 { return 0; }
    let next = w.r32(b);
    w.w32(pool + 16, next);
    w.add(pool + 12, -1);
    b + 4
}
/// Give a block back. (0x800196e0)
pub fn give(w: &mut impl Host, pool: u32, b: u32) { let v = w.r32(pool + 16); w.w32(b - 4, v); w.w32(pool + 16, b - 4); w.add(pool + 12, 1); }
/// Give back a placed model. (0x80023f00)
pub fn give_model(w: &mut impl Host, m: u32) { let p = w.r32(0x8007_e294); give(w, p, m); }
/// New temporary id for an object. (0x80019a74)
pub fn new_id(w: &mut impl Host, table: u32, o: u32) -> u32 {
    if table == 0 { return 0; }
    let k = w.r32(table + 12);
    if k == w.r32(table + 4) { return 0; }
    let e = table + 16 + k * 8;
    let next = w.r32(e + 4);
    w.w32(table + 12, next);
    w.add(table + 8, 1);
    let serial = w.r32(table);
    w.w32(e, serial);
    w.w32(table, if serial + 1 > 0x7f_ffff { 1 } else { serial + 1 });
    w.w32(e + 4, o);
    (serial << 9).wrapping_add(k + 1)
}
/// Release a temporary id. (0x80019b04)
pub fn free_id(w: &mut impl Host, table: u32, id: u32) {
    if table == 0 { return; }
    let k = (id & 0x1ff).wrapping_sub(1);
    if k >= w.r32(table + 4) { return; }
    let e = table + 16 + k * 8;
    if w.r32(e) != id >> 9 { return; }
    let first = w.r32(table + 12);
    w.w32(e, !0);
    w.w32(e + 4, first);
    w.w32(table + 12, k);
    w.add(table + 8, -1);
}
/// Set which object a permanent id means. (0x80019a30)
pub fn set_permanent(w: &mut impl Host, id: u32, table: u32, o: u32) { if table != 0 && id != 0 { w.w32(table + 4 + (id >> 13) * 4, o); } }

/// Which pool a kind of object comes from.
enum Memory { Pool(u32), Fixed, Own }
fn memory(w: &mut impl Host, kind: u32) -> Memory {
    let f = w.r32(kind + 0x14);
    let p = w.r32(kind + 0x10);
    if f & 0x40_0000 != 0 { Memory::Pool(w.r32(p + 0x10)) } else if f & 0x80_0000 != 0 { Memory::Pool(p) } else if f & 0x100_0000 != 0 { Memory::Fixed } else { Memory::Own }
}
/// Memory for an object of a kind, cleared. (0x80045fd4)
pub fn allocate(w: &mut impl Host, kind: u32) -> u32 {
    let size = w.r32(kind + 8);
    let o = match memory(w, kind) {
        Memory::Pool(p) => take(w, p),
        Memory::Fixed => { let p = w.r32(kind + 0x10); w.call(0x8003_ecd0, &[p]) }
        Memory::Own => { let f = w.r32(kind + 0x28); return w.call(f, &[size]); }
    };
    if o != 0 { for k in 0..size { w.w8(o + k, 0); } }
    o
}
/// (0x800460a4)
pub fn free(w: &mut impl Host, o: u32) -> u32 {
    let kind = w.r32(o + KIND);
    match memory(w, kind) {
        Memory::Pool(p) => give(w, p, o),
        Memory::Fixed => {}
        Memory::Own => return method(w, o, 0x3c, 0, 0),
    }
    0
}
/// Join a new part to the end of a carrier. (0x80046138)
pub fn join(w: &mut impl Host, carrier: u32, part: u32) {
    let last = crate::flight::last_part(w, carrier);
    let n = w.u16(last + 0x2a);
    w.w16(part + 0x2a, n.wrapping_add(1) as u16);
    w.w32(last + PART, part);
}
/// Unlink a part from its carrier. (0x800464bc)
pub fn detach(w: &mut impl Host, o: u32) {
    let id = w.r32(o + CARRIER);
    let mut p = list::by_id(w, id);
    while p != 0 {
        let next = w.r32(p + PART);
        if next == o { let after = w.r32(o + PART); w.w32(p + PART, after); w.w32(o + PART, 0); return; }
        p = next;
    }
}
/// Fill in a new object, then let its kind do its own part. Returns 0 or an error. (0x8003b7b4)
pub fn set_up(w: &mut impl Host, o: u32, new: u32) -> u32 {
    let kind = w.r32(o + KIND);
    let f = w.r32(new + 0x28) | w.r32(kind + 0x14) & 0xe000_0000;
    w.w32(o + FLAGS, f);
    if f as i32 >= 0 { let t = w.r32(0x8007_e694); w.w32(o + TIME, t.wrapping_sub(1)); }
    let data = w.r32(new + 0x30);
    w.w32(o + DATA, data);
    let (look, part) = (w.r32(data), w.i16(o + 0x2a));
    let m = model_number(w, look, part);
    w.w16(o + 0x28, m as u16);
    for k in 0..6 { let v = w.r32(new + k * 4); w.w32(o + POS + k * 4, v); }
    method(w, o, 0x2c, new, 0)
}
/// Model number of a part of a described object. (0x80027868)
pub fn model_number(w: &mut impl Host, look: u32, part: i32) -> u32 {
    let (t, parts) = (w.r32(0x8008_87f4), w.r32(0x8008_87fc));
    let first = w.u16(t + look * 2) as i32;
    w.u16(parts.wrapping_add(((first + part) * 0x18 + 0x26) as u32))
}
/// Create an object. Returns its id, 0 when it was refused, or a negative error. (0x8004626c)
pub fn create(w: &mut impl Host, kind: u32, carrier: u32, id: u32, new: u32) -> i32 {
    if kind == 0 { return -0x3e3; }
    let o = allocate(w, kind);
    if o == 0 { return -0x3e6; }
    w.w32(o + KIND, kind);
    w.w32(o + PART, 0);
    w.w32(o + CARRIER, carrier);
    let mut error = 0;
    if id != 0 {
        w.w32(o + ID, id);
        let t = w.r32(PERMANENT);
        set_permanent(w, id, t, o);
        w.w16(o + 0x2a, 0xffff);
        w.bits(o + FLAGS, 0, 0x2000);
    } else {
        let t = w.r32(TEMPORARY);
        let id = new_id(w, t, o);
        w.w32(o + ID, id);
        if id == 0 { error = 1; } else if carrier == 0 { w.w32(o + CARRIER, id); w.w16(o + 0x2a, 0xffff); } else { let c = list::by_id(w, carrier); join(w, c, o); }
    }
    if error == 0 { error = set_up(w, o, new); }
    if error == 0 { return w.i32(o + ID); }
    // The original releases id 0 here, which does nothing.
    if w.r32(o + FLAGS) & DYING == 0 { free(w, o); }
    0
}
/// Create an object and put it in the world. (0x80046208)
pub fn add(w: &mut impl Host, kind: u32, carrier: u32, id: u32, new: u32) -> u32 {
    let id = create(w, kind, carrier, id, new);
    if id > 0 { let o = list::by_id(w, id as u32); enter(w, o); }
    id as u32
}
/// Put an object in the map grid, or in the list of moving effects. (0x80047b34)
pub fn enter(w: &mut impl Host, o: u32) {
    if w.r32(0x8007_e718) & 5 == 1 { enter_list(w, o); } else { object::grid_add(w, o); }
    w.add(0x8007_e594, 1);
}
/// (0x8004813c)
pub fn enter_list(w: &mut impl Host, o: u32) { if w.r32(o + FLAGS) & LISTED == 0 { list::push_back(w, 0x8008_75d0, o); w.bits(o + FLAGS, 0, LISTED); } }
/// Release an object's placed model, keeping the shared one. (0x8003b694)
pub fn drop_model(w: &mut impl Host, o: u32) {
    if w.r32(o + FLAGS) & PLACED == 0 || object::kind_flags(w, o) & PLACED == 0 { return; }
    let m = w.r32(o + MODEL);
    let shared = w.r32(m);
    w.bits(o + FLAGS, PLACED, 0);
    give_model(w, m);
    w.w32(o + MODEL, shared);
}
/// Remove the objects waiting to go. (0x8004819c)
pub fn free_waiting(w: &mut impl Host) {
    let mut o = w.r32(WAITING);
    loop {
        let next = w.r32(o);
        if next == 0 { return; }
        list::remove(w, o);
        w.bits(o + FLAGS, DYING, 0);
        let (carrier, id) = (w.r32(o + CARRIER), w.r32(o + ID));
        if carrier != id { detach(w, o); }
        w.add(0x8007_e42c, -1);
        drop_model(w, o);
        method(w, o, 0x38, 0, 0);
        let id = w.r32(o + ID);
        if id & 0x1ff == 0 { let t = w.r32(PERMANENT); set_permanent(w, id, t, 0); } else { let t = w.r32(TEMPORARY); free_id(w, t, id); }
        free(w, o);
        o = next;
    }
}

/// Take a block for a model. (0x80023ec4)
pub fn take_model(w: &mut impl Host, out: u32) -> bool { let pool = w.r32(0x8007_e294); let b = take(w, pool); w.w32(out, b); b != 0 }
