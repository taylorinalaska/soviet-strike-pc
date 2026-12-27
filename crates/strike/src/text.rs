//! Bitmap fonts and text measurement.

/// One character of a `.PFN` font: 11 bytes on disc.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Glyph { pub code: u16, pub w: u8, pub h: u8, pub u: u16, pub v: u16, pub advance: i8, pub dx: i8, pub dy: i8 }
pub const GLYPH_SIZE: usize = 11;

impl Glyph {
    pub fn parse(b: &[u8]) -> Glyph {
        let h = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
        Glyph { code: h(0), w: b[2], h: b[3], u: h(4), v: h(6), advance: b[8] as i8, dx: b[9] as i8, dy: b[10] as i8 }
    }
}
/// Glyphs sorted by character code.
pub struct Font { pub glyphs: Vec<Glyph> }
impl Font {
    pub fn parse(b: &[u8], count: usize) -> Font { Font { glyphs: b.chunks_exact(GLYPH_SIZE).take(count).map(Glyph::parse).collect() } }
    /// Position of a character. Most fonts start at the space, so try that slot first. (0x80051568)
    pub fn find(&self, code: u32) -> Option<usize> {
        let guess = code.wrapping_sub(0x20) as usize;
        if self.glyphs.get(guess).is_some_and(|g| g.code as u32 == code) { return Some(guess); }
        self.glyphs.binary_search_by_key(&(code as u16), |g| g.code).ok()
    }
    /// Width and tallest glyph of up to `limit` characters, stopping at a zero. (0x80051810)
    pub fn measure(&self, text: &[u8], limit: usize) -> (i32, u32) {
        text.iter().take_while(|c| **c != 0).take(limit).filter_map(|c| self.find(*c as u32))
            .fold((0, 0), |(w, h), i| (w + self.glyphs[i].advance as i32, h.max(self.glyphs[i].h as u32)))
    }
}
