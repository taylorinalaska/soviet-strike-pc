//! Starting and stopping the parts of the machine, the screens, the fade between front end and mission, and recorded play.
use crate::{game, host::Host, strings};

// Graphics library.
const SYNC: u32 = 0x8005_d5ec;
const SCREEN_SYNC: u32 = 0x8005_c430;
const SHOW: u32 = 0x8005_dcc0;
const SHOWING: u32 = 0x8005_d550;
/// Which of the two screens is shown.
const SIDE: u32 = 0x8007_e750;
/// Drawing areas of the two screens and of both together (0x5c bytes each), and what is displayed (20 bytes each).
const AREAS: u32 = 0x8009_0520;
const SCREENS: u32 = 0x8009_0654;
const SWITCH: u32 = 0x8007_e634;
const FRAMES_ON: u32 = 0x8007_e614;
const FRAME: u32 = 0x8007_e56c;
/// Recorded play: which step, when it began, whether it runs (4), 512 steps of buttons, how long, unused.
const STEP: u32 = 0x8007_e73c;
const STEP_BEGAN: u32 = 0x8007_e6ac;
const RECORDED: u32 = 0x8007_e684;
const STEPS: u32 = 0x8008_8e3c;
const CLOCK: u32 = 0x8007_e78c;

/// Set up two screens of 320 x 240, one above the other in video memory. (0x8001b584)
pub fn open_screens(w: &mut impl Host, reset: u32, clear: u32) {
    for a in [SWITCH, 0x8007_e738, 0x8007_e520, 0x8007_e5c0, 0x8007_e554] { w.w32(a, 0); }
    if reset < 2 { w.call(0x8005_d14c, &[reset]); w.call(SHOWING, &[(reset != 0 || clear != 0) as u32]); }
    w.call(0x8005_d3bc, &[0]);
    for (k, (y, high)) in [(0, 240), (240, 240), (0, 960)].into_iter().enumerate() {
        let a = AREAS + k as u32 * 0x5c;
        for (k, v) in [0, y, 320, high, 0, y, 0, 0, 0, 0].into_iter().enumerate() { w.w16(a + k as u32 * 2, v); }
        w.w8(a + 0x17, 1);
        w.w8(a + 0x18, 0);
    }
    let all = AREAS + 0xb8;
    let dither = w.r32(0x8007_e554) as u8;
    w.w8(all + 0x16, dither);
    for k in 0x19..0x1c { w.w8(all + k, 0); }
    w.w16(all + 0x14, 10);
    for (k, y) in [0, 240].into_iter().enumerate() {
        let s = SCREENS + k as u32 * 20;
        for (k, v) in [0, y, 320, 240, 0, 0, 0, 0, 0, 0].into_iter().enumerate() { w.w16(s + k as u32 * 2, v); }
    }
    if clear != 0 { w.call(0x8005_d780, &[0x8007_df1c, 0, 0, 0]); }
    w.w32(SIDE, 0);
    let count = if w.r32(SWITCH) == 0 { 0x8007_e520 } else { 0x8007_e738 };
    let v = w.call(SYNC, &[1]);
    w.add(count, v as i32);
    w.call(SYNC, &[0]);
    while w.r32(SWITCH) != 0 { w.call(SCREEN_SYNC, &[0]); }
    w.call(SYNC, &[0]);
    w.w32(SWITCH, 0);
    let s = SCREENS + w.r32(SIDE) * 20;
    w.call(SHOW, &[s]);
    w.call(SHOWING, &[1]);
}
/// Fade what is on the screen to black, in 33 steps. (0x8001b908)
pub fn fade_out(w: &mut impl Host) {
    const COPY: u32 = 0x8005_d8dc;
    const WHITE: u32 = 0x8008_1194;
    let t = w.push(0x30);
    let (rect, quad) = (t, t + 8);
    let set = |w: &mut _, v: [u32; 4]| for (k, v) in v.into_iter().enumerate() { Host::w16(w, rect + k as u32 * 2, v as u16); };
    for k in 0..0x1000 { w.w16(WHITE + k * 2, 0xffff); }
    set(w, [0x2c0, 0x100, 0x40, 0x40]);
    w.call(0x8005_d814, &[rect, WHITE]);
    let y = w.r32(SIDE) * 20 + SCREENS + 2;
    let y = w.u16(y);
    set(w, [0, y, 320, 240]);
    w.call(SYNC, &[0]);
    w.call(COPY, &[rect, 0x2c0, 0]);
    w.call(SYNC, &[0]);
    set(w, [0x2c0, 0, 320, 240]);
    for level in (0..0x81u32).step_by(4) {
        w.call(SYNC, &[0]);
        let y = w.r32(SIDE) * 20 + SCREENS + 2;
        let y = w.i16(y);
        w.call(COPY, &[rect, 0, y as u32]);
        w.call(SYNC, &[0]);
        // One see-through quad over the whole screen that takes away `level`.
        w.w8(quad + 3, 9);
        w.w32(quad + 4, 0x2e00_0000 | level * 0x1_0101);
        for (k, (x, y, u, v)) in [(0, 0, 0, 0), (320, 0, 32, 0), (0, 240, 0, 32), (320, 240, 32, 32)].into_iter().enumerate() {
            let p = quad + 8 + k as u32 * 8;
            w.w16(p, x); w.w16(p + 2, y); w.w8(p + 4, u); w.w8(p + 5, v);
        }
        let page = w.call(0x8005_fff8, &[2, 2, 0x2c0, 0x100]);
        w.w16(quad + 0x16, page as u16);
        w.call(0x8005_daf0, &[quad]);
        w.call(SYNC, &[0]);
        next_frame(w);
        let side = w.r32(SIDE);
        if (side as i32) < 4 { w.call(SHOW, &[SCREENS + side * 20]); }
        let side = 1u32.wrapping_sub(side);
        w.w32(SIDE, side);
        let (colour, dither) = (w.r32(0x8007_df24), w.r32(0x8007_e554) as u8);
        for k in 0..3 { w.w8(AREAS + 0x19 + k, (colour >> (8 * k)) as u8); }
        w.w8(AREAS + 0x16, dither); w.w8(AREAS + 0x72, dither);
        w.w16(AREAS + 0x14, 5); w.w16(AREAS + 0x70, 5);
        w.call(0x8005_dbc4, &[AREAS + side * 0x5c]);
    }
    w.pop(0x30);
}
/// Wait until drawing is done and the next picture begins. (0x800200bc)
pub fn next_frame(w: &mut impl Host) {
    w.call(SYNC, &[0]);
    if w.r32(FRAMES_ON) == 0 { w.call(SCREEN_SYNC, &[0]); return; }
    let now = w.r32(FRAME);
    while w.r32(FRAME) == now { w.call(SCREEN_SYNC, &[!0]); }
}
/// (0x8001f3f4)
pub fn open_pads(w: &mut impl Host, how: u32) {
    w.call(0x8005_c210, &[0x8008_9ca8, 12, 0, 0]);
    w.call(0x8005_c220, &[]);
    w.w32(0x8007_e6b8, 1);
    open_recorded(w, how);
}
/// (0x8001f448)
pub fn close_pads(w: &mut impl Host) { w.call(0x8005_c230, &[]); w.w32(0x8007_e6b8, !0); }
/// With 2, play what is recorded for the level (its name with another ending) in place of the pad. (0x8001f530)
pub fn open_recorded(w: &mut impl Host, how: u32) {
    w.w32(RECORDED, if how == 2 { 4 } else { 0 });
    w.w32(STEP_BEGAN, !0);
    w.w32(STEP, 0);
    if how != 2 { return; }
    let t = w.push(0x20);
    let level = w.r32(0x8007_e51c);
    strings::copy(w, t, level);
    let n = strings::length(w, t);
    w.w8(t + n - 4, 0);
    strings::append(w, t, 0x8007_df70);
    let set = w.r32(0x8007_df38);
    let r = w.call(0x8001_ec00, &[t, set, STEPS, t + 0x18]) as i32;
    w.pop(0x20);
    if r < 0 || w.r8(STEPS + 2) != 1 { w.w32(RECORDED, 0); }
}
/// (0x8001f5f0)
pub fn end_recorded(w: &mut impl Host) { w.w32(STEP, !0); w.w32(RECORDED, 0); w.w32(0x8007_e510, 7); }
/// Buttons of recorded play; any press of `buttons` with the top bit but one ends it. (0x8001f610)
pub fn recorded(w: &mut impl Host, pad: u32, buttons: u32) -> u32 {
    let step = w.r32(STEP);
    let mut at = STEPS.wrapping_add(step.wrapping_mul(4));
    let now = w.r32(CLOCK);
    let began = w.r32(STEP_BEGAN);
    if step == 0 && began == !0 {
        while w.call(0x8001_f470, &[pad]) & 0xfff9_0000 != 0 {}
        let v = w.u16(STEPS);
        game::set_seed(w, v);
        let now = w.r32(CLOCK);
        w.w32(STEP_BEGAN, now);
    } else {
        let long = w.u8(at + 2);
        let late = now.wrapping_sub(began);
        if long < late {
            at += 4;
            w.w32(STEP, step.wrapping_add(1));
            w.w32(STEP_BEGAN, now);
            // Time lost here comes off the next step.
            let (late, next) = (late.wrapping_sub(long) as i32, w.u8(at + 2) as i32);
            w.w8(at + 2, if next < late { 0 } else { (next - late) as u8 });
        }
    }
    let v = w.u16(at);
    if buttons & 0x4000_0000 != 0 || v == 0xffff || w.i32(STEP) > 0x1ff { end_recorded(w); return 0; }
    v << 16
}
/// (0x8001fed4)
pub fn open_sound_memory(w: &mut impl Host) -> u32 { w.call(0x8006_c1a0, &[0x20, 0x8008_31a4]); 0 }
/// Start everything that belongs to the console: pads, interrupts, memory card, sound memory, transforms. (0x8001fefc)
pub fn open(w: &mut impl Host, how: u32) -> u32 {
    open_pads(w, how);
    w.call(0x8005_c624, &[]);
    w.call(0x8007_267c, &[0]);
    if how == 0 {
        w.call(0x8005_c260, &[]);
        w.call(0x8005_c120, &[1]);
        w.call(0x8005_c110, &[0]);
        w.call(0x8005_c130, &[]);
        w.call(0x8005_c0e0, &[]);
        w.call(0x8005_c280, &[]);
        w.call(0x8005_c2a0, &[0]);
    }
    w.call(0x8005_c2a0, &[0]);
    w.call(0x8006_4118, &[]);
    open_sound_memory(w);
    w.call(0x8006_0870, &[]);
    w.w32(FRAMES_ON, 0);
    0
}
/// (0x8001ffa0)
pub fn close(w: &mut impl Host, how: u32) -> u32 {
    if how == 0 { w.call(0x8005_c260, &[]); w.call(0x8005_c140, &[]); w.call(0x8005_c260, &[]); }
    close_pads(w);
    if w.r32(FRAMES_ON) != 0 { w.call(0x8002_01a8, &[]); }
    w.call(0x8005_c6b4, &[0]);
    0
}
/// (0x80011e1c)
pub fn open_program(w: &mut impl Host) {
    if w.call(0x8001_f120, &[]) != 0 { w.call(0x8007_1688, &[]); }
    w.call(0x8004_42a8, &[]);
    game::set_seed(w, 0x10d8_13f7);
}
/// (0x80011e60)
pub fn close_program(w: &mut impl Host) { w.call(0x8001_d7d4, &[]); w.call(0x8001_f1f0, &[]); }
/// Start the disc and make the paths of its three folders. (0x800442a8)
pub fn open_disc(w: &mut impl Host) {
    const DRIVE: u32 = 0x8008_8bd4;
    const DATA: u32 = 0x8008_8954;
    w.call(0x8001_d674, &[0x8004_4268, 0x8004_4288, 0]);
    for k in 0..2 { let v = w.r8(0x8007_e138 + k); w.w8(DRIVE + k, v); }
    for (to, name) in [(DATA, 0x8007_e13c), (0x8008_8974, 0x8007_e144), (0x8008_8934, 0x8007_e14c)] { strings::copy(w, to, DRIVE); strings::append(w, to, name); }
    w.w32(0x8007_df40, 0x8007_666c);
    w.w32(0x8007_df38, 1);
    w.call(0x8001_cf88, &[DATA]);
}
/// (0x80044444)
pub fn before_reads(w: &mut impl Host) { game::nothing_4(w); }
/// (0x80040018)
pub fn nothing(_: &mut impl Host) {}
