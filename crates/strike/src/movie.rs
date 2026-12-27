//! Films. A film file is a row of 2048-byte sectors: a mark, the sector's number, and 0x7f8 bytes of data. The data
//! is a row of chunks: type and size (high byte first), then pictures ("MDEC") or sound ("ad20" and the like).
//! The original also had pictures of another type, "MDC2", in its player; no film on the disc has them.
use crate::{create, decoder, files, game, host::Host, sound, strings, texture};

const GET: u32 = 0x8001_f210;
const FREE: u32 = 0x8001_f334;
const VSYNC: u32 = 0x8005_c430;
const DRAW_SYNC: u32 = 0x8005_d5ec;
const LOAD_IMAGE: u32 = 0x8005_d814;
const STORE_IMAGE: u32 = 0x8005_d878;
const MOVE_IMAGE: u32 = 0x8005_d8dc;
const CLEAR_IMAGE: u32 = 0x8005_d780;
const SHOW_SCREEN: u32 = 0x8005_dcc0;
const USE_CANVAS: u32 = 0x8005_dbc4;
const LIGHTS: u32 = 0x8005_d550;
const DECODER_RESET: u32 = 0x8007_267c;
const DECODE: u32 = 0x8007_27ac;
const TAKE: u32 = 0x8007_2828;
const CODES_SYNC: u32 = 0x8007_2848;
const PIXELS_SYNC: u32 = 0x8007_2868;
const ON_CODES: u32 = 0x8007_2888;
const ON_PIXELS: u32 = 0x8007_28ac;
const HOLD: u32 = 0x8005_c260;
const RELEASE: u32 = 0x8005_c280;
const ON_FRAME: u32 = 0x8005_c6b4;
const SOUND: u32 = 0x8002_4dcc;

/// The picture part: two rectangles, the current one (+0x10), a column on its way (+0x1c), pixels (+0x24), two buffers
/// for codes (+0x28), the current one (+0x30), two canvases (+0x34) and screens (+0xec), the screen shown (+0x114),
/// pictures so far (+0x118), whether one is ready (+0x11c), old callbacks (+0x120), whether columns are sent
/// by interrupt (+0x128).
const PICTURE: u32 = 0x8007_e1a4;
const PICTURE_SIZE: u32 = 0x130;
/// Decoder mode, and halfwords per 8 pixels over 4: 3 for 24-bit pixels, 2 for 15-bit ones.
const MODE: u32 = 0x8007_e1a8;
const HALFWORDS: u32 = 0x8007_e1ac;

/// Send the next column of the picture, and ask for the one after. The decoder calls this. (0x80051d50)
pub fn column_ready(w: &mut impl Host) {
    let p = w.r32(PICTURE);
    let pixels = w.r32(p + 0x24);
    w.call(LOAD_IMAGE, &[p + 0x1c, pixels]);
    let p = w.r32(PICTURE);
    let x = w.r16(p + 0x1c).wrapping_add((w.r32(HALFWORDS) * 8) as u16);
    w.w16(p + 0x1c, x);
    let r = p + w.r32(p + 0x10) * 8;
    if (x as i16 as i32) < w.i16(r) + w.i16(r + 4) {
        let (pixels, n) = (w.r32(p + 0x24), w.i16(p + 0x20) * w.i16(p + 0x22) / 2);
        w.call(TAKE, &[pixels, n as u32]);
        return;
    }
    w.w32(p + 0x11c, 1);
    let k = (w.r32(p + 0x10) == 0) as u32;
    w.w32(p + 0x10, k);
    for j in [0, 2] { let v = w.r16(p + k * 8 + j); w.w16(p + 0x1c + j, v); }
}
/// Width and height of a picture chunk.
fn size(w: &mut impl Host, chunk: u32) -> (u32, u32) { (w.r16(chunk + 8).swap_bytes() as u32, w.r16(chunk + 10).swap_bytes() as u32) }
fn unpack_next(w: &mut impl Host, chunk: u32) { let p = w.r32(PICTURE); let k = w.r32(p + 0x30); let to = w.r32(p + 0x28 + k * 4); texture::unpack(w, chunk + 16, to); }
fn decode_last(w: &mut impl Host) { let p = w.r32(PICTURE); let k = 1 - w.r32(p + 0x30); let (codes, mode) = (w.r32(p + 0x28 + k * 4), w.r32(MODE)); w.call(DECODE, &[codes, mode]); }
fn count_picture(w: &mut impl Host) {
    w.call(DECODER_RESET, &[1]);
    let p = w.r32(PICTURE);
    w.add(p + 0x118, 1);
    let k = w.r32(p + 0x30);
    w.w32(p + 0x30, 1u32.wrapping_sub(k));
    w.call(DRAW_SYNC, &[0]);
}
/// Unpack a picture while the one before is decoded, then send that one. (0x80051e54)
pub fn picture(w: &mut impl Host, chunk: u32, x: u32, y: u32) {
    let (wide, high) = size(w, chunk);
    let (p, n) = (w.r32(PICTURE), w.r32(HALFWORDS));
    let y = if w.r32(p + 0x114) == 0 { y } else { y + 0x100 };
    let mut left = (x.wrapping_mul(n) >> 1) as u16;
    if w.r32(p + 0x118) == 0 { unpack_next(w, chunk); let p = w.r32(PICTURE); w.w32(p + 0x11c, 0); }
    else {
        let mut pixels = w.r32(p + 0x24);
        decode_last(w);
        w.call(TAKE, &[pixels, (high * n * 8 >> 1) * (wide >> 4)]);
        unpack_next(w, chunk);
        w.call(PIXELS_SYNC, &[0]);
        let r = w.push(8);
        for (k, v) in [(2, y as u16), (4, (n << 3) as u16), (6, high as u16)] { w.w16(r + k, v); }
        for _ in 0..wide.div_ceil(16) {
            w.call(DRAW_SYNC, &[0]);
            w.w16(r, left);
            w.call(LOAD_IMAGE, &[r, pixels]);
            left = left.wrapping_add((n * 8) as u16);
            pixels += (n << 3) * high * 2;
        }
        w.pop(8);
        let p = w.r32(PICTURE);
        w.w32(p + 0x11c, 1);
    }
    count_picture(w);
}
/// The same, with columns sent as soon as they are decoded. (0x800521c8)
pub fn picture_in_columns(w: &mut impl Host, chunk: u32, x: u32, y: u32) {
    let (wide, high) = size(w, chunk);
    let (p, n) = (w.r32(PICTURE), w.r32(HALFWORDS));
    if w.r32(p + 0x118) == 0 {
        let (x, across, high) = ((x + 0x21c) as u16, (wide * n >> 1) as u16, high as u16);
        for (k, v) in [x, y as u16, across, high, x, (y + 0x100) as u16, across, high, 0, 0].into_iter().enumerate() { w.w16(p + k as u32 * 2, v); }
        for (k, v) in [x, y as u16, (n << 3) as u16, high].into_iter().enumerate() { w.w16(p + 0x1c + k as u32 * 2, v); }
        unpack_next(w, chunk);
        let p = w.r32(PICTURE);
        w.w32(p + 0x11c, 0);
    } else {
        w.w32(p + 0x11c, 0);
        decode_last(w);
        let p = w.r32(PICTURE);
        let (pixels, n) = (w.r32(p + 0x24), w.i16(p + 0x20) * w.i16(p + 0x22) / 2);
        w.call(TAKE, &[pixels, n as u32]);
        unpack_next(w, chunk);
        w.call(PIXELS_SYNC, &[0]);
        while { let p = w.r32(PICTURE); w.r32(p + 0x11c) == 0 } { w.call(VSYNC, &[!0]); }
    }
    count_picture(w);
}
/// (0x800524b0)
pub fn next_picture(w: &mut impl Host, chunk: u32, x: u32, y: u32) {
    let p = w.r32(PICTURE);
    if w.r32(p + 0x128) == 0 { picture(w, chunk, x, y) } else { picture_in_columns(w, chunk, x, y) }
}
/// Show the finished screen and use the other. (0x800524f4)
pub fn swap(w: &mut impl Host) {
    let p = w.r32(PICTURE);
    if w.r32(p + 0x11c) == 0 { return; }
    w.call(VSYNC, &[0]);
    let p = w.r32(PICTURE);
    let k = w.r32(p + 0x114);
    w.call(SHOW_SCREEN, &[p + k * 0x14 + 0xec]);
    let p = w.r32(PICTURE);
    let k = 1u32.wrapping_sub(w.r32(p + 0x114));
    w.w32(p + 0x114, k);
    w.call(USE_CANVAS, &[p + k * 0x5c + 0x34]);
}
/// Copy the last picture to the first screen if it is not there. (0x80052588)
pub fn leave_on_first(w: &mut impl Host) {
    let p = w.r32(PICTURE);
    if w.r32(p + 0x114) == 1 { return; }
    let (from, to) = (w.r16(p + 0x102), w.i16(p + 0xee));
    w.call(DRAW_SYNC, &[0]);
    move_image(w, [0x21c, from, 0x1e0, 0xf0], 0x21c, to as u32);
    w.call(DRAW_SYNC, &[0]);
    w.call(VSYNC, &[0]);
    let p = w.r32(PICTURE);
    w.call(SHOW_SCREEN, &[p + 0xec]);
    w.call(VSYNC, &[0]);
}
fn move_image(w: &mut impl Host, r: [u16; 4], x: u32, y: u32) {
    let p = w.push(8);
    for k in 0..4 { w.w16(p + k * 2, r[k as usize]); }
    w.call(MOVE_IMAGE, &[p, x, y]);
    w.pop(8);
}
/// (0x80052610)
pub fn use_24_bits(w: &mut impl Host) { w.w32(MODE, 1); w.w32(HALFWORDS, 3); }
/// (0x80052628)
pub fn use_15_bits(w: &mut impl Host) { w.w32(MODE, 2); w.w32(HALFWORDS, 2); }
/// (0x8005263c)
pub fn picture_bytes(_: &mut impl Host) -> u32 { PICTURE_SIZE }
/// (0x80052644)
pub fn close_picture(w: &mut impl Host) {
    if w.r32(PICTURE) == 0 { return; }
    w.call(CODES_SYNC, &[0]);
    w.call(PIXELS_SYNC, &[0]);
    w.call(HOLD, &[]);
    let p = w.r32(PICTURE);
    for (f, k) in [(ON_PIXELS, 0x120), (ON_CODES, 0x124)] { let old = w.r32(p + k); w.call(f, &[old]); }
    w.w32(PICTURE, 0);
    w.w32(p + 0x120, 0);
    w.w32(p + 0x124, 0);
    w.call(RELEASE, &[]);
    w.call(DECODER_RESET, &[1]);
}
/// Set up the picture part: its record, two buffers for codes, one for pixels. (0x800526c0)
pub fn open_picture(w: &mut impl Host, p: u32, first: u32, second: u32, pixels: u32, kept: u32, columns: u32, clear: u32, show: u32) -> bool {
    if p == 0 || first == 0 || second == 0 || pixels == 0 { return false; }
    decoder::open_tables(w);
    for k in 0..PICTURE_SIZE { w.w8(p + k, 0); }
    w.w32(PICTURE, p);
    w.call(DRAW_SYNC, &[0]);
    w.call(CODES_SYNC, &[0]);
    w.call(PIXELS_SYNC, &[0]);
    if clear != 0 {
        w.call(VSYNC, &[0]);
        let r = w.push(16);
        for (k, v) in [0x300_0000, 0x200_0000, 0x21c, 0x1ff << 16 | 0x1e4].into_iter().enumerate() { w.w32(r + k as u32 * 4, v); }
        w.call(0x8005_daf0, &[r]);
        w.pop(16);
        w.call(DRAW_SYNC, &[0]);
    }
    for (y, k) in [(0, 0), (0x100, 1)] {
        w.call(0x8005_fefc, &[p + 0x34 + k * 0x5c, 0x21c, y, 0x140, 0xf0]);
        w.call(0x8005_ffbc, &[p + 0xec + k * 0x14, 0x21c, y, 0x140, 0xf0]);
    }
    let deep = (w.r32(MODE) == 1) as u8;
    for k in 0..2 { w.w8(p + 0xfd + k * 0x14, deep); w.w8(p + 0xfc + k * 0x14, 0); }
    w.w32(p + 0x114, 0);
    w.call(VSYNC, &[0]);
    if show != 0 {
        let k = 1 - w.r32(p + 0x114);
        w.call(USE_CANVAS, &[p + k * 0x5c + 0x34]);
        w.call(SHOW_SCREEN, &[p + k * 0x14 + 0xec]);
        w.call(LIGHTS, &[1]);
    }
    for (k, v) in [(0x28, first), (0x2c, second), (0x24, pixels), (0x12c, kept)] { w.w32(p + k, v); }
    w.call(HOLD, &[]);
    w.w32(p + 0x128, columns);
    for (f, v, k) in [(ON_PIXELS, if columns != 0 { 0x8005_1d50 } else { 0 }, 0x120), (ON_CODES, 0, 0x124)] { let old = w.call(f, &[v]); w.w32(p + k, old); }
    w.call(RELEASE, &[]);
    w.call(DECODER_RESET, &[0]);
    true
}

/// The sound part. Bytes per side taken (+0) and put in (+4) so far, whether it plays (+8), a ring of 0x3c00 bytes for
/// the left side (+0x10) and the right (+0x3c10), silence (+0x7810), old callbacks (+0x7b10), whether the clock runs
/// (+0x7b1c), the clock (+0x7b20: 0x400 per picture), frames (+0x7b24), what plays in each quarter of sound memory
/// (+0x7b28), bytes sent (+0x7b38), eighths played (+0x7b3c), quarters sent (+0x7b40), a transfer under way (+0x7b44:
/// left 1, right 2), whether from the ring (+0x7b48), the right side's data and count for it (+0x7b4c), places
/// in sound memory (+0x7b54), voices (+0x7b5c), their old echo (+0x7b64), format (+0x7b6c), closed (+0x7b70), pitch (+0x7b74).
const STREAM: u32 = 0x8007_e4a4;
const STREAM_SIZE: u32 = 0x7b78;
const RING: u32 = 0x3c00;
const RIGHT: u32 = 0x3c10;
const SILENCE: u32 = 0x7810;
/// A quarter of the ring in sound memory, and of a side's bytes sent at a time.
const PART: u32 = 0x300;
const SPU_ON_IRQ: u32 = 0x8006_d7ec;
const SPU_IRQ: u32 = 0x8006_d67c;
const SPU_ECHO: u32 = 0x8006_d4a8;
const SPU_KEY: u32 = 0x8006_d854;
const SPU_ON_SENT: u32 = 0x8006_e234;

/// The clock at a place in the sound. (0x80052998)
pub fn clock_at(w: &mut impl Host, bytes: u32) -> u32 {
    let s = w.r32(STREAM);
    let (by, of) = match (w.r32(s + 0x7b6c), w.r32(s + 0x7b74)) { (0, 0x800) => (0x14d0, 0x1117), (0, _) => (0x6d440, 0x8_2ba3), (1, _) => (0x40, 0x3f), _ => return 0 };
    (bytes as u64 * by / of) as u32
}
/// Send a part to the next quarter of sound memory; the block flags make the voice run around. (0x80052a34)
pub fn send(w: &mut impl Host, from: u32, bytes: u32, side: u32) {
    let s = w.r32(STREAM);
    for k in 0..PART / 16 { w.w8(from + k * 16 + 1, 2); }
    let n = w.r32(s + 0x7b40);
    if n & 3 == 0 { w.w8(from + 1, 6); } else if n & 3 == 3 { w.w8(from + 0x2f1, 3); }
    w.w32(s + 0x7b28 + (n & 3) * 4, bytes);
    let place = w.r32(s + 0x7b54 + side * 4);
    if side == 1 { w.w32(s + 0x7b40, n + 1); }
    w.call(0x8006_e104, &[0]);
    w.call(0x8006_e0b0, &[place + (n & 3) * PART]);
    w.call(0x8006_e050, &[from, PART]);
}
/// After the left side, send the right. The sound library calls this, now within `send` already. (0x80052b3c)
pub fn sent(w: &mut impl Host) {
    let s = w.r32(STREAM);
    match w.r32(s + 0x7b44) {
        1 => { let (from, n) = (w.r32(s + 0x7b4c), w.r32(s + 0x7b50)); w.w32(s + 0x7b44, 2); send(w, from, n, 1); }
        2 => { w.w32(s + 0x7b44, 0); if w.r32(s + 0x7b48) != 0 { w.add(s, PART as i32); w.w32(s + 0x7b48, 0); } }
        _ => {}
    }
}
fn waiting(w: &mut impl Host, bytes: u32, side: u32) -> u32 {
    let s = w.r32(STREAM);
    let (from, to) = (w.r32(s), w.r32(s + 4));
    if bytes < to.wrapping_sub(from) && w.r32(s + 0x7b70) == 0 { s + from % RING + side } else { 0 }
}
/// The next bytes for the left side, or 0 if there are not enough. (0x80052bc4)
pub fn left_waiting(w: &mut impl Host, bytes: u32) -> u32 { waiting(w, bytes, 0x10) }
/// (0x80052c38)
pub fn right_waiting(w: &mut impl Host, bytes: u32) -> u32 { waiting(w, bytes, RIGHT) }
/// Every eighth of sound memory played: send more, set the clock right. The sound unit calls this. (0x80052cac)
pub fn eighth_played(w: &mut impl Host) {
    w.call(SPU_IRQ, &[0]);
    w.call(SPU_ON_IRQ, &[0]);
    let s = w.r32(STREAM);
    if w.r32(s + 0x7b44) == 0 && w.i32(s + 0x7b40).wrapping_mul(2).wrapping_sub(w.i32(s + 0x7b3c)) < 6 {
        let left = left_waiting(w, PART);
        w.w32(s + 0x7b44, 1);
        if left == 0 {
            w.w32(s + 0x7b48, 0);
            w.w32(s + 0x7b4c, s + SILENCE);
            w.w32(s + 0x7b50, 0);
            send(w, s + SILENCE, 0, 0);
        } else {
            let (right, n) = (right_waiting(w, PART), w.r32(s + 0x7b38));
            w.w32(s + 0x7b48, 1);
            w.w32(s + 0x7b4c, right);
            w.w32(s + 0x7b50, n);
            send(w, left, n, 0);
            w.add(s + 0x7b38, PART as i32);
        }
    }
    let k = w.r32(s + 0x7b3c);
    if k & 1 == 0 {
        let n = w.r32(s + 0x7b28 + (k & 6) * 2);
        if n != 0 { let t = clock_at(w, n); w.w32(s + 0x7b20, t); }
    }
    let k = w.add(s + 0x7b3c, 1) as u32;
    let place = w.r32(s + 0x7b54);
    w.call(0x8006_d7ac, &[place + (k & 7) * PART / 2]);
    w.call(SPU_ON_IRQ, &[0x8005_2cac]);
    w.call(SPU_IRQ, &[1]);
}
/// Set up one of the two voices. (0x80052e4c)
pub fn set_voice(w: &mut impl Host, voice: u32, place: u32, pitch: u32) {
    let s = w.r32(STREAM);
    let c = w.push(0x28);
    w.w32(c, 3);
    w.w16(c + 4, 0x3fff);
    w.w16(c + 6, 0x3fff);
    w.call(0x8006_e294, &[c]);
    w.pop(0x28);
    let v = w.push(0x40);
    for (k, x) in [(0, voice), (4, 0xff93), (0x1c, place), (0x24, 1), (0x28, 1), (0x2c, 3)] { w.w32(v + k, x); }
    for (k, side) in [(8, 0x7b5c), (0xa, 0x7b60)] { let on = w.r32(s + side) == voice; w.w16(v + k, if on { 0x3fff } else { 0 }); }
    for (k, x) in [(0x14, pitch as u16), (0x30, 0), (0x32, 0), (0x34, 0), (0x36, 0), (0x38, 0xf)] { w.w16(v + k, x); }
    w.call(0x8006_d8cc, &[v]);
    w.pop(0x40);
}
/// Each frame. (0x80052f24)
pub fn tick(w: &mut impl Host) -> u32 {
    let s = w.r32(STREAM);
    if w.r32(s + 0x7b1c) == 0 { return 0; }
    w.add(s + 0x7b20, 0x100);
    w.add(s + 0x7b24, 1) as u32
}
/// Fill three quarters of sound memory and start the voices. (0x80052f68)
pub fn play(w: &mut impl Host) {
    let s = w.r32(STREAM);
    if w.r32(s + 8) == 0 {
        w.w32(s + 0x7b38, PART);
        for _ in 0..3 {
            let (mut left, mut right) = (left_waiting(w, PART), s + SILENCE);
            if left == 0 { left = right; } else { right = right_waiting(w, PART); }
            w.w32(s + 0x7b44, 1);
            w.w32(s + 0x7b48, 1);
            w.w32(s + 0x7b4c, right);
            w.w32(s + 0x7b50, 1);
            let n = w.r32(s + 0x7b38);
            send(w, left, n, 0);
            w.add(s + 0x7b38, PART as i32);
            while w.r32(s + 0x7b44) != 0 { w.call(VSYNC, &[!0]); }
        }
        w.w32(s + 0x7b44, 3);
        eighth_played(w);
        w.w32(s + 0x7b44, 0);
        w.w32(s + 8, 1);
    }
    let (left, right) = (w.r32(s + 0x7b5c), w.r32(s + 0x7b60));
    for (v, k) in [(left, 0x7b64), (right, 0x7b68)] { let old = w.call(SPU_ECHO, &[0, v]); w.w32(s + k, old); }
    w.call(SPU_KEY, &[1, left | right]);
}
/// (0x800530b8)
pub fn set_format(w: &mut impl Host, k: u32) { let s = w.r32(STREAM); w.w32(s + 0x7b6c, k); }
/// (0x800530cc)
pub fn run_clock(w: &mut impl Host) { let s = w.r32(STREAM); w.w32(s + 0x7b1c, 1); }
/// (0x800530e0)
pub fn hold_clock(w: &mut impl Host) { let s = w.r32(STREAM); w.w32(s + 0x7b1c, 0); }
/// (0x800530f4)
pub fn clock(w: &mut impl Host) -> u32 { let s = w.r32(STREAM); w.r32(s + 0x7b20) }
/// When a picture is due. (0x80053198)
pub fn due(w: &mut impl Host, k: u32) -> u32 {
    let s = w.r32(STREAM);
    if w.r32(s + 0x7b6c) == 1 { (k as u64 * 0x27_1000 / 0xbb5) as u32 } else { k << 10 }
}
/// Put a sound chunk into the ring, when there is room. Types "ad2x" hold a left and a right half. (0x80053344)
pub fn add_sound(w: &mut impl Host, chunk: u32) {
    let kind = w.r32(chunk).swap_bytes();
    let head = if kind >> 16 == 0x6164 { 16 } else { 12 };
    let mut n = w.r32(chunk + 4).swap_bytes().wrapping_sub(head);
    let left = chunk + head;
    let mut right = left;
    if kind & !0xff == 0x6164_3200 { n >>= 1; right += n; }
    let s = w.r32(STREAM);
    while w.r32(s).wrapping_sub(w.r32(s + 4).wrapping_sub(RING)) < n { w.call(VSYNC, &[!0]); }
    let at = w.r32(s + 4) % RING;
    let first = n.min(RING - at);
    for (from, side) in [(left, 0x10), (right, RIGHT)] {
        for k in 0..n { let v = w.r8(from + k); w.w8(s + side + if k < first { at + k } else { k - first }, v); }
    }
    w.add(s + 4, n as i32);
}
/// (0x80053714)
pub fn empty_sound(w: &mut impl Host) {
    w.call(HOLD, &[]);
    let s = w.r32(STREAM);
    for k in [0, 4, 0xc, 0x7b28, 0x7b2c, 0x7b30, 0x7b34, 0x7b20] { w.w32(s + k, 0); }
    w.w32(s + 0x7b38, 1);
    w.call(RELEASE, &[]);
}
/// (0x80053778)
pub fn silence_voices(w: &mut impl Host) {
    let s = w.r32(STREAM);
    let (left, right) = (w.r32(s + 0x7b5c), w.r32(s + 0x7b60));
    w.call(SPU_KEY, &[0, left | right]);
    for (v, k) in [(left, 0x7b64), (right, 0x7b68)] { let old = w.r32(s + k); w.call(SPU_ECHO, &[old, v]); }
}
/// (0x800537d8)
pub fn close_sound(w: &mut impl Host) {
    w.call(HOLD, &[]);
    silence_voices(w);
    w.call(SPU_IRQ, &[0]);
    let s = w.r32(STREAM);
    for (f, k) in [(SPU_ON_IRQ, 0x7b14), (SPU_ON_SENT, 0x7b18)] { let old = w.r32(s + k); w.call(f, &[old]); }
    w.w32(s + 0x7b1c, 0);
    let old = w.r32(s + 0x7b10);
    if old != 0 { w.call(ON_FRAME, &[old]); }
    w.w32(s + 0x7b20, 0);
    w.call(RELEASE, &[]);
    empty_sound(w);
}
/// (0x80053874)
pub fn sound_memory(_: &mut impl Host) -> u32 { PART * 4 }
/// (0x8005387c)
pub fn sound_bytes(_: &mut impl Host) -> u32 { STREAM_SIZE }
/// Set up the sound part: record, voice and place in sound memory of each side, pitch, whether to count frames. (0x80053884)
pub fn open_sound(w: &mut impl Host, s: u32, left: u32, left_at: u32, right: u32, right_at: u32, pitch: u32, count: u32) -> bool {
    if s == 0 || left_at == 0 || right_at == 0 || left == 0 || right == 0 { return false; }
    w.w32(STREAM, s);
    for k in 0..STREAM_SIZE { w.w8(s + k, 0); }
    for k in 0..PART / 16 { w.w8(s + SILENCE + k * 16 + 1, 2); }
    for (k, v) in [(0x7b38, 1), (0x7b54, left_at), (0x7b58, right_at), (0x7b5c, left), (0x7b60, right), (0x7b74, pitch)] { w.w32(s + k, v); }
    set_voice(w, left, left_at, pitch);
    set_voice(w, right, right_at, pitch);
    w.call(HOLD, &[]);
    let old = w.call(SPU_ON_IRQ, &[0]);
    w.w32(s + 0x7b14, old);
    let old = w.call(SPU_ON_SENT, &[0x8005_2b3c]);
    w.w32(s + 0x7b18, old);
    let old = if count != 0 { w.call(ON_FRAME, &[0x8005_2f24]) } else { 0 };
    w.w32(s + 0x7b10, old);
    w.call(RELEASE, &[]);
    true
}

/// A film file, read as one row of data without the sectors' heads.
struct Data { place: u32, size: u32, at: u32 }
impl Data {
    fn open(w: &mut impl Host, f: u32) -> Data { let (place, bytes) = files::place(w, f); Data { place, size: bytes / 2048 * 0x7f8, at: 0 } }
    /// Read ahead without going on; false at the end.
    fn look(&self, w: &mut impl Host, to: u32, n: u32) -> bool {
        if n == 0 || n > self.size - self.at.min(self.size) { return false; }
        let mut done = 0;
        while done < n {
            let at = self.at + done;
            let (sector, from) = (at / 0x7f8, at % 0x7f8);
            let part = (0x7f8 - from).min(n - done);
            w.read_file(self.place + sector * 2048 + 8 + from, to + done, part);
            done += part;
        }
        true
    }
}
/// Chunks this large or larger are not chunks.
const LARGEST: u32 = 0x4000;
/// Memory for codes and pixels, and where the parts start in it.
const WORK: u32 = 0x5_4400;

/// Play an open film to its end or until a button is pressed.
fn play_film(w: &mut impl Host, f: u32, pitch: u32, x: u32, y: u32, clear: u32, place: u32) {
    if place == 3 { w.call(0x8001_f194, &[]); }
    let mut taken = vec![];
    let mut get = |w: &mut _, n: u32| { let p = Host::call(w, GET, &[n, place]); if p != 0 { taken.push(p); } p };
    let work = get(w, WORK);
    let (picture, chunk, stream) = if work != 0 { (get(w, PICTURE_SIZE), get(w, LARGEST), get(w, STREAM_SIZE)) } else { (0, 0, 0) };
    if picture != 0 && chunk != 0 && stream != 0 {
        use_24_bits(w);
        if open_picture(w, picture, work, work + 0xe000, work + 0x1_c000, 0, 0, clear, 1) {
            let room = w.call(0x8004_ee58, &[]);
            if room != 0 && open_sound(w, stream, 0x40_0000, room, 0x80_0000, room + PART * 4, pitch, 1) {
                set_format(w, 0);
                let mut data = Data::open(w, f);
                let mut pictures = 0;
                while w.call(0x8001_f470, &[0]) & 0x4008_0000 == 0 && data.look(w, chunk, 8) {
                    let (kind, size) = (w.r32(chunk).swap_bytes(), w.r32(chunk + 4).swap_bytes());
                    if size >= LARGEST { data.at += 4; continue; }
                    if !data.look(w, chunk, size) { break; }
                    match &kind.to_be_bytes() {
                        b"MDEC" => {
                            if pictures == 1 { play(w); }
                            run_clock(w);
                            let due = due(w, pictures);
                            next_picture(w, chunk, x, y);
                            while clock(w) < due { w.call(VSYNC, &[0]); }
                            swap(w);
                            pictures += 1;
                        }
                        b"Ad10" | b"Ad11" | b"ad10" | b"ad11" | b"ad20" | b"ad21" => add_sound(w, chunk),
                        _ => {}
                    }
                    data.at += size;
                }
                leave_on_first(w);
                close_sound(w);
            }
            close_picture(w);
        }
    }
    for p in taken.into_iter().rev() { w.call(FREE, &[p]); }
}
const CANVAS_BYTES: u32 = 0x60;
const FRAME_NOTHING: u32 = 0x8005_43a0;
const OLD_ON_FRAME: u32 = 0x8007_e64c;
/// Set while a film runs in the middle of a mission.
const IN_MISSION: u32 = 0x8007_e1b4;
/// Play a film at a place on the screen, on black. (0x800540b4)
pub fn show(w: &mut impl Host, name: u32, x: u32, y: u32, set: i32, place: u32) {
    for _ in 0..2 { w.call(VSYNC, &[0]); }
    let canvas = w.push(CANVAS_BYTES);
    w.call(0x8005_dc88, &[canvas]);
    let f = files::open(w, name, set);
    if f >= 0 { play_film(w, f as u32, 0x800, x, y, 1, place); files::close(w, f as u32); }
    w.call(VSYNC, &[0]);
    w.call(LIGHTS, &[0]);
    if w.r32(IN_MISSION) == 0 { w.call(CLEAR_IMAGE, &[0x8007_df1c, 0, 0, 0]); }
    w.call(USE_CANVAS, &[canvas]);
    w.pop(CANVAS_BYTES);
}
/// Parts of video memory under a film: kept at (+0, +2), from (+4, +6), size (+8, +0xa).
const KEPT: u32 = 0x8007_8320;
fn kept(w: &mut impl Host, down: u32, back: bool) {
    for k in 0..4 {
        let r = KEPT + k * 12;
        let v: [u16; 6] = std::array::from_fn(|j| w.r16(r + j as u32 * 2));
        w.call(DRAW_SYNC, &[0]);
        if back { move_image(w, [v[0], v[1].wrapping_add(down as u16), v[4], v[5]], v[2] as u32, v[3] as u32); }
        else { move_image(w, [v[2], v[3], v[4], v[5]], v[0] as u32, (v[1] as u32).wrapping_add(down)); }
        w.call(DRAW_SYNC, &[0]);
    }
}
/// Move what lies under a film out of the way. (0x80054208)
pub fn keep(w: &mut impl Host, down: u32) { kept(w, down, false) }
/// (0x800542d4)
pub fn put_back(w: &mut impl Host, down: u32) { kept(w, down, true) }
/// (0x800543a0)
pub fn no_frame(_: &mut impl Host) {}
fn on_frame_off(w: &mut impl Host) { w.call(HOLD, &[]); let old = w.call(ON_FRAME, &[FRAME_NOTHING]); w.w32(OLD_ON_FRAME, old); w.call(RELEASE, &[]); }
fn on_frame_back(w: &mut impl Host) { w.call(HOLD, &[]); let old = w.r32(OLD_ON_FRAME); w.call(ON_FRAME, &[old]); w.call(RELEASE, &[]); }
/// Play a film over the pause screen, which stays around it. Films have 24-bit pixels, so the screen is
/// changed to those first. (0x800543a8)
pub fn show_over(w: &mut impl Host, name: u32, x: u32, y: u32) {
    w.call(SOUND, &[0x17, 8, 0x89, 9, 1, 0]);
    let f = files::open(w, name, 1);
    w.call(SOUND, &[0x18, 8, 0x89, 0]);
    if f < 0 { return; }
    for _ in 0..2 { w.call(VSYNC, &[0]); }
    let screen = w.push(CANVAS_BYTES + 0x38);
    let (new, rect, canvas) = (screen + 0x18, screen + 0x30, screen + 0x38);
    w.call(0x8005_e0e4, &[screen]);
    w.call(0x8005_dc88, &[canvas]);
    let (left, top) = (w.r16(screen), w.r16(screen + 2));
    if top == 0 { w.call(DRAW_SYNC, &[0]); move_image(w, [0, 0, 0x140, 0xf0], 0, 0xf0); w.call(DRAW_SYNC, &[0]); }
    on_frame_off(w);
    let row = w.call(GET, &[0x280, 3]);
    let deep = w.call(GET, &[0x3c0, 3]);
    let set = |w: &mut _, v: [u16; 4]| for k in 0..4 { Host::w16(w, rect + k * 2, v[k as usize]); };
    for y in 0..0xf0 {
        set(w, [left, top.wrapping_add(y), 0x140, 1]);
        w.call(DRAW_SYNC, &[0]);
        w.call(STORE_IMAGE, &[rect, row]);
        w.call(DRAW_SYNC, &[0]);
        for k in 0..0x140 {
            let c = w.u16(row + k * 2);
            for j in 0..3 { let v = c >> (j * 5) & 31; w.w8(deep + k * 3 + j, (v << 3 | v >> 2) as u8); }
        }
        set(w, [0x21c, y, 0x1e0, 1]);
        w.call(LOAD_IMAGE, &[rect, deep]);
    }
    w.call(DRAW_SYNC, &[0]);
    w.call(FREE, &[deep]);
    w.call(FREE, &[row]);
    w.call(0x8005_ffbc, &[new, 0x21c, 0, 0x140, 0xf0]);
    w.w8(new + 0x11, 1);
    w.w8(new + 0x10, 0);
    w.call(VSYNC, &[0]);
    w.call(SHOW_SCREEN, &[new]);
    keep(w, 0);
    w.call(DRAW_SYNC, &[0]);
    move_image(w, [0x21c, 0, 0x1e0, 0xf0], 0x21c, 0x100);
    w.call(DRAW_SYNC, &[0]);
    play_film(w, f as u32, 0x800, x.wrapping_add(0x168), y, 0, 3);
    files::close(w, f as u32);
    put_back(w, 0);
    w.call(DRAW_SYNC, &[0]);
    move_image(w, [0, 0xf0, 0x140, 0xf0], 0, 0);
    w.call(DRAW_SYNC, &[0]);
    w.call(VSYNC, &[0]);
    w.call(SHOW_SCREEN, &[screen]);
    w.call(USE_CANVAS, &[canvas]);
    on_frame_back(w);
    w.pop(CANVAS_BYTES + 0x38);
}
/// A film that belongs to the story, in the middle of a mission. (0x8005472c)
pub fn show_story(w: &mut impl Host) {
    const FILM: u32 = 0x8007_e098;
    let player = |w: &mut _, on: u32| { let p = Host::r32(w, 0x8007_e170); let f = Host::r32(w, p + 12); let f = Host::r32(w, f + 0x74); Host::call(w, f, &[p, 0x48, on, 0]); };
    let all = w.push(0x18);
    let name = all + 8;
    for k in [0, 4] { let v = w.r32(0x8007_e1b8 + k); w.w32(all + k, v); }
    w.call(VSYNC, &[0]);
    w.call(SOUND, &[0x11, 0]);
    w.call(SOUND, &[0xe, 0]);
    create::call_method_of_all(w, 8, 0, 0);
    player(w, 0);
    sound::stop_all(w);
    game::hold_map(w, 0);
    game::stop_clock(w, 1);
    for _ in 0..3 { w.call(VSYNC, &[0]); }
    on_frame_off(w);
    w.call(LIGHTS, &[0]);
    w.call(CLEAR_IMAGE, &[all, 0, 0, 0]);
    let down = w.r32(0x8007_e750).wrapping_mul(0xf0) & 0xf0;
    keep(w, down);
    let k = w.i32(FILM);
    let values = w.push(8);
    if k != 10 { w.set(values, (k >> 1) + 1); w.w32(values + 4, if k & 1 != 0 { 0x42 } else { 0x41 }); }
    strings::format(w, name, if k == 10 { 0x8001_0d38 } else { 0x8001_0d44 }, values);
    w.pop(8);
    w.w32(IN_MISSION, 1);
    show(w, name, 0x168, 0xc, 1, 3);
    w.w32(IN_MISSION, 0);
    texture::release_area(w, 0, 0, 0x400, 0x200);
    put_back(w, down);
    w.call(CLEAR_IMAGE, &[all, 0, 0, 0]);
    for _ in 0..2 { w.call(VSYNC, &[0]); }
    on_frame_back(w);
    game::stop_clock(w, 0);
    game::release_map(w);
    player(w, 1);
    create::call_method_of_all(w, 4, 0, 0);
    w.call(SOUND, &[0x12, 0]);
    w.w32(0x8007_e094, 0);
    w.pop(0x18);
}
