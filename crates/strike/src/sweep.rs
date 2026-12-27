//! Finding objects near a point, and the exact collision test for a moving object.
//! `object::sweep` sets up the globals used here.
use crate::{host::{Host, V3}, list, math::{self, div, mul}, matrix, object::{self, CARRIER, FLAGS, KIND, MODEL, POS}};

const AT_X: u32 = 0x8007_e600;
const AT_Z: u32 = 0x8007_e60c;
const REACH: u32 = 0x8007_e63c;
const CELLS: u32 = 0x8008_9cb8;
/// First hit so far: object, distance, its hit-by and hits masks, its placed model.
const HIT: u32 = 0x8007_e300;
const HIT_DISTANCE: u32 = 0x8007_e2fc;
/// Distance of the test in progress.
const DISTANCE: u32 = 0x8007_e314;
const HIT_POINT: u32 = 0x8008_8b44;

fn cell_of(v: i32) -> i32 { (v >> 16) / 16 }

/// Visit one grid cell if the search circle can touch it. (0x800334cc)
pub fn search_cell(w: &mut impl Host, cx: i32, cz: i32) -> bool {
    let (x, z) = (w.i32(AT_X), w.i32(AT_Z));
    let nearest = |c: i32, v: i32| match (c - (cell_of(v) & 0x1f)).signum() { -1 => ((c + 1) << 20) - 1, 0 => v, _ => c << 20 };
    let d = math::rough_distance(nearest(cx, x), nearest(cz, z), x, z);
    let cell = CELLS + (cz * 0x300 + cx * 0x18) as u32;
    if d > w.i32(REACH).wrapping_add(w.i32(cell + 0x14)) { return false; }
    let f = w.r32(0x8007_e580);
    object::for_each(w, cell, f, 0)
}
/// Visit grid cells in growing square rings until a visit says stop. (0x8003314c)
pub fn search(w: &mut impl Host, with_radius: u32) -> bool {
    let (x, z) = (w.i32(AT_X), w.i32(AT_Z));
    let (cx, cz) = (cell_of(x) & 0x1f, cell_of(z) & 0x1f);
    if search_cell(w, cx, cz) { return true; }
    let reach = if with_radius == 0 { w.i32(REACH) } else { w.i32(REACH).wrapping_add(w.i32(0x8007_e728)) };
    let (x0, z0) = (cell_of(x.wrapping_sub(reach)).max(0), cell_of(z.wrapping_sub(reach)).max(0));
    let (x1, z1) = (cell_of(x.wrapping_add(reach)).min(31), cell_of(z.wrapping_add(reach)).min(31));
    // Sides still growing, and the ring. Side columns skip the corners the rows cover.
    let (mut up, mut down, mut left, mut right) = (true, true, true, true);
    let (mut l, mut r, mut top, mut bottom) = (cx, cx, cz, cz);
    let (mut first, mut last) = (cz, cz);
    loop {
        if down { first = bottom; bottom -= 1; if bottom < z0 { (first, bottom, down) = (z0, z0, false); } }
        if up { last = top; top += 1; if z1 < top { (last, top, up) = (z1, z1, false); } }
        if left { l -= 1; if l < x0 { (l, left) = (x0, false); } }
        if right { r += 1; if x1 < r { (r, right) = (x1, false); } }
        for c in l..=r {
            if up && search_cell(w, c, top) { return true; }
            if down && search_cell(w, c, bottom) { return true; }
        }
        for c in first..=last {
            if left && search_cell(w, l, c) { return true; }
            if right && search_cell(w, r, c) { return true; }
        }
        if !(up || down || left || right) { return false; }
    }
}

/// Does the moving object hit this one, nearer than any other so far? (0x8003239c)
pub fn hit_test(w: &mut impl Host, o: u32) -> u32 {
    let f = w.push(0x130);
    test(w, o, f + 0x18);
    w.pop(0x130);
    0
}
fn test(w: &mut impl Host, o: u32, at: u32) {
    let mover = w.r32(0x8007_e2d0);
    if w.r32(o + FLAGS) & 0x10_0000 != 0 || o == mover { return; }
    let owner = w.r32(0x8007_e2f8);
    if owner != 0 && w.r32(owner + CARRIER) == w.r32(o + CARRIER) { return; }
    let kind = w.r32(o + KIND);
    let kf = w.r32(kind + 0x14);
    if kf & 0x400_0000 != 0 { return; }
    let (hit_by, hits) = (kf & 0x7f, (kf & 0x3f80) >> 7);
    if hits & w.r32(0x8007_e2c8) == 0 && hit_by & w.r32(0x8007_e2cc) == 0 { return; }
    if kf & 1 != 0 {
        let id = w.r32(o + 0xd0);
        let owner = list::by_id(w, id);
        if owner != 0 && w.r32(owner + CARRIER) == w.r32(mover + CARRIER) { return; }
    }
    let locate = w.r32(kind + 0x5c);
    w.call(locate, &[o, 0x30, at, 0]);
    let p = w.r32(at);
    let there = w.vec(p);
    let d = math::rough_distance(there[0], there[2], w.i32(AT_X), w.i32(AT_Z));
    if object::size(w, o, 0).wrapping_add(w.i32(REACH)) < d { return; }

    let from = { let p = w.r32(0x8007_e2dc); w.vec(p) };
    let dir = w.vec(0x8007_e2e0);
    let tall = w.i32(0x8007_e2d8);
    let model = object::model(w, o);
    let placed = if kf & 0x200_0000 == 0 && w.r32(o + FLAGS) & 0x1000_0000 != 0 { w.r32(o + MODEL) } else { 0 };
    let boxes = if model != 0 && placed != 0 { w.r32(model + 0x40) } else { 0 };
    let point = if boxes != 0 {
        // Work in the model's own axes.
        let base = w.vec(o + POS);
        matrix::use_inverse(w, placed + 4, 0, 8);
        let start = matrix::transform(w, [0, 1, 2].map(|k| from[k].wrapping_sub(base[k])));
        let way = matrix::transform(w, dir);
        let grow = tall - (tall >> 2);
        let n = w.r32(boxes);
        let mut found = None;
        for k in 0..n {
            let b = boxes + 4 + k * 0x18;
            let (c, half) = (w.vec(b), w.vec(b + 12));
            found = hit_box(w, start, way, c, half, grow);
            if found.is_some() { break; }
        }
        let Some(p) = found else { return };
        Some(p)
    } else {
        let r = tall.wrapping_add(object::size(w, o, 1));
        let d = [0, 1, 2].map(|k| there[k].wrapping_sub(from[k]));
        let dot = |a: V3, b: V3| (0..3).fold(0i32, |s, k| s.wrapping_add(mul(a[k], b[k])));
        let along = dot(d, dir);
        let gap = dot(d, d).wrapping_sub(mul(r, r));
        if mul(along, along).wrapping_sub(gap) < 0 { return; }
        w.set(DISTANCE, along);
        None
    };
    let distance = w.i32(DISTANCE);
    if w.r32(HIT) != 0 && distance >= w.i32(HIT_DISTANCE) { return; }
    w.w32(HIT + 4, hit_by);
    w.w32(HIT + 8, hits);
    w.set(HIT_DISTANCE, distance);
    w.w32(HIT + 12, placed);
    w.w32(HIT, o);
    let p = point.unwrap_or_else(|| {
        // Not the true hit point: the original measures from the unit direction to the target.
        let d = [0, 1, 2].map(|k| { let t = there[k].wrapping_sub(from[k]); if dir[k] < t { t.wrapping_sub(dir[k]) } else { dir[k].wrapping_sub(t) } });
        let near = |a: i32, b: i32| a.wrapping_add(b).wrapping_sub(a.min(b) >> 1);
        let far = near(d[1], near(d[0], d[2]));
        [0, 1, 2].map(|k| from[k].wrapping_add(mul(dir[k], far)))
    });
    w.set_vec(HIT_POINT, p);
}
/// Where a ray enters a box grown by `grow`, moved back out to the box's own surface.
fn hit_box(w: &mut impl Host, start: V3, way: V3, centre: V3, half: V3, grow: i32) -> Option<V3> {
    let low = [0, 1, 2].map(|k| centre[k].wrapping_sub(half[k]).wrapping_sub(grow));
    let high = [0, 1, 2].map(|k| centre[k].wrapping_add(half[k]).wrapping_add(grow));
    // The face on the start's side of each axis, or none when it is between the two.
    let face = [0, 1, 2].map(|k| if start[k] < low[k] { Some(low[k]) } else if high[k] < start[k] { Some(high[k]) } else { None });
    if face == [None; 3] { return Some(start); }
    let time = [0, 1, 2].map(|k| match face[k] { Some(f) if way[k] != 0 => div(f.wrapping_sub(start[k]), way[k]), _ => -1 });
    let mut axis = 0;
    for k in 1..3 { if time[axis] < time[k] { axis = k; } }
    let t = time[axis];
    w.set(DISTANCE, t);
    if t < 0 { return None; }
    let mut p = [0; 3];
    for k in 0..3 {
        p[k] = if k == axis { face[k].unwrap_or(start[k]) } else { start[k].wrapping_add(mul(t, way[k])) };
        if k != axis && (p[k] < low[k] || high[k] < p[k]) { return None; }
        if let Some(f) = face[k] { p[k] = if f == low[k] { p[k].wrapping_add(grow) } else { p[k].wrapping_sub(grow) }; }
    }
    Some(p)
}
/// Visit objects within `reach` of a point: `first` picks which to consider, `last` acts on those
/// in range and may stop the search. (0x800330f0)
#[allow(clippy::too_many_arguments)]
pub fn visit_near(w: &mut impl Host, x: i32, z: i32, reach: i32, first: u32, first_arg: u32, last: u32, last_arg: u32, with_radius: u32) {
    for (a, v) in [(0x8007_e608, 0), (0x8007_e580, 0x8003_3620), (0x8007_e31c, first_arg), (0x8007_e320, last), (0x8007_e324, last_arg), (0x8007_e318, first), (AT_X, x as u32), (AT_Z, z as u32), (REACH, reach as u32)] { w.w32(a, v); }
    search(w, with_radius);
}
