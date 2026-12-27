//! Software GPU: 1024x512 16-bit VRAM and the full GP0/GP1 command set.
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Gpu {
    pub vram: Vec<u16>,
    fifo: Vec<u32>,
    need: usize,
    poly: bool,
    image: Option<Img>,
    out: Option<Img>,
    status: u32,
    tw: [u32; 4],
    clip: [i32; 4],
    off: [i32; 2],
    dma_dir: u32,
    disp: (u32, u32),
    hrange: (u32, u32),
    vrange: (u32, u32),
    mode: u32,
    blank: bool,
    pub line: u32,
    pub vblank: bool,
    pub field: bool,
    readreg: u32,
    cost: u64,
    /// Primitive counters since last cleared: polygons, lines, rectangles.
    pub counts: [u32; 3],
    /// For a second, finer picture: what is drawn, in order.
    #[serde(skip)]
    pub record: Option<Record>,
}
/// Everything that reaches video memory, for a renderer that draws it again at another resolution.
#[derive(Clone, PartialEq, Default)]
pub struct Record {
    pub events: Vec<Event>,
    /// Exact places of the corners in the next command, by word: x, y and depth. Without one a corner is where its word says.
    pub fine: Vec<Option<[f32; 3]>>,
    /// Edge of a wide picture that the next shape belongs to: -1 left, 1 right.
    pub side: i8,
    /// 64 x 64 squares of video memory changed since they were last recorded.
    changed: u128,
}
#[derive(Clone, PartialEq, Debug)]
pub enum Event {
    /// Video memory as it now is, before something is drawn with it.
    Texture { x: u32, y: u32, w: u32, h: u32, data: Vec<u16> },
    Shape(Shape),
    /// Places are in video memory.
    Fill { x: u32, y: u32, w: u32, h: u32, rgb: [u8; 3] },
    Copy { from: [u32; 2], to: [u32; 2], w: u32, h: u32 },
    /// A picture was sent to this place; `data` is what is there now.
    Image { x: u32, y: u32, w: u32, h: u32, data: Vec<u16> },
}
/// Three or four corners in Z order, a line of two, all in video memory.
#[derive(Clone, PartialEq, Debug)]
pub struct Shape {
    pub corners: Vec<Corner>,
    pub clip: [i32; 4],
    pub textured: bool,
    /// Texture colours as they are, not multiplied by the corners'.
    pub raw: bool,
    pub blend: Option<u8>,
    /// Texture page and palette as in the commands, and the texture window.
    pub page: u32,
    pub palette: u32,
    pub window: [u32; 4],
    pub side: i8,
}
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Corner { pub at: [f32; 2], /** 0 if not known. */ pub depth: f32, pub rgb: [u8; 3], pub uv: [f32; 2] }
impl Record {
    /// For a renderer that has seen nothing yet.
    pub fn everything() -> Record { Record { changed: !0, ..Default::default() } }
    fn change(&mut self, x: i32, y: i32, w: i32, h: i32) {
        if w <= 0 || h <= 0 { return; }
        for j in y >> 6..=(y + h - 1) >> 6 { for i in x >> 6..=(x + w - 1) >> 6 { self.changed |= 1 << ((j & 7) * 16 + (i & 15)); } }
    }
}
fn part(vram: &[u16], x: u32, y: u32, w: u32, h: u32) -> Vec<u16> {
    (0..h).flat_map(|j| (0..w).map(move |i| ((y + j & 511) * 1024 + (x + i & 1023)) as usize)).map(|o| vram[o]).collect()
}
#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
struct Img { x: u32, y: u32, w: u32, h: u32, i: u32 }
#[derive(Clone, Copy, Default)]
struct V { x: i32, y: i32, c: [i32; 3], u: i32, v: i32 }
#[derive(Clone, Copy)]
struct Paint { tex: bool, raw: bool, semi: bool, dither: bool, clut: u32, page: u32 }
const DITHER: [[i32; 4]; 4] = [[-4, 0, -3, 1], [2, -2, 3, -1], [-3, 1, -4, 0], [3, -1, 2, -2]];
fn s11(v: u32) -> i32 { (v << 21) as i32 >> 21 }
fn rgb(v: u32) -> [i32; 3] { [(v & 255) as i32, (v >> 8 & 255) as i32, (v >> 16 & 255) as i32] }

impl Gpu {
    pub fn new() -> Self {
        Gpu { vram: vec![0; 1024 * 512], fifo: vec![], need: 0, poly: false, image: None, out: None, status: 0, tw: [0; 4], clip: [0, 0, 1023, 511],
            off: [0; 2], dma_dir: 0, disp: (0, 0), hrange: (0x260, 0xc60), vrange: (0x10, 0x100), mode: 0, blank: true, line: 0, vblank: false,
            field: false, readreg: 0, cost: 0, counts: [0; 3], record: None }
    }
    /// What differs in effect from another chip, leaving out the beam's place and counters.
    pub fn differs(&self, o: &Gpu) -> Option<String> {
        if let Some(k) = (0..self.vram.len()).find(|&k| self.vram[k] != o.vram[k]) { return Some(format!("video memory at {},{}: {:04x} {:04x}", k % 1024, k / 1024, self.vram[k], o.vram[k])); }
        let state = |g: &Gpu| format!("{:x?}", (&g.fifo, g.poly, g.image.is_some(), g.out.is_some(), g.status, g.tw, g.clip, g.off, (g.disp, g.hrange, g.vrange, g.mode, g.blank)));
        let (a, b) = (state(self), state(o));
        (a != b).then(|| format!("{a} / {b}"))
    }
    pub fn take_cost(&mut self) -> u64 { std::mem::take(&mut self.cost) }
    pub fn dot_div(&self) -> u32 { if self.mode & 0x40 != 0 { 7 } else { [10, 8, 5, 4][(self.mode & 3) as usize] } }
    pub fn stat(&self) -> u32 {
        let m = self.mode;
        let mut s = self.status & 0x1fff | (m & 0x40) << 10 | (m & 0x3f) << 17 | (self.blank as u32) << 23 | 0x1400_0000 | self.dma_dir << 29;
        if m & 0x20 == 0 || self.field { s |= 1 << 13; }
        if self.out.is_some() { s |= 1 << 27; }
        s |= match self.dma_dir { 1 => 1, 2 => s >> 28 & 1, 3 => s >> 27 & 1, _ => 0 } << 25;
        let odd = if m & 0x24 == 0x24 { self.field } else { self.line & 1 != 0 };
        if odd && !self.vblank { s |= 1 << 31; }
        s
    }
    pub fn read(&mut self) -> u32 {
        let Some(mut im) = self.out else { return self.readreg };
        let mut v = 0;
        for k in 0..2 {
            if im.i < im.w * im.h {
                let (x, y) = ((im.x + im.i % im.w) & 1023, (im.y + im.i / im.w) & 511);
                v |= (self.vram[(y * 1024 + x) as usize] as u32) << (16 * k);
                im.i += 1;
            }
        }
        self.out = if im.i < im.w * im.h { Some(im) } else { None };
        v
    }
    pub fn gp1(&mut self, w: u32) {
        match w >> 24 & 0x3f {
            0 => { let (v, l, b, f, r) = (std::mem::take(&mut self.vram), self.line, self.vblank, self.field, self.record.take()); *self = Gpu::new(); self.vram = v; self.record = r; self.line = l; self.vblank = b; self.field = f; }
            1 => { self.fifo.clear(); self.need = 0; self.image = None; self.poly = false; }
            3 => self.blank = w & 1 != 0,
            4 => self.dma_dir = w & 3,
            5 => self.disp = (w & 0x3fe, w >> 10 & 0x1ff),
            6 => self.hrange = (w & 0xfff, w >> 12 & 0xfff),
            7 => self.vrange = (w & 0x3ff, w >> 10 & 0x3ff),
            8 => self.mode = w & 0xff,
            0x10..=0x1f => self.readreg = match w & 7 {
                2 => self.tw[0] | self.tw[1] << 5 | self.tw[2] << 10 | self.tw[3] << 15,
                3 => (self.clip[0] | self.clip[1] << 10) as u32, 4 => (self.clip[2] | self.clip[3] << 10) as u32,
                5 => self.off[0] as u32 & 0x7ff | (self.off[1] as u32 & 0x7ff) << 11, 7 => 2, _ => self.readreg },
            _ => {}
        }
    }
    pub fn gp0(&mut self, w: u32) {
        if let Some(mut im) = self.image {
            for k in 0..2 {
                if im.i < im.w * im.h {
                    let (x, y) = ((im.x + im.i % im.w) & 1023, (im.y + im.i / im.w) & 511);
                    self.store((y * 1024 + x) as usize, (w >> (16 * k)) as u16);
                    im.i += 1;
                }
            }
            self.image = if im.i < im.w * im.h { Some(im) } else { None };
            if let (None, Some(r)) = (&self.image, &mut self.record) {
                r.change(im.x as i32, im.y as i32, im.w as i32, im.h as i32);
                r.events.push(Event::Image { x: im.x, y: im.y, w: im.w, h: im.h, data: part(&self.vram, im.x, im.y, im.w, im.h) });
            }
            return;
        }
        if self.poly { // polyline in progress
            if w & 0xf000_f000 == 0x5000_5000 && self.fifo.len() >= 3 { self.poly = false; self.fifo.clear(); return; }
            self.fifo.push(w);
            self.polyline();
            return;
        }
        if self.fifo.is_empty() {
            let c = w >> 24;
            self.need = match c {
                2 => 3,
                0x20..=0x3f => { let n = if c & 8 != 0 { 4 } else { 3 }; 1 + n + if c & 4 != 0 { n } else { 0 } + if c & 16 != 0 { n - 1 } else { 0 } }
                0x40..=0x5f => { if c & 8 != 0 { self.poly = true; self.fifo.push(w); return; } if c & 16 != 0 { 4 } else { 3 } }
                0x60..=0x7f => 2 + (c >> 2 & 1) as usize + (c >> 3 & 3 == 0) as usize,
                0x80..=0x9f => 4,
                0xa0..=0xdf => 3,
                _ => 1,
            };
        }
        self.fifo.push(w);
        if self.fifo.len() >= self.need { let f = std::mem::take(&mut self.fifo); self.run(&f); }
    }
    fn polyline(&mut self) {
        let f = &self.fifo; let c0 = f[0]; let sh = c0 >> 28 & 1 != 0;
        let pt = |k: usize| if sh { (f[k * 2], f[k * 2 + 1]) } else { (c0, f[k + 1]) };
        let have = if sh { f.len() / 2 } else { f.len() - 1 };
        if (sh && f.len() % 2 != 0) || have < 2 { return; }
        let (a, b) = (pt(have - 2), pt(have - 1));
        self.line(c0, a, b);
    }
    #[inline] fn store(&mut self, o: usize, v: u16) {
        if self.status & 0x1000 != 0 && self.vram[o] & 0x8000 != 0 { return; }
        self.vram[o] = v | ((self.status >> 11 & 1) as u16) << 15;
    }
    fn run(&mut self, f: &[u32]) {
        let c = f[0] >> 24;
        match c {
            2 => {
                let col = rgb(f[0]); let p = (col[0] >> 3 | (col[1] >> 3) << 5 | (col[2] >> 3) << 10) as u16;
                let (x, y, w, h) = (f[1] & 0x3f0, f[1] >> 16 & 511, ((f[2] & 0x3ff) + 15) & !15, f[2] >> 16 & 511);
                for j in 0..h { for i in 0..w { self.vram[(((y + j) & 511) * 1024 + ((x + i) & 1023)) as usize] = p; } }
                self.cost += (w * h / 8) as u64;
                if let Some(r) = &mut self.record { r.change(x as i32, y as i32, w as i32, h as i32); r.events.push(Event::Fill { x, y, w, h, rgb: col.map(|k| k as u8) }); }
            }
            0x20..=0x3f => self.polygon(f),
            0x40..=0x5f => { let b = if c & 16 != 0 { (f[2], f[3]) } else { (f[0], f[2]) }; self.line(f[0], (f[0], f[1]), b); }
            0x60..=0x7f => self.rect(f),
            0x80..=0x9f => {
                let (sx, sy, dx, dy) = (f[1] & 1023, f[1] >> 16 & 511, f[2] & 1023, f[2] >> 16 & 511);
                let (w, h) = (((f[3] & 0xffff).wrapping_sub(1) & 1023) + 1, ((f[3] >> 16).wrapping_sub(1) & 511) + 1);
                if self.record.is_some() { self.texture(sx, sy, w, h); }
                for j in 0..h {
                    let row: Vec<u16> = (0..w).map(|i| self.vram[(((sy + j) & 511) * 1024 + ((sx + i) & 1023)) as usize]).collect();
                    for (i, p) in row.into_iter().enumerate() { self.store((((dy + j) & 511) * 1024 + ((dx + i as u32) & 1023)) as usize, p); }
                }
                self.cost += (w * h * 2) as u64;
                if let Some(r) = &mut self.record { r.change(dx as i32, dy as i32, w as i32, h as i32); r.events.push(Event::Copy { from: [sx, sy], to: [dx, dy], w, h }); }
            }
            0xa0..=0xdf => {
                let im = Img { x: f[1] & 1023, y: f[1] >> 16 & 511, w: ((f[2] & 0xffff).wrapping_sub(1) & 1023) + 1, h: ((f[2] >> 16).wrapping_sub(1) & 511) + 1, i: 0 };
                if c < 0xc0 { self.image = Some(im) } else { self.out = Some(im) }
            }
            0xe1 => self.status = self.status & !0x7ff | f[0] & 0x7ff,
            0xe2 => self.tw = [f[0] & 31, f[0] >> 5 & 31, f[0] >> 10 & 31, f[0] >> 15 & 31],
            0xe3 => { self.clip[0] = (f[0] & 1023) as i32; self.clip[1] = (f[0] >> 10 & 511) as i32; }
            0xe4 => { self.clip[2] = (f[0] & 1023) as i32; self.clip[3] = (f[0] >> 10 & 511) as i32; }
            0xe5 => self.off = [s11(f[0]), s11(f[0] >> 11)],
            0xe6 => self.status = self.status & !0x1800 | (f[0] & 3) << 11,
            _ => {}
        }
    }
    /// Tell the finer picture about a shape: corners with the command word that holds their place.
    fn tell(&mut self, p: &Paint, v: &[(V, usize)]) {
        if self.record.is_none() { return; }
        let of = |g: fn(&V) -> i32| (v.iter().map(|k| g(&k.0)).min().unwrap(), v.iter().map(|k| g(&k.0)).max().unwrap());
        let (xs, ys) = (of(|k| k.x), of(|k| k.y));
        if xs.1 - xs.0 > 1023 || ys.1 - ys.0 > 511 { return; }
        if p.tex {
            let ((u0, u1), (v0, v1)) = if self.tw[0] | self.tw[1] != 0 { ((0, 255), (0, 255)) } else { (of(|k| k.u), of(|k| k.v)) };
            let shift = match p.page >> 7 & 3 { 0 => 2, 1 => 1, _ => 0 };
            let (bx, by) = ((p.page & 15) * 64, (p.page >> 4 & 1) * 256);
            self.texture(bx + (u0 as u32 >> shift), by + v0 as u32, (u1 as u32 >> shift) - (u0 as u32 >> shift) + 1, (v1 - v0) as u32 + 1);
            if shift > 0 { self.texture((p.clut & 0x3f) * 16, p.clut >> 6 & 511, if shift == 2 { 16 } else { 256 }, 1); }
        }
        let (off, clip, window) = (self.off, self.clip, self.tw);
        let r = self.record.as_mut().unwrap();
        let corners = v.iter().map(|(k, word)| {
            let [x, y, depth] = r.fine.get(*word).copied().flatten().unwrap_or([k.x as f32, k.y as f32, 0.0]);
            Corner { at: [x + off[0] as f32, y + off[1] as f32], depth, rgb: k.c.map(|c| c as u8), uv: [k.u as f32, k.v as f32] }
        }).collect();
        r.events.push(Event::Shape(Shape { corners, clip, textured: p.tex, raw: p.raw, blend: p.semi.then_some((p.page >> 5 & 3) as u8), page: p.page, palette: p.clut, window, side: r.side }));
        let (x0, y0) = ((xs.0 + off[0]).max(clip[0]), (ys.0 + off[1]).max(clip[1]));
        r.change(x0, y0, (xs.1 + off[0]).min(clip[2]) - x0 + 1, (ys.1 + off[1]).min(clip[3]) - y0 + 1);
    }
    /// Record a part of video memory if it changed, in whole squares.
    fn texture(&mut self, x: u32, y: u32, w: u32, h: u32) {
        let r = self.record.as_mut().unwrap();
        for j in y >> 6..=(y + h - 1).min(511) >> 6 { for i in x >> 6..=x + w - 1 >> 6 {
            let (i, bit) = (i & 15, 1u128 << (j * 16 + (i & 15)));
            if r.changed & bit == 0 { continue; }
            r.changed &= !bit;
            r.events.push(Event::Texture { x: i * 64, y: j * 64, w: 64, h: 64, data: part(&self.vram, i * 64, j * 64, 64, 64) });
        } }
    }
    fn texel(&self, p: &Paint, u: i32, v: i32) -> u16 {
        let u = (u as u32 & 255) & !(self.tw[0] * 8) | (self.tw[2] & self.tw[0]) * 8;
        let v = (v as u32 & 255) & !(self.tw[1] * 8) | (self.tw[3] & self.tw[1]) * 8;
        let (bx, by) = ((p.page & 15) * 64, (p.page >> 4 & 1) * 256);
        let at = |x: u32, y: u32| self.vram[((y & 511) * 1024 + (x & 1023)) as usize];
        let (cx, cy) = ((p.clut & 0x3f) * 16, p.clut >> 6 & 511);
        match p.page >> 7 & 3 {
            0 => at(cx + (at(bx + u / 4, by + v) as u32 >> (u % 4 * 4) & 15), cy),
            1 => at(cx + (at(bx + u / 2, by + v) as u32 >> (u % 2 * 8) & 255), cy),
            _ => at(bx + u, by + v),
        }
    }
    #[inline] fn plot(&mut self, p: &Paint, x: i32, y: i32, c: [i32; 3], u: i32, v: i32) {
        let mut stp = true;
        let mut bit15 = 0;
        let mut c = c;
        if p.tex {
            let t = self.texel(p, u, v);
            if t == 0 { return; }
            stp = t & 0x8000 != 0;
            bit15 = t & 0x8000;
            let tc = [(t & 31) as i32, (t >> 5 & 31) as i32, (t >> 10 & 31) as i32];
            if p.raw { c = tc.map(|k| k << 3); } else { for k in 0..3 { c[k] = tc[k] * c[k] >> 4; } }
        }
        if p.dither && !(p.tex && p.raw) { let d = DITHER[(y & 3) as usize][(x & 3) as usize]; for k in &mut c { *k += d; } }
        let mut c = c.map(|k| k.clamp(0, 255) >> 3);
        let o = (y * 1024 + x) as usize;
        if p.semi && stp {
            let b = self.vram[o];
            let b = [(b & 31) as i32, (b >> 5 & 31) as i32, (b >> 10 & 31) as i32];
            for k in 0..3 { c[k] = match p.page >> 5 & 3 { 0 => (b[k] + c[k]) >> 1, 1 => (b[k] + c[k]).min(31), 2 => (b[k] - c[k]).max(0), _ => (b[k] + (c[k] >> 2)).min(31) }; }
        }
        self.store(o, c[0] as u16 | (c[1] as u16) << 5 | (c[2] as u16) << 10 | bit15);
    }
    fn polygon(&mut self, f: &[u32]) {
        self.counts[0] += 1;
        let c = f[0] >> 24;
        let (tex, quad, shade) = (c & 4 != 0, c & 8 != 0, c & 16 != 0);
        let n = if quad { 4 } else { 3 };
        let mut v = [V::default(); 4];
        let mut words = [0; 4];
        let (mut i, mut clut, mut page) = (0, 0, self.status & 0x1ff);
        for k in 0..n {
            if k == 0 || shade { v[k].c = rgb(f[i]); i += 1; } else { v[k].c = v[0].c; }
            v[k].x = s11(f[i]); v[k].y = s11(f[i] >> 16); words[k] = i; i += 1;
            if tex {
                v[k].u = (f[i] & 255) as i32; v[k].v = (f[i] >> 8 & 255) as i32;
                if k == 0 { clut = f[i] >> 16; } else if k == 1 { page = f[i] >> 16; }
                i += 1;
            }
        }
        if tex { self.status = self.status & !0x9ff | page & 0x1ff; }
        let raw = c & 1 != 0;
        let p = Paint { tex, raw, semi: c & 2 != 0, dither: self.status & 0x200 != 0 && (shade || (tex && !raw)), clut, page };
        if self.record.is_some() { let c: Vec<_> = v.into_iter().zip(words).take(n).collect(); self.tell(&p, &c); }
        self.tri(&p, [v[0], v[1], v[2]]);
        if quad { self.tri(&p, [v[1], v[2], v[3]]); }
    }
    fn tri(&mut self, p: &Paint, mut v: [V; 3]) {
        for a in 0..3 { for b in 0..a { if (v[a].x - v[b].x).abs() > 1023 || (v[a].y - v[b].y).abs() > 511 { return; } } }
        for k in &mut v { k.x += self.off[0]; k.y += self.off[1]; }
        let area = |a: &V, b: &V, x: i32, y: i32| (b.x - a.x) as i64 * (y - a.y) as i64 - (b.y - a.y) as i64 * (x - a.x) as i64;
        let mut ar = area(&v[0], &v[1], v[2].x, v[2].y);
        if ar == 0 { return; }
        if ar < 0 { v.swap(1, 2); ar = -ar; }
        let (x0, x1) = (v.iter().map(|k| k.x).min().unwrap().max(self.clip[0]), v.iter().map(|k| k.x).max().unwrap().min(self.clip[2] + 1));
        let (y0, y1) = (v.iter().map(|k| k.y).min().unwrap().max(self.clip[1]), v.iter().map(|k| k.y).max().unwrap().min(self.clip[3] + 1));
        // Pixels on right and bottom edges are not drawn.
        let bias = |a: &V, b: &V| if b.y < a.y || (b.y == a.y && b.x > a.x) { 0 } else { -1i64 };
        let e = [(1, 2), (2, 0), (0, 1)];
        let bi = e.map(|(a, b)| bias(&v[a], &v[b]));
        let grad = |g: fn(&V) -> i32| { // 16.16 plane through the three vertices
            let (d1, d2) = ((g(&v[1]) - g(&v[0])) as i64, (g(&v[2]) - g(&v[0])) as i64);
            let dx = ((d1 * (v[2].y - v[0].y) as i64 - d2 * (v[1].y - v[0].y) as i64) << 16) / ar;
            let dy = ((d2 * (v[1].x - v[0].x) as i64 - d1 * (v[2].x - v[0].x) as i64) << 16) / ar;
            (dx, dy, ((g(&v[0]) as i64) << 16) + 0x8000)
        };
        let g = [grad(|k| k.c[0]), grad(|k| k.c[1]), grad(|k| k.c[2]), grad(|k| k.u), grad(|k| k.v)];
        for y in y0..y1 {
            let mut w = e.map(|(a, b)| area(&v[a], &v[b], x0, y));
            let step = e.map(|(a, b)| -(v[b].y - v[a].y) as i64);
            let mut at = g.map(|(dx, dy, c)| c + dx * (x0 - v[0].x) as i64 + dy * (y - v[0].y) as i64);
            for x in x0..x1 {
                if w[0] + bi[0] >= 0 && w[1] + bi[1] >= 0 && w[2] + bi[2] >= 0 && y < 512 && x < 1024 {
                    let q = at.map(|k| (k >> 16) as i32);
                    self.plot(p, x, y, [q[0], q[1], q[2]], q[3], q[4]);
                    self.cost += 1;
                }
                for k in 0..3 { w[k] += step[k]; }
                for k in 0..5 { at[k] += g[k].0; }
            }
        }
    }
    fn line(&mut self, c0: u32, a: (u32, u32), b: (u32, u32)) {
        self.counts[1] += 1;
        let p = Paint { tex: false, raw: false, semi: c0 >> 25 & 1 != 0, dither: self.status & 0x200 != 0, clut: 0, page: self.status & 0x1ff };
        let (x0, y0, x1, y1) = (s11(a.1), s11(a.1 >> 16), s11(b.1), s11(b.1 >> 16));
        let (ca, cb) = (rgb(a.0), rgb(b.0));
        let (dx, dy) = (x1 - x0, y1 - y0);
        let n = dx.abs().max(dy.abs());
        if dx.abs() > 1023 || dy.abs() > 511 { return; }
        if self.record.is_some() { let end = |x, y, c| (V { x, y, c, u: 0, v: 0 }, usize::MAX); self.tell(&p, &[end(x0, y0, ca), end(x1, y1, cb)]); }
        for i in 0..=n {
            let l = |s: i32, d: i32| if n == 0 { s } else { (((s as i64) << 32) + (((d as i64) << 32) / n as i64) * i as i64 + (1 << 31) >> 32) as i32 };
            let (x, y) = (l(x0, dx) + self.off[0], l(y0, dy) + self.off[1]);
            if x < self.clip[0] || x > self.clip[2] || y < self.clip[1] || y > self.clip[3] { continue; }
            self.plot(&p, x, y, [0, 1, 2].map(|k| l(ca[k], cb[k] - ca[k])), 0, 0);
        }
        self.cost += n as u64;
    }
    fn rect(&mut self, f: &[u32]) {
        self.counts[2] += 1;
        let c = f[0] >> 24;
        let tex = c & 4 != 0;
        let (x, y) = (s11(f[1]) + self.off[0], s11(f[1] >> 16) + self.off[1]);
        let (mut u, mut v, mut clut) = (0, 0, 0);
        if tex { u = (f[2] & 255) as i32; v = (f[2] >> 8 & 255) as i32; clut = f[2] >> 16; }
        let (w, h) = match c >> 3 & 3 { 1 => (1, 1), 2 => (8, 8), 3 => (16, 16), _ => { let s = f[2 + tex as usize]; ((s & 1023) as i32, (s >> 16 & 511) as i32) } };
        let p = Paint { tex, raw: c & 1 != 0, semi: c & 2 != 0, dither: false, clut, page: self.status & 0x1ff };
        let col = rgb(f[0]);
        if self.record.is_some() && w > 0 && h > 0 {
            let (x, y) = (x - self.off[0], y - self.off[1]);
            let c: Vec<_> = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, j)| (V { x: x + i * w, y: y + j * h, c: col, u: u + i * w, v: v + j * h }, usize::MAX)).into();
            self.tell(&p, &c);
        }
        for j in 0..h { for i in 0..w {
            let (px, py) = (x + i, y + j);
            if px < self.clip[0] || px > self.clip[2] || py < self.clip[1] || py > self.clip[3] { continue; }
            self.plot(&p, px, py, col, u + i, v + j);
        } }
        self.cost += (w * h) as u64;
    }
    /// Where in video memory the visible picture is, and whether it has 24-bit colours; None while the screen is black.
    pub fn shown(&self) -> Option<(u32, u32, bool)> { (!self.blank).then_some((self.disp.0, self.disp.1, self.mode & 0x10 != 0)) }
    /// Size of the visible picture.
    pub fn size(&self) -> (usize, usize) {
        let w = (self.hrange.1.saturating_sub(self.hrange.0) / self.dot_div() + 2) & !3;
        let mut h = self.vrange.1.saturating_sub(self.vrange.0);
        if self.mode & 0x24 == 0x24 { h *= 2; }
        (w.clamp(1, 640) as usize, h.clamp(1, 480) as usize)
    }
    /// The visible picture as RGB bytes.
    pub fn picture(&self) -> (usize, usize, Vec<u8>) {
        let (w, h) = self.size();
        let mut o = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            let row = ((self.disp.1 as usize + y) & 511) * 1024;
            for x in 0..w {
                if self.blank { o.extend([0; 3]); }
                else if self.mode & 0x10 != 0 {
                    let b = self.disp.0 as usize * 2 + x * 3;
                    for k in 0..3 { let q = self.vram[row + ((b + k) / 2 & 1023)]; o.push(if (b + k) & 1 == 0 { q as u8 } else { (q >> 8) as u8 }); }
                } else {
                    let q = self.vram[row + ((self.disp.0 as usize + x) & 1023)] as u32;
                    for k in 0..3 { let c = q >> (5 * k) & 31; o.push((c << 3 | c >> 2) as u8); }
                }
            }
        }
        (w, h, o)
    }
}
