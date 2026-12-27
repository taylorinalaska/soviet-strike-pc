//! The picture decoder's bookkeeping, and unpacking of its codes for films and wide pictures.
use crate::host::Host;

const GET: u32 = 0x8001_f210;
const FREE: u32 = 0x8001_f334;
const VSYNC: u32 = 0x8005_c430;
const RESET: u32 = 0x8007_267c;
const DECODE: u32 = 0x8007_27ac;
const TAKE: u32 = 0x8007_2828;
const CODES_SYNC: u32 = 0x8007_2848;
const PIXELS_SYNC: u32 = 0x8007_2868;
const ON_CODES: u32 = 0x8007_2888;
const ON_PIXELS: u32 = 0x8007_28ac;
/// Tables of packed codes: by the first 13 bits, and by 17 bits of which the first eight are 0.
const SHORT: u32 = 0x8007_e174;
const LONG: u32 = 0x8007_e178;
/// Memory for them.
const MEMORY: [(u32, u32); 2] = [(0x8007_e714, 0x8000), (0x8007_e754, 0x800)];
const STATE: u32 = 0x8007_e354;
const CODES_BUSY: u32 = 0x8007_e358;
const PIXELS_BUSY: u32 = 0x8007_e35c;
const KIND: u32 = 0x8007_e360;
/// 1 for 24-bit pixels, and the bit for the mark on 15-bit ones.
const DEEP: u32 = 0x8007_e364;
const MARK: u32 = 0x8007_e368;
const OLD_CALLBACKS: [u32; 2] = [0x8007_e5f8, 0x8007_e548];
const BLOCKS: u32 = 0x8007_e5e4;
/// Codes to unpack before a pause, in halfwords, and whether a pause may only be after a whole square of 6 blocks.
const PAUSE: u32 = 0x8007_e17c;
const WHOLE: u32 = 0x8007_e5d0;
const WHOLE_SQUARES: u32 = 0x2000_0000;

/// (0x8003956c)
pub fn open_tables(w: &mut impl Host) {
    if w.r32(SHORT) != 0 && w.r32(LONG) != 0 { return; }
    for (at, n) in MEMORY { if w.r32(at) == 0 { let p = w.call(GET, &[n, 1]); w.w32(at, p); } }
    let (a, b) = (w.r32(MEMORY[0].0), w.r32(MEMORY[1].0));
    make_tables(w, a, b);
}
/// (0x800395ec)
pub fn close_tables(w: &mut impl Host) {
    for (at, _) in [MEMORY[1], MEMORY[0]] { let p = w.r32(at); if p != 0 { w.call(FREE, &[p]); } }
    for (at, _) in MEMORY { w.w32(at, 0); }
    forget_tables(w);
}
/// (0x8004b5c4)
pub fn forget_tables(w: &mut impl Host) { w.w32(SHORT, 0); w.w32(LONG, 0); }
/// Spread the lists of codes (length, meaning, and the bits, high ones first) over tables. (0x8004b46c)
pub fn make_tables(w: &mut impl Host, short: u32, long: u32) -> i32 {
    w.w32(SHORT, short);
    w.w32(LONG, long);
    if short == 0 || long == 0 { return -1; }
    for (to, list, count, bits, shift) in [(short, 0x8007_693cu32, 0x60, 13u32, 3), (long, 0x8007_6c3c, 0x80, 9, 7)] {
        for k in 0..count {
            let (n, code, first) = (w.u16(list + k * 8), w.r16(list + k * 8 + 2), w.u16(list + k * 8 + 6) >> shift);
            for j in 0..1u32 << (bits.wrapping_sub(n) & 31) {
                let p = to + ((first | j) & 0xffff) * 4;
                w.w16(p + 2, code);
                w.w16(p, n as u16);
            }
        }
    }
    0
}
fn idle(w: &mut impl Host) { w.call(CODES_SYNC, &[0]); w.call(PIXELS_SYNC, &[0]); }
/// Take over the decoder's interrupts. (0x8003963c)
pub fn start(w: &mut impl Host) {
    w.w32(CODES_BUSY, 0);
    w.w32(PIXELS_BUSY, 0);
    idle(w);
    for (f, ours, old) in [(ON_PIXELS, 0x8003_9d04u32, OLD_CALLBACKS[0]), (ON_CODES, 0x8003_9ca8, OLD_CALLBACKS[1])] { let v = w.call(f, &[ours]); w.w32(old, v); }
    w.w32(STATE, 1);
}
/// (0x8003977c)
pub fn restart(w: &mut impl Host) { start(w); }
/// (0x8003969c)
pub fn set_depth(w: &mut impl Host, deep: u32, mark: u32) { w.w32(DEEP, deep & 1); w.w32(0x8007_e36c, (deep & 1) + 2); w.w32(MARK, (mark & 1) << 1); }
/// Size of a picture: columns of 16 pixels, and height. (0x800396c0)
pub fn set_size(w: &mut impl Host, columns: u32, high: i32) {
    let (deep, bytes) = (w.r32(DEEP) != 0, w.r32(0x8007_e36c));
    let (columns, high) = (columns & 0xff, high as i16 as i32 as u32);
    let wide = if deep { 24 } else { 16 };
    let column = (wide * bytes).wrapping_mul(high);
    for (a, v) in [(0x8007_e394u32, high), (0x8007_e398, columns), (0x8007_e374, wide), (0x8007_e370, column), (0x8007_e378, wide * bytes),
        (0x8007_e37c, (column.wrapping_mul(columns) as i32 >> 2) as u32), (0x8007_e380, if deep { 0x300 } else { 0x200 })] { w.w32(a, v); }
}
/// (0x80039740)
pub fn open(w: &mut impl Host, deep: u32, mark: u32) { set_depth(w, deep & 0xff, mark & 0xff); start(w); open_tables(w); w.w32(STATE, 1); }
fn give_back(w: &mut impl Host) {
    for (f, old) in [(ON_PIXELS, OLD_CALLBACKS[0]), (ON_CODES, OLD_CALLBACKS[1])] { let v = w.r32(old); w.call(f, &[v]); }
    for a in OLD_CALLBACKS { w.w32(a, 0); }
}
/// (0x8003979c)
pub fn stop(w: &mut impl Host) { idle(w); if w.r32(STATE) != 5 { give_back(w); } w.w32(STATE, 4); }
/// Stop for now; `stop` will not give the interrupts back again. (0x800397fc)
pub fn pause(w: &mut impl Host) { idle(w); give_back(w); w.w32(STATE, 5); }

/// Wait while a flag is 1; 0 if it stays so.
fn wait_for(w: &mut impl Host, flag: u32, count: u32) -> u32 {
    w.w32(count, 0);
    while w.r32(flag) == 1 {
        if w.add(count, 1) > 0x10_0000 { return 0; }
        w.call(VSYNC, &[!0]);
    }
    1
}
/// Wait until the codes are taken. (0x80039c58)
pub fn wait_codes(w: &mut impl Host) -> u32 { wait_for(w, CODES_BUSY, 0x8007_e628) }
/// Wait until the pixels are done. (0x80039cb4)
pub fn wait_pixels(w: &mut impl Host) -> u32 { wait_for(w, PIXELS_BUSY, 0x8007_e6cc) }

/// (0x8004aed4)
pub fn pause_when(w: &mut impl Host, how: u32) { if how & 0xf000_0000 != 0 { w.w32(WHOLE, how & 0xf000_0000); } }
/// (0x8004aef0)
pub fn pause_after(w: &mut impl Host, n: u32) -> u32 { let old = w.r32(PAUSE); w.w32(PAUSE, if n == 0 { 0xff_ffff } else { n }); old }

/// Where the unpacking stopped: codes from +0 to +4, input +8, last average +0xc, bits +0x10, bits used +0x14,
/// scale +0x18, the first two halfwords +0x1c and +0x20, blocks of this square +0x24.
const AT: u32 = 0x8007_e454;
/// Unpack codes as `texture::unpack` does, but with a pause after a number of them. `from` is the packed picture,
/// or 1 to go on into a new buffer, or 0 to go on in the same. Gives the number of blocks if there is more,
/// 0 at the end, -1 if it cannot. (0x8004af14)
pub fn unpack_some(w: &mut impl Host, from: u32, to: u32) -> i32 {
    let (short, long) = (w.r32(SHORT), w.r32(LONG));
    if short == 0 || long == 0 { return -1; }
    w.w32(BLOCKS, 0);
    let (mut to, room) = (to, w.r32(PAUSE).wrapping_mul(2));
    let fresh = from >= 2;
    let (mut out, end, mut p);
    if fresh {
        w.w32(AT + 0x24, 0);
        for k in [0, 2] { let v = w.r16(from + k); w.w32(AT + 0x1c + k * 2, v as u32); w.w16(to + k, v); }
        let scale = w.u16(from + 4) << 10;
        w.w32(AT + 0x18, scale);
        end = to.wrapping_add(room);
        if !matches!(w.r16(from + 6), 1 | 2) { return -1; }
        let v = w.u16(from + 8) << 16 | w.u16(from + 10);
        w.w32(AT + 0x14, 10);
        w.w32(AT + 0xc, v >> 22);
        w.w32(AT + 0x10, v << 10);
        w.w16(to + 4, (scale | v >> 22) as u16);
        (out, p) = (to + 6, from + 12);
    } else {
        if from == 0 { to = w.r32(AT); out = w.r32(AT + 4); end = out.wrapping_add(room); }
        else {
            if to == 0 { to = w.r32(AT); }
            for k in [0, 2] { let v = w.r16(AT + 0x1c + k * 2); w.w16(to + k, v); }
            (out, end) = (to + 4, to.wrapping_add(room));
        }
        p = w.r32(AT + 8);
    }
    let scale = w.r32(AT + 0x18);
    let (mut bits, mut used, mut average) = (w.r32(AT + 0x10), w.r32(AT + 0x14), w.r32(AT + 0xc));
    let refill = |w: &mut _, bits: &mut u32, used: &mut u32, p: &mut u32| if *used & 16 != 0 { *used &= 15; *bits |= Host::u16(w, *p) << *used; *p += 2; };
    let mut go_on = !fresh;
    let left = loop {
        if go_on {
            bits <<= 10;
            used += 10;
            refill(w, &mut bits, &mut used, &mut p);
            w.w16(out, (scale | average & 0x3ff) as u16);
            out += 2;
            go_on = false;
        }
        let e = if bits >> 19 < 32 {
            let e = long + (bits >> 15) * 4;
            bits <<= 8;
            used += 8;
            refill(w, &mut bits, &mut used, &mut p);
            e
        } else { short + (bits >> 19) * 4 };
        let n = w.u16(e);
        bits <<= n & 31;
        used += n;
        refill(w, &mut bits, &mut used, &mut p);
        let code = w.r16(e + 2);
        if code == 0x7c1f {
            w.w16(out, (bits >> 16) as u16);
            bits = bits << 16 | w.u16(p) << (used & 31);
            p += 2;
            out += 2;
            continue;
        }
        w.w16(out, code);
        out += 2;
        if code != 0xfe00 { continue; }
        let blocks = w.add(BLOCKS, 1);
        average = bits >> 22;
        if average == 0x1ff { break 0; }
        let k = w.r32(AT + 0x24) + 1;
        w.w32(AT + 0x24, if k == 6 { 0 } else { k });
        if out >= end && (k == 6 || w.r32(WHOLE) != WHOLE_SQUARES) { break blocks; }
        go_on = true;
    };
    w.w32(AT + 0xc, average);
    w.w32(AT + 0x10, bits);
    w.w32(AT + 0x14, used);
    if left != 0 { w.w32(AT, to); w.w32(AT + 4, out); w.w32(AT + 8, p); }
    // The decoder takes the codes 32 words at a time.
    let mut size = out.wrapping_sub(4).wrapping_sub(to);
    if size & 0x7f != 0 && out & 2 != 0 { w.w16(out, 0xfe00); out += 2; size += 2; }
    while size & 0x7f != 0 { w.w32(out, 0xfe00_fe00); out += 4; size += 4; }
    w.w16(to, (size >> 2) as u16);
    left
}
/// Unpack, decode and send a picture to video memory, a piece at a time through two buffers for codes. (0x80039a5c)
pub fn show(w: &mut impl Host, from: u32, x: i32, y: i32, pixels: u32, first: u32, second: u32, size: u32) -> bool {
    let (x, y) = (x as i16 as i32, y as i16);
    w.w32(STATE, 2);
    w.w32(KIND, 2);
    let old = pause_after(w, size >> 2);
    pause_when(w, WHOLE_SQUARES);
    let mut codes = 0;
    let mut from = from;
    loop {
        codes = if codes == first { second } else { first };
        let more = unpack_some(w, from, codes);
        if w.call(0x8003_9c58, &[]) == 0 || w.call(0x8003_9cb4, &[]) == 0 { w.call(RESET, &[0]); }
        // The piece before may still be on its way to video memory. The original was too slow for that to matter.
        w.finish_uploads();
        if from != 1 {
            from = 1;
            let left = if w.r32(DEEP) != 0 { x + x / 2 } else { x };
            w.set(0x8007_e38c, left);
            let (wide, high) = (w.r16(0x8007_e374), w.r16(0x8007_e394));
            for (k, v) in [left as u16, y as u16, wide, high].into_iter().enumerate() { w.w16(0x8007_e39c + k as u32 * 2, v); }
            w.w32(0x8007_e388, pixels);
            w.set(0x8007_e390, y as i32);
        }
        w.w32(CODES_BUSY, 1);
        let squares = w.r32(BLOCKS) / 6;
        w.w32(0x8007_e384, squares);
        let mode = w.r32(DEEP).wrapping_add(w.r32(MARK));
        w.call(DECODE, &[codes, mode]);
        w.w32(PIXELS_BUSY, 1);
        let words = squares.wrapping_mul(w.r32(0x8007_e380)) >> 2;
        w.call(TAKE, &[pixels, words]);
        if more == 0 { break; }
    }
    pause_after(w, old);
    let r = w.call(CODES_SYNC, &[0]) != 0;
    while w.call(0x8003_9c58, &[]) == 0 {}
    while w.call(0x8003_9cb4, &[]) == 0 {}
    w.w32(STATE, 1);
    w.w32(KIND, 0);
    r
}
