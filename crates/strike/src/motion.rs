//! Turning, speeds and directions. Angles here have 16 extra fraction bits: a turn is 0x10000000.
use crate::{host::Host, math, object};

const TURN: u32 = 0xfff_ffff;

/// Turn an angle towards a target: a fraction of the gap per step, within limits.
/// Returns the last amount turned. (0x80017be4)
pub fn turn_towards(w: &mut impl Host, target: u32, angle: u32, share: i32, least: i32, most: i32, steps: i32) -> i32 {
    let gap = |a: u32| (target.wrapping_sub(a).wrapping_add(0x800_0000) & TURN) as i32 - 0x800_0000;
    let mut by = 0;
    for _ in 0..steps as u32 {
        let a = w.r32(angle);
        if gap(a) == 0 { return 0; }
        by = gap(a) / share;
        if by.wrapping_abs() < least {
            by = if by < 0 { -least } else { least };
            let a = a.wrapping_add(by as u32) & TURN;
            w.w32(angle, a);
            if (by ^ gap(a)) < 0 { w.w32(angle, target); }
        } else {
            if by.wrapping_abs() > most { by = if by < 0 { -most } else { most }; }
            w.w32(angle, a.wrapping_add(by as u32) & TURN);
        }
    }
    by
}
/// The same for a plain number. (0x80017f00)
pub fn move_towards(w: &mut impl Host, target: i32, value: u32, share: i32, least: i32, most: i32, steps: i32) {
    for _ in 0..steps as u32 {
        let v = w.i32(value);
        let gap = target.wrapping_sub(v);
        if gap == 0 { continue; }
        let by = gap / share;
        if by.wrapping_abs() < least {
            let n = if by < 0 { v.wrapping_sub(least) } else { v.wrapping_add(least) };
            w.set(value, n);
            if if by < 0 { n < target } else { target < n } { w.set(value, target); }
        } else {
            let by = if most < by.wrapping_abs() { if by < 0 { -most } else { most } } else { by };
            w.set(value, v.wrapping_add(by));
        }
    }
}
/// Quick direction of (x, y), 256 steps per turn. (0x800180a4)
pub fn direction(x: i32, y: i32) -> i32 {
    if x == 0 && y == 0 { return 0; }
    let (a, b) = (x.wrapping_abs(), y.wrapping_abs());
    let part = |n: i32, d: i32| if d == 0 { -1 } else { (n << 5).wrapping_div(d) };
    match (a < b, y < 0, x < 0) {
        (false, false, false) => part(b, a),
        (false, false, true) => 0x80 - part(b, a),
        (false, true, false) => -part(b, a),
        (false, true, true) => part(b, a) - 0x80,
        (true, false, false) => 0x40 - part(a, b),
        (true, false, true) => part(a, b) + 0x40,
        (true, true, false) => part(a, b) - 0x40,
        (true, true, true) => -0x40 - part(a, b),
    }
}
pub fn direction_of(_: &mut impl Host, x: i32, y: i32) -> i32 { direction(x, y) }
/// Waypoints count in eighths of a cell.
fn eighths(v: i32) -> i32 { v >> 12 & !1 }
/// Rough distance to a waypoint. (0x80029fa4)
pub fn waypoint_distance(w: &mut impl Host, p: u32, x: i32, z: i32) -> i32 {
    let v = w.vec(p);
    let (x, z) = (x.wrapping_sub(eighths(v[0])).wrapping_abs(), z.wrapping_sub(eighths(v[2])).wrapping_abs());
    x.wrapping_add(z).wrapping_sub(x.min(z) >> 1)
}
/// Heading to a waypoint. (0x8002a000)
pub fn waypoint_heading(w: &mut impl Host, p: u32, x: i32, z: i32) -> i32 {
    let v = w.vec(p);
    direction(eighths(v[2]).wrapping_sub(z), eighths(v[0]).wrapping_sub(x)).wrapping_add(0x80).wrapping_mul(0x10_0000)
}
/// Speed for each of four throttle settings. (0x80029f50)
pub fn cruise_speed(_: &mut impl Host, k: i32) -> u32 { match k { 0 => 800, 1 => 0x641, 2 => 0xc83, 3 => 0x15e6, _ => 0xdb0 } }
/// Whether a surface word is of kind 9. (0x8002a08c)
pub fn is_kind_nine(_: &mut impl Host, v: u32) -> bool { v >> 9 & 0xf == 9 }
/// Its direction, or a marker for none. (0x80029ed4)
pub fn surface_direction(w: &mut impl Host, v: u32) -> u32 { if is_kind_nine(w, v) { v >> 13 & 0xfff } else { 0xf000_0000 } }

/// Move a position by a velocity given in the object's own axes. (0x8003d4dc)
pub fn advance(w: &mut impl Host, pos: u32, vel: u32, angles: u32, steps: i32) {
    let t = w.tables();
    let v = w.vec(vel).map(|v| v.wrapping_mul(steps));
    let (roll, pitch, yaw) = (w.i32(angles + 8), w.i32(angles + 4), w.i16(angles + 2));
    let (x, y) = t.rotate((roll.wrapping_neg() >> 16) as u32, v[0], v[1]);
    let (y, z) = t.rotate((pitch.wrapping_neg() >> 16) as u32, y, v[2]);
    let (z, x) = t.rotate(yaw as u32, z, x);
    let p = w.vec(pos);
    // The world is 512 cells across and wraps round.
    w.set_vec(pos, [p[0].wrapping_add(x) & 0x1ff_ffff, p[1].wrapping_add(y), p[2].wrapping_add(z) & 0x1ff_ffff]);
}
/// Apply thrust, drag and speed limits to each axis, then move. (0x8003ea7c)
///
/// `drive` holds three speeds, three 16-bit throttles and a pointer to 24-byte axis records:
/// thrust, lift, drag, highest speed, lowest speed, axis number, last-record flag.
pub fn drive(w: &mut impl Host, o: u32, drive: u32, steps: i32) {
    let mut axis = w.r32(drive + 0x14);
    let mut lift = 0;
    loop {
        if lift == 0 { lift = w.i32(axis + 4); }
        let k = w.i16(axis + 0x14);
        let throttle = w.i16(drive.wrapping_add((k * 2) as u32) + 0xc);
        let speed = drive.wrapping_add((k * 4) as u32);
        let push = if throttle == 0 { 0 } else { w.i32(axis).wrapping_mul(throttle) >> 8 };
        let mut v = w.i32(speed);
        if push != 0 { v = v.wrapping_add(push.wrapping_mul(steps)); w.set(speed, v); }
        if v != 0 {
            let drag = v.wrapping_abs().min(w.i32(axis + 8).wrapping_mul(steps));
            v = v.wrapping_sub(if v < 0 { -(drag >> 2) } else { drag });
            let (top, bottom) = (w.i32(axis + 12), w.i32(axis + 16));
            w.set(speed, if top < v { top } else if v < bottom { bottom } else { v });
        }
        if w.i16(axis + 0x16) != 0 { break; }
        axis += 0x18;
    }
    advance(w, o + object::POS, drive, o + object::ANGLE, steps);
    w.add(drive + 4, lift);
}
/// Heading of one point from another, 4096 steps per turn. (0x8009b608)
pub fn heading_between(w: &mut impl Host, a: u32, b: u32) -> u32 {
    let (a, b) = (w.vec(a), w.vec(b));
    let v = w.call(0x8006_0f30, &[b[2].wrapping_sub(a[2]) as u32, a[0].wrapping_sub(b[0]) as u32]);
    ((v << 16).wrapping_add(0xfc00_0000) & TURN) >> 16
}
/// Rough flat distance between two world points.
pub fn rough(a: [i32; 3], b: [i32; 3]) -> i32 { math::rough_distance(a[0], a[2], b[0], b[2]) }
/// Step x and z along a heading. (0x8003ce1c)
pub fn step_forward(w: &mut impl Host, x: u32, z: u32, by: i32, angle: u32) {
    let (s, c) = w.tables().sin_cos(angle);
    w.add(x, math::mul(s, by));
    w.add(z, math::mul(c, by));
}
