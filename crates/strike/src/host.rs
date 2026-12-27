//! What ported code needs from its surroundings while part of the game is still original:
//! the game's memory, calls to functions not ported yet, and the fixed-point transform unit.
//!
//! Functions that use `Host` keep the game's own data layout so each can replace the original
//! on its own. Once a whole module is native its data moves into ordinary Rust types.
use crate::math::Tables;
use std::rc::Rc;

pub type V3 = [i32; 3];

pub trait Host {
    fn r8(&mut self, a: u32) -> u8;
    fn r16(&mut self, a: u32) -> u16;
    fn r32(&mut self, a: u32) -> u32;
    fn w8(&mut self, a: u32, v: u8);
    fn w16(&mut self, a: u32, v: u16);
    fn w32(&mut self, a: u32, v: u32);
    /// Call a function by its original address, native or not.
    fn call(&mut self, f: u32, args: &[u32]) -> u32;
    /// Reserve bytes of the game's stack for data that called code must see, and release them.
    fn push(&mut self, bytes: u32) -> u32;
    fn pop(&mut self, bytes: u32);
    /// Transform unit: control and data registers, and commands.
    fn gte_ctl(&mut self, i: usize, v: u32);
    fn gte_put(&mut self, i: usize, v: u32);
    fn gte_get(&mut self, i: usize) -> u32;
    fn gte_run(&mut self, op: u32);
    fn tables(&mut self) -> Rc<Tables>;
    /// Where a file is ("FOLDER\\NAME.EXT", in capitals) and its size, and bytes from such a place to memory.
    fn find_file(&mut self, path: &str) -> Option<(u32, u32)>;
    fn read_file(&mut self, at: u32, to: u32, bytes: u32);
    /// A sector with all its parts, counted from a file's place.
    fn raw_sector(&mut self, at: u32, n: u32) -> [u8; 2352];
    /// Play decoded sound over the rest, instead of what played before; whether some is left; and stop.
    fn play_samples(&mut self, s: Vec<[i16; 2]>);
    fn samples_left(&mut self) -> bool;
    fn stop_samples(&mut self);
    /// Wait until pictures sent to video memory have arrived. Only native code is fast enough to need it.
    fn finish_uploads(&mut self);
    /// Pixels decoded and not fetched yet.
    fn decoded(&mut self) -> &mut std::collections::VecDeque<u8>;
    /// Call a function that the console's hardware used to call.
    fn interrupt(&mut self, f: u32);
    /// The graphics chip: drawing commands, a control command, and a word of its answer.
    fn screen_send(&mut self, words: &[u32]);
    fn screen_control(&mut self, word: u32);
    fn screen_take(&mut self) -> u32;
    /// The sound chip: its registers, counted in halves, and bytes to and from the place in its memory that register 0xd3 gives.
    fn sound_read(&mut self, reg: u32) -> u16;
    fn sound_write(&mut self, reg: u32, v: u16);
    fn sound_send(&mut self, data: &[u8]);
    fn sound_take(&mut self, bytes: u32) -> Vec<u8>;
    /// For a finer picture than the original's: the unrounded place (x, y, depth) of the transform unit's register 12 to 14; remember
    /// one for the packed corner at an address; and find it again. Hosts with the original picture need none of it.
    fn exact(&mut self, _reg: usize) -> [f32; 3] { [0.0; 3] }
    fn note(&mut self, _at: u32, _place: [f32; 3]) {}
    fn noted(&mut self, _at: u32) -> [f32; 3] { [0.0; 3] }
    /// Draw a shape of `n` words whose first is at `at`.
    fn screen_shape(&mut self, at: u32, n: u32) { let words: Vec<u32> = (0..n).map(|k| self.r32(at + k * 4)).collect(); self.screen_send(&words); }
    /// Extra picture on each side, in the original's pixels.
    fn margin(&mut self) -> i32 { 0 }
    /// What is drawn from now on belongs to the left (-1) or right (1) edge of a wide picture, or to the middle (0).
    fn side(&mut self, _side: i8) {}
    /// A flat shape is being made at this address.
    fn placed(&mut self, _at: u32) {}
    /// What the player calls a button of the console (its bit), if this is not one.
    fn key_name(&mut self, _button: u16) -> Option<String> { None }
    /// Keep a text (up to 127 letters) in memory outside the original's, by number below 512, and give its address.
    fn keep_text(&mut self, _k: u32, _text: &str) -> u32 { unreachable!("only hosts with key names keep texts") }
    /// What the player does with mouse and keyboard in flight. None: the original's controls.
    fn pilot(&mut self) -> Option<&mut crate::pilot::Pilot> { None }
    /// Are the controls those of `pilot`? (Asking for the pilot also tells the host that a flight is going on.)
    fn modern(&mut self) -> bool { false }
    /// The next thing done with the mouse in a menu.
    fn pointer(&mut self) -> Option<crate::pilot::Pointer> { None }
    /// A letter typed, or 8 for the backspace key.
    fn typed(&mut self) -> Option<u8> { None }
    /// For the list of controls: name and key of control `k`.
    fn action(&mut self, _k: usize) -> Option<(String, String)> { None }
    /// The next random number, 0 to 32767.
    fn random(&mut self) -> u32;
    /// Read a file of saved games; write one, and whether that worked.
    fn load_save(&mut self, name: &str) -> Option<Vec<u8>>;
    fn store_save(&mut self, name: &str, bytes: &[u8]) -> bool;

    fn u8(&mut self, a: u32) -> u32 { self.r8(a) as u32 }
    fn u16(&mut self, a: u32) -> u32 { self.r16(a) as u32 }
    fn i8(&mut self, a: u32) -> i32 { self.r8(a) as i8 as i32 }
    fn i16(&mut self, a: u32) -> i32 { self.r16(a) as i16 as i32 }
    fn i32(&mut self, a: u32) -> i32 { self.r32(a) as i32 }
    fn set(&mut self, a: u32, v: i32) { self.w32(a, v as u32) }
    fn vec(&mut self, a: u32) -> V3 { [self.i32(a), self.i32(a + 4), self.i32(a + 8)] }
    fn set_vec(&mut self, a: u32, v: V3) { for k in 0..3 { self.set(a + 4 * k, v[k as usize]); } }
    /// Set and clear bits of a word.
    fn bits(&mut self, a: u32, clear: u32, set: u32) { let v = self.r32(a); self.w32(a, v & !clear | set); }
    fn add(&mut self, a: u32, d: i32) -> i32 { let v = self.i32(a).wrapping_add(d); self.set(a, v); v }
}

/// Function arguments and results as the original passes them, in 32-bit registers.
pub trait Arg { fn arg(v: u32) -> Self; }
impl Arg for u32 { fn arg(v: u32) -> u32 { v } }
impl Arg for i32 { fn arg(v: u32) -> i32 { v as i32 } }
pub trait Ret { fn ret(self) -> u32; }
impl Ret for () { fn ret(self) -> u32 { 0 } }
impl Ret for u32 { fn ret(self) -> u32 { self } }
impl Ret for i32 { fn ret(self) -> u32 { self as u32 } }
impl Ret for bool { fn ret(self) -> u32 { self as u32 } }
