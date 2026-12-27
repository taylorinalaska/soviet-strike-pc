//! Which objects are updated and drawn, the camera that follows the player, and map streaming.
use crate::{camera, ground::{self, CENTRE, FAR, NEAR, YAW}, host::Host, land::{self, EYE}, list, math::{self, mul}, motion, object::*, spawn};

const PLAYER: u32 = 0x8007_e170;
const CLOCK: u32 = 0x8007_e694;
/// The map grid's 32 x 32 object lists.
const GRID_LISTS: u32 = 0x8008_9cb8;
const BIG_LIST: u32 = 0x8009_06d0;

fn grid(x: i32, z: i32) -> u32 { GRID_LISTS.wrapping_add((x * 24 + z * 0x300) as u32) }

/// List the objects near the screen, furthest first. (0x80048430)
pub fn list_seen(w: &mut impl Host) {
    let [x, z] = [2, 10].map(|k| ((w.i16(CENTRE + k) / 16 & 31) - 2).clamp(0, 27));
    const LISTS: u32 = 0x8008_75dc;
    w.w32(COUNT, 0);
    w.w32(0x8007_e730, 0);
    for k in 0..25 { w.w32(LISTS + k as u32 * 4, grid(x + k % 5, z + k / 5)); }
    w.w32(LISTS + 100, BIG_LIST);
    let out = w.r32(0x8007_e71c);
    collect(w, LISTS, 26, out, 0xfa);
}
const COUNT: u32 = 0x8007_e44c;
/// Add the visible objects of some lists to a table sorted by depth. (0x800489b0)
pub fn collect(w: &mut impl Host, lists: u32, n: i32, out: u32, mut room: i32) {
    let t = w.tables();
    let across = w.r32(YAW).wrapping_add(0x400);
    let eye = w.vec(EYE);
    let up = land::clearance(w, FAR + 24);
    let [far_left, far_right, near_left] = [FAR, FAR + 48, NEAR].map(|p| w.vec(p));
    let [left, right, near, far] = [ground::LEFT_EDGE, ground::RIGHT_EDGE, ground::NEAR_EDGE, ground::FAR_EDGE].map(|p| w.r32(p));
    let side = |p: [i32; 2], from: [i32; 3], a: u32| t.line_side(p[0], p[1], from[0], from[2], a);
    for k in 0..n.max(0) as u32 {
        let l = w.r32(lists + k * 4);
        let mut o = w.r32(l);
        while room != 0 && w.r32(o) != 0 {
            if visible(w, o, |p, r, top| {
                side(p, far_left, left).wrapping_add(r) > 0 && side(p, far_right, right).wrapping_sub(r) < 0
                    && side(p, near_left, near).wrapping_add(r) > 0 && side(p, far_left, far).wrapping_sub(top.wrapping_sub(up)) < 0
            }) {
                let p = flat(w, o);
                let depth = side(p, eye, across).wrapping_abs();
                w.set(o + 0x50, depth);
                let kind = w.r32(o + KIND);
                let lift = match &w.r32(kind).to_be_bytes() { b"BRDG" | b"ZONE" => size(w, o, 0), b"BOAT" => size(w, o, 0).wrapping_mul(2), _ => 0 };
                let y = w.i32(o + POS + 4);
                w.set(o + 0x54, depth.wrapping_sub(y).wrapping_add(lift));
                let mut part = w.r32(o + PART);
                while part != 0 {
                    let s = w.push(8);
                    method(w, part, 0x5c, s, 0);
                    let at = w.r32(s);
                    w.pop(8);
                    let p = [w.i32(at), w.i32(at + 8)];
                    w.set(part + 0x50, side(p, eye, across).wrapping_abs());
                    part = w.r32(part + PART);
                }
                room -= 1;
                let c = w.r32(COUNT);
                w.w32(out + c * 4, o);
                w.add(COUNT, 1);
                w.add(0x8007_e730, 1);
            }
            o = w.r32(o);
        }
    }
    w.w32(0x8007_e664, 0);
    sort_by_depth(w, out);
}
/// Where a drawn object stands: its placed model if it has one.
fn flat(w: &mut impl Host, o: u32) -> [i32; 2] { let p = match placed_model(w, o) { 0 => o + POS, m => m + 0x34 }; [w.i32(p), w.i32(p + 8)] }
fn visible(w: &mut impl Host, o: u32, inside: impl Fn([i32; 2], i32, i32) -> bool) -> bool {
    const HIDDEN: u32 = 0x800_0000;
    let placed = placed_model(w, o);
    let flags = w.r32(o + FLAGS);
    if flags & HIDDEN != 0 { return false; }
    if kind_flags(w, o) & NO_MODEL == 0 {
        let m = if w.i16(o + 0x5c) >= 1 { refresh_model(w, o) } else { let m = w.r32(o + MODEL); if flags & PLACED == 0 { m } else { w.r32(m) } };
        if m == 0 || placed == 0 { return false; }
    }
    let r = size(w, o, 0);
    let p = flat(w, o);
    let y = w.i32(o + POS + 4);
    // The model's height is only looked up once the other edges pass; loading it has effects.
    if !inside(p, r, i32::MAX / 2) { return false; }
    let high = size(w, o, 2);
    inside(p, r, r.wrapping_add(high).wrapping_add(high / 4).wrapping_add(y))
}
fn sort_by_depth(w: &mut impl Host, t: u32) {
    let n = w.i32(COUNT);
    let mut gap = 1;
    while gap <= n { gap = gap * 3 + 1; }
    while gap > 2 {
        gap /= 3;
        for i in gap..n {
            let at = |k: i32| t + k as u32 * 4;
            let o = w.r32(at(i));
            let v = w.i32(o + 0x54);
            let mut j = i - gap;
            while j >= 0 { let other = w.r32(at(j)); if w.i32(other + 0x54) <= v { break; } w.w32(at(j + gap), other); j -= gap; }
            if j + gap != i { w.w32(at(j + gap), o); }
        }
    }
}

/// Give up the models of an object's parts. (0x8003b658)
pub fn drop_models(w: &mut impl Host, mut o: u32) -> u32 { while o != 0 { spawn::drop_model(w, o); o = w.r32(o + PART); } 0 }

/// Update objects: those near the screen every frame, the rest a few at a time. (0x80046804)
pub fn update_objects(w: &mut impl Host) {
    // The 3 x 3 squares around the middle of the screen, as last time and now.
    const WAS: u32 = 0x8007_e410; // x, z, then last x, last z, first x, first z
    const START: u32 = 0x8007_e428;
    const HOME: u32 = 0x8007_e620;
    const HOME_DONE: u32 = 0x8007_e43c;
    const STAGE: u32 = 0x8007_e718;
    const NEXT: u32 = 0x8007_e438;
    const NEXT_NUMBER: u32 = 0x8007_e434;
    const PREPARE: u32 = 0x8003_b538;
    const AWAKE: u32 = 0x8004_6774;
    let [ox, oz, ox1, oz1, ox0, oz0] = [0, 4, 8, 12, 16, 20].map(|k| w.i32(WAS + k));
    let p = w.r32(PLAYER);
    let home = grid(w.i16(p + POS + 2) / 16 & 31, w.i16(p + POS + 10) / 16 & 31);
    w.w32(HOME, home);
    let (x, z) = (w.i16(CENTRE + 2) / 16, w.i16(CENTRE + 10) / 16);
    let (x0, x1, z0, z1) = ((x - 1).max(0), (x + 1).min(32), (z - 1).max(0), (z + 1).min(32));
    w.w32(HOME_DONE, 0);
    fn leave(w: &mut impl Host, xs: (i32, i32), zs: (i32, i32)) {
        for z in zs.0..=zs.1 { for x in xs.0..=xs.1 { if grid(x, z) != w.r32(HOME) { for_each(w, grid(x, z), 0x8003_b658, 0); } } }
    }
    fn enter(w: &mut impl Host, xs: (i32, i32), zs: (i32, i32)) {
        for z in zs.0..=zs.1 { for x in xs.0..=xs.1 { if grid(x, z) == w.r32(HOME) { w.w32(HOME_DONE, 1); } for_each(w, grid(x, z), PREPARE, 0); } }
    }
    if w.r32(START) != 0 {
        enter(w, (x0, x1), (z0, z1));
        w.w32(START, 0);
    } else {
        // Rows and columns that went out of range, then those that came in.
        let both = if z < oz { (oz0, z1) } else if z > oz { (z0, oz1) } else { (z0, z1) };
        if z < oz { leave(w, (ox0, ox1), (z1 + 1, oz1)); } else if z > oz { leave(w, (ox0, ox1), (oz0, z0 - 1)); }
        if x < ox { leave(w, (x1 + 1, ox1), both); } else if x > ox { leave(w, (ox0, x0 - 1), both); }
        if z < oz { enter(w, (x0, x1), (z0, oz0 - 1)); } else if z > oz { enter(w, (x0, x1), (oz1 + 1, z1)); }
        if x < ox { enter(w, (x0, ox0 - 1), both); } else if x > ox { enter(w, (ox1 + 1, x1), both); }
    }
    for (k, v) in [x, z, x1, z1, x0, z0].into_iter().enumerate() { w.set(WAS + k as u32 * 4, v); }
    if w.r32(HOME_DONE) == 0 { let h = w.r32(HOME); for_each(w, h, PREPARE, 0); }
    w.w32(HOME_DONE, 0);
    w.bits(STAGE, 0, 1);
    fn near(w: &mut impl Host, l: u32) { let v = w.r16(l + 0x12); w.w16(l + 0x12, v | 1); }
    for z in z0..=z1 {
        for x in x0..=x1 {
            let l = grid(x, z);
            if l == w.r32(HOME) { w.w32(HOME_DONE, 1); }
            for_each(w, l, AWAKE, 1);
            near(w, l);
            let t = w.r32(CLOCK);
            w.w32(l + 0xc, t);
        }
    }
    if w.r32(HOME_DONE) == 0 {
        let l = w.r32(HOME);
        near(w, l);
        for_each(w, l, AWAKE, 1);
        let (l, t) = (w.r32(HOME), w.r32(CLOCK));
        w.w32(l + 0xc, t);
    }
    w.bits(STAGE, 0, 2);
    for_each(w, BIG_LIST, AWAKE, 0);
    w.bits(STAGE, 2, 4);
    for_each(w, 0x8008_75d0, AWAKE, 1);
    w.bits(STAGE, 5, 8);
    let mut share = w.i32(0x8007_e594) / 15;
    while share > 0 {
        let l = w.r32(NEXT);
        if w.r32(l + 0xc) != w.r32(CLOCK) {
            for_each(w, l, 0x8004_67bc, 1);
            let l = w.r32(NEXT);
            let v = w.r16(l + 0x12);
            w.w16(l + 0x12, v & 0xfffe);
        }
        let l = w.r32(NEXT);
        share -= w.u16(l + 0x10) as i32;
        if w.add(NEXT_NUMBER, 1) < 0x400 { w.w32(NEXT, l + 24); } else { w.w32(NEXT, GRID_LISTS); w.w32(NEXT_NUMBER, 0); }
    }
    w.bits(STAGE, 8, 0);
    spawn::free_waiting(w);
}

/// Scale a flat vector to a length. (0x8001a130)
pub fn set_length(w: &mut impl Host, n: i32, p: u32) { let v = [w.i32(p), w.i32(p + 4)]; let r = with_length(n, v); w.set(p, r[0]); w.set(p + 4, r[1]); }
fn with_length(n: i32, v: [i32; 2]) -> [i32; 2] {
    let old = math::sqrt(mul(v[0], v[0]).wrapping_add(mul(v[1], v[1])) as u32) as i32;
    if old > 0 { let k = math::div(n, old); v.map(|x| mul(x, k)) } else { v }
}

/// Move the camera after the player, in one of four styles. (0x800444c0)
pub fn follow(w: &mut impl Host) {
    const STYLE: u32 = 0x8007_e54c;
    const LAST_STYLE: u32 = 0x8007_e3ec;
    const LAST_TIME: u32 = 0x8007_e3fc;
    const JUMP: u32 = 0x8007_e3f8;
    const AT: u32 = 0x8008_42a0;
    const WANT_AT: u32 = 0x8008_42ac;
    const WANT_ANGLES: u32 = 0x8008_42b8;
    const ANGLES: u32 = 0x8009_20bc;
    const BACK: u32 = 0x8007_e3f4;
    const WANT_BACK: u32 = 0x8007_e674;
    const TURN: u32 = 0xfff_ffff;
    const DOWN: u32 = 0xfeab_0000;
    const NORMAL: i32 = -0x2f_5000;
    let p = w.r32(PLAYER);
    let v = w.vec(p + POS);
    w.set_vec(WANT_AT, v);
    let steps = w.i32(CLOCK).wrapping_sub(w.i32(LAST_TIME));
    let (s, c) = { let a = w.i16(p + ANGLE + 2); w.tables().sin_cos(a as u32) };
    let ahead = |w: &mut _| { Host::add(w, WANT_AT, mul(s, 0x3_0000)); Host::add(w, WANT_AT + 8, mul(c, 0x3_0000)); };
    let level = |w: &mut _| { Host::w32(w, WANT_ANGLES + 4, DOWN); Host::w32(w, WANT_ANGLES + 8, 0); };
    let heading = w.r32(p + ANGLE);
    let (mut share, mut least, mut tilt) = (10, 0x3_0000, 20);
    let (style, last) = (w.r32(STYLE), w.r32(LAST_STYLE));
    match style {
        // Turns with the helicopter.
        0 => { level(w); w.w32(WANT_ANGLES, heading & TURN); ahead(w); (share, least) = (20, 0x4_0000); w.set(WANT_BACK, NORMAL); }
        // Wanders to random angles.
        2 => {
            if last != 2 {
                let r = list::random(w);
                w.w32(WANT_ANGLES, heading.wrapping_add(r & 0x7ff_ffff).wrapping_add(0x400_0000) & TURN);
                let r = list::random(w);
                w.w32(WANT_ANGLES + 4, DOWN.wrapping_sub(r & 0x7f_ffff) & TURN);
                let r = list::random(w);
                w.w32(WANT_ANGLES + 8, r.wrapping_sub(0xff_ffff) & 0xff_ffff);
                let r = list::random(w);
                w.set(WANT_BACK, -0x1e_0000 - (r % 0xa_0000) as i32);
            }
            (share, least, tilt) = (30, 0x1_8000, 30);
        }
        // Circles.
        3 if w.r32(0x8007_e3f0) == 0 => {
            level(w);
            w.w32(WANT_ANGLES, heading.wrapping_add(0x155_0000) & TURN);
            ahead(w);
            (share, least) = (40, 0xc000);
            w.set(WANT_BACK, NORMAL);
        }
        // Keeps its direction.
        1 | 3 => {
            if matches!(last, 0 | 2 | 3) { w.w32(WANT_ANGLES, heading); w.set(WANT_BACK, NORMAL); }
            level(w);
            ahead(w);
        }
        _ => {}
    }
    let (at, angles) = (w.vec(WANT_AT), w.vec(WANT_ANGLES));
    if w.r32(JUMP) == 0 {
        for k in [0, 2] {
            if last == style { w.set(AT + k * 4, at[k as usize]); } else { motion::move_towards(w, at[k as usize], AT + k * 4, 0x18, 0x3333, 0x2_0000, steps); }
        }
        motion::move_towards(w, at[1], AT + 4, 0x18, 0x3333, 0x2_0000, steps);
        for (k, share, least) in [(0, share, least), (1, tilt, 0xc000), (2, tilt, 0xc000)] { motion::turn_towards(w, angles[k] as u32, ANGLES + k as u32 * 4, share, least, 0x1000_0000, steps); }
    } else {
        w.set_vec(ANGLES, angles);
        w.w32(JUMP, 0);
        w.set_vec(AT, at);
    }
    let v = w.i32(WANT_BACK);
    motion::move_towards(w, v, BACK, 0x18, 0x3333, 0x2_0000, steps);
    let a = w.vec(ANGLES);
    let yaw = a[0] >> 16;
    camera::place(w, yaw as u32, (a[1].wrapping_neg() >> 16) as u32, (a[2].wrapping_neg() >> 16) as u32, AT);
    let back = w.i32(BACK);
    camera::move_forward(w, back);
    let e = w.vec(EYE);
    let (s, c) = w.tables().sin_cos(yaw as u32);
    let off = { let n = w.i32(0x8007_e6d0); with_length(n, [s, c]) };
    let r = w.push(0x10);
    w.set_vec(r, [e[0].wrapping_sub(off[0]), e[1], e[2].wrapping_sub(off[1])]);
    camera::move_to(w, r);
    w.pop(0x10);
    w.w32(LAST_STYLE, style);
    let t = w.r32(CLOCK);
    w.w32(LAST_TIME, t);
    ground::find_view(w);
}

const WANTED: u32 = 0x8008_4008;
const SPARE: u32 = 0x8008_40d4;
/// Loaded map blocks: 9 of block number and state (3 = empty).
const BLOCKS: u32 = 0x8008_8df4;
/// Decide which of the 9 nearest map blocks to load, nearest first, and which loaded ones to
/// replace, furthest first. (0x80043758)
pub fn choose_blocks(w: &mut impl Host, p: u32) {
    let (px, pz) = (w.i32(p), 0x200_0000i32.wrapping_sub(w.i32(p + 8)));
    let [cx, cz] = [(px, 0x8009_1078, 0x8008_88e6), (pz, 0x8009_1088, 0x8008_88e8)].map(|(v, size, limit)| {
        let n = w.i32(size);
        let v = v.wrapping_sub(n.wrapping_mul(0x5_0000) >> 1);
        let most = ((w.u16(limit) >> 4) << 16) as i32 - n.wrapping_mul(0x5_0000);
        (if v < 0 { 0 } else { v.min(most) }) as u32 / n as u32 >> 16
    });
    let distance = |w: &mut _, col: u32, row: u32| {
        let [x, z] = [(0x8009_1078, col), (0x8009_1088, row)].map(|(s, v)| { let s = Host::i32(w, s); ((v & 0xffff) as i32).wrapping_mul(s).wrapping_mul(0x1_0000).wrapping_add(s.wrapping_mul(0x1_0000) >> 1) });
        Host::tables(w).length(px.wrapping_sub(x), pz.wrapping_sub(z))
    };
    for k in 0..25 {
        let (col, row) = (cx + k % 5, cz + k / 5);
        let d = distance(w, col, row);
        w.set(WANTED + 8 + k * 8, d);
        w.w32(WANTED + 4 + k * 8, (col << 8).wrapping_add(row));
    }
    w.w32(WANTED, 25);
    list::sort_rising(w, WANTED);
    w.w32(WANTED, 9);
    for k in 0..9 {
        let b = BLOCKS + k * 8;
        let d = if w.r32(b + 4) == 3 { 0x3e7_0000 } else { let (col, row) = (w.u8(b + 1), w.u8(b)); distance(w, col, row) };
        w.set(SPARE + 8 + k * 8, d);
        w.w32(SPARE + 4 + k * 8, k);
    }
    w.w32(SPARE, 9);
    list::sort_falling(w, SPARE);
    let mut i = 0;
    while i < w.r32(WANTED) {
        let key = w.r32(WANTED + 4 + i * 8);
        let have = (0..w.r32(SPARE)).find(|j| { let b = BLOCKS + w.r32(SPARE + 4 + j * 8) * 8; w.r32(b + 4) != 3 && w.r32(b) == key });
        if let Some(j) = have { list::delete_entry(w, WANTED, i); list::delete_entry(w, SPARE, j); } else { i += 1; }
    }
}
/// Start loading the most needed map block, if none is on its way. (0x800440a8)
pub fn stream(w: &mut impl Host, a: u32, b: u32, wait: u32) -> u32 {
    let _ = (a, b);
    if w.r32(0x8007_e3e0) == 2 { return !0; }
    choose_blocks(w, CENTRE);
    let mut k = 0;
    while (k as i32) < w.i32(SPARE) {
        let b = w.r32(SPARE + 4 + k * 8);
        if w.r32(BLOCKS + 4 + b * 8) == 1 { list::delete_entry(w, SPARE, k); } else { k += 1; }
    }
    if w.i32(0x8007_e12c) < -2 || w.i32(0x8007_e12c) >= 0 || w.r32(WANTED) == 0 || w.r32(SPARE) == 0 { return !0; }
    let (to, block) = (w.r32(SPARE + 4), w.r32(WANTED + 4));
    w.call(0x8004_33a8, &[to, block, wait]);
    w.r32(WANTED + 4)
}
/// Start a new frame of texture use. (0x80036328)
pub fn new_texture_frame(w: &mut impl Host) {
    w.add(0x8007_e334, 1);
    let t = w.r32(0x8007_e330);
    for k in (0..w.u8(t)).rev() { let c = w.r32(t + 4 + k * 4); let n = w.r8(c + 13); w.w8(c + 14, n); }
}
