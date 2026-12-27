//! Adapters: read a function's inputs from original memory, call the native version, write the result back.
use psx::{compare::Native, Machine};
use std::{cell::OnceCell, rc::Rc};
use strike::{host::{Arg, Host, Ret}, math::Tables};

/// The machine seen as the surroundings of ported code.
struct World<'a>(&'a mut Machine);
thread_local! { static TABLES: OnceCell<Rc<Tables>> = const { OnceCell::new() }; }
/// Places on the disc are counted with the two seconds before its first sector, as the film code expects.
const LEAD_IN: u32 = 150 * 2048;
impl Host for World<'_> {
    fn r8(&mut self, a: u32) -> u8 { self.0.read8(a) }
    fn r16(&mut self, a: u32) -> u16 { self.0.read16(a) }
    fn r32(&mut self, a: u32) -> u32 { self.0.read32(a) }
    fn w8(&mut self, a: u32, v: u8) { self.0.write8(a, v) }
    fn w16(&mut self, a: u32, v: u16) { self.0.write16(a, v) }
    fn w32(&mut self, a: u32, v: u32) { self.0.write32(a, v) }
    fn call(&mut self, f: u32, args: &[u32]) -> u32 {
        // The callee may store its first four arguments just above its return point.
        let room = (args.len().max(4) as u32 * 4 + 7) & !7;
        let sp = self.push(room);
        for (k, v) in args.iter().enumerate().skip(4) { self.0.write32(sp + k as u32 * 4, *v); }
        let r = self.0.call_any(f, args);
        self.pop(room);
        r
    }
    fn push(&mut self, bytes: u32) -> u32 { self.0.r[29] -= bytes; self.0.r[29] }
    fn pop(&mut self, bytes: u32) { self.0.r[29] += bytes; }
    fn gte_ctl(&mut self, i: usize, v: u32) { self.0.gte.write_ctrl(i, v) }
    fn gte_put(&mut self, i: usize, v: u32) { self.0.gte.write_data(i, v) }
    fn gte_get(&mut self, i: usize) -> u32 { self.0.gte.read_data(i) }
    fn gte_run(&mut self, op: u32) { self.0.gte.command(op); }
    fn find_file(&mut self, path: &str) -> Option<(u32, u32)> { files::find_on_disc(&mut |s| self.0.cd.disc.sector(s)[24..24 + 2048].try_into().unwrap(), path).map(|(at, n)| (at + LEAD_IN, n)) }
    fn read_file(&mut self, at: u32, to: u32, bytes: u32) {
        let at = at - LEAD_IN;
        let mut done = 0;
        while done < bytes {
            let (s, from) = ((at + done) / 2048, (at + done) % 2048);
            let b = self.0.cd.disc.sector(s);
            let n = (2048 - from).min(bytes - done);
            for k in 0..n { self.0.write8(to + done + k, b[(24 + from + k) as usize]); }
            done += n;
        }
    }
    fn raw_sector(&mut self, at: u32, n: u32) -> [u8; 2352] { self.0.cd.disc.sector((at - LEAD_IN) / 2048 + n) }
    fn play_samples(&mut self, s: Vec<[i16; 2]>) { self.0.cd.play(s) }
    fn samples_left(&mut self) -> bool { self.0.cd.left() }
    fn stop_samples(&mut self) { self.0.cd.stop() }
    fn finish_uploads(&mut self) { if !self.0.comparing() { self.call(0x8005_d5ec, &[0]); } }
    fn decoded(&mut self) -> &mut std::collections::VecDeque<u8> { &mut self.0.decoded }
    fn interrupt(&mut self, f: u32) { if !self.0.comparing() { self.call(f, &[]); } }
    fn screen_send(&mut self, words: &[u32]) { for v in words { self.0.gpu.gp0(*v); } self.0.gpu.take_cost(); }
    fn screen_control(&mut self, word: u32) { self.0.gpu.gp1(word) }
    fn screen_take(&mut self) -> u32 { self.0.gpu.read() }
    fn random(&mut self) -> u32 { self.0.random() }
    fn sound_read(&mut self, reg: u32) -> u16 { self.0.spu.read(reg * 2) }
    fn sound_write(&mut self, reg: u32, v: u16) { self.0.spu.write(reg * 2, v) }
    fn sound_send(&mut self, data: &[u8]) { for b in data.chunks_exact(4) { self.0.spu.dma_write(u32::from_le_bytes(b.try_into().unwrap())); } }
    fn sound_take(&mut self, bytes: u32) -> Vec<u8> { (0..bytes / 4).flat_map(|_| self.0.spu.dma_read().to_le_bytes()).collect() }
    fn load_save(&mut self, name: &str) -> Option<Vec<u8>> { std::fs::read(self.0.saves.join(name)).ok() }
    /// The new file takes the old one's place only once it is complete.
    fn store_save(&mut self, name: &str, bytes: &[u8]) -> bool {
        let (new, old) = (self.0.saves.join(format!("{name}.new")), self.0.saves.join(name));
        std::fs::create_dir_all(&self.0.saves).and_then(|_| std::fs::write(&new, bytes)).and_then(|_| std::fs::rename(&new, &old)).is_ok()
    }
    /// The tables never change after loading, so read them once.
    fn tables(&mut self) -> Rc<Tables> {
        TABLES.with(|t| t.get_or_init(|| {
            let p = self.r32(0x8007_df10);
            Rc::new(Tables { sine: (0..1025).map(|k| self.i32(0x8007_2d98 + k * 4)).collect(), length: (0..128 * 64 + 64).map(|k| self.r16(p + k * 2)).collect() })
        }).clone())
    }
}
/// A function's arguments: four registers, then the stack.
fn args(m: &mut Machine) -> [u32; 12] { let sp = m.r[29]; std::array::from_fn(|k| if k < 4 { m.r[4 + k] } else { m.ram_r32(sp + k as u32 * 4) }) }

use strike::*;
macro_rules! natives { ($($addr:literal $m:ident::$f:ident($($k:literal)*) $ret:literal;)*) => { &[$(Native {
    addr: $addr, name: stringify!($f), returns: $ret,
    f: { fn h(m: &mut Machine) { let _v = args(m); let r = Ret::ret($m::$f(&mut World(m) $(, Arg::arg(_v[$k]))*)); if $ret { m.r[2] = r; } } h },
}),*] } }
/// Disc access, which works in another way than the original's. In both programs.
pub const REPLACED: &[Native] = strike::replaced_table!(natives);
/// The drawing library. `NATIVE=draw` compares it with the original by what is in video memory afterwards.
pub const DRAWING: &[Native] = strike::drawing_table!(natives);
/// The picture decoder, compared by the pixels it makes, also with `NATIVE=draw`.
pub const DECODER: &[Native] = strike::decoder_table!(natives);
/// The rest of it. The chip's own version of these has nothing to compare with.
pub const DECODER_WAITS: &[Native] = strike::decoder_waits_table!(natives);
/// The sound library, compared with NATIVE=draw too, by what is in the sound chip afterwards.
pub const SOUND: &[Native] = strike::sound_table!(natives);
/// The rest of it: nothing to compare.
pub const SOUND_WAITS: &[Native] = strike::sound_waits_table!(natives);
/// Recordings, and the start of the disc: these work the sound output directly, so they are not run when comparing.
pub const DIRECT: &[Native] = strike::direct_table!(natives);
/// In both programs.
pub const COMMON: &[Native] = strike::common_table!(natives);
/// Only while the gameplay overlay is loaded.
pub const GAME: &[Native] = strike::game_table!(natives);
/// Only while the front end's overlay is loaded. Both overlays share their addresses, so these are
/// listed without the top bit.
pub const FEND: &[Native] = strike::fend_table!(natives);
/// Messages are tables of (key, value) ended by a zero key, sent through a ring buffer and two
/// work buffers. The value beside the zero key is whatever was on the caller's stack.
pub fn after_end_mark(m: &Machine, a: u32) -> bool {
    let r = |p: u32| m.ram_r32(p);
    let queue = r(0x8007_e5a4);
    let inside = |base: u32, size: u32| a.wrapping_sub(base & 0x1f_ffff) < size;
    let (ring, size) = (r(queue), r(queue + 4));
    let word = a & !3;
    // The ring wraps, so the word before its first one is its last.
    let key = if word == ring & 0x1f_ffff { ring + size - 4 } else { 0x8000_0000 | word - 4 };
    (inside(ring, size) || inside(r(0x8007_e5ac), 0x200) || inside(r(0x8007_e778), 0x200)) && r(key) == 0
}

/// The last byte of each note that the music engine remembers is copied along but means nothing.
fn note_padding(m: &Machine, a: u32) -> bool {
    let r = |p: u32| m.ram_r32(p);
    let e = r(0x8007_e518);
    if e >> 24 != 0x80 { return false; }
    (0..r(e + 8).min(32)).any(|k| {
        let song = r(e + 12 + k * 4);
        let d = a.wrapping_sub(r(song + 0x14) & 0x1f_ffff);
        let at = (d % 0x1dc).wrapping_sub(0x38);
        d < r(song + 0x10).min(64) * 0x1dc && at < 0x180 && at % 12 == 11
    })
}
pub fn unused(m: &Machine, a: u32) -> bool { after_end_mark(m, a) || note_padding(m, a) }

/// Graphics library functions that are recorded instead of run during a comparison:
/// VSync, DrawSync, ClearImage, LoadImage, StoreImage, MoveImage, ClearOTagR, DrawOTag and the screen settings.
pub const LIBRARY: &[u32] = &[0x8005c430, 0x8005d5ec, 0x8005d780, 0x8005d814, 0x8005d878, 0x8005d8dc, 0x8005da58, 0x8005db50, 0x8005dcc0, 0x8005dbc4, 0x8005d550,
    // Decoder, sound library, random numbers.
    0x8007267c, 0x800727ac, 0x80072828, 0x80072848, 0x80061498, 0x8006145c, 0x80069b00, 0x80069ef0, 0x8006a6b4, 0x8006aa68, 0x800614e4, 0x8006df5c, 0x80071758,
    // Waits for the decoder, which only an interrupt can end.
    0x80039c58, 0x80039cb4,
    // Disc: find a place in a file, read.
    0x8001dd78, 0x8001e070,
    // Films and recordings: next frame, play a film, start, step and stop a recording.
    0x800524b0, 0x800540b4, 0x80056884, 0x800568c0, 0x8005660c, 0x800567f4,
    // Picture decoder: start, size, decode, stop.
    0x8003977c, 0x800396c0, 0x80039a5c, 0x800397fc, 0x80039740, 0x8003979c,
    // Sound memory: write, read, wait.
    0x8006e050, 0x8006dff0, 0x8006e17c,
    // Sound: table, start, end, speech voice, volume, no echo, banks (close, header, samples, wait), room, key, voice, callback.
    0x80064158, 0x80064748, 0x80064788, 0x80064c68, 0x80061218, 0x800657d0, 0x80064ca0, 0x80064d8c, 0x80065270, 0x80065340, 0x8006c1f4, 0x8006d854, 0x8006d8cc,
    // Files: open, close. Start and stop of graphics, a single shape, pads, interrupts, cards, echo, sound memory, transforms.
    0x8001db4c, 0x8001d828, 0x8005d14c, 0x8005daf0, 0x8005c210, 0x8005c220, 0x8005c230, 0x8005c624, 0x8005c260, 0x8005c120, 0x8005c110, 0x8005c130,
    0x8005c0e0, 0x8005c280, 0x8005c2a0, 0x80064118, 0x8006c1a0, 0x80060870, 0x8005c140, 0x8005c6b4,
    // Films: decoder and sound unit callbacks, waits, echo, levels, screens; sound interrupts.
    0x80072868, 0x80072888, 0x800728ac, 0x8006d67c, 0x8006d7ec, 0x8006d7ac, 0x8006d4a8, 0x8006e294, 0x8006e234, 0x8006e104, 0x8006e0b0, 0x8005e0e4, 0x8005dc88,
    // Counter; in the menus: stop and start the credits' music.
    0x8005c350, 0x0009e76c, 0x0009e800];
/// Stand in for a library call: do what the game waits for, and hash what it would send.
pub fn imitate(m: &mut Machine, f: u32) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    let (a, b, c) = (m.r[4], m.r[5], m.r[6]);
    // Rectangles may be on the stack, so they count by content.
    match f {
        0x8005_d780 | 0x8005_d814 | 0x8005_d878 | 0x8005_d8dc => { (m.ram_r32(a), m.ram_r32(a + 4)).hash(&mut h); (if matches!(f, 0x8005_d878 | 0x8005_d814) { 0 } else { b }, if matches!(f, 0x8005_d780 | 0x8005_d8dc) { c } else { 0 }).hash(&mut h); }
        0x8005_da58 => (a, b).hash(&mut h),
        0x8005_24b0 | 0x8005_40b4 | 0x8005_67f4 => (a, b, c).hash(&mut h),
        0x8005_6884 => (a, b).hash(&mut h),
        0x8003_96c0 => (a, b).hash(&mut h),
        0x8003_9a5c => { (a, b, c, m.r[7]).hash(&mut h); for k in 0..3 { m.ram_r32(m.r[29] + 16 + k * 4).hash(&mut h); } }
        0x8005_68c0 | 0x8005_660c | 0x8003_977c | 0x8003_979c | 0x8003_97fc | 0x0009_e76c | 0x0009_e800 => {}
        0x8001_dd78 => (a, b, c).hash(&mut h),
        // A buffer on the stack may be anywhere.
        0x8001_e070 => (a, if b & 0x1f_f000 >= 0x1f_e000 { 0 } else { b }, c).hash(&mut h),
        0x8006_e050 | 0x8006_dff0 | 0x8003_9740 | 0x8007_27ac | 0x8007_2828 | 0x8006_145c => (a, b).hash(&mut h),
        0x8006_1498 => (a, b, c, m.r[7]).hash(&mut h),
        0x8005_c220 | 0x8005_c230 | 0x8005_c624 | 0x8005_c260 | 0x8005_c130 | 0x8005_c0e0 | 0x8005_c280 | 0x8006_4118 | 0x8006_0870 | 0x8005_c140 => {}
        0x8001_db4c => { let mut p = a; loop { let c = m.read8(p); c.hash(&mut h); p += 1; if c == 0 { break; } } b.hash(&mut h); }
        0x8005_c210 => (a, b, c, m.r[7]).hash(&mut h),
        0x8006_c1a0 => (a, b).hash(&mut h),
        0x8005_daf0 => for k in 1..=(m.ram_r32(a) >> 24).min(9) { let v = m.ram_r32(a + k * 4); (if matches!(k, 3 | 7 | 9) { v & 0xffff } else { v }).hash(&mut h); },
        0x8006_4748 | 0x8006_4788 | 0x8006_57d0 => {}
        0x8006_1218 | 0x8006_4d8c | 0x8006_5270 | 0x8006_d854 => (a, b).hash(&mut h),
        // The fields that the game sets; the others are left over from other code.
        0x8006_d8cc => for k in [0, 4, 8, 0x14, 0x1c, 0x24, 0x28, 0x2c, 0x30, 0x34, 0x38] { let v = m.ram_r32(a + k); (if matches!(k, 0x14 | 0x38) { v & 0xffff } else { v }).hash(&mut h); },
        0x8006_e294 => (m.ram_r32(a), m.ram_r32(a + 4)).hash(&mut h),
        0x8006_d4a8 => (a, b).hash(&mut h),
        0x8005_e0e4 | 0x8005_dc88 => {}
        0x8006_4158 | 0x8006_aa68 => (a, b, c).hash(&mut h),
        0x8006_9b00 | 0x8006_a6b4 | 0x8006_9ef0 => { (a, b, c, m.r[7]).hash(&mut h); for k in 0..if f == 0x8006_9ef0 { 1 } else { 3 } { m.ram_r32(m.r[29] + 16 + k * 4).hash(&mut h); } }
        0x8006_14e4 | 0x8007_1758 | 0x8003_9c58 | 0x8003_9cb4 => {}
        _ => a.hash(&mut h),
    }
    match f {
        // Nothing is read back, so what is read must not depend on where the buffer is.
        0x8005_d878 => { let size = m.ram_r32(a + 4); for k in 0..((size & 0xffff) * (size >> 16) / 2).min(0x4_0000) { m.write32(b + k * 4 & !3, 0x739c_0001); } }
        // The interrupt after the last column of a film's picture.
        0x8007_2868 => { m.r[2] = 0; let p = m.read32(0x8007_e1a4); if p != 0 { m.write32(p + 0x11c, 1); } }
        0x8007_2888 | 0x8007_28ac | 0x8006_d7ec | 0x8006_d4a8 | 0x8006_e234 | 0x8005_c6b4 => m.r[2] = 0x4321,
        0x8005_e0e4 | 0x8005_dc88 => { for k in 0..if f == 0x8005_e0e4 { 5 } else { 23 } { m.write32(a + k * 4, 0); } m.r[2] = a; }
        0x8007_1758 => m.r[2] = (m.recorded.as_ref().map_or(0, |r| r.len()) as u32 * 7919 + 12345) & 0x7fff,
        0x8003_9c58 | 0x8003_9cb4 => m.r[2] = 1,
        0x8006_e050 | 0x8006_dff0 => m.r[2] = b.min(0x7f000),
        0x8006_e17c | 0x8006_5340 => m.r[2] = 1,
        0x8001_db4c => m.r[2] = 5,
        // Headers are used at once: make every size in them 8.
        0x8001_e070 if c <= 16 => { for k in 0..c / 4 { m.write32(b + k * 4, 0x8_0008); } m.r[2] = 0; }
        0x8001_d828 => m.r[2] = 1,
        0x8006_c1f4 => m.r[2] = 0x2000,
        0x8007_2848 | 0x8006_df5c | 0x8006_9b00 => m.r[2] = 0,
        // The screen switch that the vertical blank interrupt would do.
        0x8005_c430 if a == !0 => m.r[2] = m.recorded.as_ref().map_or(0, |r| r.len()) as u32,
        0x8005_c430 => m.write32(0x8007_e634, 0),
        0x8005_c350 => m.r[2] = 4321,
        0x8005_da58 => {
            for k in 1..b { m.write32(a + k * 4, a + k * 4 - 4 & 0xff_ffff); }
            m.write32(a, 0x7_c5a8);
            m.r[2] = a;
        }
        0x8005_db50 => {
            let mut p = a & 0x1f_ffff;
            for _ in 0..20_000 {
                let tag = m.ram_r32(0x8000_0000 | p);
                for k in 0..=tag >> 24 { m.ram_r32(0x8000_0000 | (p + k * 4 & 0x1f_fffc)).hash(&mut h); }
                if tag & 0xff_ffff == 0xff_ffff { break; }
                p = tag & 0x1f_fffc;
            }
        }
        0x8005_d814 => {
            let size = m.ram_r32(a + 4);
            for k in 0..((size & 0xffff) * (size >> 16) / 2).min(0x4_0000) { m.ram_r32(b + k * 4 & !3).hash(&mut h); }
        }
        _ => {}
    }
    h.finish()
}
