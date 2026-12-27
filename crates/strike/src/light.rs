//! Surface lighting.
use crate::host::Host;

/// Scene light, set once per object. Addresses are the original globals.
#[derive(Clone, Copy, Debug)]
pub struct Light {
    pub dir: [i32; 3], // 0x8007e7f8
    pub flash: i32,    // 0x8007e268
    pub glow: i32,     // 0x8007e26c
    pub contrast: i32, // 0x8007e270
    pub mask: u32,     // 0x8007e264
}
impl Light {
    /// Index into the colour ramp for a surface. (0x8001602c)
    pub fn shade(&self, normal: [i32; 3], tone: u32, flatten: bool) -> u32 {
        let dot = (0..3).fold(0i32, |s, k| s.wrapping_add((self.dir[k] >> 2).wrapping_mul(normal[k] >> 2) >> 12));
        let level = (dot.wrapping_add(0x1_0000) >> 9).wrapping_add((tone << 2 | tone >> 2) as i32 - 0x20);
        let mut i = self.ramp(level);
        if flatten { i = (((i as i32).wrapping_mul(self.contrast) >> 8) + (0x100 - self.contrast >> 1)) as u32; }
        i
    }
    /// Place a brightness in the ramp: glowing and flashing objects have their own ranges.
    fn ramp(&self, level: i32) -> u32 {
        if self.glow != 0 {
            let v = self.glow.wrapping_add(self.flash) as u32;
            if v > 0x40 { 0x44 } else { v + 4 }
        } else if self.flash != 0 {
            0x170 + self.flash.wrapping_add(4).clamp(0, 0x6f) as u32
        } else {
            0x70 + level.clamp(0, 0xff) as u32
        }
    }
    /// The scene light as the game stores it.
    pub fn load(w: &mut impl Host) -> Light { Light { dir: w.vec(0x8007_e7f8), flash: w.i32(0x8007_e268), glow: w.i32(0x8007_e26c), contrast: w.i32(0x8007_e270), mask: w.r32(0x8007_e264) } }
}
const RAMP: u32 = 0x8007_e804;
/// Colour of a textured surface. (0x8001602c)
pub fn shade(w: &mut impl Host, normal: u32, tone: u32, flatten: u32) -> u32 {
    let l = Light::load(w);
    let n = w.vec(normal);
    w.r32(RAMP.wrapping_add(l.shade(n, tone, flatten != 0).wrapping_mul(4))) & l.mask
}
/// Colour of a plain surface: a base colour plus a second one scaled by the light. (0x80016198)
pub fn plain_colour(w: &mut impl Host, normal: u32, material: u32) -> u32 {
    let l = Light::load(w);
    // 15-bit colour to three 8-bit channels, red first.
    let split = |c: u32| [10, 5, 0].map(|s| { let v = c >> s & 0x1f; v << 3 | v >> 2 });
    let base = split(w.u16(material + 10)).map(|v| v as i32 - 0x80 >> 8);
    let n = w.vec(normal);
    let dot = (0..3).fold(0i32, |s, k| s.wrapping_add((l.dir[k] >> 2).wrapping_mul(n[k] >> 2) >> 12));
    let c = if w.r32(material) & 0xf000 == 0 || dot < 0 {
        base[0] as u32 | (base[1] << 8) as u32 | (base[2] << 16) as u32
    } else {
        let lit = split(w.u16(material + 12));
        (0..3).fold(0, |c, k| {
            let level = (lit[k].wrapping_mul(dot as u32) >> 16).wrapping_add(base[k] as u32) as i32;
            c | w.u8(RAMP + l.ramp(level) * 4 + k as u32) << (8 * k)
        })
    };
    c & l.mask
}
/// Light of a scene: direction, contrast, and tables of colours by brightness: 112 steps up to a colour, 256 from the
/// middle of the scale, 112 from half the colour to white. The record has the direction's two angles, glow, three
/// parts of the colour and contrast; without one a plain light is used. (0x80014cb4)
pub fn set_scene(w: &mut impl Host, p: u32) {
    let (pitch, yaw, glow, colour, contrast) = if p == 0 { (900, 1600, -0x40, [0xc0; 3], 0x50) } else {
        (w.i16(p + 2), w.i16(p), w.i8(p + 4).clamp(-0x60, 0x60), std::array::from_fn(|k| w.u8(p + 5 + k as u32).min(0xc0)), w.u8(p + 8))
    };
    crate::sequence::from_polar(w, 0x10000, pitch as u32, yaw as u32, 0x8009_3004);
    w.set(0x8007_e260, glow);
    w.w32(0x8007_e270, contrast);
    let mix = |v: [u32; 3]| v[0] | v[1].wrapping_mul(0x100) | v[2].wrapping_mul(0x10000);
    for k in 1..0x71 { w.w32(0x8007_e804 + (k - 1) * 4, mix(colour.map(|c| (((c >> 1) + 0x33) * k / 0x70).wrapping_sub(0x33)))); }
    let middle = (glow + 0x80) as u32;
    for k in 1..0x101u32 { w.w32(0x8007_e9c4 + (k - 1) * 4, mix(colour.map(|c| (c.wrapping_sub(middle).wrapping_mul(k) >> 8).wrapping_add(middle)))); }
    for k in 1..0x71 { w.w32(0x8007_edc4 + (k - 1) * 4, mix(colour.map(|c| (0xff - (c >> 1)) * k / 0x70 + (c >> 1)))); }
}
