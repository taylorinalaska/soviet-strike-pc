//! Sound unit: 24 ADPCM voices, envelopes, noise and reverb at 44.1 kHz.
#[derive(Clone, Copy, Default, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
struct Voice { addr: u32, rep: u32, pos: u32, buf: [i16; 28], hist: [i32; 2], tail: [i16; 3], env: i32, phase: u8, wait: u32, vol: [Vol; 2], out: i32, flags: u8 }
#[derive(Clone, Copy, Default, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
struct Vol { reg: u16, level: i32, wait: u32 }
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Spu { regs: Vec<u16>, pub ram: Vec<u8>, v: [Voice; 24], main: [Vol; 2], taddr: u32, endx: u32, noise: i32, noise_t: i32, rev: u32, tick: bool, rev_out: [i32; 2], rev_in: [i32; 2], pub irq: bool, irq_flag: bool, cap: u32, gauss: Vec<i32> }

/// Envelope step shared by voices and sweeps: returns (cycles to wait, change).
fn step(rate: u32, down: bool, exp: bool, lvl: i32) -> (u32, i32) {
    let (sh, st) = (rate >> 2, (rate & 3) as i32);
    let mut d = if down { -8 + st } else { 7 - st };
    let mut w = 1u32 << sh.saturating_sub(11);
    d <<= 11u32.saturating_sub(sh);
    if exp && !down && lvl > 0x6000 { w *= 4; }
    if exp && down { d = d * lvl >> 15; }
    (w, d)
}
impl Vol {
    fn run(&mut self) -> i32 {
        if self.reg & 0x8000 == 0 { self.level = ((self.reg << 1) as i16) as i32; return self.level; }
        if self.wait > 1 { self.wait -= 1; return self.level; }
        let (w, d) = step((self.reg & 0x7f) as u32, self.reg & 0x2000 != 0, self.reg & 0x4000 != 0, self.level);
        self.wait = w; self.level = (self.level + d).clamp(0, 0x7fff);
        self.level
    }
}
impl Spu {
    /// What differs from another chip, if anything. How a transfer is made (two bits of the control register) does not matter.
    pub fn differs(&self, o: &Spu) -> Option<String> {
        for (k, (a, b)) in self.regs.iter().zip(&o.regs).enumerate() {
            let m = if k == 0xd5 { !0x30 } else { !0 };
            if a & m != b & m { return Some(format!("register {k:x} is {a:x} / {b:x}")); }
        }
        if let Some(k) = self.ram.iter().zip(&o.ram).position(|(a, b)| a != b) { return Some(format!("memory at {k:x}")); }
        if let Some(k) = (0..24).find(|k| self.v[*k] != o.v[*k]) { return Some(format!("voice {k}: {:?} / {:?}", self.v[k], o.v[k])); }
        if self.main != o.main || self.taddr != o.taddr || self.endx != o.endx || self.rev != o.rev || self.irq != o.irq || self.irq_flag != o.irq_flag { return Some("volume, place, ends or alarm".into()); }
        None
    }
    pub fn new() -> Spu {
        // Interpolation kernel: the hardware table is a windowed Gaussian that sums to about 0x7f80.
        let mut g = vec![0i32; 512];
        for (i, e) in g.iter_mut().enumerate() {
            let x = (511 - i) as f64 / 256.0 + 1.0 / 512.0;
            let s = (std::f64::consts::PI * x * 2.048 / 2.0).sin() / x;
            let w = (0.42 + 0.5 * (std::f64::consts::PI * x / 2.0).cos() + 0.08 * (std::f64::consts::PI * x).cos()).max(0.0);
            *e = (s * w * 1e6) as i32;
        }
        for i in 0..128 { // normalise each phase
            let idx = [i, 255 - i, 256 + i, 511 - i];
            let sum: i64 = idx.iter().map(|k| g[*k] as i64).sum();
            for k in idx { g[k] = (g[k] as i64 * 0x7f80 / sum) as i32; }
        }
        Spu { regs: vec![0; 512], ram: vec![0; 0x80000], v: [Voice::default(); 24], main: Default::default(), taddr: 0, endx: 0, noise: 1, noise_t: 0, rev: 0, tick: false,
            rev_out: [0; 2], rev_in: [0; 2], irq: false, irq_flag: false, cap: 0, gauss: g }
    }
    fn ctrl(&self) -> u16 { self.regs[0xd5] }
    fn bits(&self, r: usize) -> u32 { self.regs[r] as u32 | (self.regs[r + 1] as u32) << 16 }
    pub fn read(&self, a: u32) -> u16 {
        let r = (a / 2) as usize & 511;
        match r {
            0..=0xbf if r % 8 == 6 => self.v[r / 8].env as u16,
            0xce => self.endx as u16, 0xcf => (self.endx >> 16) as u16,
            0xd7 => self.ctrl() & 0x3f | (self.irq_flag as u16) << 6 | (self.ctrl() & 0x20) << 2 | ((self.cap >= 0x200) as u16) << 11,
            _ => self.regs[r],
        }
    }
    pub fn write(&mut self, a: u32, v: u16) {
        let r = (a / 2) as usize & 511;
        self.regs[r] = v;
        match r {
            0..=0xbf => { let k = r / 8; match r % 8 {
                0 | 1 => { self.v[k].vol[r % 8].reg = v; self.v[k].vol[r % 8].wait = 0; }
                6 => self.v[k].env = v as i16 as i32,
                7 => self.v[k].rep = v as u32 * 8,
                _ => {}
            } }
            0xc0 | 0xc1 => { self.main[r - 0xc0].reg = v; self.main[r - 0xc0].wait = 0; }
            0xc4 | 0xc5 => for k in 0..16 { let n = k + (r - 0xc4) * 16; if v >> k & 1 != 0 && n < 24 { self.key_on(n); } },
            0xc6 | 0xc7 => for k in 0..16 { let n = k + (r - 0xc6) * 16; if v >> k & 1 != 0 && n < 24 && self.v[n].phase != 0 { self.v[n].phase = 4; self.v[n].wait = 0; } },
            0xd1 => self.rev = v as u32 * 8,
            0xd3 => self.taddr = v as u32 * 8,
            0xd4 => { let t = self.taddr; self.ram_w(t, v); self.taddr = (t + 2) & 0x7ffff; }
            0xd5 => if v & 0x40 == 0 { self.irq_flag = false; },
            _ => {}
        }
    }
    fn ram_w(&mut self, a: u32, v: u16) { self.check(a, 2); let o = (a & 0x7fffe) as usize; self.ram[o..o + 2].copy_from_slice(&v.to_le_bytes()); }
    fn check(&mut self, a: u32, n: u32) {
        let i = self.regs[0xd2] as u32 * 8;
        if self.ctrl() & 0x8040 == 0x8040 && !self.irq_flag && i >= a && i < a + n { self.irq_flag = true; self.irq = true; }
    }
    pub fn dma_write(&mut self, w: u32) { for v in [w as u16, (w >> 16) as u16] { let t = self.taddr; self.ram_w(t, v); self.taddr = (t + 2) & 0x7ffff; } }
    pub fn dma_read(&mut self) -> u32 { let o = (self.taddr & 0x7fffc) as usize; self.taddr = (self.taddr + 4) & 0x7ffff; u32::from_le_bytes(self.ram[o..o + 4].try_into().unwrap()) }
    fn key_on(&mut self, n: usize) {
        let a = self.regs[n * 8 + 3] as u32 * 8;
        let v = &mut self.v[n];
        *v = Voice { addr: a, rep: a, vol: v.vol, phase: 1, ..Default::default() };
        self.endx &= !(1 << n);
        self.block(n);
    }
    fn block(&mut self, n: usize) {
        let a = self.v[n].addr & 0x7fff0;
        self.check(a, 16);
        let b: [u8; 16] = self.ram[a as usize..a as usize + 16].try_into().unwrap();
        let v = &mut self.v[n];
        v.tail = [v.buf[25], v.buf[26], v.buf[27]];
        let (sh, f) = ((b[0] & 15) as i32, (b[0] >> 4 & 7).min(4) as usize);
        let sh = if sh > 12 { 9 } else { sh };
        let (k0, k1) = ([0, 60, 115, 98, 122][f], [0, 0, -52, -55, -60][f]);
        for i in 0..28 {
            let q = (b[2 + i / 2] >> (i % 2 * 4) & 15) as i32;
            let s = (((q << 28 >> 16) >> sh) + ((v.hist[0] * k0 + v.hist[1] * k1 + 32) >> 6)).clamp(-32768, 32767);
            v.hist = [s, v.hist[0]];
            v.buf[i] = s as i16;
        }
        v.flags = b[1];
        if v.flags & 4 != 0 { v.rep = a; }
        v.addr = a + 16;
    }
    fn envelope(&mut self, n: usize) {
        let (lo, hi) = (self.regs[n * 8 + 4] as u32, self.regs[n * 8 + 5] as u32);
        let v = &mut self.v[n];
        if v.wait > 1 { v.wait -= 1; return; }
        let sus = (((lo & 15) + 1) * 0x800) as i32;
        let (w, d) = match v.phase {
            1 => step(lo >> 8 & 0x7f, false, lo & 0x8000 != 0, v.env),
            2 => step((lo >> 4 & 15) * 4, true, true, v.env),
            3 => step(hi >> 6 & 0x7f, hi & 0x4000 != 0, hi & 0x8000 != 0, v.env),
            4 => step((hi & 31) * 4, true, hi & 0x20 != 0, v.env),
            _ => return,
        };
        v.wait = w;
        v.env = (v.env + d).clamp(0, 0x7fff);
        match v.phase { 1 if v.env >= 0x7fff => v.phase = 2, 2 if v.env <= sus => v.phase = 3, 4 if v.env <= 0 => v.phase = 0, _ => {} }
    }
    pub fn sample(&mut self, cd: [i16; 2]) -> [i16; 2] {
        // Noise generator
        let c = self.ctrl();
        self.noise_t -= 4 + (c >> 8 & 3) as i32;
        if self.noise_t < 0 {
            let p = (self.noise >> 15 ^ self.noise >> 12 ^ self.noise >> 11 ^ self.noise >> 10 ^ 1) & 1;
            self.noise = (self.noise << 1 | p) & 0xffff;
            while self.noise_t < 0 { self.noise_t += 0x20000 >> (c >> 10 & 15); }
        }
        let (pmon, non, eon) = (self.bits(0xc8), self.bits(0xca), self.bits(0xcc));
        let (mut l, mut r, mut rl, mut rr) = (0i32, 0i32, 0i32, 0i32);
        for n in 0..24 {
            if self.v[n].phase == 0 { self.v[n].out = 0; continue; }
            let v = self.v[n];
            let i = (v.pos >> 12) as usize;
            let at = |k: i32| if k < 0 { v.tail[(3 + k) as usize] as i32 } else { v.buf[k as usize] as i32 };
            let s = if non >> n & 1 != 0 { self.noise as i16 as i32 } else {
                let g = (v.pos >> 4 & 255) as usize; let i = i as i32;
                (self.gauss[255 - g] * at(i - 3) >> 15) + (self.gauss[511 - g] * at(i - 2) >> 15) + (self.gauss[256 + g] * at(i - 1) >> 15) + (self.gauss[g] * at(i) >> 15)
            };
            let o = s * v.env >> 15;
            self.v[n].out = o;
            let vl = self.v[n].vol[0].run(); let vr = self.v[n].vol[1].run();
            let (a, b) = (o * vl >> 15, o * vr >> 15);
            l += a; r += b;
            if eon >> n & 1 != 0 { rl += a; rr += b; }
            self.envelope(n);
            let mut p = self.regs[n * 8 + 2] as i32;
            if n > 0 && pmon >> n & 1 != 0 { p = (p as i16 as i32 * (self.v[n - 1].out + 0x8000) >> 15) & 0xffff; }
            self.v[n].pos += p.min(0x4000) as u32;
            while self.v[n].pos >= 28 << 12 {
                self.v[n].pos -= 28 << 12;
                if self.v[n].flags & 1 != 0 {
                    self.endx |= 1 << n;
                    self.v[n].addr = self.v[n].rep;
                    if self.v[n].flags & 2 == 0 && non >> n & 1 == 0 { self.v[n].env = 0; self.v[n].phase = 0; }
                }
                self.block(n);
            }
        }
        if c & 0x4000 == 0 { l = 0; r = 0; }
        if c & 1 != 0 {
            let vl = self.regs[0xd8] as i16 as i32; let vr = self.regs[0xd9] as i16 as i32;
            let (a, b) = (cd[0] as i32 * vl >> 15, cd[1] as i32 * vr >> 15);
            l += a; r += b;
            if c & 4 != 0 { rl += a; rr += b; }
        }
        // Capture buffers, also used as a sound interrupt clock
        self.cap = (self.cap + 2) & 0x3ff;
        let (cp, o1, o3) = (self.cap, self.v[1].out as u16, self.v[3].out as u16);
        for (b, x) in [(0, cd[0] as u16), (0x400, cd[1] as u16), (0x800, o1), (0xc00, o3)] { self.ram_w(b + cp, x); }
        // Reverb runs at half rate
        self.tick ^= true;
        if self.tick { self.rev_in = [rl.clamp(-32768, 32767), rr.clamp(-32768, 32767)]; self.reverb(); }
        l += self.rev_out[0]; r += self.rev_out[1];
        let (ml, mr) = (self.main[0].run(), self.main[1].run());
        let f = |x: i32, m: i32| ((x.clamp(-32768, 32767) * m) >> 15).clamp(-32768, 32767) as i16;
        [f(l, ml), f(r, mr)]
    }
    fn reverb(&mut self) {
        let base = self.regs[0xd1] as u32 * 8;
        let size = 0x80000 - base;
        let cur = self.rev;
        let g = |s: &Spu, i: usize| s.regs[0xe0 + i] as i16 as i32;
        let ad = |s: &Spu, i: usize, off: i64| -> u32 { let o = s.regs[0xe0 + i] as i64 * 8 + off + (cur - base) as i64; base + o.rem_euclid(size as i64) as u32 };
        let rd = |s: &Spu, a: u32| i16::from_le_bytes([s.ram[(a & 0x7fffe) as usize], s.ram[(a & 0x7fffe) as usize + 1]]) as i32;
        let en = self.ctrl() & 0x80 != 0;
        // register indices: 0 dAPF1,1 dAPF2,2 vIIR,3-6 vCOMB1-4,7 vWALL,8 vAPF1,9 vAPF2,10 mLSAME,11 mRSAME,12-15 comb1/2 L/R,16 dLSAME,17 dRSAME,18 mLDIFF,19 mRDIFF,20-23 comb3/4,24 dLDIFF,25 dRDIFF,26 mLAPF1,27 mRAPF1,28 mLAPF2,29 mRAPF2,30 vLIN,31 vRIN
        let sat = |x: i32| x.clamp(-32768, 32767);
        let inp = [self.rev_in[0] * g(self, 30) >> 15, self.rev_in[1] * g(self, 31) >> 15];
        if en {
            for (m, d, i) in [(10, 16, 0), (11, 17, 1), (18, 25, 0), (19, 24, 1)] {
                let prev = rd(self, ad(self, m, -2));
                let x = sat(inp[i] + (rd(self, ad(self, d, 0)) * g(self, 7) >> 15));
                let v = sat(((x - prev) as i64 * g(self, 2) as i64 >> 15) as i32 + prev);
                let a = ad(self, m, 0); self.ram_w(a, v as i16 as u16);
            }
        }
        let vol = [self.regs[0xc2] as i16 as i32, self.regs[0xc3] as i16 as i32];
        for c in 0..2 {
            let mut o = 0;
            for (k, m) in [12, 14, 20, 22].into_iter().enumerate() { o += rd(self, ad(self, m + c, 0)) * g(self, 3 + k) >> 15; }
            let mut o = sat(o);
            for (m, d, v) in [(26, 0, 8), (28, 1, 9)] {
                let off = -(self.regs[0xe0 + d] as i64 * 8);
                let del = rd(self, ad(self, m + c, off));
                let x = sat(o - (del * g(self, v) >> 15));
                if en { let a = ad(self, m + c, 0); self.ram_w(a, x as i16 as u16); }
                o = sat((x * g(self, v) >> 15) + del);
            }
            self.rev_out[c] = o * vol[c] >> 15;
        }
        self.rev = if cur + 2 >= 0x80000 { base } else { cur + 2 };
    }
}
