//! The PC's own menu, drawn over the game in the style of its menus: picture, sound, keys, and leaving the game.
use crate::settings::{Settings, BUTTONS};
use strike::{data, text::{Font, Glyph}};

pub const WIDE: usize = 320;
pub const HIGH: usize = 240;
const BLUE: [u8; 3] = [99, 165, 247];
const GOLD: [u8; 3] = [239, 189, 82];
const GREEN: [u8; 3] = [82, 239, 33];
const TEAL: [u8; 3] = [24, 132, 140];
const ORANGE: [u8; 3] = [173, 107, 24];
const DARK: [u8; 4] = [20, 8, 10, 225];
const STEP: i32 = 12;

/// The game's own font: its characters and picture, four bits a pixel (the first in the high half), brighter for higher numbers.
struct Letters { font: Font, wide: usize, pixels: Vec<u8> }
impl Letters {
    fn new(file: &[u8]) -> Result<Letters, String> {
        let font = data::font(file)?;
        let at = data::u32_at(file, 0x1c).ok_or("short font")? as usize;
        let (wide, high) = (data::u16_at(file, at + 4).ok_or("short font")? as usize, data::u16_at(file, at + 6).ok_or("short font")? as usize);
        let p = file.get(at + 16..at + 16 + wide * high / 2).ok_or("font picture cut off")?;
        Ok(Letters { font, wide, pixels: p.iter().flat_map(|b| [b >> 4, b & 15]).collect() })
    }
    fn glyph(&self, c: u8) -> Option<Glyph> { self.font.find(c as u32).map(|k| self.font.glyphs[k]) }
    fn width(&self, s: &str) -> i32 { s.bytes().filter_map(|c| self.glyph(c)).map(|g| g.advance as i32).sum() }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press { Up, Down, Left, Right, Yes, No }
/// What the window has to do after a press.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Then { Stay, Close, Quit }
#[derive(Clone, Copy, PartialEq)]
enum Page { Main, Keys, Pad }
#[derive(Clone, Copy, PartialEq, Debug)]
enum Row { Resume, FullScreen, Sharp, Wide, Edges, Pictures, Sync, Volume, Behind, Keys, Pad, Reset, Quit, Bind(usize), Back }
const MAIN: [Row; 13] = [Row::Resume, Row::FullScreen, Row::Sharp, Row::Wide, Row::Edges, Row::Pictures, Row::Sync, Row::Volume, Row::Behind, Row::Keys, Row::Pad, Row::Reset, Row::Quit];

pub struct Options { small: Letters, large: Letters, page: Page, row: usize, /** Waiting for a key for this button. */ pub waiting: Option<usize>, pub open: bool }
impl Options {
    /// Fonts come from the game's disc.
    pub fn new(small: &[u8], large: &[u8]) -> Result<Options, String> { Ok(Options { small: Letters::new(small)?, large: Letters::new(large)?, page: Page::Main, row: 0, waiting: None, open: false }) }
    fn rows(&self) -> Vec<Row> { if self.page == Page::Main { MAIN.to_vec() } else { (0..14).map(Row::Bind).chain([Row::Back]).collect() } }
    fn top(&self) -> i32 { if self.page == Page::Main { 52 } else { 42 } }
    pub fn show(&mut self) { (self.open, self.page, self.row, self.waiting) = (true, Page::Main, 0, None); }
    /// Is a key for the keyboard, rather than a pad button, wanted?
    pub fn wants_key(&self) -> bool { self.waiting.is_some() && self.page == Page::Keys }
    pub fn wants_pad(&self) -> bool { self.waiting.is_some() && self.page == Page::Pad }
    /// The awaited key or button; nothing leaves it as it was.
    pub fn bind(&mut self, s: &mut Settings, name: Option<&str>) {
        let Some(k) = self.waiting.take() else { return };
        if let Some(n) = name { Settings::bind(if self.page == Page::Keys { &mut s.keys } else { &mut s.pads }, k, n); }
    }
    pub fn press(&mut self, s: &mut Settings, p: Press) -> Then {
        let rows = self.rows();
        match p {
            Press::Up => { self.row = (self.row + rows.len() - 1) % rows.len(); return Then::Stay; }
            Press::Down => { self.row = (self.row + 1) % rows.len(); return Then::Stay; }
            Press::No => { if self.page == Page::Main { self.open = false; return Then::Close; } self.leave(); return Then::Stay; }
            _ => {}
        }
        let flip = |b: &mut bool| *b = !*b;
        match rows[self.row] {
            Row::FullScreen => flip(&mut s.full_screen),
            Row::Sharp => flip(&mut s.sharp),
            Row::Wide => flip(&mut s.wide),
            Row::Edges => flip(&mut s.smooth_edges),
            Row::Pictures => flip(&mut s.smooth_pictures),
            Row::Sync => flip(&mut s.wait_for_screen),
            Row::Behind => flip(&mut s.pause_behind),
            Row::Volume => s.volume = match p { Press::Left => s.volume.saturating_sub(10), Press::Right => (s.volume + 10).min(100), _ => (s.volume + 10) % 110 },
            row if p == Press::Yes => match row {
                Row::Resume => { self.open = false; return Then::Close; }
                Row::Keys => (self.page, self.row) = (Page::Keys, 0),
                Row::Pad => (self.page, self.row) = (Page::Pad, 0),
                Row::Reset => *s = Settings { full_screen: s.full_screen, window: s.window, ..Default::default() },
                Row::Quit => return Then::Quit,
                Row::Bind(k) => self.waiting = Some(k),
                _ => self.leave(),
            },
            _ => {}
        }
        Then::Stay
    }
    fn leave(&mut self) { self.row = if self.page == Page::Pad { 10 } else { 9 }; self.page = Page::Main; }
    /// The mouse is at this place of the 320 x 240 picture; true if on a row, which it then chooses.
    pub fn point(&mut self, x: f32, y: f32) -> bool {
        let k = ((y - self.top() as f32 + 3.0) / STEP as f32).floor();
        let on = self.waiting.is_none() && (30.0..290.0).contains(&x) && k >= 0.0 && (k as usize) < self.rows().len();
        if on { self.row = k as usize; }
        on
    }
    /// 320 x 240 pixels of red, green, blue and how solid.
    pub fn draw(&self, s: &Settings) -> Vec<u8> {
        let mut c = Canvas(vec![0; WIDE * HIGH * 4]);
        c.fill(24, 14, 272, 214, DARK);
        c.frame(24, 14, 272, 214, ORANGE);
        let title = match self.page { Page::Main => "OPTIONS", Page::Keys => "KEYBOARD", Page::Pad => "GAMEPAD" };
        c.text(&self.large, title, 34, if self.page == Page::Main { 26 } else { 19 }, GOLD);
        let yes = |b: bool| if b { "On" } else { "Off" }.to_string();
        for (k, row) in self.rows().into_iter().enumerate() {
            let y = self.top() + k as i32 * STEP;
            let (name, value) = match row {
                Row::Resume => ("Resume Game", String::new()),
                Row::FullScreen => ("Full Screen", yes(s.full_screen)),
                Row::Sharp => ("Picture", if s.sharp { "Sharp" } else { "Original 320x240" }.into()),
                Row::Wide => ("Shape", if s.wide { "Wide" } else { "Original 4:3" }.into()),
                Row::Edges => ("Smooth Edges", yes(s.smooth_edges)),
                Row::Pictures => ("Smooth Textures", yes(s.smooth_pictures)),
                Row::Sync => ("Vertical Sync", yes(s.wait_for_screen)),
                Row::Volume => ("Volume", format!("{}%", s.volume)),
                Row::Behind => ("Pause In Background", yes(s.pause_behind)),
                Row::Keys => ("Keyboard Controls", String::new()),
                Row::Pad => ("Gamepad Controls", String::new()),
                Row::Reset => ("Restore Defaults", String::new()),
                Row::Quit => ("Quit To Windows", String::new()),
                Row::Back => ("Back", String::new()),
                Row::Bind(k) => (BUTTONS[k].2, if self.waiting == Some(k) { if self.page == Page::Pad { "Press A Button..." } else { "Press A Key..." }.into() } else {
                    let l = if self.page == Page::Keys { &s.keys[k] } else { &s.pads[k] };
                    if l.is_empty() { "None".into() } else { l.iter().map(|n| if self.page == Page::Pad { pad_name(n) } else { spoken(n) }).collect::<Vec<_>>().join(", ") }
                }),
            };
            let on = k == self.row;
            // Settings that only matter for the sharp picture.
            let idle = !s.sharp && matches!(row, Row::Wide | Row::Edges | Row::Pictures);
            if on { c.frame(30, y - 3, 260, STEP + 1, GREEN); }
            c.text(&self.small, name, 36, y - 3, if on { GOLD } else if idle { TEAL } else { BLUE });
            let w = self.small.width(&value);
            c.text(&self.small, &value, 284 - w, y - 3, if on { GOLD } else if idle { TEAL } else { BLUE });
        }
        c.0
    }
}
/// Pad buttons as they are marked on most pads for the PC.
fn pad_name(n: &str) -> String {
    match n {
        "South" => "A", "East" => "B", "West" => "X", "North" => "Y", "LeftTrigger" => "LB", "RightTrigger" => "RB", "LeftTrigger2" => "LT", "RightTrigger2" => "RT", "Select" => "View", "Start" => "Menu",
        "LeftThumb" => "Left Stick", "RightThumb" => "Right Stick", "LeftUp" => "Stick Up", "LeftDown" => "Stick Down", "LeftLeft" => "Stick Left", "LeftRight" => "Stick Right",
        _ => return if let Some(way) = n.strip_prefix("DPad") { format!("Pad {way}") } else { spoken(n) },
    }.into()
}
/// `KeyW` as `W`, `ArrowUp` as `Arrow Up`.
fn spoken(n: &str) -> String {
    let n = n.strip_prefix("Key").or(n.strip_prefix("Digit")).unwrap_or(n);
    let mut out = String::new();
    for c in n.chars() { if c.is_ascii_uppercase() && out.chars().last().is_some_and(|p| p.is_ascii_lowercase()) { out.push(' '); } out.push(c); }
    out
}
struct Canvas(Vec<u8>);
impl Canvas {
    fn put(&mut self, x: i32, y: i32, c: [u8; 4]) {
        if !(0..WIDE as i32).contains(&x) || !(0..HIGH as i32).contains(&y) { return; }
        self.0[(y as usize * WIDE + x as usize) * 4..][..4].copy_from_slice(&c);
    }
    fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: [u8; 4]) { for j in 0..h { for i in 0..w { self.put(x + i, y + j, c); } } }
    fn frame(&mut self, x: i32, y: i32, w: i32, h: i32, [r, g, b]: [u8; 3]) {
        let c = [r, g, b, 255];
        self.fill(x, y, w, 1, c); self.fill(x, y + h - 1, w, 1, c); self.fill(x, y, 1, h, c); self.fill(x + w - 1, y, 1, h, c);
    }
    /// `y` is the top of the line.
    fn text(&mut self, l: &Letters, s: &str, mut x: i32, y: i32, colour: [u8; 3]) {
        for b in s.bytes() {
            let Some(g) = l.glyph(b) else { continue };
            for j in 0..g.h as usize { for i in 0..g.w as usize {
                let v = l.pixels.get((g.v as usize + j) * l.wide + g.u as usize + i).copied().unwrap_or(0) as u32;
                if v > 1 { let [r, g_, b] = colour.map(|c| (c as u32 * v / 15) as u8); self.put(x + g.dx as i32 + i as i32, y + g.dy as i32 + j as i32, [r, g_, b, 255]); }
            } }
            x += g.advance as i32;
        }
    }
}
