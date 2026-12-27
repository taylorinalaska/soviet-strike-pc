//! The game's memory: a heap with a sorted list of free blocks, and one large scratch block that
//! is handed out from the bottom up and taken back in reverse.
//!
//! A free block holds the next free block and its own size; a used block holds its size, and its
//! address is 4 bytes further on.
use crate::host::Host;

/// First free block of each heap, 16 bytes apart; +8 end, +c start.
const FREE: u32 = 0x8008_8cf4;
/// The scratch block: its size, then the space handed out.
const SCRATCH: u32 = 0x8007_e648;
const SCRATCH_NEXT: u32 = 0x8007_e558;
const SCRATCH_END: u32 = 0x8007_e5d8;
const SCRATCH_MOST: u32 = 0x8007_e668;
const SCRATCH_LAST: u32 = 0x8007_e670;

/// (0x8001edd8)
pub fn set_up(w: &mut impl Host, start: u32, size: u32, heap: u32) {
    let h = FREE + heap * 16;
    w.w32(h + 12, start);
    w.w32(h + 8, start.wrapping_add(size & !7));
    w.w32(h, start);
    w.w32(start, 0);
    w.w32(start + 4, size & !7);
}
/// (0x8001f0f0)
pub fn set_up_main(w: &mut impl Host) { let (a, n) = (w.r32(0x8007_b35c), w.r32(0x8007_b360)); w.call(0x8001_edd8, &[a, n, 0]); }
/// (0x8001ee44)
pub fn free_total(w: &mut impl Host, heap: u32) -> u32 {
    let (mut p, mut n) = (w.r32(FREE + heap * 16), 0u32);
    while p != 0 { n = n.wrapping_add(w.r32(p + 4)).wrapping_sub(4); p = w.r32(p); }
    n
}
/// (0x8001ee80)
pub fn free_largest(w: &mut impl Host, heap: u32) -> u32 {
    let (mut p, mut n) = (w.r32(FREE + heap * 16), 0);
    while p != 0 { n = n.max(w.r32(p + 4)); p = w.r32(p); }
    n.wrapping_sub(4)
}
/// Take the first block that is large enough. (0x8001eecc)
pub fn take(w: &mut impl Host, bytes: u32, heap: u32) -> u32 {
    let n = bytes.wrapping_add(11) & !7;
    let mut link = FREE + heap * 16;
    let mut p = w.r32(link);
    while p != 0 {
        let (next, size) = (w.r32(p), w.r32(p + 4));
        if size >= n {
            if size == n { w.w32(link, next); } else {
                w.w32(link, p + n);
                w.w32(p + n, next);
                w.w32(p + n + 4, size - n);
            }
            w.w32(p, n);
            return p + 4;
        }
        link = p;
        p = next;
    }
    0
}
/// Take the end of the last block that is large enough. (0x8001ef64)
pub fn take_high(w: &mut impl Host, bytes: u32, heap: u32) -> u32 {
    let n = bytes.wrapping_add(11) & !7;
    let mut link = FREE + heap * 16;
    let mut p = w.r32(link);
    let mut found = None;
    while p != 0 {
        if n <= w.r32(p + 4) { found = Some((link, p)); }
        link = p;
        p = w.r32(p);
    }
    let Some((link, p)) = found else { return 0 };
    let size = w.r32(p + 4);
    let q = p + (size - n);
    if size == n { let next = w.r32(p); w.w32(link, next); } else { w.w32(p + 4, size - n); }
    w.w32(q, n);
    q + 4
}
/// Put a block back and join it with free neighbours. (0x8001f018)
pub fn give_back(w: &mut impl Host, block: u32) {
    if block == 0 { return; }
    let mut p = block - 4;
    let size = w.r32(p);
    w.add(0x8007_e560, size as i32);
    let (mut before, mut after) = (0, w.r32(FREE));
    while after != 0 && after < p { before = after; after = w.r32(after); }
    if before != 0 && before.wrapping_add(w.r32(before + 4)) == p {
        w.add(before + 4, size as i32);
        p = before;
    } else {
        w.w32(p + 4, size);
        w.w32(p, after);
        w.w32(if before == 0 { FREE } else { before }, p);
    }
    if after != 0 && p.wrapping_add(w.r32(p + 4)) == after {
        let (n, next) = (w.i32(after + 4), w.r32(after));
        w.add(p + 4, n);
        w.w32(p, next);
    }
}
/// (0x8001f120)
pub fn no_scratch(w: &mut impl Host) -> u32 { for a in [SCRATCH_NEXT, SCRATCH, SCRATCH_MOST, SCRATCH_END] { w.w32(a, 0); } 0 }
/// (0x8001f138)
pub fn take_scratch(w: &mut impl Host, bytes: u32) {
    let p = w.call(0x8001_f210, &[bytes.wrapping_add(4), 1]);
    w.w32(SCRATCH, p);
    w.w32(p, bytes);
    w.w32(SCRATCH_NEXT, p + 4);
    w.w32(SCRATCH_MOST, p + 4);
    w.w32(SCRATCH_END, (p + 4).wrapping_add(bytes.wrapping_add(3) & !3));
}
/// (0x8001f194)
pub fn empty_scratch(w: &mut impl Host) { let p = w.r32(SCRATCH); w.w32(SCRATCH_NEXT, p.wrapping_add(4)); }
/// (0x8001f1ac)
pub fn forget_most(w: &mut impl Host) { let p = w.r32(SCRATCH); w.w32(SCRATCH_MOST, p.wrapping_add(4)); }
/// (0x8001f1c4)
pub fn free_scratch(w: &mut impl Host) { let p = w.r32(SCRATCH); if p != 0 { w.call(0x8001_f334, &[p]); w.w32(SCRATCH, 0); } }
/// (0x8001f1f0)
pub fn end(w: &mut impl Host) { w.call(0x8001_f1c4, &[]); }
/// Get memory: 0 and 1 from the bottom of the heap, 4 from its top, 3 from the scratch block. (0x8001f210)
pub fn get(w: &mut impl Host, bytes: u32, place: u32) -> u32 {
    if bytes == 0 { return 0; }
    match place {
        0 | 1 => w.call(0x8001_eecc, &[bytes, 0]),
        2 => 0,
        4 => w.call(0x8001_ef64, &[bytes, 0]),
        3 => {
            if w.r32(0x8007_e5b0) != 0 && w.r32(0x8007_e540) != 0 { w.call(0x8001_fe8c, &[0x8001_0210]); return 0; }
            let p = w.r32(SCRATCH_NEXT);
            if bytes > w.r32(SCRATCH_END).wrapping_sub(p) { w.call(0x8007_1688, &[u32::MAX]); return p; }
            let next = p.wrapping_add(bytes.wrapping_add(3) & !3);
            if next > w.r32(SCRATCH_MOST) { w.w32(SCRATCH_MOST, next); }
            w.w32(SCRATCH_NEXT, next);
            w.w32(SCRATCH_LAST, p);
            p
        }
        _ => { w.call(0x8007_1688, &[u32::MAX]); 0 }
    }
}
/// (0x8001f334)
pub fn free(w: &mut impl Host, p: u32) -> u32 {
    if p == 0 { return u32::MAX; }
    let s = w.r32(SCRATCH);
    if s < p && p <= w.r32(SCRATCH_END) && s != 0 {
        if p == w.r32(SCRATCH_LAST) { w.w32(SCRATCH_LAST, 0); w.w32(SCRATCH_NEXT, p); }
    } else { w.call(0x8001_f018, &[p]); }
    0
}
