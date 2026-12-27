//! The PC as the surroundings of the game: memory, clock, controls, chips in software, files.
//!
//! Time passes only when the game waits (`wait_frame`, or a look at the frame counter); its own work takes none. A frame is
//! 566,239 ticks of the console's clock, a sample 768. At the end of each frame `each` shows the picture and reads the controls.
pub mod controls;
pub mod options;
pub mod render;
pub mod settings;
use chips::{disc::Disc, gpu::Gpu, gte::Gte, spu::Spu};
use std::{collections::VecDeque, path::PathBuf, rc::Rc};
use strike::{files, host::{Arg, Host, Ret}, math::Tables, *};

pub const TICKS_PER_SECOND: u64 = 33_868_800;
pub const TICKS_PER_FRAME: u64 = 263 * 2153;
const TICKS_PER_SAMPLE: u64 = 768;
/// How far a look at the frame counter moves the clock, so that loops that wait for something get there.
const LOOK: u64 = 32 * TICKS_PER_SAMPLE;
/// Places on the disc are counted with the two seconds before its first sector.
const LEAD_IN: u32 = 150 * 2048;
const PROGRAM: &str = "SLUS_000.61";
/// The first word of the overlay area says which half of the program is loaded; 5 is the game.
const OVERLAY: u32 = 0x8009_7f44;

/// Where texts in other words are, beyond the original's memory.
const TEXTS: usize = 0x8100_0000;
/// Unwinds the game when it is closed.
struct Closed;
type Native = fn(&mut Pc, &[u32; 12]) -> u32;
type EachFrame = Box<dyn FnMut(&mut Pc) -> bool>;

pub struct Pc {
    pub ram: Vec<u8>,
    scratch: Vec<u8>,
    sp: u32,
    gte: Gte,
    pub gpu: Gpu,
    pub spu: Spu,
    disc: Disc,
    tables: Option<Rc<Tables>>,
    clock: u64,
    next_sample: u64,
    next_frame: u64,
    pub frame: u64,
    /// Sound made since it was last taken.
    pub audio: Vec<[i16; 2]>,
    /// Decoded sound played over the rest.
    clip: VecDeque<[i16; 2]>,
    decoded: VecDeque<u8>,
    /// Buttons of the first controller, in its own bit order.
    pub pad: u16,
    pads_at: Option<u32>,
    pads_on: bool,
    on_frame: u32,
    on_sound: u32,
    seed: u32,
    pub saves: PathBuf,
    /// Extra picture on each side for wide screens, in the original's pixels.
    pub margin: i32,
    /// Unrounded places of corners, each with the packed corner it belongs to, by word of memory.
    exact: Vec<(u32, [f32; 3])>,
    /// Edge of a wide picture that flat shapes belong to now, and those of the shapes in memory, by word.
    side: i8,
    sides: Vec<i8>,
    /// The player's names for the console's buttons, by bit. Empty: keep the original's texts.
    pub key_names: Vec<(u16, String)>,
    /// Controls by mouse and keyboard, if `modern`; what was done with the mouse in a menu, letters typed, and the list of controls.
    pub modern: bool,
    pub pilot: pilot::Pilot,
    pub pointers: VecDeque<pilot::Pointer>,
    pub letters: VecDeque<u8>,
    pub actions: Vec<(String, String)>,
    /// Frames in which the game last asked for the pilot and for the mouse.
    flown: Option<u64>,
    asked: Option<u64>,
    /// Texts in other words, 128 bytes each.
    texts: Vec<u8>,
    /// Work at the end of each frame; false closes the game.
    each: Option<EachFrame>,
}

macro_rules! find { ($($addr:literal $m:ident::$f:ident($($k:literal)*) $ret:literal;)*) => { |f: u32| -> Option<Native> { match f {
    $($addr => { fn h(w: &mut Pc, _a: &[u32; 12]) -> u32 { Ret::ret($m::$f(w $(, Arg::arg(_a[$k]))*)) } Some(h) })*
    _ => None
} } } }
/// The native function for an original address. Both halves of the program use the same addresses, so the menus' are listed without
/// the top bit.
fn native(f: u32, in_game: bool) -> Option<Native> {
    let f = if f >= OVERLAY && !in_game { f & 0x1fff_ffff } else { f };
    let tables = [common_table!(find), fend_table!(find), game_table!(find), drawing_table!(find), decoder_table!(find), decoder_waits_table!(find), sound_table!(find), sound_waits_table!(find), direct_table!(find), replaced_table!(find)];
    tables.iter().find_map(|t| t(f))
}

impl Pc {
    /// The program's data comes from the disc itself.
    pub fn new(disc: Disc, saves: PathBuf) -> Result<Pc, String> {
        let mut pc = Pc { ram: vec![0; 0x20_0000], scratch: vec![0; 1024], sp: 0, gte: Gte::default(), gpu: Gpu::new(), spu: Spu::new(), disc, tables: None, clock: 0,
            next_sample: TICKS_PER_SAMPLE, next_frame: 240 * 2153, frame: 0, audio: vec![], clip: VecDeque::new(), decoded: VecDeque::new(), pad: 0, pads_at: None, pads_on: false,
            on_frame: 0, on_sound: 0, seed: 0, saves, margin: 0, exact: vec![], side: 0, sides: vec![0; 0x8_0000], key_names: vec![], modern: false, pilot: Default::default(), pointers: VecDeque::new(), letters: VecDeque::new(), actions: vec![], flown: None, asked: None, texts: vec![0; 512 * 128], each: None };
        let (at, size) = pc.find_file(PROGRAM).ok_or(format!("{PROGRAM} is not on the disc"))?;
        let exe = pc.bytes((at - LEAD_IN) as u64, size);
        let word = |o: usize| u32::from_le_bytes(exe[o..o + 4].try_into().unwrap());
        let (to, n) = ((word(0x18) & 0x1f_ffff) as usize, word(0x1c) as usize);
        pc.ram[to..to + n].copy_from_slice(&exe[0x800..0x800 + n]);
        // What the program's first steps did: the stack at the top of memory, and the rest between it and the program for the game to share out.
        const HEAP: u32 = 0x800a_65f0;
        let top = pc.r32(0x8007_dee4) - 8;
        let room = top - pc.r32(0x8007_dee0) - (HEAP & 0x1fff_ffff);
        pc.w32(0x8007_b35c, HEAP);
        pc.w32(0x8007_b360, room);
        pc.sp = top | 0x8000_0000;
        Ok(pc)
    }
    /// Play until the game is closed.
    pub fn run(&mut self, each: impl FnMut(&mut Pc) -> bool + 'static) {
        self.each = Some(Box::new(each));
        let end = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| program::run(self)));
        if let Err(e) = end { if !e.is::<Closed>() { std::panic::resume_unwind(e); } }
    }
    /// Where the player is now, for the meaning of the keys.
    pub fn whereabouts(&mut self) -> controls::Place {
        use controls::Place::*;
        let recent = |t: Option<u64>| t.is_some_and(|t| self.frame - t < 12);
        let (flown, asked) = (recent(self.flown), recent(self.asked));
        if self.r32(OVERLAY) == 5 {
            if self.r32(0x8007_df94) == 0 { return if flown { Flight } else { Wait }; }
            // On the map: a film, a recording, or the map itself.
            if !asked { Wait } else if self.r32(0x8007_dfbc) != 0 { Call } else { Map }
        } else if !asked || self.r32(menu::PLAYING) != 0 { Wait } else {
            match self.i32(menu::STATE) { menu::PICK_MENU => Top, menu::PICK_CHOICE => Menu, menu::ON_PAGE => if mouse::writing(self) { Writing } else { Menu }, _ => Wait }
        }
    }
    /// Take over what the player does.
    pub fn use_hands(&mut self, h: controls::Hands, once: controls::Once) {
        self.pad = h.pad;
        let p = &mut self.pilot;
        (p.ahead, p.side, p.turn, p.fire, p.guns) = (h.ahead, h.side, h.turn, h.fire, h.guns);
        p.swing = (p.swing + once.swing).clamp(-pilot::FURTHEST, pilot::FURTHEST);
        p.step += once.step;
        if once.choose != 0 { p.choose = once.choose; }
        p.last |= once.last;
        if !matches!(self.whereabouts(), controls::Place::Flight | controls::Place::Wait) { self.pointers.extend(once.pointers); } else { self.pointers.clear(); }
        self.letters.extend(once.letters);
    }
    /// A whole file of the disc.
    pub fn file(&mut self, path: &str) -> Option<Vec<u8>> { self.find_file(path).map(|(at, n)| self.bytes((at - LEAD_IN) as u64, n)) }
    fn bytes(&self, at: u64, n: u32) -> Vec<u8> {
        let mut v = Vec::with_capacity(n as usize);
        while v.len() < n as usize {
            let p = at + v.len() as u64;
            let from = (p % 2048) as usize;
            let k = (2048 - from).min(n as usize - v.len());
            v.extend(&self.disc.sector((p / 2048) as u32)[24 + from..24 + from + k]);
        }
        v
    }
    /// Let time pass: sound is made, and each frame ends in turn.
    fn pass(&mut self, until: u64) {
        while self.clock < until {
            self.clock = until.min(self.next_sample).min(self.next_frame);
            if self.clock == self.next_sample {
                self.next_sample += TICKS_PER_SAMPLE;
                let over = self.clip.pop_front().unwrap_or_default();
                let s = self.spu.sample(over);
                self.audio.push(s);
                if std::mem::take(&mut self.spu.irq) && self.on_sound != 0 { self.call(self.on_sound, &[]); }
            }
            if self.clock == self.next_frame { self.next_frame += TICKS_PER_FRAME; self.end_frame(); }
        }
    }
    fn end_frame(&mut self) {
        self.frame += 1;
        self.gpu.field ^= true;
        if let Some(mut f) = self.each.take() {
            let go = f(self);
            self.each = Some(f);
            if !go { std::panic::resume_unwind(Box::new(Closed)); }
        }
        if let (Some(at), true) = (self.pads_at, self.pads_on) {
            let v = !self.pad;
            for (k, x) in [0, 0x41, v as u8, (v >> 8) as u8].into_iter().enumerate() { self.w8(at + k as u32, x); }
        }
        if self.on_frame != 0 { self.call(self.on_frame, &[]); }
    }
    /// What the console's library did that has no part of its own in the game.
    fn console(&mut self, f: u32, a: &[u32]) -> Option<u32> {
        let a = |k: usize| a.get(k).copied().unwrap_or(0);
        Some(match f {
            // Wait for the end of the frame, or look at the frame counter.
            0x8005_c430 => { let to = if a(0) == !0 { self.clock + LOOK } else { self.next_frame }; self.pass(to); self.frame as u32 }
            0x8005_c6b4 => std::mem::replace(&mut self.on_frame, a(0)),
            0x8006_d7ec => std::mem::replace(&mut self.on_sound, a(0)),
            0x8005_c210 => { self.pads_at = Some(a(0)); let second = a(2); if second != 0 { self.w8(second, 0xff); } 1 }
            0x8005_c220 => { self.pads_on = true; 1 }
            0x8005_c230 => { self.pads_on = false; 0 }
            0x8005_c350 => (self.clock / 8) as u32 & 0xffff,
            // Interrupts and the memory card.
            0x8005_c260 | 0x8005_c280 | 0x8005_c624 | 0x8005_c2a0 | 0x8005_c0e0 | 0x8005_c110 | 0x8005_c120 | 0x8005_c130 | 0x8005_c140 => 0,
            0x8007_1688 => std::panic::resume_unwind(Box::new(Closed)),
            _ => return None,
        })
    }
    fn place(&mut self, a: u32, n: usize) -> &mut [u8] {
        let p = (a & 0x1fff_ffff) as usize;
        if p < 0x80_0000 { let o = p & 0x1f_ffff; &mut self.ram[o..o + n] }
        else if (0x1f80_0000..0x1f80_0400).contains(&p) { let o = p & 0x3ff; &mut self.scratch[o..o + n] }
        else if (TEXTS..TEXTS + 0x1_0000).contains(&(a as usize)) { let o = a as usize - TEXTS; &mut self.texts[o..o + n] }
        else { panic!("no memory at {a:08x}") }
    }
}

impl Host for Pc {
    fn r8(&mut self, a: u32) -> u8 { self.place(a, 1)[0] }
    fn r16(&mut self, a: u32) -> u16 { u16::from_le_bytes(self.place(a & !1, 2).try_into().unwrap()) }
    fn r32(&mut self, a: u32) -> u32 { u32::from_le_bytes(self.place(a & !3, 4).try_into().unwrap()) }
    fn w8(&mut self, a: u32, v: u8) { self.place(a, 1)[0] = v }
    fn w16(&mut self, a: u32, v: u16) { self.place(a & !1, 2).copy_from_slice(&v.to_le_bytes()) }
    fn w32(&mut self, a: u32, v: u32) { self.place(a & !3, 4).copy_from_slice(&v.to_le_bytes()) }
    fn call(&mut self, f: u32, args: &[u32]) -> u32 {
        let f = f | 0x8000_0000;
        if let Some(v) = self.console(f, args) { return v; }
        let in_game = self.r32(OVERLAY) == 5;
        let Some(n) = native(f, in_game) else { panic!("no native function for {f:08x} ({})", if in_game { "game" } else { "menus" }) };
        // Some functions find their arguments in memory, where the original's caller put them.
        let room = (args.len().max(4) as u32 * 4 + 7) & !7;
        let sp = self.push(room);
        for (k, v) in args.iter().enumerate().skip(4) { self.w32(sp + k as u32 * 4, *v); }
        let a = std::array::from_fn(|k| if k < 4 { args.get(k).copied().unwrap_or(0) } else { self.r32(sp + k as u32 * 4) });
        let r = n(self, &a);
        self.pop(room);
        r
    }
    fn push(&mut self, bytes: u32) -> u32 { self.sp -= bytes; self.sp }
    fn pop(&mut self, bytes: u32) { self.sp += bytes; }
    fn gte_ctl(&mut self, i: usize, v: u32) { self.gte.write_ctrl(i, v) }
    fn gte_put(&mut self, i: usize, v: u32) { self.gte.write_data(i, v) }
    fn gte_get(&mut self, i: usize) -> u32 { self.gte.read_data(i) }
    fn gte_run(&mut self, op: u32) { self.gte.command(op); }
    fn tables(&mut self) -> Rc<Tables> {
        if self.tables.is_none() {
            let p = self.r32(0x8007_df10);
            self.tables = Some(Rc::new(Tables { sine: (0..1025).map(|k| self.i32(0x8007_2d98 + k * 4)).collect(), length: (0..128 * 64 + 64).map(|k| self.r16(p + k * 2)).collect() }));
        }
        self.tables.clone().unwrap()
    }
    fn find_file(&mut self, path: &str) -> Option<(u32, u32)> { files::find_on_disc(&mut |s| self.disc.sector(s)[24..24 + 2048].try_into().unwrap(), path).map(|(at, n)| (at + LEAD_IN, n)) }
    fn read_file(&mut self, at: u32, to: u32, bytes: u32) { for (k, b) in self.bytes((at - LEAD_IN) as u64, bytes).into_iter().enumerate() { self.w8(to + k as u32, b); } }
    fn raw_sector(&mut self, at: u32, n: u32) -> [u8; 2352] { self.disc.sector((at - LEAD_IN) / 2048 + n) }
    fn play_samples(&mut self, s: Vec<[i16; 2]>) { self.clip = s.into(); }
    fn samples_left(&mut self) -> bool { !self.clip.is_empty() }
    fn stop_samples(&mut self) { self.clip.clear(); }
    fn finish_uploads(&mut self) {}
    fn decoded(&mut self) -> &mut VecDeque<u8> { &mut self.decoded }
    fn interrupt(&mut self, f: u32) { self.call(f, &[]); }
    fn screen_send(&mut self, words: &[u32]) { for v in words { self.gpu.gp0(*v); } self.gpu.take_cost(); }
    fn screen_shape(&mut self, at: u32, n: u32) {
        let words: Vec<u32> = (0..n).map(|k| self.r32(at + k * 4)).collect();
        if self.gpu.record.is_none() { return self.screen_send(&words); }
        let first = (at as usize & 0x1f_ffff) / 4;
        let mut fine = std::mem::take(&mut self.gpu.record.as_mut().unwrap().fine);
        fine.clear();
        for (k, v) in words.iter().enumerate() {
            // Used once, so that an old place never fits a new shape by chance.
            let e = self.exact.get_mut(first + k).map(std::mem::take).filter(|e| e.0 == *v && e.1[2] >= 1.0);
            let near = |e: &(u32, [f32; 3])| (e.1[0] - *v as i16 as f32).abs() <= 2.0 && (e.1[1] - (*v >> 16) as i16 as f32).abs() <= 2.0;
            fine.push(e.filter(near).map(|e| e.1));
        }
        let r = self.gpu.record.as_mut().unwrap();
        r.fine = fine;
        r.side = self.sides[first.saturating_sub(1)];
        self.screen_send(&words);
        let r = self.gpu.record.as_mut().unwrap();
        r.fine.clear();
        r.side = 0;
    }
    fn exact(&mut self, reg: usize) -> [f32; 3] { self.gte.exact[reg - 12] }
    fn note(&mut self, at: u32, place: [f32; 3]) {
        if self.gpu.record.is_none() { return; }
        if self.exact.is_empty() { self.exact = vec![Default::default(); self.ram.len() / 4]; }
        let v = self.r32(at);
        self.exact[(at as usize & 0x1f_ffff) / 4] = (v, place);
    }
    fn noted(&mut self, at: u32) -> [f32; 3] {
        let v = self.r32(at);
        self.exact.get((at as usize & 0x1f_ffff) / 4).filter(|e| e.0 == v).map_or([0.0; 3], |e| e.1)
    }
    fn margin(&mut self) -> i32 { self.margin }
    fn side(&mut self, side: i8) { self.side = side; }
    fn placed(&mut self, at: u32) { self.sides[(at as usize & 0x1f_ffff) / 4] = self.side; }
    fn key_name(&mut self, button: u16) -> Option<String> { self.key_names.iter().find(|n| n.0 == button).map(|n| n.1.clone()) }
    fn pilot(&mut self) -> Option<&mut pilot::Pilot> { self.flown = Some(self.frame); self.modern.then_some(&mut self.pilot) }
    fn modern(&mut self) -> bool { self.modern }
    fn pointer(&mut self) -> Option<pilot::Pointer> { self.asked = Some(self.frame); self.pointers.pop_front() }
    fn typed(&mut self) -> Option<u8> { self.letters.pop_front() }
    fn action(&mut self, k: usize) -> Option<(String, String)> { self.actions.get(k).cloned() }
    fn keep_text(&mut self, k: u32, text: &str) -> u32 {
        let at = k as usize * 128;
        let mut t: Vec<u8> = text.chars().take(127).map(|c| c as u32 as u8).collect();
        t.resize(128, 0);
        self.texts[at..at + 128].copy_from_slice(&t);
        (TEXTS + at) as u32
    }
    fn screen_control(&mut self, word: u32) { self.gpu.gp1(word) }
    fn screen_take(&mut self) -> u32 { self.gpu.read() }
    fn random(&mut self) -> u32 { self.seed = self.seed.wrapping_mul(0x41c6_4e6d).wrapping_add(0x3039); self.seed >> 16 & 0x7fff }
    fn sound_read(&mut self, reg: u32) -> u16 { self.spu.read(reg * 2) }
    fn sound_write(&mut self, reg: u32, v: u16) { self.spu.write(reg * 2, v) }
    fn sound_send(&mut self, data: &[u8]) { for b in data.chunks_exact(4) { self.spu.dma_write(u32::from_le_bytes(b.try_into().unwrap())); } }
    fn sound_take(&mut self, bytes: u32) -> Vec<u8> { (0..bytes / 4).flat_map(|_| self.spu.dma_read().to_le_bytes()).collect() }
    fn load_save(&mut self, name: &str) -> Option<Vec<u8>> { std::fs::read(self.saves.join(name)).ok() }
    /// The new file takes the old one's place only once it is complete.
    fn store_save(&mut self, name: &str, bytes: &[u8]) -> bool {
        let (new, old) = (self.saves.join(format!("{name}.new")), self.saves.join(name));
        std::fs::create_dir_all(&self.saves).and_then(|_| std::fs::write(&new, bytes)).and_then(|_| std::fs::rename(&new, &old)).is_ok()
    }
}
/// Both tracks of the user's disc, in the `rom` folder of `root`.
pub fn open_disc(root: &std::path::Path) -> Result<Disc, String> {
    let track = |k| root.join(format!("rom/Soviet Strike (Track {k}).bin"));
    let second = track(2);
    Disc::open(&track(1), second.exists().then_some(second.as_path())).map_err(|e| format!("{}: {e}", track(1).display()))
}
/// The game nests deeply; give it a thread with room for that.
pub fn on_big_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new().stack_size(64 << 20).spawn(f).expect("thread").join().unwrap_or_else(|e| std::panic::resume_unwind(e))
}
