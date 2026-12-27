//! Motion decoder: run-length, dequantise, inverse DCT, colour convert.
use std::collections::VecDeque;
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Mdec { cmd: u32, need: usize, buf: Vec<u32>, qy: Vec<u8>, quv: Vec<u8>, scale: Vec<i16>, out: VecDeque<u32>, dma_in: bool, dma_out: bool }
const ZIG: [usize; 64] = [0,1,8,16,9,2,3,10,17,24,32,25,18,11,4,5,12,19,26,33,40,48,41,34,27,20,13,6,7,14,21,28,35,42,49,56,57,50,43,36,29,22,15,23,30,37,44,51,58,59,52,45,38,31,39,46,53,60,61,54,47,55,62,63];

impl Mdec {
    pub fn control(&mut self, v: u32) {
        if v >> 31 != 0 { self.need = 0; self.buf.clear(); self.out.clear(); }
        self.dma_in = v >> 30 & 1 != 0; self.dma_out = v >> 29 & 1 != 0;
    }
    pub fn stat(&self) -> u32 {
        let mut s = (self.cmd >> 25 & 15) << 23 | 4 << 16 | (self.need.wrapping_sub(self.buf.len() + 1) as u32 & 0xffff);
        if self.out.is_empty() { s |= 1 << 31; }
        if self.need > 0 { s |= 1 << 29; }
        if self.dma_in { s |= 1 << 28; }
        if self.dma_out && !self.out.is_empty() { s |= 1 << 27; }
        s
    }
    pub fn available(&self) -> usize { self.out.len() }
    pub fn output(&mut self) -> u32 { self.out.pop_front().unwrap_or(0) }
    pub fn input(&mut self, w: &[u32]) {
        for &v in w {
            if self.need == 0 {
                self.cmd = v;
                self.need = match v >> 29 { 1 => (v & 0xffff) as usize, 2 => if v & 1 != 0 { 32 } else { 16 }, 3 => 32, _ => 0 };
                self.buf.clear();
                continue;
            }
            self.buf.push(v);
            if self.buf.len() == self.need {
                self.need = 0;
                let b: Vec<u8> = std::mem::take(&mut self.buf).iter().flat_map(|k| k.to_le_bytes()).collect();
                match self.cmd >> 29 {
                    1 => self.decode(&b),
                    2 => { self.qy = b[..64].to_vec(); if b.len() >= 128 { self.quv = b[64..].to_vec(); } }
                    _ => self.scale = b.chunks(2).map(|k| i16::from_le_bytes([k[0], k[1]])).collect(),
                }
            }
        }
    }
    fn block(&self, d: &[u16], p: &mut usize, q: &[u8]) -> Option<[i32; 64]> {
        let mut b = [0i32; 64];
        while *p < d.len() && d[*p] == 0xfe00 { *p += 1; }
        let mut n = *d.get(*p)?; *p += 1;
        let qs = (n >> 10) as i32;
        let s10 = |n: u16| ((n << 6) as i16 >> 6) as i32;
        let mut k = 0usize;
        let mut v = s10(n) * q[0] as i32;
        loop {
            if qs == 0 { v = s10(n) * 2; }
            let v2 = v.clamp(-0x400, 0x3ff);
            if qs > 0 { b[ZIG[k]] = v2 } else { b[k] = v2 }
            let Some(&m) = d.get(*p) else { break }; n = m; *p += 1;
            k += (n >> 10) as usize + 1;
            if k > 63 { break; }
            v = (s10(n) * q[k] as i32 * qs + 4) / 8;
        }
        // Two passes with the table the program uploaded.
        let mut t = [0i64; 64];
        for x in 0..8 { for y in 0..8 { t[x + y * 8] = (0..8).map(|z| b[x + z * 8] as i64 * (self.scale[y + z * 8] / 8) as i64).sum(); } }
        let mut o = [0i32; 64];
        for x in 0..8 { for y in 0..8 {
            let s: i64 = (0..8).map(|z| t[z + y * 8] * (self.scale[x + z * 8] / 8) as i64).sum();
            o[x + y * 8] = ((s + 0x200_0000) >> 26).clamp(-128, 127) as i32;
        } }
        Some(o)
    }
    fn decode(&mut self, b: &[u8]) {
        if self.scale.len() < 64 || self.qy.len() < 64 { return; }
        let d: Vec<u16> = b.chunks(2).map(|k| u16::from_le_bytes([k[0], k[1]])).collect();
        let (depth, signed, b15) = (self.cmd >> 27 & 3, self.cmd >> 26 & 1 != 0, (self.cmd >> 25 & 1) as u16);
        let quv = if self.quv.is_empty() { self.qy.clone() } else { self.quv.clone() };
        let qy = self.qy.clone();
        let mut p = 0;
        let mut bytes: Vec<u8> = vec![];
        let flip = if signed { 0 } else { 128 };
        while p < d.len() {
            if depth < 2 {
                let Some(y) = self.block(&d, &mut p, &qy) else { break };
                if depth == 1 { bytes.extend(y.iter().map(|k| (k + flip) as u8)); }
                else { bytes.extend(y.chunks(2).map(|k| ((k[0] + flip) >> 4 & 15 | (k[1] + flip) & 0xf0) as u8)); }
                continue;
            }
            let Some(cr) = self.block(&d, &mut p, &quv) else { break };
            let Some(cb) = self.block(&d, &mut p, &quv) else { break };
            let mut px = [[0u8; 3]; 256];
            let mut ok = true;
            for q in 0..4 {
                let Some(y) = self.block(&d, &mut p, &qy) else { ok = false; break };
                let (ox, oy) = (q % 2 * 8, q / 2 * 8);
                for j in 0..8 { for i in 0..8 {
                    let (x, yy) = (ox + i, oy + j);
                    let c = x / 2 + yy / 2 * 8;
                    let (r, bl, l) = (cr[c] as f32, cb[c] as f32, y[i + j * 8]);
                    let f = |k: f32| ((l + k as i32).clamp(-128, 127) + flip) as u8;
                    px[x + yy * 16] = [f(1.402 * r), f(-0.3437 * bl - 0.7143 * r), f(1.772 * bl)];
                } }
            }
            if !ok { break; }
            if depth == 2 { for c in px { bytes.extend(c); } }
            else { for c in px { let v = (c[0] >> 3) as u16 | ((c[1] >> 3) as u16) << 5 | ((c[2] >> 3) as u16) << 10 | b15 << 15; bytes.extend(v.to_le_bytes()); } }
        }
        while bytes.len() % 4 != 0 { bytes.push(0); }
        self.out.extend(bytes.chunks(4).map(|k| u32::from_le_bytes([k[0], k[1], k[2], k[3]])));
    }
}
