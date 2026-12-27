//! Surface lighting.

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
        let mut i = if self.glow != 0 {
            let v = self.glow.wrapping_add(self.flash) as u32;
            let v = if v > 0x40 { 0x44 } else { v + 4 };
            v.min(0x6f)
        } else if self.flash != 0 {
            0x170 + self.flash.wrapping_add(4).clamp(0, 0x6f) as u32
        } else {
            0x70 + level.clamp(0, 0xff) as u32
        };
        if flatten { i = (((i as i32).wrapping_mul(self.contrast) >> 8) + (0x100 - self.contrast >> 1)) as u32; }
        i
    }
}
