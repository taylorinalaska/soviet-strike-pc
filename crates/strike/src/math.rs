//! 16.16 fixed-point maths. Angles have 4096 steps per turn.

/// Lookup tables, read from the player's own copy of the game.
pub struct Tables {
    /// First quarter of a sine wave: 1025 entries, 1.0 = 0x8000. (0x80072d98)
    pub sine: Vec<i32>,
    /// Length of (a, b) for 7-bit a and b, 64 entries per row. (pointer at 0x8007df10)
    pub length: Vec<u16>,
}

/// Multiply two 16.16 numbers.
#[inline]
pub fn mul(a: i32, b: i32) -> i32 { ((a as i64 * b as i64) >> 16) as i32 }

impl Tables {
    /// Sine and cosine as 16.16. (0x80017fd4)
    pub fn sin_cos(&self, angle: u32) -> (i32, i32) {
        let i = (angle & 0x3ff) as usize;
        let (up, down) = (self.sine[i] << 1, self.sine[0x400 - i] << 1);
        match angle >> 10 & 3 {
            0 => (up, down),
            1 => (down, -up),
            2 => (-up, -down),
            _ => (-down, up),
        }
    }
    /// Rotate a point. (0x8001a814)
    pub fn rotate(&self, angle: u32, x: i32, y: i32) -> (i32, i32) {
        let (s, c) = self.sin_cos(angle);
        (mul(c, x).wrapping_sub(mul(s, y)), mul(s, x).wrapping_add(mul(c, y)))
    }
    /// Signed distance of a point from a line through (`ox`, `oy`) at `angle`. (0x8001a290)
    pub fn line_side(&self, x: i32, y: i32, ox: i32, oy: i32, angle: u32) -> i32 {
        let (s, c) = self.sin_cos((angle & 0xfff).wrapping_neg());
        mul(c, x.wrapping_sub(ox)).wrapping_sub(mul(s, oy.wrapping_sub(y)))
    }
    /// Table-driven length of a 2D vector. (0x80018ce8)
    pub fn length(&self, x: i32, y: i32) -> i32 {
        let (a, b) = (x.wrapping_abs(), y.wrapping_abs());
        let (long, short) = if a < b { (b, a) } else { (a, b) };
        // The original asks the maths chip for leading sign bits, not leading zeros.
        let bits = if long < 0 { (!long).leading_zeros() } else { long.leading_zeros() };
        let sh = bits.wrapping_sub(2) & 31;
        let hi = |v: i32| (((v as u32) << sh) >> 24) as usize;
        ((self.length[hi(long) * 0x40 + hi(short)] as i32) << 15) >> sh
    }
}

/// Unsigned 16.16 divide by shift and subtract. (0x8001832c)
///
/// Kept bit by bit: the original only subtracts when the remainder is strictly larger,
/// so exact divisions come out one step lower than a normal divide.
pub fn div_unsigned(n: u32, d: u32) -> u32 {
    let (mut rem, mut rest, mut q, mut carry) = (n >> 15, n << 17, 0u32, false);
    for _ in 0..32 {
        q <<= 1;
        if carry || d < rem {
            rem = rem.wrapping_sub(d);
            q |= 1;
        }
        carry = rem >> 31 != 0;
        rem = rem << 1 | rest >> 31;
        rest <<= 1;
    }
    q
}
/// Signed 16.16 divide. (0x80018384)
pub fn div(n: i32, d: i32) -> i32 {
    let q = div_unsigned(n.wrapping_abs() as u32, d.wrapping_abs() as u32) as i32;
    if (n < 0) != (d < 0) { q.wrapping_neg() } else { q }
}
/// Square root of a 16.16 number. (0x800182e0)
pub fn sqrt(mut v: u32) -> u32 {
    let (mut rem, mut root) = (0u32, 0u32);
    for _ in 0..24 {
        rem = rem << 2 | v >> 30;
        v <<= 2;
        let t = root * 4 + 1;
        root *= 2;
        if t <= rem { rem -= t; root += 1; }
    }
    root
}
/// Cheap distance: the longer side plus half the shorter one.
pub fn rough_distance(ax: i32, az: i32, bx: i32, bz: i32) -> i32 {
    let gap = |p: i32, q: i32| if q < p { p.wrapping_sub(q) } else { q.wrapping_sub(p) };
    let (x, z) = (gap(ax, bx), gap(az, bz));
    x.wrapping_add(z).wrapping_sub(x.min(z) >> 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn divide_keeps_the_original_quirk() {
        assert_eq!(div(3 << 16, 2 << 16), 0x17fff); // exact quotients land one step low
        assert_eq!(div(-(3 << 16), 2 << 16), -0x17fff);
        assert_eq!(div(1 << 16, 3 << 16), 0x5555);
    }
    #[test]
    fn square_roots() { assert_eq!(sqrt(4 << 16), 2 << 16); assert_eq!(sqrt(2 << 16), 0x16a09); }
}
