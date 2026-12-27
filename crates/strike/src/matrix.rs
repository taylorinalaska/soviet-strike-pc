//! 3x3 matrices of 16.16 numbers and the transform unit.
use crate::host::{Host, V3};

const RTPS: u32 = 0x18_0001;
/// Rotate vector 0 and add the translation, all with 12 fraction bits.
const TRANSFORM: u32 = 0x48_0012;
const SQUARE: u32 = 0xa0_0428;

/// Load a rotation, given as nine words in the order the unit wants them.
fn load(w: &mut impl Host, m: u32, order: [u32; 9]) {
    if m == 0 { return; }
    let v = order.map(|k| w.i32(m + k * 4) >> 4);
    for k in 0..4 { w.gte_ctl(k, v[k * 2] as u32 & 0xffff | (v[k * 2 + 1] as u32) << 16); }
    w.gte_ctl(4, v[8] as u32 & 0xffff);
}
fn move_to(w: &mut impl Host, t: u32, shift: u32) {
    let v = if t == 0 { [0; 3] } else { w.vec(t).map(|x| x >> (shift & 31)) };
    for k in 0..3 { w.gte_ctl(5 + k, v[k] as u32); }
}
/// Use a matrix and offset for later transforms. (0x8001aa9c)
pub fn use_matrix(w: &mut impl Host, m: u32, t: u32, shift: u32) { load(w, m, [0, 3, 6, 1, 4, 7, 2, 5, 8]); move_to(w, t, shift) }
/// The same with the matrix turned round, which undoes a rotation. (0x8001ab8c)
pub fn use_inverse(w: &mut impl Host, m: u32, t: u32, shift: u32) { load(w, m, [0, 1, 2, 3, 4, 5, 6, 7, 8]); move_to(w, t, shift) }

/// Results 1 to 3 of the last command as 16.16.
fn result(w: &mut impl Host) -> V3 { [25, 26, 27].map(|k| (w.gte_get(k) << 8) as i32) }
fn put(w: &mut impl Host, xy: u32, z: u32) { w.gte_put(0, xy); w.gte_put(1, z); }
/// Transform a 16.16 point with the matrix in use.
pub fn transform(w: &mut impl Host, v: V3) -> V3 {
    put(w, (v[0] >> 8) as u32 & 0xffff | ((v[1] >> 8) as u32) << 16, (v[2] >> 8) as u32);
    w.gte_run(TRANSFORM);
    result(w)
}
/// Transform a point stored as packed 16-bit values.
pub fn transform_packed(w: &mut impl Host, p: u32) -> V3 {
    let (xy, z) = (w.r32(p), w.r32(p + 4));
    put(w, xy, z);
    w.gte_run(TRANSFORM);
    result(w)
}
/// Rotate a point. (0x8001af30)
pub fn rotate_point(w: &mut impl Host, m: u32, v: u32, out: u32) { use_matrix(w, m, 0, 8); let p = w.vec(v); let r = transform(w, p); w.set_vec(out, r); }
/// Rotate and move a point by a 12-word transform. (0x8001afd0)
pub fn transform_point(w: &mut impl Host, m: u32, v: u32, out: u32) { let p = w.vec(v); let r = to_world(w, m, p); w.set_vec(out, r); }
pub fn to_world(w: &mut impl Host, m: u32, v: V3) -> V3 { use_matrix(w, m, m + 0x24, 8); transform(w, v) }
/// Rotate several points. (0x8001ad78)
pub fn rotate_points(w: &mut impl Host, m: u32, v: u32, out: u32, n: u32) {
    use_matrix(w, m, 0, 8);
    for k in 0..n { let p = w.vec(v + k * 12); let r = transform(w, p); w.set_vec(out + k * 12, r); }
}

/// Table-driven 1/x. (0x80019cfc)
pub fn reciprocal(w: &mut impl Host, v: i32) -> i32 {
    let lead = if v < 0 { (!v).leading_zeros() } else { v.leading_zeros() } as i32;
    let sh = 0x14 - lead;
    let mut t = |k: i32| w.i32(0x8007_d194u32.wrapping_add((k as u32) << 2));
    if sh > 0 { t(v >> sh) >> sh } else { let s = -sh as u32 & 31; t(v << s) << s }
}
/// The same for either sign. (0x80019d88)
pub fn reciprocal_signed(w: &mut impl Host, v: i32) -> i32 { if v < 1 { reciprocal(w, v.wrapping_neg()).wrapping_neg() } else { reciprocal(w, v) } }
/// Square of a vector's length. (0x80019e90)
pub fn length_squared(w: &mut impl Host, p: u32) -> i32 {
    let v = w.vec(p);
    for k in 0..3 { w.gte_put(9 + k, (v[k] >> 8) as u32); }
    w.gte_run(SQUARE);
    (0..3).fold(0i32, |s, k| s.wrapping_add(w.gte_get(25 + k) as i32))
}
/// Scale a vector to length 1 and return its old length. (0x80019ee0)
pub fn normalize(w: &mut impl Host, p: u32) -> i32 {
    let n = crate::math::sqrt(length_squared(w, p) as u32) as i32;
    if n > 0 { let r = reciprocal(w, n); let v = w.vec(p); w.set_vec(p, v.map(|x| crate::math::mul(x, r))); }
    n
}
fn small(a: i32, b: i32) -> i32 { (a >> 2).wrapping_mul(b >> 2) >> 12 }
/// (0x8001a550)
pub fn cross(w: &mut impl Host, a: u32, b: u32, out: u32) {
    let (a, b) = (w.vec(a), w.vec(b));
    let c = |i: usize, j: usize| small(b[i], a[j]).wrapping_sub(small(b[j], a[i]));
    w.set_vec(out, [c(2, 1), c(0, 2), c(1, 0)]);
}
/// out = a + b * scale. (0x8001a614)
pub fn add_scaled(w: &mut impl Host, a: u32, b: u32, scale: i32, out: u32) {
    for k in 0..3 { let v = w.i32(a + k * 4).wrapping_add(crate::math::mul(w.i32(b + k * 4), scale)); w.set(out + k * 4, v); }
}
/// (0x80018dbc)
pub fn identity(w: &mut impl Host, m: u32) { for k in 0..9 { w.w32(m + k * 4, if k % 4 == 0 { 0x1_0000 } else { 0 }); } }
/// Rotation about one axis: 0 = x, 1 = y, 2 = z. (0x80018ecc)
pub fn axis_rotation(w: &mut impl Host, axis: u32, angle: u32, m: u32) {
    let (s, c) = w.tables().sin_cos(angle);
    identity(w, m);
    let list: &[(u32, i32)] = match axis {
        0 => &[(4, c), (8, c), (5, s), (7, -s)],
        1 => &[(0, c), (8, c), (6, s), (2, -s)],
        2 => &[(0, c), (4, c), (1, s), (3, -s)],
        _ => &[],
    };
    for &(k, v) in list { w.set(m + k * 4, v); }
}
/// Rotation from yaw, pitch and roll. (0x8001907c)
pub fn from_angles(w: &mut impl Host, yaw: u32, pitch: u32, roll: u32, m: u32) {
    let (y, p, r) = (yaw & 0xfff, pitch & 0xfff, roll & 0xfff);
    match (y != 0, p != 0, r != 0) {
        (false, false, false) => return identity(w, m),
        (_, false, false) => return axis_rotation(w, 1, y, m),
        (false, true, false) => return axis_rotation(w, 0, p, m),
        (false, false, true) => return axis_rotation(w, 2, r, m),
        _ => {}
    }
    let t = w.tables();
    let ((sy, cy), (sp, cp), (sr, cr)) = (t.sin_cos(y), t.sin_cos(p), t.sin_cos(r));
    let v = if r == 0 {
        [cy, 0, -sy, small(sp, sy), cp, small(sp, cy), small(cp, sy), -sp, small(cp, cy)]
    } else if y == 0 {
        [cr, small(sr, cp), small(sr, sp), -sr, small(cr, cp), small(cr, sp), 0, -sp, cp]
    } else if p == 0 {
        [small(cr, cy), sr, -small(cr, sy), -small(sr, cy), cr, small(sr, sy), sy, 0, cy]
    } else {
        let (sp2, sy, cy, cp, sr, cr) = (sp >> 2, sy >> 2, cy >> 2, cp >> 2, sr >> 2, cr >> 2);
        let (a, b) = (sr * sp2 >> 14, sp2 * cr >> 14);
        [(cr * cy >> 12) + (a * sy >> 12), sr * cp >> 12, (a * cy >> 12) - (cr * sy >> 12),
         (b * sy >> 12) - (sr * cy >> 12), cr * cp >> 12, (sr * sy >> 12) + (b * cy >> 12),
         cp * sy >> 12, -sp, cp * cy >> 12]
    };
    for (k, x) in v.into_iter().enumerate() { w.set(m + k as u32 * 4, x); }
}
/// Row offsets inside a transform come from a small table. (0x80019044, 0x80019004)
fn row(w: &mut impl Host, m: u32, k: u32) -> u32 { m + w.r32(0x8007_4d9c + k * 4) * 4 }
pub fn set_row(w: &mut impl Host, m: u32, k: u32, v: u32) { let p = row(w, m, k); let v = w.vec(v); w.set_vec(p, v); }
pub fn get_row(w: &mut impl Host, m: u32, k: u32, out: u32) { let p = row(w, m, k); let v = w.vec(p); w.set_vec(out, v); }
/// (0x80018de8)
pub fn copy(w: &mut impl Host, from: u32, to: u32) { crate::list::copy(w, from, to, 12) }

/// Screen distance and centre.
pub fn lens(w: &mut impl Host, cy: i32) { let h = w.r32(0x8007_e570); w.gte_ctl(26, h); w.gte_ctl(24, 0xa0 << 16); w.gte_ctl(25, (cy as u32) << 16); }
/// Screen x, y, depth and size of a world point. (0x80017008)
pub fn project(w: &mut impl Host, p: u32, out: u32) {
    let (v, c) = (w.vec(p), w.vec(0x8009_2f0c));
    const VIEW: u32 = 0x8009_2f98;
    use_matrix(w, VIEW, 0, 8);
    let t = transform(w, [0, 1, 2].map(|k| v[k].wrapping_sub(c[k])));
    for k in 0..3 { w.gte_ctl(5 + k, (t[k] >> 8) as u32); }
    lens(w, 0x78);
    put(w, 0, 0);
    w.gte_run(RTPS);
    let s = w.gte_get(14) as i32;
    w.set(out, s as i16 as i32);
    w.set(out + 4, s >> 16);
    let z = w.gte_get(27) as i32;
    w.set(out + 8, z);
    let k = crate::math::div(w.i32(0x8007_e570) << 3, z);
    let zoom = w.i32(0x8007_e624);
    w.set(out + 12, ((k >> 8).wrapping_mul(0x16e) >> 8).wrapping_mul(zoom));
}
/// Project packed points to (x, y) pairs with visibility flags; true if none is off the top or left.
/// With `view` set, also keep view-space points, and a depth beside each pair. (0x8001713c, 0x80017294)
///
/// The original meant to test all four edges, but its limits are 65536 times too big,
/// so only negative positions count as outside.
fn project_all(w: &mut impl Host, m: u32, pts: u32, view: Option<u32>, screen: u32, flags: u32, n: u32) -> bool {
    use_matrix(w, m, m + 0x24, 8);
    lens(w, -0x78);
    let mut any = 0;
    for k in 0..n {
        let (xy, z) = (w.r32(pts + k * 8), w.r32(pts + k * 8 + 4));
        put(w, xy, z);
        w.gte_run(RTPS);
        let s = w.gte_get(14) as i32;
        let (x, y) = (s as i16 as i32, -(s >> 16));
        w.w16(screen + k * 8, x as u16);
        w.w16(screen + k * 8 + 2, y as u16);
        if let Some(v) = view {
            let z = w.gte_get(27);
            w.w16(screen + k * 8 + 4, z as u16);
            let r = result(w);
            w.set_vec(v + k * 12, r);
        }
        let f = ((x as u32 <= 320 << 16) as u8) << 5 | ((y as u32 <= 240 << 16) as u8) << 4;
        any |= f;
        w.w8(flags + k, f);
    }
    any == 0x30
}
pub fn project_points(w: &mut impl Host, m: u32, pts: u32, screen: u32, flags: u32, n: u32) -> bool { project_all(w, m, pts, None, screen, flags, n) }
pub fn project_points_3d(w: &mut impl Host, m: u32, pts: u32, view: u32, screen: u32, flags: u32, n: u32) -> bool { project_all(w, m, pts, Some(view), screen, flags, n) }
/// Screen size of radii attached to projected points. (0x80019c5c)
pub fn project_sizes(w: &mut impl Host, screen: u32, sizes: u32, out: u32, n: u32) {
    let h = w.i32(0x8007_e570);
    for k in 0..n {
        let (i, r) = (w.r32(sizes + k * 8), w.i32(sizes + k * 8 + 4));
        let z = w.i16(screen.wrapping_add(i << 3) + 4) << 12;
        w.set(out + k * 4, crate::math::div(h.wrapping_mul(r), z));
    }
}

/// Add a vector times a scale to a point, with little precision. (0x8001a714)
pub fn move_along(w: &mut impl Host, from: u32, by: u32, scale: i32, out: u32) {
    for k in [0, 4, 8] { let v = w.i32(from + k).wrapping_add((w.i32(by + k) >> 2).wrapping_mul(scale >> 2) >> 12); w.set(out + k, v); }
}
fn rough(v: V3) -> i32 { let mut v = v.map(i32::wrapping_abs); v.sort(); v[2].wrapping_add(v[0].wrapping_add(v[1]) >> 2) }
/// Rough distance between two points. (0x8001a784)
pub fn rough_distance(w: &mut impl Host, a: u32, b: u32) -> i32 { let (a, b) = (w.vec(a), w.vec(b)); rough([0, 1, 2].map(|k| a[k].wrapping_sub(b[k]))) }
/// (0x8001a97c)
pub fn rough_length(w: &mut impl Host, v: u32) -> i32 { let v = w.vec(v); rough(v) }
/// Shift a vector until its length is between a half and one. Returns the rough length. (0x8001a9f4)
pub fn rough_normalize(w: &mut impl Host, p: u32) -> i32 {
    let n = rough_length(w, p);
    let top = 31 - if n < 0 { n.leading_ones() } else { n.leading_zeros() } as i32;
    if top < 0 { return n; }
    let v = w.vec(p);
    w.set_vec(p, v.map(|c| if top < 16 { c << (15 - top) } else { c >> (top - 15) }));
    n
}
/// Distance between two points on a plane. (0x8001b17c)
pub fn flat_distance(w: &mut impl Host, a: u32, b: u32) -> u32 {
    use crate::math;
    let mut square = |k: u32| { let d = w.i32(b + k).wrapping_sub(w.i32(a + k)); math::mul(d, d) as u32 };
    let n = square(0).wrapping_add(square(4));
    math::sqrt(n)
}
/// Turn a vector by yaw, pitch and roll. (0x8003d450)
pub fn turn_vector(w: &mut impl Host, v: u32, a: u32) {
    let (a, mut p) = (w.vec(a), w.vec(v));
    let t = w.tables();
    (p[2], p[0]) = t.rotate((a[0].wrapping_neg() >> 16) as u32, p[2], p[0]);
    (p[1], p[2]) = t.rotate((a[1] >> 16) as u32, p[1], p[2]);
    if a[2] != 0 { (p[0], p[1]) = t.rotate((a[2] >> 16) as u32, p[0], p[1]); }
    w.set_vec(v, p);
}
/// Rough flat distance of a point from another, as seen along some angles. (0x8003d39c)
pub fn turned_distance(w: &mut impl Host, angles: u32, from: u32, to: u32) -> i32 {
    let (a, b) = (w.vec(from), w.vec(to));
    let r = w.push(0x28);
    w.set_vec(r + 0x10, [0, 1, 2].map(|k| b[k].wrapping_sub(a[k])));
    turn_vector(w, r + 0x10, angles);
    let v = w.vec(r + 0x10);
    w.pop(0x28);
    let (x, y) = (v[0].wrapping_abs(), v[1].wrapping_abs());
    x.wrapping_add(y).wrapping_sub(x.min(y) >> 1)
}
