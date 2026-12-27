//! Screen clipping.

/// The original picture size.
pub const SCREEN: (i32, i32) = (320, 240);

fn outcode(x: i32, y: i32, (w, h): (i32, i32)) -> u32 {
    (if x < 0 { 1 } else if x >= w { 2 } else { 0 }) | (if y >= h { 4 } else if y < 0 { 8 } else { 0 })
}
/// Does a line touch the screen? Cohen-Sutherland clipping. (0x80097f48, gameplay overlay)
pub fn line_visible(mut a: (i32, i32), b: (i32, i32), size: (i32, i32)) -> bool {
    let (w, h) = size;
    let (mut ca, cb) = (outcode(a.0, a.1, size), outcode(b.0, b.1, size));
    while ca != 0 && cb != 0 {
        if ca & cb != 0 { return false; }
        let (dx, dy) = (b.0.wrapping_sub(a.0), b.1.wrapping_sub(a.1));
        let across = |y: i32| a.0.wrapping_add(dx.wrapping_mul(y.wrapping_sub(a.1)).wrapping_div(dy));
        let down = |x: i32| a.1.wrapping_add(dy.wrapping_mul(x.wrapping_sub(a.0)).wrapping_div(dx));
        // Both ends are outside here, and the original always moves the first one.
        a = if ca & 1 != 0 { (0, down(0)) } else if ca & 2 != 0 { (w - 1, down(w - 1)) }
            else if ca & 4 != 0 { (across(h - 1), h - 1) } else { (across(0), 0) };
        ca = outcode(a.0, a.1, size);
    }
    true
}
