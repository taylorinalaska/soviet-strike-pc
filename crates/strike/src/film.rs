//! Films in the middle of a mission: the picture decoder, and the clips of the co-pilot after something happened.
use crate::{game, host::Host, list, player::{ME, SOUND}};

const GET: u32 = 0x8001_f210;
const FREE: u32 = 0x8001_f334;
const DECODER_STOP: u32 = 0x8003_979c;
/// Two buffers for codes, of the largest frame's size.
const CODES: u32 = 0x8007_e404;

/// Set up the picture decoder for strips of 64 x 64. (0x80044fc0)
pub fn start_decoder(w: &mut impl Host) { w.w32(0x8007_e40c, 0); w.call(0x8003_9740, &[0, 1]); w.call(0x8003_96c0, &[4, 0x40]); }
/// (0x80044ff4)
pub fn pause_decoder(w: &mut impl Host) { w.call(0x8003_97fc, &[]); }
/// (0x80045014)
pub fn restart_decoder(w: &mut impl Host) { start_decoder(w); }
/// (0x80045034)
pub fn open_decoder(w: &mut impl Host) {
    start_decoder(w);
    for k in 0..2 { let n = w.u16(0x8008_88f8) + 4; let p = w.call(GET, &[n, 1]); w.w32(CODES + k * 4, p); }
}
/// (0x80045088)
pub fn close_decoder(w: &mut impl Host) {
    for k in 0..2 { let p = w.r32(CODES + k * 4); w.call(FREE, &[p]); }
    w.call(DECODER_STOP, &[]);
    w.call(0x8007_28ac, &[0]);
    w.call(0x8007_2888, &[0]);
}
/// Memory for the disc reader. (0x80044268)
pub fn take(w: &mut impl Host, bytes: u32, place: u32) -> u32 { w.call(GET, &[bytes, place]) }
/// (0x80044288)
pub fn give_back(w: &mut impl Host, p: u32) { w.call(FREE, &[p]); }
/// Show clip `k` over the game. (0x8002cc34)
pub fn show(w: &mut impl Host, _: u32, _: u32, k: u32) -> u32 {
    game::hold_map(w, 2);
    restart_decoder(w);
    let out = w.push(8);
    w.call(0x8005_6904, &[k, out, out + 4]);
    w.bits(ME + 0x134, 0, 0xc000);
    w.call(SOUND, &[0x23, 0]);
    let (a, b) = (w.r32(out), w.r32(out + 4));
    w.pop(8);
    w.call(0x8005_67f4, &[b, a, 0x8007_e1cc]);
    0
}
/// Sometimes a clip after a crash, by how many attempts are left.
/// Each list has three ranges (first and last clip), then the clips. (0x80030a24)
pub fn after_crash(w: &mut impl Host) {
    if list::random(w) & 0xffff >= 0x7fff { return; }
    let settings = w.r32(0x8007_e6ec);
    let m = w.i8(settings + 1);
    let mask = w.r32(0x8007_54d8_u32.wrapping_add((m * 4) as u32));
    let left = w.u8(ME + 0x137) & 15 & mask;
    let k = 4u32.wrapping_sub(32 - left.leading_zeros());
    let clips = w.r32(0x8007_b344 + k * 4);
    let flags = w.r32(ME + 0x14);
    let range = if flags & 0x200 != 0 { w.w32(ME + 0x14, flags & !0x200); 0 } else if flags & 0x100 != 0 { 2 } else { 1 };
    let (first, last) = (w.u16(clips + range * 4), w.u16(clips + range * 4 + 2));
    let n = last.wrapping_sub(first).wrapping_add(1);
    if first == 0xffff || n == 0 { return; }
    let k = first + 6 + list::random(w) % n;
    let k = w.u16(clips + k * 2);
    w.call(0x8002_cc34, &[ME, 0x4c, k, 0]);
}
/// A clip's file and its number there, from 1. (0x80056904)
pub fn place_of_clip(w: &mut impl Host, k: i32, file: u32, number: u32) { w.set(number, (k & 31) + 1); w.set(file, k >> 5); }
