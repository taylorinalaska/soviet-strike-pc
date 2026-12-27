//! 3D models: placing, projecting and drawing them.
//!
//! A model header points at its points (+0x28), normals (+0x2c), faces (+0x30), materials
//! (+0x34) and sphere sizes (+0x38). A placed model is: model, 9-word rotation, position,
//! centre in the world, door/part state.
use crate::{draw, host::{Host, V3}, light, matrix, texture};

const VIEW: u32 = 0x8007_e7b0;
const EYE_DIR: u32 = 0x8007_e7a4;
const NORMAL: u32 = 0x8007_e7ec;
const SCREEN: u32 = 0x8007_e250;
const FLAGS: u32 = 0x8007_e254;
const ORDER: u32 = 0x8007_e258;
const RADII: u32 = 0x8007_e248;
const CAMERA_SPIN: u32 = 0x8007_e574;

/// Scratch memory for one model. (0x80014498 empties it, 0x800144ac takes some)
pub fn scratch_reset(w: &mut impl Host) { let v = w.r32(0x8007_e23c); w.w32(0x8007_e240, v); }
pub fn scratch(w: &mut impl Host, bytes: i32) -> u32 { let p = w.r32(0x8007_e240); w.add(0x8007_e240, bytes.wrapping_add(3) & !3); p }

/// Turn a placed model to three angles. (0x80015070)
pub fn set_angles(w: &mut impl Host, m: u32, a: u32) { angles(w, a, m + 4) }
fn angles(w: &mut impl Host, a: u32, out: u32) {
    let v = [2, 6, 10].map(|k| w.i16(a + k));
    matrix::from_angles(w, v[0] as u32, -v[1] as u32, -v[2] as u32, out);
}
/// (0x800150a8)
pub fn set_position(w: &mut impl Host, m: u32, p: u32) { matrix::set_row(w, m + 4, 3, p) }
/// Turn a placed model further. (0x80015018)
pub fn add_angles(w: &mut impl Host, m: u32, a: u32) {
    let f = w.push(0x40);
    angles(w, a, f + 8);
    matrix::rotate_points(w, m + 4, f + 8, m + 4, 3);
    w.pop(0x40);
}
/// Work out where the model's centre is. (0x80015170)
pub fn update_centre(w: &mut impl Host, m: u32, model: u32) {
    let c = if model == 0 { w.vec(m + 0x28) } else {
        matrix::use_matrix(w, m + 4, m + 0x28, 8);
        let p = w.r32(model + 0x28) + 4;
        matrix::transform_packed(w, p)
    };
    w.set_vec(m + 0x34, c);
}
/// Rotation and position as the camera sees them. (0x80016d88)
pub fn to_view(w: &mut impl Host, t: u32, out: u32) {
    let (p, c) = (w.vec(t + 0x24), w.vec(0x8009_2f0c));
    w.set_vec(t + 0x24, [0, 1, 2].map(|k| p[k].wrapping_sub(c[k])));
    matrix::rotate_points(w, 0x8009_2f18, t, out, 4);
    w.set_vec(t + 0x24, p);
}
/// Place a model in view and find its centre there. (0x80015220)
pub fn place_in_view(w: &mut impl Host, m: u32, view: u32, centre: u32) {
    let view = if view == 0 { VIEW } else { view };
    to_view(w, m + 4, view);
    matrix::use_matrix(w, view, view + 0x24, 8);
    let model = w.r32(m);
    let p = w.r32(model + 0x28) + 4;
    let c = matrix::transform_packed(w, p);
    w.set_vec(if centre == 0 { 0x8007_e7e0 } else { centre }, c);
}
fn project(w: &mut impl Host, m: u32, keep_3d: bool) -> bool {
    let model = w.r32(m);
    let points = w.r32(model + 0x28);
    let n = w.i32(points);
    let flags = scratch(w, n);
    w.w32(FLAGS, flags);
    w.w8(flags, 0x30);
    let screen = scratch(w, n << 3);
    w.w32(SCREEN, screen);
    let space = scratch(w, if keep_3d { n * 12 } else { 12 });
    w.w32(0x8007_e24c, space);
    let c = w.vec(0x8007_e7e0);
    w.set_vec(space, c);
    // Point 0 is the centre, already done.
    let n = (n - 1) as u32;
    let seen = if keep_3d { matrix::project_points_3d(w, VIEW, points + 12, space + 12, screen + 8, flags + 1, n) } else { matrix::project_points(w, VIEW, points + 12, screen + 8, flags + 1, n) };
    if !seen { return false; }
    let sizes = w.r32(model + 0x38);
    let n = w.i32(sizes);
    if n > 0 {
        let out = scratch(w, n << 2);
        w.w32(RADII, out);
        matrix::project_sizes(w, screen, sizes + 4, out, n as u32);
    }
    true
}
/// (0x800154b0)
pub fn project_flat(w: &mut impl Host, m: u32) -> bool { project(w, m, false) }
/// (0x80015388)
pub fn project_3d(w: &mut impl Host, m: u32) -> bool { project(w, m, true) }
/// Bring a model's textures into video memory and correct its texture positions for any
/// that have moved since last time. (0x80014888)
pub fn load_textures(w: &mut impl Host, model: u32) -> u32 {
    let t = w.r32(model - 4);
    if t == 0 { return 0; }
    for k in 0..w.i16(t).max(0) as u32 {
        let e = t + 4 + k * 12;
        let (id, image) = (w.u16(e + 4), w.r32(e + 8));
        let (wide, high) = (w.i16(image + 4), w.i16(image + 6));
        let page = texture::page_for(w, image + 12, id, wide, high, 0);
        let loads = w.r32(texture::LOADED + id * 8 + 4);
        if w.r32(e) == loads { continue; }
        w.w32(e, loads);
        let (x, y) = if page == 0 { (0, 0) } else { (w.r16(page + 16), w.r16(page + 8)) };
        w.w16(image, x);
        w.w16(image + 2, y);
        let (dx, dy) = ((x as u8 & 0x3f).wrapping_sub(w.r8(e + 6)), (y as u8).wrapping_sub(w.r8(e + 7)));
        w.w8(e + 6, x as u8 & 0x3f);
        w.w8(e + 7, y as u8);
        move_textures(w, model, image, dx, dy);
    }
    0
}
fn move_textures(w: &mut impl Host, model: u32, image: u32, dx: u8, dy: u8) {
    let t = w.r32(model + 0x34);
    let (x, y) = (w.i16(image) as u32, w.i16(image + 2) as u32);
    let shift = |w: &mut _, p: u32, by: u8| { let v = Host::r8(w, p); Host::w8(w, p, v.wrapping_add(by)); };
    for k in 0..w.i16(t).max(0) as u32 {
        let e = t + 4 + k * 16;
        let kind = w.r8(e);
        if kind != 4 && kind != 8 { continue; }
        let uv = w.r32(e + 4);
        if w.r32(uv + 16) == image {
            let depth = w.u8(uv + 10);
            let dx = ((dx as u32) << (2u32.wrapping_sub(depth) & 31)) as u8;
            if kind == 8 { shift(w, e + 2, dx); shift(w, e + 3, dx); }
            let blend = w.u8(uv + 11);
            w.w16(uv + 6, draw::texture_page(depth, blend, x, y) as u16);
            for c in 0..4 { shift(w, uv + c * 4, dx); shift(w, uv + c * 4 + 1, dy); }
        }
        let pal = w.r32(uv + 20);
        if w.r32(pal) == image { let (px, py) = (w.u8(pal + 4).wrapping_add(x), w.u8(pal + 5).wrapping_add(y)); w.w16(uv + 2, draw::palette_id(px, py) as u16); }
    }
}
/// Draw faces in file order. (0x800150d0)
pub fn plain_order(w: &mut impl Host, m: u32) {
    let model = w.r32(m);
    let faces = w.r32(model + 0x30);
    let n = w.i32(faces);
    if n < 2 {
        let p = scratch(w, 5);
        w.w32(ORDER, p);
        w.set(p, n);
        w.w8(p + 4, 0);
        return;
    }
    let p = scratch(w, n + 4);
    w.w32(ORDER, p);
    for k in 0..n as u32 { w.w8(p + 4 + k, k as u8); }
    w.w32(0x8007_e274, 1);
    w.set(p, n);
}
/// Draw a placed model. The top byte of `effect` picks glow or flash. (0x8001650c)
pub fn draw_model(w: &mut impl Host, m: u32, effect: u32) -> bool {
    scratch_reset(w);
    let (eye, at) = (w.vec(crate::land::EYE), w.vec(m + 0x34));
    matrix::use_inverse(w, m + 4, 0, 8);
    let d = matrix::transform(w, [0, 1, 2].map(|k| eye[k].wrapping_sub(at[k])));
    w.set_vec(EYE_DIR, d);
    matrix::normalize(w, EYE_DIR);
    let sun = w.vec(0x8009_3004);
    let l = matrix::transform(w, sun);
    w.set_vec(0x8007_e7f8, l);
    let model = w.r32(m);
    let head = w.r32(model);
    let seen = if head >> 25 & 3 < 2 { project_flat(w, m) } else { project_3d(w, m) };
    if !seen { return false; }
    load_textures(w, model);
    w.w32(0x8007_e274, 0);
    if w.r32(model) & 0x2000_0000 == 0 { plain_order(w, m); } else {
        // Eight stored face orders, one for each eighth of a turn.
        matrix::use_inverse(w, VIEW, 0, 8);
        let c = w.vec(0x8007_e7e0);
        let r = matrix::transform(w, c);
        let (x, z) = (r[0].wrapping_neg(), r[2].wrapping_neg());
        let k = match (x < 0, z < 0) {
            (true, true) => if x <= z { 6 } else { 7 },
            (true, false) => if z <= r[0] { 5 } else { 4 },
            (false, true) => (x >= r[2]) as u32,
            (false, false) => if z <= x { 2 } else { 3 },
        };
        w.w32(0x8007_e25c, k);
        let p = w.r32(model + 4 + k * 4);
        w.w32(ORDER, p);
    }
    w.w32(0x8007_e264, 0xff_ffff);
    w.w32(0x8007_e26c, 0);
    w.w32(0x8007_e268, 0);
    if effect >> 24 != 0 {
        let k = effect >> 28 & 3;
        if effect >> 30 == 2 { w.w32(0x8007_e268, k << 4) } else { w.w32(0x8007_e26c, (3 - k) * 16) }
    }
    draw_faces(w, m);
    true
}
/// (0x80015f70)
pub fn draw_faces(w: &mut impl Host, m: u32) {
    let model = w.r32(m);
    let faces = w.r32(model + 0x30);
    let mut k = 0;
    loop {
        let order = w.r32(ORDER);
        if k >= w.r32(order) { break; }
        let f = faces + 4 + w.u8(order + 4 + k) * 8;
        let p = shape(w, m, f);
        if p != 0 { let model = w.r32(m); let t = w.r32(model + 0x34) + w.u8(f + 2) * 16 + 4; paint(w, t, p); }
        k += 1;
    }
}
const fn xy(x: i32, y: i32) -> u32 { x as u32 & 0xffff | (y as u32) << 16 }

/// Put a face's corners in a new shape, or return 0 if it cannot be seen. (0x800155c8)
pub fn shape(w: &mut impl Host, m: u32, f: u32) -> u32 {
    let model = w.r32(m);
    let (head, pts) = (w.r32(f), w.r32(f + 4));
    let material = w.r32(model + 0x34) + (head >> 16 & 0xff) * 16 + 4;
    let plain = w.r8(material) == 1;
    w.w32(0x8007_e278, 1);
    let screen = w.r32(SCREEN);
    let radii = w.r32(RADII);
    let point = |w: &mut _, k: u32| Host::r32(w, screen + (pts >> (8 * k) & 0xff) * 8);
    let radius = |w: &mut _, k: u32| Host::i32(w, radii + (pts >> (8 * k) & 0xff) * 4);
    let spin = |w: &mut _, x: i32, y: i32| { let a = Host::r32(w, CAMERA_SPIN); let r = Host::tables(w).rotate(a, x, y); (r.0 >> 16, r.1 >> 16) };
    let split = |p: u32| ((p & 0xffff) as i32, p as i32 >> 16);
    // Flat pictures always face the camera.
    let face_camera = |w: &mut _| { let d = Host::vec(w, EYE_DIR); Host::set_vec(w, NORMAL, d); };
    let fine;
    let exact = |w: &mut _, k: u32| Host::noted(w, screen + (pts >> (8 * k) & 0xff) * 8);
    // Corners around a point.
    let around = |c: [f32; 3], d: [[f32; 2]; 4]| d.map(|d| [c[0] + d[0], c[1] + d[1], c[2]]);
    let corners = match head >> 10 & 0x3f {
        // Square sprite.
        4 => {
            let r = radius(w, 2) >> 12;
            let (x, y) = split(point(w, 0));
            let (c, f) = (exact(w, 0), radius(w, 2) as f32 / 4096.0);
            fine = around(c, [[-f, -f], [f, -f], [f, f], [-f, f]]);
            face_camera(w);
            [xy(x - r, y - r), xy(x + r, y - r), xy(x + r, y + r), xy(x - r, y + r)]
        }
        // Square sprite that keeps level as the camera spins.
        5 => {
            let r = radius(w, 2) << 4;
            let (x, y) = split(point(w, 0));
            let (a, b) = spin(w, r, 0);
            let (c, [p, q]) = (exact(w, 0), turned(w, r, 0));
            fine = around(c, [[-p + q, -p - q], [p + q, -p + q], [p - q, p + q], [-p - q, p - q]]);
            face_camera(w);
            [xy(x - a + b, y - a - b), xy(x + a + b, y - a + b), xy(x + a - b, y + a + b), xy(x - a - b, y + a - b)]
        }
        // Upright post between two points with its own widths.
        11 => {
            let (low, high) = (point(w, 0), point(w, 1));
            let (rl, rh) = (radius(w, 2) >> 12, radius(w, 3) >> 12);
            let (lo, hi) = (exact(w, 0), exact(w, 1));
            let (fl, fh) = (radius(w, 2) as f32 / 4096.0, radius(w, 3) as f32 / 4096.0);
            fine = [[lo[0] - fh, hi[1], hi[2]], [lo[0] + fh, hi[1], hi[2]], [hi[0] + fl, lo[1], lo[2]], [hi[0] - fl, lo[1], lo[2]]];
            face_camera(w);
            let side = |p: u32, y: u32, d: i32| (p & 0xffff).wrapping_add(d as u32) & 0xffff | y & 0xffff_0000;
            [side(low, high, -rh), side(low, high, rh), side(high, low, rl), side(high, low, -rl)]
        }
        // Sprite with separate width and height.
        12 => {
            let (x, y) = split(point(w, 0));
            let (a, b) = (radius(w, 2) >> 12, radius(w, 3) >> 12);
            let (c, f, g) = (exact(w, 0), radius(w, 2) as f32 / 4096.0, radius(w, 3) as f32 / 4096.0);
            fine = around(c, [[-f, -g], [f, -g], [f, g], [-f, g]]);
            face_camera(w);
            [xy(x - a, y - b), xy(x + a, y - b), xy(x + a, y + b), xy(x - a, y + b)]
        }
        13 => {
            let (x, y) = split(point(w, 0));
            let r = radius(w, 2) << 4;
            let (ax, ay) = spin(w, r, 0);
            let r = radius(w, 2) << 4;
            let (bx, by) = spin(w, 0, r);
            let (c, [ex, ey], [fx, fy]) = (exact(w, 0), turned(w, r, 0), turned(w, 0, r));
            fine = around(c, [[-ex - fx, -ey - fy], [ex - fx, ey - fy], [ex - fx, ey + fy], [-ex + fx, -ey + fy]]);
            face_camera(w);
            // The third corner takes -bx where a true rectangle needs +bx; the original does this too.
            [xy(x - ax - bx, y - ay - by), xy(x + ax - bx, y + ay - by), xy(x + ax - bx, y + ay + by), xy(x - ax + bx, y - ay + by)]
        }
        // Strip that grows with the model's state, such as a winch line.
        14 => {
            let k = (w.r32(m + 0x40) & 0x7f_ffff) >> 14;
            if k == 0 { return 0; }
            let p = point(w, 0);
            face_camera(w);
            let r = radius(w, 3) as u32;
            let (l, r_, top) = (p.wrapping_sub(4) & 0xffff, p.wrapping_add(4) & 0xffff, p & 0xffff_0000);
            let end = (r.wrapping_mul(k) >> 4).wrapping_add(top) & 0xffff_0000;
            let uv = w.r32(material + 4);
            let (a, b) = (w.u8(material + 2), w.u8(material + 3));
            let v = b.wrapping_add(k.wrapping_mul(a.wrapping_sub(b)) >> 8) as u8;
            w.w8(uv + 4, v);
            w.w8(uv, v);
            let (c, down) = (exact(w, 0), (r.wrapping_mul(k) >> 4) as f32 / 65536.0);
            fine = around(c, [[-4.0, 0.0], [4.0, 0.0], [4.0, down], [-4.0, down]]);
            [l | top, r_ | top, r_ | end, l | end]
        }
        _ => {
            w.w32(0x8007_e278, 0);
            let t = w.r32(model + 0x2c) + (head >> 24) * 8 + 4;
            let n = [0, 2, 4].map(|k| w.i16(t + k) * 4);
            w.set_vec(NORMAL, n);
            let side = w.r32(0x8007_e25c);
            if head & w.r32(0x8007_2d78 + side * 4) != 0 && facing(w, n) < 0 {
                if head & 0x100 == 0 { return 0; }
                if w.r32(0x8007_e274) != 0 { return 0; }
                w.set_vec(NORMAL, n.map(|v| -v));
            }
            let flags = w.r32(FLAGS);
            let seen = (0..4).fold(0, |a, k| a | w.u8(flags + (pts >> (8 * k) & 0xff)));
            if seen < 0x30 { return 0; }
            fine = [0, 1, 2, 3].map(|k| exact(w, k));
            [0, 1, 2, 3].map(|k| point(w, k))
        }
    };
    new_shape(w, plain, [corners[0], corners[1], corners[3], corners[2]], [fine[0], fine[1], fine[3], fine[2]])
}
/// Screen offset turned with the camera, unrounded.
fn turned(w: &mut impl Host, x: i32, y: i32) -> [f32; 2] { let a = w.r32(CAMERA_SPIN); let r = w.tables().rotate(a, x, y); [r.0 as f32 / 65536.0, r.1 as f32 / 65536.0] }
fn facing(w: &mut impl Host, n: V3) -> i32 { let d = w.vec(EYE_DIR); (0..3).fold(0i32, |s, k| s.wrapping_add((d[k] >> 2).wrapping_mul(n[k]))) }
/// Corners go in Z order; textured shapes leave gaps for texture positions.
fn new_shape(w: &mut impl Host, plain: bool, c: [u32; 4], fine: [[f32; 3]; 4]) -> u32 {
    let p = draw::slot(w);
    let gap = if plain { 4 } else { 8 };
    for (k, v) in c.into_iter().enumerate() { w.w32(p + 8 + k as u32 * gap, v); w.note(p + 8 + k as u32 * gap, fine[k]); }
    p
}
/// Colour or texture a shape and finish it. (0x80015d6c)
pub fn paint(w: &mut impl Host, material: u32, p: u32) {
    let head = w.r32(material);
    match head & 0xff {
        1 => {
            let c = light::plain_colour(w, NORMAL, material);
            w.w8(p + 3, 5);
            w.w32(p + 4, c | if (4..9).contains(&(head >> 8 & 0xf)) { 0x2a00_0000 } else { 0x2800_0000 });
        }
        4 | 8 => {
            let uv = w.r32(material + 4);
            let flat = w.r32(0x8007_e278);
            let c = light::shade(w, NORMAL, head >> 12 & 0xf, flat);
            let triangle = w.r32(uv + 12) & 0x2_0000 != 0;
            w.w8(p + 3, if triangle { 7 } else { 9 });
            w.w32(p + 4, c | if triangle { 0x2600_0000 } else { 0x2e00_0000 });
            for k in 0..4 { let v = w.r32(uv + k * 4); w.w32(p + 12 + k * 8, v); }
        }
        k => { w.call(0x8001_fe8c, &[0x8001_00e0, k]); return; }
    }
    draw::done(w);
}
/// Draw one loose face, such as a piece of wreckage. (0x800168fc)
pub fn draw_piece(w: &mut impl Host, _: u32, material: u32, normal: u32) {
    let n = [0, 2, 4].map(|k| w.i16(normal + k));
    let away = facing(w, n) < 0;
    w.set_vec(NORMAL, n.map(|v| if away { v * -4 } else { v * 4 }));
    let s = w.r32(SCREEN);
    let c = [0, 8, 24, 16].map(|k| w.r32(s + k));
    let fine = [0, 8, 24, 16].map(|k| w.noted(s + k));
    let plain = w.r8(material) == 1;
    let p = new_shape(w, plain, c, fine);
    w.w32(0x8007_e278, 0);
    paint(w, material, p);
}

/// A new model at the origin. (0x80014fc8)
pub fn set_up(w: &mut impl Host, m: u32, shape: u32) {
    unit(w, m + 4);
    for k in 13..16 { w.w32(m + k * 4, 0xff_0000); }
    w.w32(m, shape);
    w.w32(m + 0x40, 0);
}
/// No rotation and no movement. (0x80018d84)
pub fn unit(w: &mut impl Host, m: u32) { matrix::identity(w, m); w.set_vec(m + 0x24, [0; 3]); }

/// Use a rotation and a centre already in view. (0x80015330)
pub fn set_view(w: &mut impl Host, m: u32, centre: u32) { matrix::copy(w, m, VIEW); let c = w.vec(centre); w.set_vec(0x8007_e7e0, c); }
/// Project the four corners of a loose face. (0x80016868)
pub fn project_piece(w: &mut impl Host, _: u32, corners: u32) -> bool {
    let (f, s, c) = (scratch(w, 4), scratch(w, 0x40), scratch(w, 0x30));
    for (p, v) in [(FLAGS, f), (SCREEN, s), (0x8007_e24c, c)] { w.w32(p, v); }
    let v = w.vec(0x8007_e7e0);
    w.set_vec(c, v);
    matrix::project_points(w, VIEW, corners, s, f, 4)
}
/// Draw one face of a model on its own, placed by a matrix. (0x80016a38)
pub fn draw_loose(w: &mut impl Host, model: u32, m: u32, corners: u32, face: u32) -> bool {
    scratch_reset(w);
    to_view(w, m, VIEW);
    let c = w.vec(VIEW + 0x24);
    w.set_vec(0x8007_e7e0, c);
    let (eye, p) = (w.vec(crate::land::EYE), w.vec(m + 0x24));
    matrix::use_inverse(w, m, 0, 8);
    let v = matrix::transform(w, [0, 1, 2].map(|k| eye[k].wrapping_sub(p[k])));
    w.set_vec(EYE_DIR, v);
    matrix::normalize(w, EYE_DIR);
    let sun = w.vec(0x8009_3004);
    let v = matrix::transform(w, sun);
    w.set_vec(0x8007_e7f8, v);
    let seen = project_piece(w, m, corners);
    for (p, v) in [(0x8007_e264, 0xff_ffff), (0x8007_e26c, 0), (0x8007_e268, 0), (0x8007_e274, 0)] { w.w32(p, v); }
    if seen {
        let f = w.r32(model + 0x30) + face * 8;
        let material = w.r32(model + 0x34) + w.u8(f + 6) * 16 + 4;
        let normal = w.r32(model + 0x2c) + w.u8(f + 7) * 8 + 4;
        load_textures(w, model);
        draw_piece(w, m, material, normal);
    }
    seen
}
