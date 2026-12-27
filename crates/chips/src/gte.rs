//! Geometry coprocessor (COP2).
#[derive(Default, Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Gte {
    v: [[i16; 3]; 3], rgbc: [u8; 4], otz: u16, ir: [i16; 4], sxy: [[i16; 2]; 3], sz: [u16; 4], rgb: [[u8; 4]; 3], res1: u32,
    mac: [i32; 4], lzcs: u32,
    rt: [[i16; 3]; 3], tr: [i32; 3], l: [[i16; 3]; 3], bk: [i32; 3], lc: [[i16; 3]; 3], fc: [i32; 3],
    ofx: i32, ofy: i32, h: u16, dqa: i16, dqb: i32, zsf3: i16, zsf4: i16, flag: u32,
    /// The screen places again, unrounded, with their depth in map units.
    #[serde(skip)]
    pub exact: [[f32; 3]; 3],
}
fn lo(v: u32) -> i16 { v as i16 }
fn hi(v: u32) -> i16 { (v >> 16) as i16 }
fn pk(a: i16, b: i16) -> u32 { a as u16 as u32 | (b as u16 as u32) << 16 }
fn unr(i: usize) -> u32 { (((0x40000 / (i as i32 + 0x100)) + 1) / 2 - 0x101).max(0) as u32 }

impl Gte {
    pub fn read_data(&self, i: usize) -> u32 {
        match i {
            0 | 2 | 4 => pk(self.v[i / 2][0], self.v[i / 2][1]),
            1 | 3 | 5 => self.v[i / 2][2] as i32 as u32,
            6 => u32::from_le_bytes(self.rgbc),
            7 => self.otz as u32,
            8..=11 => self.ir[i - 8] as i32 as u32,
            12..=14 => pk(self.sxy[i - 12][0], self.sxy[i - 12][1]),
            15 => pk(self.sxy[2][0], self.sxy[2][1]),
            16..=19 => self.sz[i - 16] as u32,
            20..=22 => u32::from_le_bytes(self.rgb[i - 20]),
            23 => self.res1,
            24..=27 => self.mac[i - 24] as u32,
            28 | 29 => { let c = |k: usize| (self.ir[k] >> 7).clamp(0, 31) as u32; c(1) | c(2) << 5 | c(3) << 10 }
            30 => self.lzcs,
            _ => if (self.lzcs as i32) < 0 { (!self.lzcs).leading_zeros() } else { self.lzcs.leading_zeros() },
        }
    }
    pub fn write_data(&mut self, i: usize, v: u32) {
        match i {
            0 | 2 | 4 => { self.v[i / 2][0] = lo(v); self.v[i / 2][1] = hi(v); }
            1 | 3 | 5 => self.v[i / 2][2] = lo(v),
            6 => self.rgbc = v.to_le_bytes(),
            7 => self.otz = v as u16,
            8..=11 => self.ir[i - 8] = lo(v),
            12..=14 => self.sxy[i - 12] = [lo(v), hi(v)],
            15 => { self.sxy[0] = self.sxy[1]; self.sxy[1] = self.sxy[2]; self.sxy[2] = [lo(v), hi(v)]; }
            16..=19 => self.sz[i - 16] = v as u16,
            20..=22 => self.rgb[i - 20] = v.to_le_bytes(),
            23 => self.res1 = v,
            24..=27 => self.mac[i - 24] = v as i32,
            28 => for k in 0..3 { self.ir[k + 1] = ((v >> (5 * k) & 31) << 7) as i16; },
            30 => self.lzcs = v,
            _ => {}
        }
    }
    fn mat(m: &[[i16; 3]; 3], k: usize) -> u32 {
        match k { 0 => pk(m[0][0], m[0][1]), 1 => pk(m[0][2], m[1][0]), 2 => pk(m[1][1], m[1][2]), 3 => pk(m[2][0], m[2][1]), _ => m[2][2] as i32 as u32 }
    }
    fn set_mat(m: &mut [[i16; 3]; 3], k: usize, v: u32) {
        match k {
            0 => { m[0][0] = lo(v); m[0][1] = hi(v) } 1 => { m[0][2] = lo(v); m[1][0] = hi(v) }
            2 => { m[1][1] = lo(v); m[1][2] = hi(v) } 3 => { m[2][0] = lo(v); m[2][1] = hi(v) } _ => m[2][2] = lo(v),
        }
    }
    pub fn read_ctrl(&self, i: usize) -> u32 {
        match i {
            0..=4 => Self::mat(&self.rt, i), 5..=7 => self.tr[i - 5] as u32,
            8..=12 => Self::mat(&self.l, i - 8), 13..=15 => self.bk[i - 13] as u32,
            16..=20 => Self::mat(&self.lc, i - 16), 21..=23 => self.fc[i - 21] as u32,
            24 => self.ofx as u32, 25 => self.ofy as u32, 26 => self.h as i16 as i32 as u32, 27 => self.dqa as i32 as u32,
            28 => self.dqb as u32, 29 => self.zsf3 as i32 as u32, 30 => self.zsf4 as i32 as u32, _ => self.flag,
        }
    }
    pub fn write_ctrl(&mut self, i: usize, v: u32) {
        match i {
            0..=4 => Self::set_mat(&mut self.rt, i, v), 5..=7 => self.tr[i - 5] = v as i32,
            8..=12 => Self::set_mat(&mut self.l, i - 8, v), 13..=15 => self.bk[i - 13] = v as i32,
            16..=20 => Self::set_mat(&mut self.lc, i - 16, v), 21..=23 => self.fc[i - 21] = v as i32,
            24 => self.ofx = v as i32, 25 => self.ofy = v as i32, 26 => self.h = v as u16, 27 => self.dqa = lo(v),
            28 => self.dqb = v as i32, 29 => self.zsf3 = lo(v), 30 => self.zsf4 = lo(v),
            _ => { self.flag = v & 0x7fff_f000; self.fix_flag(); }
        }
    }
    fn fix_flag(&mut self) { if self.flag & 0x7f87_e000 != 0 { self.flag |= 1 << 31; } }

    // Overflow-checked 44-bit accumulate for MAC1..3.
    fn chk(&mut self, k: usize, v: i64) -> i64 {
        if v >= 1 << 43 { self.flag |= 1 << (31 - k); } else if v < -(1 << 43) { self.flag |= 1 << (28 - k); }
        v << 20 >> 20
    }
    fn set_ir(&mut self, k: usize, v: i64, lm: bool) {
        let lo = if lm { 0 } else { -0x8000 };
        if v < lo || v > 0x7fff { self.flag |= 1 << (25 - k); }
        self.ir[k] = v.clamp(lo, 0x7fff) as i16;
    }
    fn set_mac_ir(&mut self, k: usize, v: i64, sf: u32, lm: bool) {
        let v = self.chk(k, v) >> sf;
        self.mac[k] = v as i32;
        self.set_ir(k, v as i32 as i64, lm);
    }
    fn mvma(&mut self, m: [[i16; 3]; 3], v: [i16; 3], t: [i32; 3], sf: u32, lm: bool) -> i64 {
        let mut last = 0;
        for k in 0..3 {
            let mut a = (t[k] as i64) << 12;
            for j in 0..3 { a = self.chk(k + 1, a + m[k][j] as i64 * v[j] as i64); }
            last = a;
            self.set_mac_ir(k + 1, a, sf, lm);
        }
        last
    }
    fn push_z(&mut self, v: i64) {
        if !(0..=0xffff).contains(&v) { self.flag |= 1 << 18; }
        self.sz = [self.sz[1], self.sz[2], self.sz[3], v.clamp(0, 0xffff) as u16];
    }
    fn mac0(&mut self, v: i64) -> i64 {
        if v > 0x7fff_ffff { self.flag |= 1 << 16; } else if v < -0x8000_0000 { self.flag |= 1 << 15; }
        self.mac[0] = v as i32;
        v
    }
    fn rtp(&mut self, k: usize, sf: u32, lm: bool, last: bool) {
        let v = self.v[k];
        let mut raw = 0;
        for r in 0..3 {
            let mut a = (self.tr[r] as i64) << 12;
            for j in 0..3 { a = self.chk(r + 1, a + self.rt[r][j] as i64 * v[j] as i64); }
            if r < 2 { self.set_mac_ir(r + 1, a, sf, lm); } else { raw = a; }
        }
        let m3 = raw >> sf;
        self.mac[3] = m3 as i32;
        let z = raw >> 12;
        if !(-0x8000..=0x7fff).contains(&z) { self.flag |= 1 << 22; }
        self.ir[3] = (m3 as i32).clamp(if lm { 0 } else { -0x8000 }, 0x7fff) as i16;
        self.push_z(z);
        let (h, sz) = (self.h as u32, self.sz[3] as u32);
        let q = if h < sz * 2 {
            let n = (sz as u16).leading_zeros();
            let (nn, d) = ((h as u64) << n, sz << n);
            let u = unr(((d & 0x7fff) + 0x40 >> 7) as usize) + 0x101;
            let d = (0x200_0080i64 - d as i64 * u as i64) >> 8;
            let d = (0x80 + d * u as i64) >> 8;
            ((nn as i64 * d + 0x8000) >> 16).min(0x1ffff)
        } else { self.flag |= 1 << 17; 0x1ffff };
        let x = self.mac0(q * self.ir[1] as i64 + self.ofx as i64) >> 16;
        let y = self.mac0(q * self.ir[2] as i64 + self.ofy as i64) >> 16;
        if !(-0x400..=0x3ff).contains(&x) { self.flag |= 1 << 14; }
        if !(-0x400..=0x3ff).contains(&y) { self.flag |= 1 << 13; }
        self.sxy = [self.sxy[1], self.sxy[2], [x.clamp(-0x400, 0x3ff) as i16, y.clamp(-0x400, 0x3ff) as i16]];
        let exact = {
            let [a, b, c] = [0, 1, 2].map(|r| self.tr[r] as f64 + (0..3).map(|j| self.rt[r][j] as f64 * v[j] as f64).sum::<f64>() / 4096.0);
            let k = h as f64 / c.max(1.0);
            [(self.ofx as f64 / 65536.0 + a * k) as f32, (self.ofy as f64 / 65536.0 + b * k) as f32, c as f32]
        };
        self.exact = [self.exact[1], self.exact[2], exact];
        if last {
            let d = self.mac0(q * self.dqa as i64 + self.dqb as i64) >> 12;
            if !(0..=0x1000).contains(&d) { self.flag |= 1 << 12; }
            self.ir[0] = d.clamp(0, 0x1000) as i16;
        }
    }
    fn push_rgb(&mut self) {
        let mut c = [0, 0, 0, self.rgbc[3]];
        for k in 0..3 {
            let v = self.mac[k + 1] >> 4;
            if !(0..=255).contains(&v) { self.flag |= 1 << (21 - k); }
            c[k] = v.clamp(0, 255) as u8;
        }
        self.rgb = [self.rgb[1], self.rgb[2], c];
    }
    /// Blend the given colour (already shifted left 12 or 16) toward the far colour by IR0.
    fn depth_cue(&mut self, c: [i64; 3], sf: u32, lm: bool) {
        for k in 0..3 { let a = ((self.fc[k] as i64) << 12) - c[k]; self.set_mac_ir(k + 1, a, sf, false); }
        for k in 0..3 { let a = c[k] + self.ir[k + 1] as i64 * self.ir[0] as i64; self.set_mac_ir(k + 1, a, sf, lm); }
    }
    fn light(&mut self, k: usize, sf: u32, lm: bool, mode: u8) {
        self.mvma(self.l, self.v[k], [0; 3], sf, lm);
        self.colour(sf, lm, mode);
    }
    /// mode 0: light colour only, 1: times vertex colour, 2: times vertex colour plus depth cue
    fn colour(&mut self, sf: u32, lm: bool, mode: u8) {
        let ir = [self.ir[1], self.ir[2], self.ir[3]];
        self.mvma(self.lc, ir, self.bk, sf, lm);
        if mode > 0 {
            let c = [0, 1, 2].map(|k| (self.rgbc[k] as i64 * self.ir[k + 1] as i64) << 4);
            if mode == 1 { for k in 0..3 { self.set_mac_ir(k + 1, c[k], sf, lm); } } else { self.depth_cue(c, sf, lm); }
        }
        self.push_rgb();
    }

    pub fn command(&mut self, op: u32) -> u64 {
        self.flag = 0;
        let sf = if op >> 19 & 1 != 0 { 12 } else { 0 };
        let lm = op >> 10 & 1 != 0;
        let cost = match op & 0x3f {
            0x01 => { self.rtp(0, sf, lm, true); 15 }
            0x30 => { for k in 0..3 { self.rtp(k, sf, lm, k == 2); } 23 }
            0x06 => {
                let s = self.sxy.map(|p| [p[0] as i64, p[1] as i64]);
                self.mac0(s[0][0] * (s[1][1] - s[2][1]) + s[1][0] * (s[2][1] - s[0][1]) + s[2][0] * (s[0][1] - s[1][1]));
                8
            }
            0x0c => {
                let d = [self.rt[0][0] as i64, self.rt[1][1] as i64, self.rt[2][2] as i64];
                let i = [self.ir[1] as i64, self.ir[2] as i64, self.ir[3] as i64];
                for k in 0..3 { let (a, b) = ((k + 1) % 3, (k + 2) % 3); self.set_mac_ir(k + 1, d[a] * i[b] - d[b] * i[a], sf, lm); }
                6
            }
            0x10 => { let c = [0, 1, 2].map(|k| (self.rgbc[k] as i64) << 16); self.depth_cue(c, sf, lm); self.push_rgb(); 8 }
            0x11 => { let c = [1, 2, 3].map(|k| (self.ir[k] as i64) << 12); self.depth_cue(c, sf, lm); self.push_rgb(); 8 }
            0x12 => {
                let m = match op >> 17 & 3 {
                    0 => self.rt, 1 => self.l, 2 => self.lc,
                    _ => { let r = (self.rgbc[0] as i16) << 4; [[-r, r, self.ir[0]], [self.rt[0][2]; 3], [self.rt[1][1]; 3]] }
                };
                let v = match op >> 15 & 3 { 3 => [self.ir[1], self.ir[2], self.ir[3]], k => self.v[k as usize] };
                match op >> 13 & 3 {
                    0 => { self.mvma(m, v, self.tr, sf, lm); }
                    1 => { self.mvma(m, v, self.bk, sf, lm); }
                    2 => { // hardware bug: the first column only affects flags
                        for k in 0..3 {
                            let a = self.chk(k + 1, ((self.fc[k] as i64) << 12) + m[k][0] as i64 * v[0] as i64) >> sf;
                            self.set_ir(k + 1, a as i32 as i64, false);
                            let b = self.chk(k + 1, m[k][1] as i64 * v[1] as i64);
                            self.set_mac_ir(k + 1, b + m[k][2] as i64 * v[2] as i64, sf, lm);
                        }
                    }
                    _ => { self.mvma(m, v, [0; 3], sf, lm); }
                }
                8
            }
            0x13 => { self.light(0, sf, lm, 2); 19 }
            0x16 => { for k in 0..3 { self.light(k, sf, lm, 2); } 44 }
            0x1b => { self.light(0, sf, lm, 1); 17 }
            0x3f => { for k in 0..3 { self.light(k, sf, lm, 1); } 39 }
            0x1e => { self.light(0, sf, lm, 0); 14 }
            0x20 => { for k in 0..3 { self.light(k, sf, lm, 0); } 30 }
            0x1c => { self.colour(sf, lm, 1); 11 }
            0x14 => { self.colour(sf, lm, 2); 13 }
            0x28 => { for k in 1..4 { let i = self.ir[k] as i64; self.set_mac_ir(k, i * i, sf, lm); } 5 }
            0x29 => { let c = [0, 1, 2].map(|k| (self.rgbc[k] as i64 * self.ir[k + 1] as i64) << 4); self.depth_cue(c, sf, lm); self.push_rgb(); 8 }
            0x2a => { for _ in 0..3 { let c = [0, 1, 2].map(|k| (self.rgb[0][k] as i64) << 16); self.depth_cue(c, sf, lm); self.push_rgb(); } 17 }
            0x2d | 0x2e => {
                let four = op & 0x3f == 0x2e;
                let s = self.sz[1] as i64 + self.sz[2] as i64 + self.sz[3] as i64 + if four { self.sz[0] as i64 } else { 0 };
                let z = self.mac0(s * if four { self.zsf4 } else { self.zsf3 } as i64) >> 12;
                if !(0..=0xffff).contains(&z) { self.flag |= 1 << 18; }
                self.otz = z.clamp(0, 0xffff) as u16;
                6
            }
            0x3d | 0x3e => {
                for k in 1..4 {
                    let base = if op & 0x3f == 0x3e { (self.mac[k] as i64) << sf } else { 0 };
                    self.set_mac_ir(k, base + self.ir[k] as i64 * self.ir[0] as i64, sf, lm);
                }
                self.push_rgb();
                5
            }
            _ => 1,
        };
        self.fix_flag();
        cost
    }
}
