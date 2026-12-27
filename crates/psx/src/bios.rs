//! High-level replacement for the BIOS calls the game uses.
use crate::Machine;

#[derive(Default, Clone, Copy, serde::Serialize, serde::Deserialize)]
struct Event { class: u32, spec: u32, mode: u32, func: u32, state: u32 } // state: 0 free, 0x1000 off, 0x2000 on, 0x4000 ready
#[derive(serde::Serialize, serde::Deserialize)]
struct Saved { r: [u32; 32], hi: u32, lo: u32, pc: u32, sr: u32 }
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Bios {
    events: [Event; 16],
    saved: Vec<Saved>,
    hook: u32,
    pad_buf: [(u32, u32); 2],
    pad_on: bool,
    pad_ack: bool,
    rcnt_ack: [bool; 4],
    seed: u32,
    card_done: Option<(u64, u32, u32)>, // cycle, class, spec
    card_seen: bool,
    /// 128 KiB memory card images. None means no card in that slot.
    pub cards: [Option<Vec<u8>>; 2],
    pub card_dirty: bool,
    pub tty: String,
    /// Calls nobody implemented, for diagnosis.
    pub unknown: Vec<(u32, u32, u32)>,
}
pub const EXC_SP: u32 = 0x8000_e000;

impl Machine {
    /// The console's random numbers.
    pub fn random(&mut self) -> u32 { self.bios.seed = self.bios.seed.wrapping_mul(0x41c6_4e6d).wrapping_add(0x3039); self.bios.seed >> 16 & 0x7fff }
    pub(crate) fn syscall(&mut self) {
        self.give_up_if_trial();
        self.touched_io = true;
        match self.r[4] {
            1 => { self.r[2] = (self.sr & 0x404 == 0x404 || self.sr & 0x401 == 0x401) as u32; self.sr &= !0x401; }
            2 => self.sr |= 0x401,
            _ => {}
        }
        self.wr = 2;
    }

    fn deliver(&mut self, class: u32, spec: u32) {
        for i in 0..16 {
            let e = self.bios.events[i];
            if e.state == 0x2000 && e.class == class && e.spec & spec != 0 {
                if e.mode == 0x1000 { if e.func != 0 { self.call_guest(e.func, &[]); } } else { self.bios.events[i].state = 0x4000; }
            }
        }
    }

    /// Interrupt entry: save state, run the BIOS handlers, then the program's own hook.
    pub(crate) fn interrupt(&mut self) {
        let s = Saved { r: self.r, hi: self.hi, lo: self.lo, pc: self.pc, sr: self.sr };
        self.bios.saved.push(s);
        self.epc = self.pc;
        self.sr &= !1;
        self.r[29] = EXC_SP - 0x800 * (self.bios.saved.len() as u32 - 1).min(4);
        let pending = self.istat & self.imask;
        if let Some((t, c, sp)) = self.bios.card_done { if self.cyc >= t { self.bios.card_done = None; self.deliver(c, sp);
            // A check that went well also reports its last sector: the game's handler skips exactly one such event.
            if (c, sp) == (0xf400_0001, 4) { self.deliver(0xf000_0011, 4); } } }
        if pending & 1 != 0 {
            if self.bios.pad_on {
                for p in 0..2 {
                    let (b, n) = self.bios.pad_buf[p];
                    if b == 0 || n < 4 { continue; }
                    if p == 0 {
                        let v = !self.pad[0];
                        for (k, x) in [0, 0x41, v as u8, (v >> 8) as u8].into_iter().enumerate() { self.write8(b + k as u32, x); }
                    } else { self.write8(b, 0xff); }
                }
                if self.bios.pad_ack { self.istat &= !1; }
            }
            self.deliver(0xf200_0003, 2);
            if self.bios.rcnt_ack[3] { self.istat &= !1; }
        }
        for t in 0..3 {
            if pending >> (4 + t) & 1 != 0 {
                self.deliver(0xf200_0000 + t, 2);
                if self.bios.rcnt_ack[t as usize] { self.istat &= !(1 << (4 + t)); }
            }
        }
        if self.istat & self.imask == 0 || self.bios.hook == 0 { self.exc_return(); return; }
        let h = self.bios.hook;
        let g = |m: &Machine, k: u32| m.ram_r32(h + k * 4);
        let (ra, sp, fp, gp) = (g(self, 0), g(self, 1), g(self, 2), g(self, 11));
        for k in 0..8 { self.r[16 + k as usize] = g(self, 3 + k); }
        self.r[31] = ra; self.r[29] = sp; self.r[30] = fp; self.r[28] = gp; self.r[2] = 1;
        self.pc = ra;
        self.npc = ra.wrapping_add(4);
    }
    fn exc_return(&mut self) {
        match self.bios.saved.pop() {
            Some(s) => { self.r = s.r; self.hi = s.hi; self.lo = s.lo; self.pc = s.pc; self.npc = s.pc.wrapping_add(4); self.sr = s.sr; }
            None => self.fail("ReturnFromException outside an interrupt".into()),
        }
    }
    pub fn irq_state(&self) -> String {
        format!("sr {:x} istat {:x} imask {:x} nested {} hook {:x} dicr {:x} chcr {:x?} saved {:x?}", self.sr, self.istat, self.imask, self.bios.saved.len(), self.bios.hook, self.dma.dicr,
            self.dma.ch.iter().map(|c| c.chcr).collect::<Vec<_>>(), self.bios.saved.iter().map(|s| (s.pc, s.sr, s.r[31])).collect::<Vec<_>>())
    }
    /// Program counter, stack pointer and return address of the main program, even inside an interrupt.
    pub fn main_state(&self) -> (u32, u32, u32) {
        self.bios.saved.first().map_or((self.pc, self.r[29], self.r[31]), |s| (s.pc, s.r[29], s.r[31]))
    }
    fn cstr(&self, a: u32) -> Vec<u8> {
        let mut o = (a & 0x1f_ffff) as usize; let mut v = vec![];
        while o < self.ram.len() && self.ram[o] != 0 && v.len() < 4096 { v.push(self.ram[o]); o += 1; }
        v
    }
    fn card(&mut self, class: u32, spec: u32) { self.bios.card_done = Some((self.cyc + 300_000, class, spec)); }

    pub(crate) fn bios_call(&mut self, table: u32) {
        let f = self.r[9] & 0xff;
        // String and memory routines only touch RAM, so they can be compared and undone.
        if !(table == 0xa0 && (0x15..=0x2e).contains(&f)) { self.give_up_if_trial(); self.touched_io = true; }
        let (a, b, c, d) = (self.r[4], self.r[5], self.r[6], self.r[7]);
        let ra = self.r[31];
        self.cyc += 20;
        let mut v = self.r[2];
        match (table, f) {
            (0xa0, 0x13) => { // setjmp
                let regs = [ra, self.r[29], self.r[30], self.r[16], self.r[17], self.r[18], self.r[19], self.r[20], self.r[21], self.r[22], self.r[23], self.r[28]];
                for (k, x) in regs.into_iter().enumerate() { self.write32(a + k as u32 * 4, x); }
                v = 0;
            }
            (0xa0, 0x15) => { let n = self.cstr(a).len() as u32; let s = self.cstr(b); self.put(a + n, &s, true); v = a; }
            (0xa0, 0x17) => { let (x, y) = (self.cstr(a), self.cstr(b));
                v = (0..).find_map(|i| { let (p, q) = (*x.get(i).unwrap_or(&0) as i32, *y.get(i).unwrap_or(&0) as i32); if p != q || p == 0 { Some(p - q) } else { None } }).unwrap() as u32; }
            (0xa0, 0x19) => { let s = self.cstr(b); self.put(a, &s, true); v = a; }
            (0xa0, 0x1a) => { let mut s = self.cstr(b); s.resize(c as usize, 0); self.put(a, &s, false); v = a; }
            (0xa0, 0x1b) => { let s = self.cstr(a); self.cyc += s.len() as u64 * 6; v = s.len() as u32; }
            (0xa0, 0x20) => { let (x, y) = (self.cstr(a), self.cstr(b)); v = x.iter().position(|k| y.contains(k)).map_or(0, |i| a + i as u32); }
            (0xa0, 0x25) => v = (a as u8).to_ascii_uppercase() as u32,
            (0xa0, 0x28) => { for i in 0..b { self.write8(a.wrapping_add(i), 0); } self.cyc += b as u64 * 4; v = a; }
            (0xa0, 0x2a) => { if a != 0 { for i in 0..c { let x = self.read8(b.wrapping_add(i)); self.write8(a.wrapping_add(i), x); } } self.cyc += c as u64 * 6; v = a; }
            (0xa0, 0x2b) => { for i in 0..c { self.write8(a.wrapping_add(i), b as u8); } self.cyc += c as u64 * 4; v = a; }
            (0xa0, 0x2f) => v = self.random(),
            (0xa0, 0x39) | (0xa0, 0x44) | (0xa0, 0x70) | (0xa0, 0x72) => {}
            (0xa0, 0x49) => { self.gpu.gp0(a); v = 0; }
            (0xa0, 0xab) | (0xa0, 0xac) => { // _card_info, _card_load
                let s = (a >> 4 & 1) as usize;
                let spec = if self.bios.cards[s].is_none() { 0x100 } else if f == 0xab && !self.bios.card_seen { self.bios.card_seen = true; 0x2000 } // just put in
                    else if f == 0xac && !self.bios.cards[s].as_ref().unwrap().starts_with(b"MC") { 0x2000 } // not formatted
                    else { 4 };
                self.card(0xf400_0001, spec); v = 1;
            }
            (0xa0, 0xad) => {}
            (0xb0, 0x07) => self.deliver(a, b),
            (0xb0, 0x08) => {
                v = !0;
                if let Some(i) = self.bios.events.iter().position(|e| e.state == 0) {
                    self.bios.events[i] = Event { class: a, spec: b, mode: c, func: d, state: 0x1000 };
                    v = 0xf100_0000 | i as u32;
                }
            }
            (0xb0, 0x09) => { self.bios.events[(a & 15) as usize].state = 0; v = 1; }
            (0xb0, 0x0a) | (0xb0, 0x0b) => {
                let e = &mut self.bios.events[(a & 15) as usize];
                v = (e.state == 0x4000) as u32;
                if v == 1 { e.state = 0x2000; }
                else if f == 0x0a && e.state == 0x2000 { return; } // WaitEvent: try again until it is delivered
            }
            (0xb0, 0x0c) => { let e = &mut self.bios.events[(a & 15) as usize]; if e.state != 0 { e.state = 0x2000; } v = 1; }
            (0xb0, 0x0d) => { let e = &mut self.bios.events[(a & 15) as usize]; if e.state != 0 { e.state = 0x1000; } v = 1; }
            (0xb0, 0x12) => { self.bios.pad_buf = [(a, b), (c, d)]; v = 1; }
            (0xb0, 0x13) => { self.bios.pad_on = true; self.bios.pad_ack = true; self.imask |= 1; self.sr |= 0x401; v = 1; }
            // The stop calls leave interrupts enabled. The game relies on it: its shutdown code (0x8001ffa0)
            // disables them twice, calls StopPAD, then waits for CD interrupts.
            (0xb0, 0x14) => { self.bios.pad_on = false; self.sr |= 0x401; }
            (0xb0, 0x17) => { self.exc_return(); return; }
            (0xb0, 0x18) => self.bios.hook = 0,
            (0xb0, 0x19) => self.bios.hook = a,
            (0xb0, 0x3f) => { let s = self.cstr(a); self.bios.tty.push_str(&String::from_utf8_lossy(&s)); self.bios.tty.push('\n'); }
            (0xb0, 0x4a) => v = 1,
            (0xb0, 0x4c) => { self.sr |= 0x401; v = 1; }
            (0xb0, 0x4b) => { self.imask |= 1; v = 1; }
            (0xb0, 0x4e) | (0xb0, 0x4f) => { // _card_write, _card_read (port, sector, buffer)
                let s = (a >> 4 & 1) as usize; let o = (b as usize & 0x3ff) * 128;
                let mut spec = 4;
                match self.bios.cards[s].take() {
                    None => spec = 0x100,
                    Some(mut m) => {
                        if c != 0 { for k in 0..128 {
                            if f == 0x4e { m[o + k] = self.read8(c + k as u32) } else { self.write8(c + k as u32, m[o + k]) }
                        } }
                        if f == 0x4e { self.bios.card_dirty = true; }
                        self.bios.cards[s] = Some(m);
                    }
                }
                self.card(0xf000_0011, spec); v = 1;
            }
            (0xb0, 0x50) => self.bios.card_seen = true,
            (0xb0, 0x5b) => { v = self.bios.pad_ack as u32; self.bios.pad_ack = a != 0; }
            (0xb0, 0x56) => { self.ram_w32(0x218, 0x8000_0300); v = 0x8000_0200; } // GetC0Table: point the patcher at unused memory
            (0xc0, 0x0a) => { let i = (a & 3) as usize; v = self.bios.rcnt_ack[i] as u32; self.bios.rcnt_ack[i] = b != 0; }
            _ => { if self.bios.unknown.len() < 64 { self.bios.unknown.push((table, f, ra)); } v = 0; }
        }
        self.r[2] = v;
        self.pc = ra;
        self.npc = ra.wrapping_add(4);
    }
    fn put(&mut self, a: u32, s: &[u8], z: bool) {
        for (i, x) in s.iter().enumerate() { self.write8(a + i as u32, *x); }
        if z { self.write8(a + s.len() as u32, 0); }
        self.cyc += s.len() as u64 * 6;
    }
}
/// A freshly formatted 128 KiB memory card.
pub fn blank_card() -> Vec<u8> {
    let mut c = vec![0u8; 128 * 1024];
    c[0] = b'M'; c[1] = b'C'; c[127] = 0x0e;
    for i in 1..16 { let f = &mut c[i * 128..(i + 1) * 128]; f[0] = 0xa0; f[8] = 0xff; f[9] = 0xff; f[127] = 0xa0; }
    for i in 16..36 { let f = &mut c[i * 128..(i + 1) * 128]; f[..4].fill(0xff); f[8] = 0xff; f[9] = 0xff; }
    let (a, b) = c.split_at_mut(63 * 128); b[..128].copy_from_slice(&a[..128]);
    c
}
