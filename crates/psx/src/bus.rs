//! Memory map, DMA, timers and device scheduling.
use crate::{Machine, LINES, LINE_CYC};

#[derive(Default, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Chan { pub madr: u32, pub bcr: u32, pub chcr: u32, pub done_at: Option<u64>, pub waiting: bool }
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Dma { pub ch: [Chan; 7], pub dpcr: u32, pub dicr: u32 }
#[derive(Default, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Timer { pub count: u32, pub mode: u32, pub target: u32, last: u64, fired: bool }

impl Machine {
    pub fn irq(&mut self, n: u32) { self.istat |= 1 << n; }

    pub(crate) fn tick(&mut self) {
        self.next_tick = self.cyc + 96;
        while self.cyc >= self.next_line {
            self.next_line += LINE_CYC;
            self.line += 1;
            self.gpu.line = self.line as u32;
            if self.line == 240 {
                self.gpu.vblank = true;
                self.frame += 1;
                self.irq(0);
            }
            if self.line == LINES { self.line = 0; self.gpu.line = 0; self.gpu.vblank = false; self.gpu.field ^= true; }
        }
        while self.cyc >= self.next_sample {
            self.next_sample += 768;
            let cd = self.cd.next_audio();
            let s = self.spu.sample(cd);
            if self.audio.len() < 1 << 20 { self.audio.push(s); }
            if std::mem::take(&mut self.spu.irq) { self.irq(9); }
        }
        for i in 0..3 { self.timer_sync(i); }
        self.cd.tick(self.cyc);
        if std::mem::take(&mut self.cd.irq) { self.irq(2); }
        for c in 0..7 {
            if self.dma.ch[c].waiting { self.dma_run(c); }
            if self.dma.ch[c].done_at.is_some_and(|t| self.cyc >= t) {
                self.dma.ch[c].done_at = None;
                self.dma.ch[c].chcr &= !0x1100_0000;
                if self.dma.dicr >> (16 + c) & 1 != 0 {
                    let was = self.dicr_master();
                    self.dma.dicr |= 1 << (24 + c);
                    if !was && self.dicr_master() { self.irq(3); }
                }
            }
        }
    }
    fn dicr_master(&self) -> bool {
        let d = self.dma.dicr;
        d >> 15 & 1 != 0 || (d >> 23 & 1 != 0 && (d >> 16 & d >> 24 & 0x7f) != 0)
    }

    fn timer_clock(&self, i: usize) -> u64 {
        let m = self.timers[i].mode;
        match i {
            0 if m >> 8 & 1 != 0 => self.cyc * 11 / 7 / self.gpu.dot_div() as u64,
            1 if m >> 8 & 1 != 0 => self.frame * LINES + self.line, // monotonic enough: resynced below
            2 if m >> 9 & 1 != 0 => self.cyc / 8,
            _ => self.cyc,
        }
    }
    fn timer_sync(&mut self, i: usize) {
        let now = if i == 1 && self.timers[1].mode >> 8 & 1 != 0 { self.cyc / LINE_CYC } else { self.timer_clock(i) };
        let t = &mut self.timers[i];
        let mut d = now.saturating_sub(t.last);
        t.last = now;
        if i == 2 && t.mode & 1 != 0 && matches!(t.mode >> 1 & 3, 0 | 3) { return; }
        let mut fire = false;
        while d > 0 {
            let to_target = if t.count < t.target { t.target - t.count } else { 0x10000 - t.count + t.target };
            let lim = to_target.min(0x10000 - t.count).max(1) as u64;
            if d < lim { t.count += d as u32; break; }
            d -= lim;
            t.count += lim as u32;
            if t.count == t.target {
                t.mode |= 0x800;
                if t.mode & 0x10 != 0 { fire = true; }
                if t.mode & 8 != 0 { t.count = 0; if t.target == 0 { break; } }
            }
            if t.count >= 0x10000 { t.count = 0; t.mode |= 0x1000; if t.mode & 0x20 != 0 { fire = true; } }
        }
        if fire && (t.mode & 0x40 != 0 || !t.fired) { t.fired = true; self.irq(4 + i as u32); }
    }

    fn dma_start(&mut self, c: usize) {
        self.dma.ch[c].waiting = true;
        self.dma_run(c);
    }
    fn dma_run(&mut self, c: usize) {
        let ch = self.dma.ch[c];
        let (bs, bn) = (ch.bcr & 0xffff, ch.bcr >> 16);
        let bs = if bs == 0 { 0x10000 } else { bs };
        let words = if ch.chcr >> 9 & 3 == 0 { bs } else { bs * bn.max(1) };
        let mut a = ch.madr & 0x1f_fffc;
        let mut cost = words as u64;
        match c {
            0 => { let v = self.dma_read(a, words); self.mdec.input(&v); a += words * 4; cost = words as u64 * 2; }
            1 => {
                if self.mdec.available() < words as usize { return; }
                for k in 0..words { let w = self.mdec.output(); self.ram_w32(a + k * 4, w); }
                a += words * 4;
                cost = words as u64 * 9; // roughly real decode speed
            }
            2 => match ch.chcr >> 9 & 3 {
                2 => {
                    let mut n = 0u32;
                    cost = 0;
                    loop {
                        let h = self.ram_r32(a);
                        let len = h >> 24;
                        for k in 0..len { let w = self.ram_r32(a + 4 + k * 4); self.gpu.gp0(w); }
                        cost += 1 + len as u64;
                        n += 1;
                        if h & 0x80_0000 != 0 || n > 200_000 { a = 0xff_ffff; break; }
                        a = h & 0x1f_fffc;
                    }
                    cost += self.gpu.take_cost();
                }
                _ if ch.chcr & 1 != 0 => { for w in self.dma_read(a, words) { self.gpu.gp0(w); } a += words * 4; cost += self.gpu.take_cost(); }
                _ => { for k in 0..words { let w = self.gpu.read(); self.ram_w32(a + k * 4, w); } a += words * 4; }
            },
            3 => { for k in 0..words { let w = self.cd.data32(); self.ram_w32(a + k * 4, w); } a += words * 4; cost *= 20; }
            4 => {
                if ch.chcr & 1 != 0 { for w in self.dma_read(a, words) { self.spu.dma_write(w); } }
                else { for k in 0..words { let w = self.spu.dma_read(); self.ram_w32(a + k * 4, w); } }
                a += words * 4;
                cost *= 4;
            }
            6 => {
                for k in 0..words {
                    let v = if k == words - 1 { 0xff_ffff } else { a.wrapping_sub(4) & 0x1f_ffff };
                    self.ram_w32(a, v);
                    a = a.wrapping_sub(4) & 0x1f_fffc;
                }
            }
            _ => {}
        }
        let ch = &mut self.dma.ch[c];
        ch.waiting = false;
        if ch.chcr >> 9 & 3 != 0 { ch.madr = a; ch.bcr &= 0xffff; }
        ch.done_at = Some(self.cyc + cost);
        self.next_tick = self.next_tick.min(self.cyc + cost);
    }
    fn dma_read(&self, a: u32, n: u32) -> Vec<u32> { (0..n).map(|k| self.ram_r32(a + k * 4)).collect() }
    #[inline] pub fn ram_r32(&self, a: u32) -> u32 { let o = (a & 0x1f_fffc) as usize; u32::from_le_bytes(self.ram[o..o + 4].try_into().unwrap()) }
    #[inline] pub fn ram_w32(&mut self, a: u32, v: u32) { let o = (a & 0x1f_fffc) as usize; self.ram[o..o + 4].copy_from_slice(&v.to_le_bytes()); }

    pub fn read32(&mut self, a: u32) -> u32 {
        let p = a & 0x1fff_ffff;
        if p < 0x80_0000 { self.cyc += 4; return self.ram_r32(p); }
        if p & !0x3ff == 0x1f80_0000 { let o = (p & 0x3fc) as usize; return u32::from_le_bytes(self.scratch[o..o + 4].try_into().unwrap()); }
        self.io_read(p, 4)
    }
    pub fn read16(&mut self, a: u32) -> u16 {
        let p = a & 0x1fff_ffff;
        if p < 0x80_0000 { self.cyc += 4; let o = (p & 0x1f_fffe) as usize; return u16::from_le_bytes([self.ram[o], self.ram[o + 1]]); }
        if p & !0x3ff == 0x1f80_0000 { let o = (p & 0x3fe) as usize; return u16::from_le_bytes([self.scratch[o], self.scratch[o + 1]]); }
        self.io_read(p, 2) as u16
    }
    pub fn read8(&mut self, a: u32) -> u8 {
        let p = a & 0x1fff_ffff;
        if p < 0x80_0000 { self.cyc += 4; return self.ram[(p & 0x1f_ffff) as usize]; }
        if p & !0x3ff == 0x1f80_0000 { return self.scratch[(p & 0x3ff) as usize]; }
        self.io_read(p, 1) as u8
    }
    pub fn write32(&mut self, a: u32, v: u32) {
        let p = a & 0x1fff_ffff;
        if self.journal.is_some() { self.note(p, 4); }
        if p < 0x80_0000 { self.ram_w32(p, v); return; }
        if p & !0x3ff == 0x1f80_0000 { let o = (p & 0x3fc) as usize; self.scratch[o..o + 4].copy_from_slice(&v.to_le_bytes()); return; }
        self.io_write(p, v, 4)
    }
    pub fn write16(&mut self, a: u32, v: u16) {
        let p = a & 0x1fff_ffff;
        if self.journal.is_some() { self.note(p, 2); }
        if p < 0x80_0000 { let o = (p & 0x1f_fffe) as usize; self.ram[o..o + 2].copy_from_slice(&v.to_le_bytes()); return; }
        if p & !0x3ff == 0x1f80_0000 { let o = (p & 0x3fe) as usize; self.scratch[o..o + 2].copy_from_slice(&v.to_le_bytes()); return; }
        self.io_write(p, v as u32, 2)
    }
    pub fn write8(&mut self, a: u32, v: u8) {
        let p = a & 0x1fff_ffff;
        if self.journal.is_some() { self.note(p, 1); }
        if p < 0x80_0000 { self.ram[(p & 0x1f_ffff) as usize] = v; return; }
        if p & !0x3ff == 0x1f80_0000 { self.scratch[(p & 0x3ff) as usize] = v; return; }
        self.io_write(p, v as u32, 1)
    }

    fn note(&mut self, p: u32, n: u32) {
        for q in p..p + n {
            let old = if p < 0x80_0000 { self.ram[(q & 0x1f_ffff) as usize] } else if p & !0x3ff == 0x1f80_0000 { self.scratch[(q & 0x3ff) as usize] } else { self.touched_io = true; return };
            if let Some((w, list)) = &mut self.watch { if q & 0x1f_fffc == *w & 0x1f_fffc { list.push((self.pc, self.r[31], q)); } }
            self.journal.as_mut().unwrap().push((if p < 0x80_0000 { q & 0x1f_ffff } else { q }, old));
        }
    }

    fn io_read(&mut self, p: u32, n: u32) -> u32 {
        self.give_up_if_trial();
        self.cyc += 3;
        self.touched_io = true;
        match p {
            0x1f80_1040 => 0xff,
            0x1f80_1044 => 5,
            0x1f80_1048..=0x1f80_105e => 0,
            0x1f80_1070 => self.istat,
            0x1f80_1072 => 0,
            0x1f80_1074 => self.imask,
            0x1f80_1076 => 0,
            0x1f80_1080..=0x1f80_10ef => {
                let c = self.dma.ch[(p >> 4 & 7) as usize];
                let v = match p & 0xc { 0 => c.madr, 4 => c.bcr, _ => c.chcr };
                v >> ((p & 3) * 8)
            }
            0x1f80_10f0 => self.dma.dpcr,
            0x1f80_10f4..=0x1f80_10f7 => (self.dma.dicr & 0x7fff_ffff | (self.dicr_master() as u32) << 31) >> ((p & 3) * 8),
            0x1f80_1100..=0x1f80_112f => {
                let i = (p >> 4 & 3) as usize;
                self.timer_sync(i);
                let t = &mut self.timers[i];
                match p & 0xf { 0 => t.count & 0xffff, 4 => { let m = t.mode | 0x400; t.mode &= !0x1800; m } 8 => t.target, _ => 0 }
            }
            0x1f80_1800..=0x1f80_1803 => {
                if p == 0x1f80_1802 && n > 1 { let mut v = 0; for k in 0..n { v |= (self.cd.data8() as u32) << (8 * k); } v } else { self.cd.read(p & 3) as u32 }
            }
            0x1f80_1810 => self.gpu.read(),
            0x1f80_1814 => self.gpu.stat(),
            0x1f80_1820 => self.mdec.output(),
            0x1f80_1824 => self.mdec.stat(),
            0x1f80_1c00..=0x1f80_1fff => { let v = self.spu.read(p & 0x3fe) as u32; if n == 4 { v | (self.spu.read((p & 0x3fe) + 2) as u32) << 16 } else { v } }
            _ => 0,
        }
    }
    fn io_write(&mut self, p: u32, v: u32, n: u32) {
        self.give_up_if_trial();
        match p {
            0x1f80_1070 => self.istat &= v,
            0x1f80_1074 => self.imask = v & 0x7ff,
            0x1f80_1080..=0x1f80_10ef => {
                let c = (p >> 4 & 7) as usize;
                match p & 0xf {
                    0 => self.dma.ch[c].madr = v & 0xff_ffff,
                    4 => if n == 2 { let b = &mut self.dma.ch[c].bcr; *b = *b & !0xffff | v } else { self.dma.ch[c].bcr = v },
                    6 => { let b = &mut self.dma.ch[c].bcr; *b = *b & 0xffff | v << 16 }
                    8 => {
                        self.dma.ch[c].chcr = v;
                        if v >> 24 & 1 != 0 { if v >> 9 & 3 != 0 || v >> 28 & 1 != 0 { self.dma_start(c) } }
                        else { self.dma.ch[c].waiting = false; self.dma.ch[c].done_at = None; }
                    }
                    _ => {}
                }
            }
            0x1f80_10f0 => self.dma.dpcr = v,
            0x1f80_10f4 => self.dma.dicr = v & 0xff_803f | self.dma.dicr & 0x7f00_0000 & !v,
            0x1f80_10f6 => self.dma.dicr = self.dma.dicr & 0xffff | (v & 0xff) << 16 | self.dma.dicr & 0x7f00_0000 & !(v << 16),
            0x1f80_1100..=0x1f80_112f => {
                let i = (p >> 4 & 3) as usize;
                self.timer_sync(i);
                let t = &mut self.timers[i];
                match p & 0xf { 0 => t.count = v & 0xffff, 4 => { t.mode = v & 0x3ff; t.count = 0; t.fired = false; } 8 => t.target = v & 0xffff, _ => {} }
                let now = if i == 1 && self.timers[1].mode >> 8 & 1 != 0 { self.cyc / LINE_CYC } else { self.timer_clock(i) };
                self.timers[i].last = now;
            }
            0x1f80_1800..=0x1f80_1803 => { let c = self.cyc; self.cd.write(p & 3, v as u8, c); }
            0x1f80_1810 => { self.gpu.gp0(v); self.gpu.take_cost(); }
            0x1f80_1814 => self.gpu.gp1(v),
            0x1f80_1820 => self.mdec.input(&[v]),
            0x1f80_1824 => self.mdec.control(v),
            0x1f80_1c00..=0x1f80_1fff => {
                self.spu.write(p & 0x3fe, v as u16);
                if n == 4 { self.spu.write((p & 0x3fe) + 2, (v >> 16) as u16); }
            }
            _ => {}
        }
    }
}
