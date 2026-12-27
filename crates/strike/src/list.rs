//! Linked lists, small tables and id lookup.
//!
//! A list head is three words: first node, zero, last node. The zero word doubles as the end
//! marker, so nodes are (next, previous) and an empty list's first node points at that zero.
use crate::host::Host;

/// Unlink a node. (0x80018cc8)
pub fn remove(w: &mut impl Host, n: u32) {
    let (next, prev) = (w.r32(n), w.r32(n + 4));
    w.w32(prev, next);
    let (next, prev) = (w.r32(n), w.r32(n + 4));
    w.w32(next + 4, prev);
}
/// Add a node at the front. (0x800189f0, 0x80018a14)
pub fn push_front(w: &mut impl Host, list: u32, n: u32) {
    let first = w.r32(list);
    w.w32(first + 4, n);
    let first = w.r32(list);
    w.w32(n, first);
    w.w32(list, n);
    w.w32(n + 4, list);
}
/// Add a node before the end marker. (0x80018a54)
pub fn push_before(w: &mut impl Host, end: u32, n: u32) {
    let last = w.r32(end + 4);
    w.w32(last, n);
    let last = w.r32(end + 4);
    w.w32(n + 4, last);
    w.w32(end + 4, n);
    w.w32(n, end);
}
/// Add a node at the back. (0x80018a34)
pub fn push_back(w: &mut impl Host, list: u32, n: u32) { push_before(w, list + 4, n) }

/// Find `key` in a zero-terminated table of (key, value) pairs. (0x800263ac)
pub fn find_pair(w: &mut impl Host, table: u32, key: u32, value: u32, index: u32) -> bool {
    if table == 0 { return false; }
    for k in 0.. {
        let v = w.r32(table + k * 8);
        if v == 0 { break; }
        if v == key {
            if value != 0 { let x = w.r32(table + k * 8 + 4); w.w32(value, x); }
            if index != 0 { w.w32(index, k); }
            return true;
        }
    }
    false
}
/// Delete entry `k` of a counted table of 8-byte entries. (0x80042e98)
pub fn delete_entry(w: &mut impl Host, table: u32, mut k: u32) {
    let n = w.r32(table);
    if k >= n { return; }
    while k < n - 1 {
        let e = table + 4 + k * 8;
        let (a, b) = (w.r32(e + 8), w.r32(e + 12));
        w.w32(e, a);
        w.w32(e + 4, b);
        k += 1;
    }
    w.w32(table, n - 1);
}
/// Insert a 36-byte record into an (array, count, capacity) table. (0x8003a78c)
pub fn insert_record(w: &mut impl Host, table: u32, record: u32, at: i32) {
    let n = w.i32(table + 4);
    if n >= w.i32(table + 8) { return; }
    let base = w.r32(table);
    let slot = |k: i32| base.wrapping_add((k * 0x24) as u32);
    for k in (at + 1..=n).rev() { copy(w, slot(k - 1), slot(k), 9); }
    copy(w, record, slot(at), 9);
    w.add(table + 4, 1);
}
/// Delete a 36-byte record. (0x8003a88c)
pub fn delete_record(w: &mut impl Host, table: u32, at: i32) {
    let n = w.i32(table + 4);
    if at >= n { return; }
    w.set(table + 4, n - 1);
    let base = w.r32(table);
    for k in at..n - 1 { let d = base.wrapping_add((k * 0x24) as u32); copy(w, d + 0x24, d, 9); }
}
pub fn copy(w: &mut impl Host, from: u32, to: u32, words: u32) { for k in 0..words { let v = w.r32(from + k * 4); w.w32(to + k * 4, v); } }

/// Object with a permanent id. (0x80019ba4)
pub fn permanent(w: &mut impl Host, table: u32, id: u32) -> u32 {
    let k = id >> 13;
    if id == 0 || w.r32(table) <= k { 0 } else { w.r32(table + 4 + k * 4) }
}
/// Object with a temporary id: slot number, plus a serial that must still match. (0x80019b5c)
pub fn temporary(w: &mut impl Host, table: u32, id: u32) -> u32 {
    let k = (id & 0x1ff).wrapping_sub(1);
    if k >= w.r32(table + 4) { return 0; }
    let e = table + 0x10 + k * 8;
    if w.r32(e) == id >> 9 { w.r32(e + 4) } else { 0 }
}
/// The object an id refers to, or 0.
pub fn by_id(w: &mut impl Host, id: u32) -> u32 {
    if id == 0 { return 0; }
    if id & 0x1ff == 0 { let t = w.r32(0x8007_e158); permanent(w, t, id) } else { let t = w.r32(0x8007_e15c); temporary(w, t, id) }
}
/// Next number from the additive random generator. (0x800197f8)
pub fn random(w: &mut impl Host) -> u32 {
    let mut step = |p: u32| { let v = w.add(p, -1); if v < 0 { w.w32(p, 0x13); 0x13 } else { v as u32 } };
    let a = step(0x8007_e280);
    let b = step(0x8007_e27c);
    let v = w.r32(0x8007_f144 + b * 4).wrapping_add(w.r32(0x8007_f144 + a * 4));
    w.w32(0x8007_f144 + b * 4, v);
    v
}
/// Read from a ring buffer: start, size, mask, read and write positions. (0x800142ec)
pub fn ring_read(w: &mut impl Host, ring: u32, to: u32, want: i32) -> i32 {
    let [base, size, mask, read, write] = [0, 4, 8, 12, 16].map(|k| w.r32(ring + k));
    let n = want.min((write.wrapping_sub(read) & mask) as i32);
    if n > 0 {
        for k in 0..n as u32 { let p = read + k; let v = w.r8(base + if p >= size { p - size } else { p }); w.w8(to + k, v); }
        let end = read + n as u32;
        w.w32(ring + 12, (if size < end { end - size } else { end }) & mask);
    }
    n
}
/// Next message from the main queue: its number, and any contents. (0x8002650c)
pub fn next_message(w: &mut impl Host, kind: u32, body: u32) -> bool {
    let (q, buf) = (w.r32(0x8007_e5a4), w.r32(0x8007_e778));
    if w.r32(q + 12) == w.r32(q + 16) { return false; }
    ring_read(w, q, buf, 4);
    let n = w.i32(buf);
    ring_read(w, q, buf + 4, n - 4);
    let v = w.r32(buf + 4);
    w.w32(kind, v);
    let n = w.i32(buf);
    if n < 9 { for k in 0..4 { w.w8(body + k, 0); } } else { for k in 0..(n - 8) as u32 { let v = w.r8(buf + 8 + k); w.w8(body + k, v); } }
    true
}
