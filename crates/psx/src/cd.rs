//! CD-ROM drive: data track, CD audio track and streamed XA audio.
use std::{collections::VecDeque, fs::File, io, os::windows::fs::FileExt, path::Path};
pub const SEC: usize = 2352;
pub struct Disc { data: File, audio: Option<File>, pub data_len: u32, pub audio_start: u32, pub end: u32 }
impl Default for Disc { fn default() -> Self { Disc { data: File::open("NUL").expect("NUL device"), audio: None, data_len: 0, audio_start: 0, end: 0 } } }
impl Disc {
    /// `audio` includes its 2-second pregap, as the cue sheet says.
    pub fn open(data: &Path, audio: Option<&Path>) -> io::Result<Disc> {
        let d = File::open(data)?; let n = (d.metadata()?.len() / SEC as u64) as u32;
        let a = audio.map(File::open).transpose()?;
        let an = match &a { Some(f) => (f.metadata()?.len() / SEC as u64) as u32, None => 0 };
        Ok(Disc { data: d, audio: a, data_len: n, audio_start: n + if an > 0 { 150 } else { 0 }, end: n + an })
    }
    pub fn sector(&self, lba: u32) -> [u8; SEC] {
        let mut b = [0; SEC];
        let r = if lba < self.data_len { self.data.seek_read(&mut b, lba as u64 * SEC as u64) }
            else if let Some(a) = &self.audio { a.seek_read(&mut b, (lba - self.data_len) as u64 * SEC as u64) } else { Ok(0) };
        let _ = r;
        b
    }
}
#[derive(PartialEq, Clone, Copy, serde::Serialize, serde::Deserialize)]
enum St { Idle, Read, Play }
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Cd {
    #[serde(skip)]
    pub disc: Disc,
    index: u8, param: Vec<u8>, resp: VecDeque<u8>, inten: u8, intf: u8,
    queue: VecDeque<(u64, u8, Vec<u8>)>, // due cycle, interrupt, response
    st: St, mode: u8, target: u32, pub pos: u32, next: u64, pending_seek: bool,
    filter: (u8, u8), sector: Vec<u8>, data: Vec<u8>, dp: usize, hdr: [u8; 8], motor: bool, muted: bool, xa_mute: bool,
    vol: [[u8; 2]; 2], vol_new: [[u8; 2]; 2],
    audio: VecDeque<[i16; 2]>, xa_old: [[i32; 2]; 2], xa_ring: [[i32; 32]; 2], xa_p: usize, xa_six: u32, now: u64,
    pub irq: bool, pub log: Vec<String>, pub logging: bool,
}
fn bcd(v: u32) -> u8 { (v / 10 * 16 + v % 10) as u8 }
fn unbcd(v: u8) -> u32 { (v >> 4) as u32 * 10 + (v & 15) as u32 }
fn msf(l: u32) -> [u8; 3] { [bcd(l / 4500), bcd(l / 75 % 60), bcd(l % 75)] }
const ZT: [[i32; 29]; 7] = [
    [0,0,0,0,0,-0x2,0xa,-0x22,0x41,-0x54,0x34,0x9,-0x10a,0x400,-0xa78,0x234c,0x6794,-0x1780,0xbcd,-0x623,0x350,-0x16d,0x6b,0xa,-0x10,0x11,-0x8,0x3,-0x1],
    [0,0,0,-0x2,0,0x3,-0x13,0x3c,-0x4b,0xa2,-0xe3,0x132,-0x43,-0x267,0xc9d,0x74bb,-0x11b4,0x9b8,-0x5bf,0x372,-0x1a8,0xa6,-0x1b,0x5,0x6,-0x8,0x3,-0x1,0],
    [0,0,-0x1,0x3,-0x2,-0x5,0x1f,-0x4a,0xb3,-0x192,0x2b1,-0x39e,0x4f8,-0x5a6,0x7939,-0x5a6,0x4f8,-0x39e,0x2b1,-0x192,0xb3,-0x4a,0x1f,-0x5,-0x2,0x3,-0x1,0,0],
    [0,-0x1,0x3,-0x8,0x6,0x5,-0x1b,0xa6,-0x1a8,0x372,-0x5bf,0x9b8,-0x11b4,0x74bb,0xc9d,-0x267,-0x43,0x132,-0xe3,0xa2,-0x4b,0x3c,-0x13,0x3,0,-0x2,0,0,0],
    [-0x1,0x3,-0x8,0x11,-0x10,0xa,0x6b,-0x16d,0x350,-0x623,0xbcd,-0x1780,0x6794,0x234c,-0xa78,0x400,-0x10a,0x9,0x34,-0x54,0x41,-0x22,0xa,-0x1,0,0x1,0,0,0],
    [0x2,-0x8,0x10,-0x23,0x2b,0x1a,-0xeb,0x27b,-0x548,0xafa,-0x16fa,0x53e0,0x3c07,-0x1249,0x80e,-0x347,0x15b,-0x44,-0x17,0x46,-0x23,0x11,-0x5,0,0,0,0,0,0],
    [-0x5,0x11,-0x23,0x46,-0x17,-0x44,0x15b,-0x347,0x80e,-0x1249,0x3c07,0x53e0,-0x16fa,0xafa,-0x548,0x27b,-0xeb,0x1a,0x2b,-0x23,0x10,-0x8,0x2,0,0,0,0,0,0],
];

impl Cd {
    pub fn new(disc: Disc) -> Cd {
        Cd { disc, index: 0, param: vec![], resp: VecDeque::new(), inten: 0x1f, intf: 0, queue: VecDeque::new(), st: St::Idle, mode: 0, target: 0, pos: 0, next: 0,
            pending_seek: false, filter: (0, 0), sector: vec![], data: vec![], dp: 0, hdr: [0; 8], motor: true, muted: false, xa_mute: false,
            vol: [[0x80, 0], [0, 0x80]], vol_new: [[0x80, 0], [0, 0x80]], audio: VecDeque::new(), xa_old: [[0; 2]; 2], xa_ring: [[0; 32]; 2], xa_p: 0, xa_six: 6,
            now: 0, irq: false, log: vec![], logging: false }
    }
    fn stat(&self) -> u8 { (self.motor as u8) << 1 | match self.st { St::Read => 0x20, St::Play => 0x80, _ => 0 } }
    fn push(&mut self, delay: u64, int: u8, r: Vec<u8>) { let t = self.now + delay; self.queue.push_back((t, int, r)); }
    fn period(&self) -> u64 { crate::CPU_HZ / if self.mode & 0x80 != 0 { 150 } else { 75 } }
    pub fn read(&mut self, p: u32) -> u8 {
        match p {
            0 => self.index | 0x10 | (self.param.is_empty() as u8) << 3 | (!self.resp.is_empty() as u8) << 5 | ((self.dp < self.data.len()) as u8) << 6,
            1 => self.resp.pop_front().unwrap_or(0),
            2 => self.data8(),
            _ => if self.index & 1 == 0 { self.inten | 0xe0 } else { self.intf | 0xe0 },
        }
    }
    pub fn data8(&mut self) -> u8 { let v = self.data.get(self.dp).copied().unwrap_or(0); self.dp += 1; v }
    pub fn data32(&mut self) -> u32 { u32::from_le_bytes([self.data8(), self.data8(), self.data8(), self.data8()]) }
    pub fn write(&mut self, p: u32, v: u8, now: u64) {
        self.now = now;
        match (p, self.index) {
            (0, _) => self.index = v & 3,
            (1, 0) => { let a = std::mem::take(&mut self.param); self.command(v, a); }
            (2, 0) => self.param.push(v),
            (3, 0) => if v & 0x80 != 0 { if self.dp >= self.data.len() { self.data = self.sector.clone(); self.dp = 0; } } else { self.data.clear(); self.dp = 0; },
            (2, 1) => self.inten = v & 31,
            (3, 1) => { self.intf &= !(v & 31); if v & 0x40 != 0 { self.param.clear(); } }
            (2, 2) => self.vol_new[0][0] = v, (3, 2) => self.vol_new[0][1] = v,
            (1, 3) => self.vol_new[1][1] = v, (2, 3) => self.vol_new[1][0] = v,
            (3, 3) => { self.xa_mute = v & 1 != 0; if v & 0x20 != 0 { self.vol = self.vol_new; } }
            _ => {}
        }
    }
    fn command(&mut self, c: u8, a: Vec<u8>) {
        const ACK: u64 = 30_000;
        if self.logging { self.log.push(format!("{} cd {c:02x} {a:02x?} pos {}", self.now, self.pos)); }
        let s = self.stat();
        let g = |i: usize| a.get(i).copied().unwrap_or(0);
        match c {
            0x01 => self.push(ACK, 3, vec![s]),
            0x02 => { self.target = (unbcd(g(0)) * 60 + unbcd(g(1))) * 75 + unbcd(g(2)); self.target = self.target.saturating_sub(150); self.pending_seek = true; self.push(ACK, 3, vec![s]); }
            0x03 => {
                if g(0) != 0 { self.target = if unbcd(g(0)) >= 2 { self.disc.audio_start } else { 0 }; self.pending_seek = true; }
                self.start(St::Play); self.push(ACK, 3, vec![s]);
            }
            0x06 | 0x1b => { self.start(St::Read); self.push(ACK, 3, vec![s | 0x20]); }
            0x07 => { self.motor = true; self.push(ACK, 3, vec![s]); self.push(ACK * 4, 2, vec![s]); }
            0x08 => { self.st = St::Idle; self.motor = false; self.push(ACK, 3, vec![s]); self.push(ACK * 4, 2, vec![0]); }
            0x09 => { let busy = self.st != St::Idle; self.st = St::Idle; self.queue.retain(|q| q.1 != 1); self.push(ACK, 3, vec![s]); let t = self.stat(); self.push(if busy { 1_000_000 } else { 60_000 }, 2, vec![t]); }
            0x0a => { self.st = St::Idle; self.mode = 0x20; self.motor = true; self.push(ACK, 3, vec![s]); self.push(ACK * 10, 2, vec![2]); }
            0x0b => { self.muted = true; self.push(ACK, 3, vec![s]); }
            0x0c => { self.muted = false; self.push(ACK, 3, vec![s]); }
            0x0d => { self.filter = (g(0), g(1)); self.push(ACK, 3, vec![s]); }
            0x0e => { self.mode = g(0); self.push(ACK, 3, vec![s]); }
            0x0f => { let r = vec![s, self.mode, 0, self.filter.0, self.filter.1]; self.push(ACK, 3, r); }
            0x10 => { let r = self.hdr.to_vec(); self.push(ACK, 3, r); }
            0x11 => {
                let (t, st) = if self.pos >= self.disc.audio_start { (2, self.disc.audio_start) } else { (1, 0) };
                let mut r = vec![t, 1]; r.extend(msf(self.pos - st)); r.extend(msf(self.pos + 150)); self.push(ACK, 3, r);
            }
            0x13 => { let n = if self.disc.end > self.disc.data_len { 2 } else { 1 }; self.push(ACK, 3, vec![s, 1, n]); }
            0x14 => { let l = match unbcd(g(0)) { 0 => self.disc.end, 1 => 0, _ => self.disc.audio_start } + 150; let m = msf(l); self.push(ACK, 3, vec![s, m[0], m[1]]); }
            0x15 | 0x16 => {
                let d = self.seek_time(); self.pos = self.target; self.pending_seek = false; self.st = St::Idle;
                self.push(ACK, 3, vec![s | 0x40]); self.push(ACK + d, 2, vec![2]);
            }
            0x19 => self.push(ACK, 3, vec![0x94, 9, 0x19, 0xc0]),
            0x1a => { self.push(ACK, 3, vec![s]); self.push(ACK * 2, 2, vec![2, 0, 0x20, 0, b'S', b'C', b'E', b'A']); }
            0x1e => { self.push(ACK, 3, vec![s]); self.push(ACK * 10, 2, vec![s]); }
            _ => self.push(ACK, 5, vec![s | 1, 0x40]),
        }
    }
    fn seek_time(&self) -> u64 { 500_000 + (self.target.abs_diff(self.pos) as u64 * 60).min(12_000_000) }
    fn start(&mut self, st: St) {
        let mut d = self.period();
        if self.pending_seek { d += self.seek_time(); self.pos = self.target; self.pending_seek = false; }
        self.queue.retain(|q| q.1 != 1);
        self.st = st;
        self.next = self.now + d;
    }
    pub fn tick(&mut self, now: u64) {
        self.now = now;
        if self.intf & 7 == 0 {
            if let Some(i) = self.queue.iter().position(|q| q.0 <= now) {
                let (_, n, r) = self.queue.remove(i).unwrap();
                self.resp = r.into();
                self.intf = n;
                if self.inten & n != 0 { self.irq = true; }
            }
        }
        if (self.st == St::Read || self.st == St::Play) && now >= self.next { self.next += self.period(); self.sector_in(); }
    }
    fn sector_in(&mut self) {
        let lba = self.pos;
        self.pos += 1;
        if lba >= self.disc.end { self.st = St::Idle; let s = self.stat(); self.push(0, 4, vec![s]); return; }
        let b = self.disc.sector(lba);
        if self.st == St::Play {
            if lba >= self.disc.data_len { for f in b.chunks(4) { let s = [i16::from_le_bytes([f[0], f[1]]), i16::from_le_bytes([f[2], f[3]])]; self.queue_audio(s); } }
            return;
        }
        if lba >= self.disc.data_len { return; }
        self.hdr.copy_from_slice(&b[12..20]);
        let (file, chan, sub, coding) = (b[16], b[17], b[18], b[19]);
        if self.mode & 0x40 != 0 && sub & 0x44 == 0x44 {
            if self.mode & 8 == 0 || (file, chan) == self.filter { self.xa(&b, coding); }
            return;
        }
        if self.mode & 8 != 0 && sub & 0x44 == 0x44 && (file, chan) != self.filter { return; }
        self.sector = if self.mode & 0x20 != 0 { b[12..].to_vec() } else { b[24..2072].to_vec() };
        let s = self.stat();
        self.queue.retain(|q| q.1 != 1); // an unread sector is overwritten
        self.push(0, 1, vec![s]);
    }
    fn queue_audio(&mut self, s: [i16; 2]) { if self.audio.len() < 44100 { self.audio.push_back(s); } }
    fn xa(&mut self, b: &[u8], coding: u8) {
        let (stereo, half, eight) = (coding & 1 != 0, coding & 4 != 0, coding & 0x10 != 0);
        let units = if eight { 4 } else { 8 };
        for g in 0..18 {
            let p = &b[24 + g * 128..24 + g * 128 + 128];
            let mut out: [Vec<i16>; 2] = [vec![], vec![]];
            for u in 0..units {
                let h = p[4 + u];
                let (sh, f) = ((h & 15) as i32, (h >> 4 & 3) as usize);
                let sh = if sh > 12 { 9 } else { sh };
                let ch = if stereo { u & 1 } else { 0 };
                let (k0, k1) = ([0, 60, 115, 98][f], [0, 0, -52, -55][f]);
                for i in 0..28 {
                    let raw = if eight { (p[16 + i * 4 + u] as i8 as i32) << 8 } else { ((((p[16 + i * 4 + u / 2] >> (u % 2 * 4)) & 15) as i32) << 28 >> 28) << 12 };
                    let o = &mut self.xa_old[ch];
                    let s = ((raw >> sh) + ((o[0] * k0 + o[1] * k1 + 32) >> 6)).clamp(-32768, 32767);
                    *o = [s, o[0]];
                    out[ch].push(s as i16);
                }
            }
            if !stereo { out[1] = out[0].clone(); }
            for i in 0..out[0].len() { for _ in 0..if half { 2 } else { 1 } { self.xa_push([out[0][i] as i32, out[1][i] as i32]); } }
        }
    }
    /// 37800 Hz to 44100 Hz: every 6 samples in give 7 out.
    fn xa_push(&mut self, s: [i32; 2]) {
        for c in 0..2 { self.xa_ring[c][self.xa_p & 31] = s[c]; }
        self.xa_p = self.xa_p.wrapping_add(1);
        self.xa_six -= 1;
        if self.xa_six == 0 {
            self.xa_six = 6;
            for t in &ZT {
                let o = [0, 1].map(|c| { let s: i32 = (1..30).map(|i| (self.xa_ring[c][self.xa_p.wrapping_sub(i) & 31] * t[i - 1]) >> 15).sum(); s.clamp(-32768, 32767) as i16 });
                self.queue_audio(o);
            }
        }
    }
    /// Sound that native code decoded itself.
    pub fn play(&mut self, s: Vec<[i16; 2]>) { self.audio = s.into(); self.muted = false; self.xa_mute = false; }
    pub fn left(&self) -> bool { !self.audio.is_empty() }
    pub fn stop(&mut self) { self.audio.clear(); }
    pub fn next_audio(&mut self) -> [i16; 2] {
        let Some(s) = self.audio.pop_front() else { return [0; 2] };
        if self.muted || self.xa_mute { return [0; 2]; }
        let f = |c: usize| ((s[0] as i32 * self.vol[0][c] as i32 + s[1] as i32 * self.vol[1][c] as i32) >> 7).clamp(-32768, 32767) as i16;
        [f(0), f(1)]
    }
}
