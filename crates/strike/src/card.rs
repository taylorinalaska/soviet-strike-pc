//! Where saved games are kept. The original drove a memory card, block by block, in the background. Here the same
//! file is one file on the PC, read and written at once. The load and save pages ask as before and see a card that is
//! always there and formatted.
use crate::host::Host;

/// The name on the PC. Its content is what the card's file held (docs/FORMATS.md).
pub const GAMES: &str = "games.sav";
/// Points to the memory the pages set aside; 0 while closed.
const CARD: u32 = 0x8007_5e40;
const SIZE: u32 = 0x11b8;
/// In that memory: the state the pages ask for, and whether the last work failed.
const STATE: u32 = 0x900;
const FAILED: u32 = 0x9a4;
const READY: i32 = 0;
const NO_CARD: i32 = -3;
const READING: i32 = -4;
const WRITING: i32 = -5;

fn set(w: &mut impl Host, o: u32, v: i32) { let p = w.r32(CARD); w.set(p + o, v); }
/// (0x800a3138 in the menus)
pub fn size(_: &mut impl Host) -> u32 { SIZE }
/// (0x800a3140 in the menus)
pub fn open(w: &mut impl Host, _socket: u32, memory: u32) -> u32 {
    if w.r32(CARD) != 0 { return 0; }
    w.w32(CARD, memory);
    for k in (0..SIZE).step_by(4) { w.w32(memory + k, 0); }
    memory
}
/// (0x800a3128 in the menus)
pub fn close(w: &mut impl Host) { w.w32(CARD, 0); }
/// (0x800a31f8 in the menus)
pub fn start(w: &mut impl Host) { set(w, STATE, READY); set(w, FAILED, 0); }
/// (0x800a32b4 in the menus)
pub fn stop(_: &mut impl Host) {}
/// The state; work is over once it has been seen. (0x800a32dc in the menus)
pub fn state(w: &mut impl Host) -> i32 {
    let p = w.r32(CARD);
    let v = w.i32(p + STATE);
    set(w, STATE, READY);
    v
}
/// There is nothing to format. (0x800a3644 in the menus)
pub fn format(_: &mut impl Host) -> u32 { 0 }
/// (0x800a3760 in the menus)
pub fn find(w: &mut impl Host, _name: u32) -> u32 { w.load_save(GAMES).is_some() as u32 }
/// (0x800a3938 in the menus)
pub fn has_room(_: &mut impl Host, _bytes: u32) -> u32 { 1 }
/// (0x800a380c in the menus)
pub fn read(w: &mut impl Host, _name: u32, to: u32, bytes: u32) -> u32 {
    let Some(f) = w.load_save(GAMES) else { set(w, FAILED, 1); return 0 };
    // What a cut-off file lacks is empty; its check sums then tell.
    for k in 0..bytes { w.w8(to + k, f.get(k as usize).copied().unwrap_or(0)); }
    set(w, FAILED, 0);
    set(w, STATE, READING);
    bytes.div_ceil(128)
}
/// (0x800a3d2c in the menus)
pub fn write(w: &mut impl Host, _name: u32, from: u32, bytes: u32, _icon: u32) -> u32 {
    let f: Vec<u8> = (0..bytes).map(|k| w.r8(from + k)).collect();
    let good = w.store_save(GAMES, &f);
    set(w, FAILED, !good as i32);
    set(w, STATE, if good { WRITING } else { NO_CARD });
    if good { 0x2000 } else { 0 }
}
/// (0x800a1d8c in the menus)
pub fn busy(_: &mut impl Host) -> u32 { 0 }
/// (0x800a1e00 in the menus)
pub fn failed(w: &mut impl Host) -> u32 { let p = w.r32(CARD); w.r32(p + FAILED) }
