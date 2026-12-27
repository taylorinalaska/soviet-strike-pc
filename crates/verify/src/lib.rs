//! Adapters: read a function's inputs from original memory, call the native version, write the result back.
use psx::{compare::Native, Machine};
use std::cell::OnceCell;
use strike::{clip, light::Light, math::{self, Tables}, terrain, text::{Font, GLYPH_SIZE}};

fn i(m: &mut Machine, a: u32) -> i32 { m.read32(a) as i32 }
thread_local! { static TABLES: OnceCell<Tables> = const { OnceCell::new() }; }
/// The tables never change after loading, so read them once.
fn tables<R>(m: &mut Machine, f: impl FnOnce(&Tables) -> R) -> R {
    TABLES.with(|t| f(t.get_or_init(|| {
        let p = m.read32(0x8007_df10);
        Tables { sine: (0..1025).map(|k| i(m, 0x8007_2d98 + k * 4)).collect(), length: (0..128 * 64 + 64).map(|k| m.read16(p + k * 2)).collect() }
    })))
}
fn a(m: &Machine, k: usize) -> i32 { m.r[4 + k] as i32 }
fn stack(m: &mut Machine, k: u32) -> u32 { let sp = m.r[29]; m.read32(sp + k * 4) }

fn sin_cos(m: &mut Machine) {
    let (v, s, c) = (m.r[4], m.r[5], m.r[6]);
    let r = tables(m, |t| t.sin_cos(v));
    m.write32(s, r.0 as u32); m.write32(c, r.1 as u32);
}
fn rotate(m: &mut Machine) {
    let (v, px, py) = (m.r[4], m.r[5], m.r[6]);
    let (x, y) = (i(m, px), i(m, py));
    let r = tables(m, |t| t.rotate(v, x, y));
    m.write32(px, r.0 as u32); m.write32(py, r.1 as u32);
}
fn line_side(m: &mut Machine) { let n = stack(m, 4); let q = [0, 1, 2, 3].map(|k| a(m, k)); m.r[2] = tables(m, |t| t.line_side(q[0], q[1], q[2], q[3], n)) as u32; }
fn length(m: &mut Machine) { let (x, y) = (a(m, 0), a(m, 1)); m.r[2] = tables(m, |t| t.length(x, y)) as u32; }
fn div_unsigned(m: &mut Machine) { m.r[2] = math::div_unsigned(m.r[4], m.r[5]); }
fn div(m: &mut Machine) { m.r[2] = math::div(a(m, 0), a(m, 1)) as u32; }
fn sqrt(m: &mut Machine) { m.r[2] = math::sqrt(m.r[4]); }
fn line_visible(m: &mut Machine) { m.r[2] = clip::line_visible((a(m, 0), a(m, 1)), (a(m, 2), a(m, 3)), clip::SCREEN) as u32; }

/// Data for one 32x32 block of map cells. (0x800436d8)
fn map_layer(m: &mut Machine, layer: u32, x: i32, z: i32) -> u32 {
    let slot = m.read8(0x8008_41a0u32.wrapping_add(((z >> 9) * 16 + (x >> 9)) as u32)) as i8;
    if slot < 0 { return 0; }
    let p = m.read32(0x8008_8910 + slot as u32 * 4);
    if m.read8(p) as u32 >> (layer + 1 & 31) & 1 == 0 { return 0; }
    p + m.read16(p + layer * 2 + 2) as u32 * 4
}
fn map_layer_h(m: &mut Machine) { m.r[2] = map_layer(m, m.r[4], a(m, 1), a(m, 2)); }
fn map_cell(m: &mut Machine, row: u32, col: u32) -> u8 {
    match map_layer(m, 3, (col as i32 >> 5) << 9, (row as i32 >> 5) << 9) { 0 => terrain::NO_DATA, p => m.read8(p + (row & 31) * 32 + (col & 31)) }
}
fn map_cell_h(m: &mut Machine) { m.r[2] = map_cell(m, m.r[4], m.r[5]) as u32; }
fn height(m: &mut Machine) {
    let (x, z) = (a(m, 0), a(m, 1));
    let (left, top, plain) = (i(m, 0x8009_c798), i(m, 0x800a_189c), i(m, 0x8009_c2f0) == 0);
    let v = terrain::height(x, z, |r, c| {
        // Cells near the camera come from a 64x64 working copy, whose top bit is a flag.
        let (ri, ci) = (r as i32, c as i32);
        let b = if ci >= left && ri >= top && ci < left + 64 && ri < top + 64 { m.read8(0x8009_c79c + (c & 63) * 5 + (r & 63) * 0x144) } else { map_cell(m, r, c) };
        if plain { b } else { b & 0x7f }
    });
    m.r[2] = v as u32;
}
fn shade(m: &mut Machine) {
    let (p, tone, flat) = (m.r[4], m.r[5], m.r[6] != 0);
    let n = [i(m, p), i(m, p + 4), i(m, p + 8)];
    let l = Light { dir: [i(m, 0x8007_e7f8), i(m, 0x8007_e7fc), i(m, 0x8007_e800)], flash: i(m, 0x8007_e268), glow: i(m, 0x8007_e26c), contrast: i(m, 0x8007_e270), mask: m.read32(0x8007_e264) };
    m.r[2] = m.read32(0x8007_e804u32.wrapping_add(l.shade(n, tone, flat).wrapping_mul(4))) & l.mask;
}
fn font(m: &mut Machine) -> (Font, u32) {
    let (p, n) = (m.read32(0x8008_8dd4), m.read32(0x8008_8dc4));
    let b: Vec<u8> = (0..n * GLYPH_SIZE as u32).map(|k| m.read8(p + k)).collect();
    (Font::parse(&b, n as usize), p)
}
fn find_glyph(m: &mut Machine) { let c = m.r[4]; let (f, p) = font(m); m.r[2] = f.find(c).map_or(0, |k| p + (k * GLYPH_SIZE) as u32); }
fn closer(m: &mut Machine) {
    let (cx, cz) = (i(m, 0x8007_e748), i(m, 0x8007_e74c));
    let (p, q) = (m.r[4], m.r[5]);
    let mut d = |p: u32| { let o = m.read32(p); let (x, z) = (i(m, o + 0x2c), i(m, o + 0x34)); math::rough_distance(x, z, cx, cz) };
    let (first, second) = (d(p), d(q));
    m.r[2] = (second <= first) as u32;
}

macro_rules! natives { ($($addr:literal $f:ident $ret:literal;)*) => { &[$(Native { addr: $addr, name: stringify!($f), f: $f, returns: $ret }),*] } }
/// In both programs.
pub const COMMON: &[Native] = natives! {
    0x80017fd4 sin_cos false;
    0x8001a814 rotate false;
    0x8001a290 line_side true;
    0x80018ce8 length true;
    0x8001832c div_unsigned true;
    0x80018384 div true;
    0x800182e0 sqrt true;
    0x800436d8 map_layer_h true;
    0x8001602c shade true;
    0x80051568 find_glyph true;
    0x8003a680 closer true;
};
/// Only while the gameplay overlay is loaded.
pub const GAME: &[Native] = natives! {
    0x80097f48 line_visible true;
    0x8009c1d8 map_cell_h true;
    0x8009accc height true;
};
