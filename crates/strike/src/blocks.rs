//! Map blocks: 5 x 5 of them around the player are kept in memory, read from disc as it moves.
//!
//! A block begins with flag bits (2: models, 4: their textures, 8: a sound bank) and the places
//! of those parts in words (+2, +4, +6). A slot is a block number (row in bits 8-15) and a state.
use crate::{host::Host, model};

/// Slots: number and state (1 loading, 2 ready, 3 empty).
const SLOTS: u32 = 0x8008_8df4;
const BLOCK: u32 = 0x8008_8910;
/// Block number and slot at each place of the 5 x 5 window.
const NUMBERS: u32 = 0x8008_fcb8;
const PLACES: u32 = 0x8008_8230;
/// Slot of every block of the map, 16 to a row, or -1.
const LOADED: u32 = 0x8008_41a0;
/// Block being read; -1 when done, -2 if it failed.
const READING: u32 = 0x8007_e12c;
const READ_SIZE: u32 = 0x8007_e3e8;
const READ_SLOT: u32 = 0x8007_e55c;
const READ_NUMBER: u32 = 0x8007_e698;
const FILE: u32 = 0x8007_e3e4;
/// Map size in blocks, and the size and place of each block in the file.
const ACROSS: u32 = 0x8009_106c;
const DOWN: u32 = 0x8009_1084;
const OFFSETS: u32 = 0x8009_1090;
const SIZES: u32 = 0x8009_1094;
const DONE: u32 = !0;
const FAILED: u32 = !1;

fn split(n: u32) -> (u32, u32) { (n >> 8 & 0xff, n & 0xff) }
fn window(n: u32) -> u32 { let (a, b) = split(n); (a % 5 * 5 + b % 5) * 4 }
fn map(n: u32) -> u32 { let (a, b) = split(n); LOADED + b * 16 + a }
fn part(w: &mut impl Host, block: u32, k: u32) -> u32 { block + w.u16(block + k * 2) * 4 }

/// Bring a block into a slot, waiting for it if asked. (0x800433a8)
pub fn load(w: &mut impl Host, slot: u32, number: u32, wait: u32) {
    let s = SLOTS + slot * 8;
    let (old, state) = (w.r32(s), w.r32(s + 4));
    if old == number || state == 1 { return; }
    let (a, b) = split(number);
    if a >= w.r32(ACROSS) || b >= w.r32(DOWN) { return; }
    if state != 3 {
        w.w32(NUMBERS + window(old), !0);
        w.w32(PLACES + window(old), !0);
        let k = w.i8(map(old));
        if k >= 0 {
            let block = w.r32(BLOCK + k as u32 * 4);
            w.w8(map(old), 0xff);
            if w.r8(block) & 8 != 0 { let p = part(w, block, 3); drop_sounds(w, p); }
        }
    }
    w.w32(NUMBERS + window(number), !0);
    w.w32(PLACES + window(number), !0);
    let at = (b * w.r32(ACROSS) + a) * 4;
    let (from, size) = { let (o, s) = (w.r32(OFFSETS), w.r32(SIZES)); (w.r32(o + at), w.r32(s + at)) };
    w.w32(READING, number);
    w.w32(READ_SIZE, size);
    let file = w.r32(FILE);
    w.call(0x8001_dd78, &[file, from, 0]);
    w.w32(READ_NUMBER, number);
    w.w32(READ_SLOT, slot);
    w.w32(s + 4, 1);
    loop {
        let (file, to, size) = (w.r32(FILE), w.r32(BLOCK + slot * 4), w.r32(READ_SIZE));
        if w.call(0x8001_e070, &[file, to, size, 0x8004_31a8]) as i32 >= 0 { break; }
    }
    if wait == 0 { return; }
    for _ in 0..0xe10 { if matches!(w.r32(READING), DONE | FAILED) { return; } w.call(0x8005_c430, &[0]); }
}
/// Called when a block has been read. (0x800431a8)
pub fn loaded(w: &mut impl Host, got: u32) {
    let slot = w.r32(READ_SLOT);
    let s = SLOTS + slot * 8;
    if got != w.r32(READ_SIZE) {
        w.w32(READING, FAILED);
        w.w32(s + 4, 3);
        w.w32(s, !0);
        return;
    }
    let n = w.r32(READ_NUMBER);
    w.w32(READING, DONE);
    w.w32(NUMBERS + window(n), n);
    w.w32(PLACES + window(n), slot);
    w.w32(s + 4, 2);
    w.w8(map(n), slot as u8);
    let block = w.r32(BLOCK + slot * 4);
    w.w32(s, n);
    let f = w.r8(block);
    if f & 2 != 0 {
        let models = part(w, block, 1);
        let mut textures = 0;
        if f & 4 != 0 { textures = part(w, block, 2); }
        set_textures(w, models, textures);
    }
    // The last nine blocks read.
    const COUNT: u32 = 0x8007_e6c8;
    let k = w.r32(COUNT);
    w.w32(0x8009_20c8 + k % 9 * 4, n);
    w.w32(COUNT, k.wrapping_add(1));
}
/// (0x80044db8)
pub fn set_textures(w: &mut impl Host, models: u32, textures: u32) {
    w.w32(models + 12, textures);
    for p in [models, textures] { if p != 0 { let v = w.r8(p + 9); w.w8(p + 9, v | 1); } }
}
/// (0x80044f94)
pub fn drop_sounds(w: &mut impl Host, p: u32) { let k = w.u16(p + 12); w.call(crate::player::SOUND, &[10, 3, k, 0]); }

/// Make a block's models ready the first time they are wanted. (0x80044c20)
pub fn prepare_models(w: &mut impl Host, p: u32) {
    let f = w.r8(p + 9);
    if f & 3 != 1 { return; }
    w.w8(p + 9, f | 2);
    let r = w.push(0x28);
    let mut from = p + w.u16(p + 18) * 4;
    for k in 0..w.u16(p + 10) {
        let to = p + w.u16(p + 22 + k * 4) * 4;
        let textures = w.r32(p + 12);
        prepare_model(w, r + 0x10, from, to.wrapping_sub(from), textures);
        from = to;
    }
    w.pop(0x28);
}
/// Turn the numbers in a model file into addresses. The file is in chunks: tag, size, number,
/// content. (0x800144cc)
pub fn prepare_model(w: &mut impl Host, out: u32, file: u32, size: u32, textures: u32) -> u32 {
    const HEADER: u32 = 0x8007_e20c;
    const COLOURS: u32 = 0x8007_e210;
    const FACES: u32 = 0x8007_e214;
    const NORMAL_LIST: u32 = 0x8007_e218;
    const BOUNDS: u32 = 0x8007_e21c;
    const SHAPES: u32 = 0x8007_e220;
    const MATERIALS: u32 = 0x8007_e224;
    const LEVELS: u32 = 0x8007_e228;
    const POINTS: u32 = 0x8007_e22c;
    const NORMALS: u32 = 0x8007_e230;
    const EDGES: u32 = 0x8007_e234;
    const CELLS: u32 = 0x8007_e238;
    model::scratch_reset(w);
    for (p, n) in [(LEVELS, 0x24), (POINTS, 8), (NORMALS, 8), (EDGES, 8), (CELLS, 400)] { let v = model::scratch(w, n); w.w32(p, v); }
    for p in [BOUNDS, SHAPES, NORMAL_LIST, MATERIALS] { w.w32(p, 0); }
    let mut at = 0;
    while at < size {
        let p = file + at;
        let (tag, long, k) = (w.r32(p), w.r32(p + 4), w.r32(p + 8));
        let single = match &tag.to_be_bytes() {
            b"3DQL" => COLOURS,
            b"3DHS" => SHAPES,
            b"3DBB" => BOUNDS,
            b"3DGI" => HEADER,
            b"3DTL" => FACES,
            b"3DRa" => NORMAL_LIST,
            b"PXPA" => MATERIALS,
            _ => 0,
        };
        if single != 0 { w.w32(single, p + 12); }
        let numbered = match &tag.to_be_bytes() { b"3DNL" => NORMALS, b"3DOR" => LEVELS, b"3DRL" => EDGES, b"PXCL" => CELLS, b"3DVL" => POINTS, _ => 0 };
        if numbered != 0 { let t = w.r32(numbered); w.w32(t.wrapping_add(k * 4), p + 12); }
        at = at.wrapping_add(long);
    }
    let m = w.r32(HEADER);
    w.w32(out, m);
    if textures == 0 { w.w32(m - 4, 0); } else {
        // Textures that move: count, then three words each.
        w.w32(m - 4, m + 0x48);
        for k in 0..w.i32(m + 0x48).max(0) as u32 {
            let e = m + 0x4c + k * 12;
            w.w32(e, 0xff_ffff);
            let v = w.r32(e + 8);
            let v = placed(w, textures, v);
            w.w32(e + 8, v);
        }
    }
    if w.r32(m) & 0x2000_0000 != 0 { let t = w.r32(LEVELS); for k in 1..9 { let v = w.r32(m + k * 4); let v = w.r32(t.wrapping_add(v * 4)); w.w32(m + k * 4, v); } }
    for (to, from) in [(0x34, FACES), (0x24, NORMAL_LIST), (0x40, BOUNDS), (0x3c, SHAPES), (0x30, COLOURS)] { let v = w.r32(from); w.w32(m + to, v); }
    for (to, from) in [(0x2c, NORMALS), (0x28, POINTS), (0x38, EDGES)] { let t = w.r32(from); let v = w.r32(t + 4); w.w32(m + to, v); }
    let faces = w.r32(m + 0x34);
    for k in 0..w.r32(faces) { prepare_face(w, faces + 4 + k * 16, textures); }
    0
}
/// Address of a numbered picture in a block's textures.
fn placed(w: &mut impl Host, textures: u32, k: u32) -> u32 { textures + w.u16(textures.wrapping_add(k * 2) + 12) * 4 }
/// (0x80014b44)
pub fn prepare_face(w: &mut impl Host, f: u32, textures: u32) -> u32 {
    let v = w.r32(f);
    let class = w.r8(0x8001_00b8 + (v >> 6 & 0x3c)) as u32 & 15;
    let v = v & !0xf00 | class << 8;
    w.w32(f, v);
    if !matches!(v as u8, 4 | 8) { return 0; }
    let cell = { let (t, k) = (w.r32(0x8007_e238), w.r32(f + 8)); w.r32(t.wrapping_add(k * 4)) };
    if cell != 0 && w.r8(cell + 6) == 0 { let k = w.r32(cell); let v = placed(w, textures, k); w.w8(cell + 6, 1); w.w32(cell, v); }
    let m = w.r32(0x8007_e224).wrapping_add(w.r32(f + 12) * 24) + 4;
    let flags = w.r8(m + 14);
    if flags & 1 == 0 {
        let k = w.r32(m + 16);
        let v = placed(w, textures, k);
        w.w32(m + 20, cell);
        w.w8(m + 14, flags | 1);
        w.w32(m + 16, v);
    }
    w.w32(f + 4, m);
    0
}
/// Third layer of a block by its number, 16 to a row. (0x80044f38)
pub fn layer_two(w: &mut impl Host, n: i32) -> u32 { match crate::land::map_layer(w, 2, n % 16 * 0x200, n / 16 << 9) { 0 => 0, p => p + 12 } }
/// (0x800444b4)
pub fn set_reader(w: &mut impl Host, v: u32) { w.w32(0x8007_e54c, v); }
