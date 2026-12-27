//! Drawing the ground, strip by strip from the back, with objects drawn between strips.
use crate::{clip, draw, host::Host, land::{self, EYE}, math::{self, mul}, matrix, motion, object, texture};

/// Five ground points along the far and near edges of the screen, left to right.
pub const FAR: u32 = 0x800a_18a0;
pub const NEAR: u32 = 0x800a_18e8;
/// Middle of the four corners.
pub const CENTRE: u32 = 0x800a_18dc;
/// Which way the camera faces.
pub const YAW: u32 = 0x8007_e77c;
/// Directions of the view's edges: across the camera, far, left, right, near.
const ACROSS: u32 = 0x8009_c37c;
pub const FAR_EDGE: u32 = 0x8009_c380;
pub const LEFT_EDGE: u32 = 0x8009_c384;
pub const RIGHT_EDGE: u32 = 0x8009_c38c;
pub const NEAR_EDGE: u32 = 0x8009_c390;
/// Corner the working copy of the map was last loaded for.
const LOADED: u32 = 0x8009_c240;
const LEFT: u32 = 0x8009_c798;
const TOP: u32 = 0x800a_189c;
const CELLS: u32 = 0x8009_c79c;
const FLAGGED: u32 = 0x8009_c2f0;
/// Ripple of flagged cells: 16 steps by column and 16 by row.
const RIPPLE_X: u32 = 0x8009_c2fc;
const RIPPLE_Z: u32 = 0x8009_c33c;
const SHADES: u32 = 0x8009_c398;
/// Textured patches in view: how many, then row and column of each.
const PATCHES: u32 = 0x800a_1924;
const PATCH_COUNT: u32 = 0x800a_1f24;
const VIEW: u32 = 0x8009_2f98;
const RTPS: u32 = 0x18_0001;
const RTPT: u32 = 0x28_0030;

fn side(w: &mut impl Host, x: i32, z: i32) -> i32 { let e = w.vec(EYE); let a = w.r32(ACROSS); w.tables().line_side(x, z, e[0], e[2], a).wrapping_abs() }

/// Work out which part of the map is on screen, and load it. (0x8009831c)
pub fn find_view(w: &mut impl Host) {
    let yaw = w.i32(YAW);
    w.set(ACROSS, yaw + 0x400);
    for (y, edge) in [(0x84, NEAR), (-0xa4, FAR)] {
        for (k, x) in [-0xb0, -0x58, 0, 0x58, 0xb0].into_iter().enumerate() { land::screen_to_ground(w, x, y, edge + k as u32 * 12); }
    }
    let v = motion::heading_between(w, FAR, NEAR);
    w.w32(LEFT_EDGE, v);
    let v = motion::heading_between(w, FAR + 48, NEAR + 48);
    w.w32(RIGHT_EDGE, v);
    let mut depth = |edge: u32| [0, 1, 2, 3, 4].map(|k| { let p = w.vec(edge + k * 12); side(w, p[0], p[2]) });
    let (near, far) = (depth(NEAR), depth(FAR));
    let (last, first) = (near.into_iter().fold(0, i32::max), far.into_iter().fold(i32::MAX, i32::min));
    // Slide the outer corners along the sides until each edge is square to the camera.
    for (p, by, edge) in [(NEAR, last - near[0], LEFT_EDGE), (NEAR + 48, last - near[4], RIGHT_EDGE), (FAR, first - far[0], LEFT_EDGE), (FAR + 48, first - far[4], RIGHT_EDGE)] {
        if by == 0 { continue; }
        let (yaw, a) = (w.i32(YAW), w.i32(edge));
        let d = land::over_cosine(w, by.abs(), yaw.wrapping_sub(a).wrapping_abs() as u32);
        motion::step_forward(w, p, p + 8, if by < 0 { d.wrapping_neg() } else { d }, a as u32);
    }
    find_centre(w);
    let p = w.r32(0x8007_e170) + object::POS;
    let at = w.vec(p);
    if at[0] != 0 || at[2] != 0 {
        let pitch = w.r32(0x8007_e5ec);
        let up = land::clearance(w, p);
        let by = seen_offset(w, up, pitch);
        let yaw = w.r32(YAW);
        let (s, c) = w.tables().sin_cos(yaw);
        move_window(w, at[0].wrapping_add(mul(s, by)), at[2].wrapping_add(mul(c, by)));
    }
}
/// (0x8009a310)
pub fn find_centre(w: &mut impl Host) -> u32 {
    for k in [0, 8] {
        let sum = [NEAR, NEAR + 48, FAR, FAR + 48].into_iter().fold(0i32, |s, p| s.wrapping_add(w.i32(p + k)));
        w.set(CENTRE + k, sum / 4);
    }
    let c = w.vec(CENTRE);
    let y = land::height(w, c[0], c[2]);
    w.set(CENTRE + 4, y);
    CENTRE
}
/// How far behind an airborne object the ground seen through it lies. (0x8009b714)
pub fn seen_offset(w: &mut impl Host, up: i32, pitch: u32) -> i32 {
    let (s, c) = w.tables().sin_cos(pitch.wrapping_add(0x400));
    let r = matrix::reciprocal_signed(w, c);
    (up >> 16).wrapping_mul(mul(s, r)).wrapping_abs()
}

/// Load the 64 x 64 working cells around a point, only the new ones if it moved a little. (0x8009a3cc)
pub fn move_window(w: &mut impl Host, x: i32, z: i32) {
    let (was, was_z) = (w.i32(LOADED), w.i16(LOADED + 6));
    let (old_col, old_row) = (was >> 16 & 0x1ff, 0x1ff - (was_z & 0x1ff));
    let left = x.wrapping_sub(0x20_0000).clamp(0, 0x1bf_ffff);
    let mut top = z.wrapping_add(0x20_0000);
    if 0x1ff_ffffi32.wrapping_sub(top) < 0 { top = 0x1ff_ffff; }
    if 0x1ff_ffffi32.wrapping_sub(top) > 0x1bf_ffff { top = 0x40_0000; }
    w.set(LOADED, left);
    w.set(LOADED + 4, top);
    let (col, row) = (left >> 16 & 0x1ff, 0x1ff - (top >> 16 & 0x1ff));
    w.w16(LEFT, col as u16);
    w.w16(TOP, row as u16);
    let load = |w: &mut _, heights: bool, r: i32, c: i32| {
        let (r, c) = (r as u32, c as u32);
        if heights { land::load_height(w, r & 63, c & 63, r, c) } else { land::load_texture(w, r & 63, c & 63, r, c) }
    };
    let (dc, dr) = (col - old_col, row - old_row);
    if dr.abs() > 32 || dc.abs() > 32 || was == -1 {
        // Too far: load everything, from the unclamped corner.
        let (left, top) = (x.wrapping_sub(0x20_0000), z.wrapping_add(0x20_0000));
        w.set(LOADED, left);
        w.set(LOADED + 4, top);
        let (col, row) = (left >> 16 & 0x1ff, !(top >> 16) & 0x1ff);
        for heights in [true, false] { for r in 0..64 { for c in 0..64 { load(w, heights, row + r, col + c); } } }
        return;
    }
    let new = |d: i32, now: i32, old: i32| if d < 0 { now..now - d } else { old + 64..old + 64 + d };
    for heights in [true, false] {
        for c in new(dc, col, old_col) { for r in row..row + 64 { load(w, heights, r, c); } }
        for r in new(dr, row, old_row) { for c in col..col + 64 { load(w, heights, r, c); } }
    }
}
/// Reload one cell if it is in the working copy. (0x8009a80c)
pub fn reload_cell(w: &mut impl Host, row: u32, col: u32) {
    let (l, t, r, c) = (w.i16(LEFT), w.i16(TOP), row as i32, col as i32);
    if l <= c && t <= r && c < l + 64 && r < t + 64 {
        land::load_height(w, row & 63, col & 63, row, col);
        land::load_texture(w, row & 63, col & 63, row, col);
    }
}
/// Reload cells of map blocks that finished streaming in. (0x8009a04c)
pub fn reload_blocks(w: &mut impl Host) {
    const DONE: u32 = 0x8007_e618;
    while w.i32(DONE) < w.i32(0x8007_e6c8) {
        let k = w.i32(DONE) % 9;
        let b = w.r32(0x8009_20c8u32.wrapping_add((k * 4) as u32));
        let (t, l) = (w.i16(TOP) as u32, w.i16(LEFT) as u32);
        let (c0, r0) = (b >> 3 & 0x1fe0, (b & 0xff) * 32);
        for r in t.max(r0)..=(t + 63).min(r0 + 31) { for c in l.max(c0)..=(l + 63).min(c0 + 31) { reload_cell(w, r, c); } }
        w.add(DONE, 1);
    }
}
/// Halve the light left on every cell. (0x8009a24c)
pub fn fade_light(w: &mut impl Host) {
    for row in (0..64).rev() {
        let any = 0x8009_c8dc + row * 0x144;
        if w.r32(any) == 0 { continue; }
        let mut sum = 0;
        for col in 0..64 {
            let p = CELLS + 4 + row * 0x144 + col * 5;
            let v = w.i8(p);
            if v != 0 { sum += v / 2; w.w8(p, (v / 2) as u8); }
        }
        w.set(any, sum);
    }
}
/// Highest cell within a radius. (0x8009a8b8)
pub fn highest(w: &mut impl Host, x: i32, z: i32, reach: i32) -> i32 {
    let n = (reach << 1) >> 16;
    let mut best = 0;
    for i in 0..n {
        let cz = (z.wrapping_sub(reach).wrapping_add(i << 16) & 0x1ff_0000) + 0xffff;
        for j in 0..n {
            let cx = x.wrapping_sub(reach).wrapping_add(j << 16) & 0x1ff_0000;
            if math::rough_distance(x, z, cx, cz) < reach { best = best.max(land::height(w, cx, cz)); }
        }
    }
    best
}
/// Slope of the ground in a direction, as an angle. (0x8009b228)
pub fn slope(w: &mut impl Host, p: u32, heading: i32, reach: i32) -> u32 {
    let v = w.vec(p);
    let here = land::height(w, v[0], v[2]);
    let (s, c) = w.tables().sin_cos((heading >> 16) as u32);
    let there = land::height(w, v[0].wrapping_add(mul(s, reach)), v[2].wrapping_add(mul(c, reach)));
    (motion::direction(reach, here.wrapping_sub(there)) as u32 & 0xff) << 20
}
/// Height of the cell under a point. (0x80099f38)
pub fn cell_height(w: &mut impl Host, x: i32, z: i32) -> i32 { (land::height_byte(w, !(z >> 16) as u32 & 0x1ff, (x >> 16) as u32 & 0x1ff) as i32) << 13 }

/// Lengths of the two sides that meet a line at the given angles. (0x8009b34c)
fn sides(w: &mut impl Host, n: i32, a: u32, b: u32) -> [i32; 2] {
    if n == 0 { return [0; 2]; }
    let t = w.tables();
    let ((sa, ca), (sb, cb)) = (t.sin_cos(a), t.sin_cos(b));
    let (la, lb) = (math::div(n, ca).wrapping_abs(), math::div(n, cb).wrapping_abs());
    let (pb, pa) = (mul(sb, lb).wrapping_abs(), mul(sa, la).wrapping_abs());
    let sum = pb.wrapping_add(pa);
    let (steep_a, steep_b) = (ca.wrapping_abs() < 600, cb.wrapping_abs() < 600);
    let share = |l: i32, p: i32| l.wrapping_mul((p << 8).wrapping_div(sum)) >> 8;
    [if steep_a { i32::MAX } else if steep_b { n } else { share(la, pb) }, if steep_b { i32::MAX } else if steep_a { n } else { share(lb, pa) }]
}
pub fn side_lengths(w: &mut impl Host, n: i32, a: u32, b: u32, out_a: u32, out_b: u32) {
    let v = sides(w, n, a, b);
    for (p, v) in [out_a, out_b].into_iter().zip(v) { if p != 0 { w.set(p, v); } }
}

/// List the 2 x 2 cell patches on screen, whose textures must be ready. (0x80098840)
pub fn list_patches(w: &mut impl Host) {
    let c = [NEAR, NEAR + 48, FAR, FAR + 48].map(|p| w.vec(p));
    let least = |k: usize| c.iter().map(|v| v[k]).min().unwrap() & !0x3_ffff;
    let most = |k: usize| c.iter().map(|v| v[k]).max().unwrap().wrapping_add(0x2_0000);
    let (x0, x1, z0, z1) = (least(0), most(0), least(2), most(2));
    let eye = w.vec(EYE);
    let flagged = w.r32(FLAGGED) != 0;
    let mut n = 0u32;
    let mut z = z0;
    while z < z1 {
        let row = ((0x1ff - (z >> 16 & 0x1ff)) >> 1) as u32 * 2;
        let depth = (((0x1ff - row as i32) << 16 | 0xffff) - eye[2]) >> 8;
        let mut x = x0;
        while x < x1 {
            let col = (x >> 17 & 0xff) as u32 * 2;
            let across = ((col << 16) as i32 - eye[0]) >> 8;
            let mut point = |r: u32, c: u32| {
                let h = w.r8(CELLS + (col + c & 63) * 5 + (row + r & 63) * 0x144);
                let h = if flagged { h & 0x7f } else { h } as i32;
                ((across + c as i32 * 0x100) as u32 & 0xffff | (((h << 13) - eye[1] >> 8) as u32) << 16, depth - r as i32 * 0x100)
            };
            let four = [point(0, 0), point(0, 2), point(2, 2), point(2, 0)];
            let s = project_four(w, four).map(|s| (s as i16 as i32, s as i32 >> 16));
            if [(0, 1), (1, 2), (2, 3), (0, 3)].into_iter().any(|(a, b)| clip::line_visible(s[a], s[b], clip::SCREEN)) {
                w.w32(PATCHES + n * 4, row | col << 16);
                n += 1;
            }
            x += 0x2_0000;
        }
        z += 0x2_0000;
    }
    w.w16(PATCH_COUNT, n as u16);
}
fn project_four(w: &mut impl Host, p: [(u32, i32); 4]) -> [u32; 4] {
    for k in 0..3 { w.gte_put(k * 2, p[k].0); w.gte_put(k * 2 + 1, p[k].1 as u32); }
    w.gte_run(RTPT);
    let s = [12, 13, 14].map(|k| w.gte_get(k));
    w.gte_put(0, p[3].0);
    w.gte_put(1, p[3].1 as u32);
    w.gte_run(RTPS);
    [s[0], s[1], s[2], w.gte_get(14)]
}

fn use_view(w: &mut impl Host) { matrix::use_matrix(w, VIEW, 0, 8); matrix::lens(w, 0x78); }
fn flush(w: &mut impl Host) { w.call(0x8001_3778, &[]); }

/// Draw the ground and everything on it. (0x80098d00)
pub fn draw(w: &mut impl Host) {
    reload_blocks(w);
    let t = w.tables();
    let (clock, speed, step) = (w.r32(0x8007_e694), w.r32(0x8009_c2f4), w.r32(0x8009_c2f8) as i32 >> 4);
    for k in 0..16 {
        let (s, c) = t.sin_cos(clock.wrapping_mul(speed).wrapping_add(k * step as u32));
        w.set(RIPPLE_X + k * 4, s >> 3);
        w.set(RIPPLE_Z + k * 4, c >> 3);
    }
    let left = motion::heading_between(w, NEAR, FAR);
    let near = motion::heading_between(w, NEAR, NEAR + 48);
    w.w32(NEAR_EDGE, near);
    let corner = left.wrapping_sub(near) & 0xfff;
    let v = motion::heading_between(w, FAR, FAR + 48);
    w.w32(FAR_EDGE, v);
    w.call(0x8004_8430, &[]);

    // Walk the map along whichever axis is closest to the screen's rows. `along` is one cell
    // to the right, `back` one strip away, and `edge` how the left edge moves per strip.
    let yaw = w.r32(YAW);
    let turn = (yaw.wrapping_add(0x200) & 0xfff) >> 10;
    let a = yaw.wrapping_sub(turn * 0x400);
    let (s, c) = t.sin_cos(a);
    let slant = mul(s, matrix::reciprocal_signed(w, c));
    let (s, c) = t.sin_cos(a.wrapping_add(corner));
    let len = sides(w, 0x1_0000, 0x400u32.wrapping_sub(a), a.wrapping_sub(0x400).wrapping_add(corner))[1];
    let (s, c) = (mul(s, len), mul(c, len));
    const ONE: i32 = 0x1_0000;
    let (along, edge, back) = match turn {
        0 => ([ONE, -slant], [c, -s], -ONE),
        1 => ([-slant, -ONE], [s, -c], -ONE),
        2 => ([-ONE, slant], [-c, s], ONE),
        _ => ([slant, ONE], [-s, c], ONE),
    };
    let start = w.vec(NEAR);
    let mut start = [start[0], start[2]];
    let mut depth = side(w, start[0].wrapping_add(0x8000), start[1].wrapping_sub(0x8000)).wrapping_add(0x1_8000);
    let length = |v: [i32; 2]| math::sqrt(mul(v[0], v[0]).wrapping_add(mul(v[1], v[1])) as u32) as i32;
    let (strip, cell) = (length(edge), length(along));
    let near = land::flat_distance(w, NEAR, NEAR + 48) as i32;
    let far = land::flat_distance(w, FAR, FAR + 48) as i32;
    let deep = land::flat_distance(w, NEAR, FAR) as i32;
    let mut wide = math::div(near, cell).wrapping_add(0x2_0000);
    let strips = math::div(deep, strip).wrapping_add(ONE);
    let widen = math::div(math::div(far, cell).wrapping_add(0x2_0000).wrapping_sub(wide), strips);
    use_view(w);
    list_patches(w);
    w.call(0x8005_d5ec, &[0]);
    w.call(0x8004_50d0, &[]);

    let mut left = start;
    let mut n = strips >> 16;
    while n != 0 {
        n -= 1;
        let mut at = start;
        let mut cells = wide >> 16;
        wide = wide.wrapping_add(widen);
        while cells != 0 {
            cells -= 1;
            draw_cell(w, at);
            at = [at[0].wrapping_add(along[0]), at[1].wrapping_add(along[1])];
        }
        flush(w);
        object::draw_behind(w, depth);
        flush(w);
        depth = depth.wrapping_sub(strip);
        left = [left[0].wrapping_add(edge[0]), left[1].wrapping_add(edge[1])];
        use_view(w);
        // Slide the start of the next strip one cell sideways when the left edge has moved past it.
        let k = turn as usize & 1;
        if start[k].wrapping_add(along[k]) >> 16 == left[k] >> 16 { for i in 0..2 { start[i] = start[i].wrapping_add(along[i]); } }
        if start[k].wrapping_sub(along[k]) >> 16 == left[k] >> 16 { for i in 0..2 { start[i] = start[i].wrapping_sub(along[i]); } }
        start[1 - k] = start[1 - k].wrapping_add(back);
    }
    object::draw_behind(w, 0);
    fade_light(w);
}
/// Draw one map cell as a shaded, textured quad.
fn draw_cell(w: &mut impl Host, at: [i32; 2]) {
    let (row, col) = (0x1ff - (at[1] >> 16 & 0x1ff) as u32, (at[0] >> 16 & 0x1ff) as u32);
    let flagged = w.r32(FLAGGED) != 0;
    // Corners in order: this cell, next column, both, next row.
    let corners = [(0, 0), (0, 1), (1, 1), (1, 0)];
    let place = corners.map(|(r, c)| CELLS + (col + c & 63) * 5 + (row + r & 63) * 0x144);
    let mut heights = [0; 4];
    for k in 0..4 {
        let b = w.u8(place[k]) as i32;
        heights[k] = if flagged && b & 0x80 != 0 {
            ((b & 0x7f) << 13) + w.i32(RIPPLE_X + (col + corners[k].1 & 15) * 4) + w.i32(RIPPLE_Z + (row + corners[k].0 & 15) * 4)
        } else { b << 13 };
    }
    let eye = w.vec(EYE);
    let (x, z) = (((col << 16) as i32 - eye[0]) >> 8, (((0x1ff - row as i32) << 16 | 0xffff) - eye[2]) >> 8);
    let points: [(u32, i32); 4] = std::array::from_fn(|k| {
        let (r, c) = corners[k];
        ((x + c as i32 * 0x100) as u32 & 0xffff | ((heights[k] - eye[1] >> 8) as u32) << 16, z - r as i32 * 0x100)
    });
    // Split along the level diagonal.
    let turned = heights[3] == heights[1];
    let p = draw::slot(w);
    w.w8(p + 3, 12);
    let spots = if turned { [0x1c, 4, 0x10, 0x28] } else { [4, 0x10, 0x28, 0x1c] };
    let screen = project_four(w, points);
    for k in 0..4 {
        let v = (w.u8(place[k] + 2) as i32).wrapping_add(w.i8(place[k] + 4));
        let shade = w.r32(SHADES + if v as u32 > 0xff { 0xff } else { v as u32 } * 4);
        w.w32(p + spots[k], if spots[k] == 4 { shade | 0x3c00_0000 } else { shade });
        if k == 1 { let code = w.r8(p + 7); w.w8(p + 7, code & 0xfd); }
    }
    for k in 0..3 { w.w32(p + spots[k] + 4, screen[k]); }
    let page = texture::ground_at(w, col, row);
    if page == 0 { w.add(0x8007_e58c, -0x34); return; }
    let (u, v) = ((col & 1) * 16 + (w.u16(page + 16) & 0x3f), w.u16(page + 8) + (row & 1) * 16 & 0xff);
    let id = w.r32(page + 8) & 0xffff_0000;
    let at = |a: u32, b: u32| u + a * 15 | v + b * 15 << 8;
    let uv = if turned { [at(1, 0), at(1, 1) | id, at(0, 0), at(0, 1)] } else { [at(0, 0), at(1, 0) | id, at(0, 1), at(1, 1)] };
    for k in 0..4 { w.w32(p + 0xc + k * 12, uv[k as usize]); }
    w.w32(p + spots[3] + 4, screen[3]);
    draw::done(w);
}

/// Get ground textures ready: ask for the missing ones, 4 x 4 cells at a time. (0x800450d0)
pub fn prepare_textures(w: &mut impl Host) {
    const COUNT: u32 = 0x8007_e400;
    /// Column, row, number, four texture keys, four pages.
    const WANTED: u32 = 0x8008_4ac4;
    const SIZE: u32 = 0x28;
    /// Wanted entry for each square, by position modulo 16.
    const SLOTS: u32 = 0x8008_54c4;
    let bit = |n: i32| (0x8008_42c4u32.wrapping_add(((n >> 5) * 4) as u32), 1u32 << (n & 31));
    w.w32(COUNT, 0);
    for k in 0..w.i16(PATCH_COUNT).max(0) as u32 {
        let col = (w.i16(PATCHES + 2 + k * 4)).unsigned_abs();
        let row = w.i16(PATCHES + k * 4) as u32;
        let page = texture::ground_at(w, col, row);
        if page != 0 && w.r8(page + 13) & 0x80 != 0 { texture::ground_page(w, col, row); continue; }
        let key = col >> 1 & 0xff | (row >> 1 & 0xff) << 8;
        let number = (row >> 2).wrapping_mul(w.r32(0x8009_107c)).wrapping_add(col >> 2) as i32;
        let slot = SLOTS + (col >> 2 & 15 | (row >> 2 & 15) << 4);
        let part = (col >> 1 & 1 | row & 2) * 4 + 8;
        let (word, mask) = bit(number);
        let n = w.r32(COUNT);
        if w.r32(word) & mask == 0 && n < 0x40 {
            w.bits(word, 0, mask);
            w.w8(slot, n as u8);
            w.w32(COUNT, n + 1);
            let e = WANTED + n * SIZE;
            for (o, v) in [(0, col >> 2), (2, row >> 2), (4, number as u32)] { w.w16(e + o, v as u16); }
            for q in 0..4 { w.w32(e + 8 + q * 4, !0); }
            w.w32(e + part, key);
        } else {
            let e = WANTED + w.u8(slot) * SIZE;
            if number == w.i16(e + 4) { w.w32(e + part, key); }
        }
    }
    for k in 0..w.i32(COUNT).max(0) as u32 {
        let e = WANTED + k * SIZE;
        let (x, z) = (w.i16(e), w.i16(e + 2));
        w.w32(0x8007_e154, 0);
        let (word, mask) = bit(w.i16(e + 4));
        w.bits(word, mask, 0);
        let mut pages = [0; 4];
        for q in 0..4 {
            let key = w.i32(e + 8 + q * 4);
            if key >= 0 { pages[q as usize] = texture::ground_page(w, (key as u32 & 0xff) << 1, (key as u32 >> 8) << 1); }
            w.w32(e + 0x18 + q * 4, pages[q as usize]);
        }
        if pages == [0; 4] { w.w32(0x8007_e154, 1); continue; }
        let bx = ((x as u32 & 0x3fff) << 2) / w.r32(0x8009_1078);
        let bz = ((z as u32 & 0x3fff) << 2) / w.r32(0x8009_1088);
        let place = (bx % 5 * 5 + bz % 5) * 4;
        if w.r32(0x8008_fcb8 + place) != bx * 0x100 + bz { continue; }
        let (deep, wide) = (w.r32(0x8009_1080), w.r32(0x8009_1068));
        let block = { let s = w.r32(0x8008_8230 + place); w.r32(0x8008_8910u32.wrapping_add(s << 2)) };
        let data = w.r32(block + 0xc + ((z as u32 % deep) * wide + x as u32 % wide) * 4);
        let buffer = 1 - w.r8(0x8007_e40c);
        w.w8(0x8007_e40c, buffer);
        for p in pages { if p != 0 { let v = w.r8(p + 13); w.w8(p + 13, v | 0x80); } }
        let to = w.r32(0x8007_e404 + buffer as u32 * 4);
        w.call(0x8003_9988, &[block.wrapping_add(data), e, 0x8008_55c4, to]);
    }
}
