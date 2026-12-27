//! A mission from start to end: opening its parts, the main loop, and closing them again.
use crate::{action, create, draw::{self, DISPLAYS, DRAWN, FLIP, SHOWN}, host::Host, level, list, object, player::{self, SOUND}, strings};

const SETTINGS: u32 = 0x8007_e6ec;
/// Set to end the mission; 1 and 2 leave no message.
const OVER: u32 = 0x8007_e510;
const LEVEL_NAME: u32 = 0x8007_e51c;
const PLAYER: u32 = 0x8007_e170;
/// Frames counted by the screen interrupt, not counted while this is set, and slow motion.
const FRAMES: u32 = 0x8007_e78c;
const STOPPED: u32 = 0x8007_e590;
const SLOW: u32 = 0x8007_e550;
/// The clock as this picture sees it.
const CLOCK: u32 = 0x8007_e694;
/// Bit 0: objects are being updated.
const BUSY: u32 = 0x8007_e718;
/// Pause screen: what it shows.
const PAUSED: u32 = 0x8007_df94;
const CLASSES: u32 = 0x8007_54f0;
const NOTHING: u32 = 0x8003_1ee4;
const GET: u32 = 0x8001_f210;
const FREE: u32 = 0x8001_f334;
const LOAD_CHECK: u32 = 0x8001_e404;
const MAP: u32 = 0x8007_e3e4;
/// How the map reader stands: 0 closed, 1 opened, 2 reading, 3 held.
const MAP_STATE: u32 = 0x8007_e3dc;
const BLOCK_BUFFERS: u32 = 0x8008_8910;

/// (0x80011a30)
pub fn stop_clock(w: &mut impl Host, on: u32) { w.w32(STOPPED, on); }
/// Show the finished picture as soon as the graphics chip is done with it.
fn flip(w: &mut impl Host) {
    let f = w.r32(FLIP);
    if f == 0 { return; }
    if w.call(0x8005_d5ec, &[1]) != 0 { w.add(0x8007_e61c, 1); return; }
    w.call(0x8005_dcc0, &[f]);
    w.call(0x8005_d550, &[1]);
    w.w32(FLIP, 0);
    let v = w.r32(0x8007_e62c);
    if v != u32::MAX { w.w32(0x8007_e62c, u32::MAX); w.w32(DRAWN, v); }
}
/// Each frame, in a mission. (0x80011a40)
pub fn frame(w: &mut impl Host) {
    const SHOW_STEPS: u32 = 0x8007_dee8;
    const STEP: u32 = 0x8007_deec;
    if w.r32(SHOW_STEPS) != 0 {
        let mut n = w.r32(STEP).wrapping_sub(1);
        if n == u32::MAX {
            // For testing: show the drawing itself, a piece at a time.
            draw::begin(w);
            let other = w.r32(SHOWN);
            draw::sync(w);
            let d = DISPLAYS + w.r32(DRAWN) * 20;
            if other == 0 { w.w32(FLIP, d); } else { w.call(0x8005_d5ec, &[0]); w.w32(FLIP, 0); w.call(0x8005_dcc0, &[d]); w.call(0x8005_d550, &[1]); }
            n = 0x1e;
        }
        w.w32(STEP, n);
    }
    flip(w);
    w.call(0x8002_4bf4, &[]);
    let s = w.r32(SETTINGS);
    let v = w.r32(s + 12) >> 9 & 1;
    w.w32(0x8007_e554, v);
}
/// Each frame, in the menus. (0x80011d6c)
pub fn menu_frame(w: &mut impl Host) { flip(w); w.call(0x8002_4bf4, &[]); }
/// Count the frame. (0x80020000)
pub fn count_frame(w: &mut impl Host) -> u32 {
    let f = w.r32(0x8007_e514);
    if f != 0 { w.call(f, &[]); }
    let v = w.r32(0x8007_e56c);
    w.w32(0x8007_e56c, 1u32.wrapping_sub(v));
    let v = w.r32(STOPPED);
    if v != 0 { return v; }
    let v = w.r32(SLOW);
    if v != 0 { return v; }
    w.add(FRAMES, 1) as u32
}
/// (0x80020074)
pub fn start_frames(w: &mut impl Host) {
    for (a, v) in [(0x8007_e56cu32, 0), (FRAMES, 0), (STOPPED, 1), (0x8007_e514, 0)] { w.w32(a, v); }
    w.call(0x8005_c6b4, &[0x8002_0000]);
    w.w32(0x8007_e614, 1);
}
/// Function to call each frame; gives the one before. (0x80020130)
pub fn each_frame(w: &mut impl Host, f: u32) -> u32 { if w.r32(0x8007_e614) == 0 { return 3; } let v = w.r32(0x8007_e514); w.w32(0x8007_e514, f); v }
/// (0x80020150)
pub fn frame_function(w: &mut impl Host) -> u32 { let f = w.r32(0x8007_e514); if w.r32(0x8007_e614) != 0 && f != 0 { f } else { 3 } }
/// (0x8002017c)
pub fn no_frame_function(w: &mut impl Host, f: u32) -> u32 { let v = w.r32(0x8007_e514); if v == 0 || f != v { 3 } else { w.w32(0x8007_e514, 0); 0 } }
/// (0x800201a8)
pub fn end_frames(w: &mut impl Host) { w.w32(0x8007_e514, 0); w.w32(0x8007_e614, 0); }

/// Open what every part of the game needs. (0x80011e88)
pub fn open(w: &mut impl Host, controls: u32) {
    w.w32(SHOWN, 0);
    w.w32(SLOW, 0);
    w.call(0x8001_fefc, &[controls]);
    w.call(0x8002_0074, &[]);
    w.call(0x8001_b584, &[if controls != 0 { 2 } else { 0 }, (controls == 0) as u32]);
    w.call(0x8002_0130, &[if controls == 0 { 0x8001_1d6c } else { 0x8001_1a40 }]);
    w.w32(CLOCK, 0);
    w.call(0x8001_36b4, &[400]);
    w.call(0x8002_49b0, &[]);
    let t = w.r32(FRAMES);
    w.call(0x8005_02a4, &[t, controls]);
    w.call(0x8003_956c, &[]);
}
/// (0x80011f2c)
pub fn close(w: &mut impl Host, controls: u32) {
    w.call(0x8003_95ec, &[]);
    w.call(0x8005_03d8, &[controls]);
    w.call(0x8002_4b54, &[]);
    w.call(0x8001_3744, &[]);
    w.call(0x8002_01a8, &[]);
    w.call(0x8001_ffa0, &[controls]);
    w.call(0x8001_1a30, &[1]);
}
/// (0x800127ec)
pub fn open_mission(w: &mut impl Host) {
    let s = w.r32(SETTINGS);
    let f = w.r32(s + 12);
    w.call(0x8001_1e88, &[if f & 0x10 != 0 { 2 } else if f & 0x20 != 0 { 3 } else { 1 }]);
    w.call(0x8001_9bec, &[]);
    w.call(0x8001_440c, &[]);
    w.call(0x8003_1bb0, &[]);
}
/// (0x80012764)
pub fn nothing_1(_: &mut impl Host) {}
/// (0x8001276c)
pub fn nothing_2(_: &mut impl Host) {}
/// (0x80014fc0)
pub fn nothing_3(_: &mut impl Host) {}
/// (0x80016cd0)
pub fn nothing_4(_: &mut impl Host) {}
/// (0x80024834)
pub fn nothing_5(_: &mut impl Host) {}
/// (0x80031ee4)
pub fn nothing_6(_: &mut impl Host) -> u32 { 0 }
/// How the mission ended: 1 done, 2 lost, 3 lost with another message. (0x80012774)
pub fn judge(w: &mut impl Host) {
    let done = level::all_done(w);
    let s = w.r32(SETTINGS);
    let v = if done { 1 } else if w.r8(s) == 0 && w.i32(s + 0x10) >= 0 { 2 } else if w.i32(s + 0x14) >= 0 { 3 } else { 2 };
    w.w32(s + 8, v);
}
/// (0x80012850)
pub fn close_mission(w: &mut impl Host) { w.call(0x8001_442c, &[]); w.call(0x8001_1f2c, &[1]); }
/// Textures, classes and the panel. (0x80012880)
pub fn open_level(w: &mut impl Host) {
    let s = w.r32(SETTINGS);
    let k = w.i8(s + 1);
    let (mut high, mut low) = (0, 0);
    if k < 6 { high = w.r32(0x8007_82d0u32.wrapping_add((k * 4) as u32)); low = w.r32(0x8007_82e8u32.wrapping_add((k * 4) as u32)); }
    w.call(0x8003_53ac, &[low, high]);
    w.call(0x8003_1e74, &[0]);
    w.call(0x8004_5d24, &[]);
    w.call(0x8004_43a8, &[]);
    w.call(0x8005_053c, &[0]);
    for f in [0x8003_6f88u32, 0x8002_3e74, 0x8002_4814] { w.call(f, &[]); }
}
/// (0x80012910)
pub fn close_level(w: &mut impl Host) {
    w.call(0x8001_b908, &[0x1e]);
    w.call(0x8005_0e54, &[0x8007_5b58]);
    w.call(0x8005_0b78, &[4]);
    for _ in 0..2 {
        w.call(0x8005_1768, &[0x8001_0084, 0x14, 0xb4]);
        w.call(0x8001_3778, &[]);
        draw::sync(w);
        draw::show(w);
        draw::sync(w);
        draw::begin(w);
    }
    for f in [0x8005_05f4u32, 0x8002_3e9c, 0x8003_7320, 0x8004_4444, 0x8004_5d64] { w.call(f, &[]); }
    w.call(0x8003_1e74, &[4]);
    w.call(0x8003_5320, &[]);
}
/// Read the level and make its objects. (0x80012e88)
pub fn load(w: &mut impl Host) {
    let name = w.r32(LEVEL_NAME);
    w.call(0x8002_7614, &[name]);
    for f in [0x8002_85e0u32, 0x8002_773c, 0x8004_b8d4, 0x8003_1ca0, 0x8004_5d90, 0x8003_a080, 0x8004_3c04, 0x8009_bfb8, 0x8002_04c4] { w.call(f, &[]); }
    let name = w.r32(LEVEL_NAME);
    w.call(0x8002_056c, &[name]);
    let s = w.r32(SETTINGS);
    let k = w.i8(s + 1);
    w.call(SOUND, &[5, 1, (k + 1) as u32, 0]);
    w.call(SOUND, &[0xf, 0x15, 0, 0]);
    w.call(0x8003_1e74, &[8]);
    w.call(0x8002_8b14, &[]);
    w.call(0x8001_1a30, &[0]);
}
/// (0x80012f48)
pub fn unload(w: &mut impl Host) {
    w.call(SOUND, &[6, 0]);
    w.call(0x8003_1e74, &[12]);
    for f in [0x8002_06b4u32, 0x8002_06dc, 0x8004_3f7c, 0x8003_a5e4, 0x8004_5ea4, 0x8003_1d88, 0x8004_b94c, 0x8002_86bc, 0x8002_7660] { w.call(f, &[]); }
}
/// The mission's main loop: one picture per round. (0x80012fc4)
pub fn main_loop(w: &mut impl Host) {
    w.w32(OVER, 0);
    w.w32(0x8007_e540, 1);
    loop {
        if w.r32(STOPPED) == 0 && w.r32(SLOW) != 0 {
            w.add(FRAMES, 1);
            let n = w.r32(SLOW);
            if n > 1 { w.w32(SLOW, n - 1); }
        }
        let t = w.r32(FRAMES);
        w.w32(CLOCK, t);
        w.call(0x8003_6328, &[]);
        draw::begin(w);
        if w.r32(0x8007_df98) != 0 { w.call(0x8002_1e3c, &[]); }
        let (p, t) = (w.r32(0x8007_e5cc), w.r32(CLOCK));
        w.call(0x8001_7a38, &[p, t]);
        let s = w.r32(SETTINGS);
        if w.r32(s + 12) & 0x2000 != 0 { let (p, t) = (w.r32(0x8007_e67c), w.r32(CLOCK)); w.call(0x8001_7a38, &[p, t]); }
        w.call(0x8001_34ac, &[]);
        if w.r32(0x8007_e094) != 0 { w.call(0x8005_472c, &[]); }
        if w.r32(PAUSED) == 0 {
            w.bits(BUSY, 0, 1);
            let o = w.r32(PLAYER);
            w.call(0x8003_b88c, &[o]);
            let o = w.r32(PLAYER);
            w.call(0x8004_7fa8, &[o]);
            w.bits(BUSY, 1, 0);
            w.call(0x8004_44c0, &[]);
            let o = w.r32(PLAYER);
            let turn = w.r32(o + object::ANGLE);
            w.call(0x8004_40a8, &[o + object::POS, turn, 0]);
            w.call(0x8004_6804, &[]);
            w.call(0x8003_a268, &[]);
            w.bits(BUSY, 0, 1);
            w.call(0x8002_8d68, &[]);
            w.bits(BUSY, 1, 0);
            for f in [0x8009_8d00u32, 0x8004_819c, 0x8003_76b0] { w.call(f, &[]); }
        } else { w.call(0x8002_183c, &[]); w.call(0x8002_28d4, &[]); }
        w.call(0x8001_3778, &[]);
        w.call(0x8001_3424, &[]);
        draw::sync(w);
        draw::show(w);
        if w.r32(OVER) != 0 { break; }
    }
    if !matches!(w.r32(OVER), 0..=2) { w.call(0x8003_0d2c, &[1]); w.call(0x8003_0be0, &[]); }
    w.call(0x8003_1b34, &[]);
    w.w32(0x8007_e540, 0);
}
/// Play a mission. (0x80013520)
pub fn play(w: &mut impl Host, settings: u32) {
    let k = w.i8(settings + 1);
    let name = w.r32(0x8007_2d60u32.wrapping_add((k * 4) as u32));
    w.w32(LEVEL_NAME, name);
    w.w32(SETTINGS, settings);
    w.call(0x8001_27ec, &[]);
    w.call(0x8004_288c, &[]);
    for (c, a) in [(2, 4), (3, 5)] { let s = w.r32(SETTINGS); let v = w.i8(s + a); w.call(SOUND, &[c, 0x19, v as u32, 0]); }
    w.call(0x8001_2880, &[]);
    w.call(0x8001_2e88, &[]);
    w.w32(0x8007_dee8, 0);
    for f in [0x8001_2fc4u32, 0x8001_2774, 0x8001_2f48, 0x8001_2910, 0x8001_2850] { w.call(f, &[]); }
}
/// Choose the message for a lost mission. (0x80030be0)
pub fn choose_message(w: &mut impl Host) {
    let s = w.r32(SETTINGS);
    let own = w.u16(0x8007_b1d0);
    let mut n = own;
    if w.r8(s + 1) != 4 { n += w.u16(0x8007_b1f4); }
    if n != 0 {
        let k = list::random(w) % n;
        let v = if k < own { w.u16(0x8007_b1d2 + k * 2) } else { w.u16(0x8007_b1f6 + (k - own) * 2) };
        w.bits(s + 0x10, 0xffff, v);
    }
    let v = w.u16(s + 0x10);
    let k = list::random(w) % 9 + 1;
    w.w32(s + 0x10, v | k << 16);
    if w.r32(player::STATE) & 0x1000_0000 != 0 { w.w32(s + 0x10, 0x111); }
}
/// (0x80030d2c)
pub fn mark_quit(w: &mut impl Host, on: u32) { w.bits(player::STATE, 0x1000_0000, (on & 1) << 28); }
/// Stop a film that plays during the mission. (0x80031b34)
pub fn stop_film(w: &mut impl Host) {
    if w.r32(player::STATUS) & 0x8000 == 0 { return; }
    for f in [0x8005_660cu32, 0x8004_4ff4, 0x8004_3ed8] { w.call(f, &[]); }
    w.bits(player::STATUS, 0xc000, 0);
    w.call(SOUND, &[0x24, 0]);
}

/// Fill in the methods classes leave out or take from the class they are based on. (0x80031bb0)
pub fn complete_classes(w: &mut impl Host) {
    let mut a = CLASSES;
    loop {
        let c = w.r32(a);
        if c == 0 { return; }
        for (at, n, nothing) in [(0x2c, 15, 0x8003_1edcu32), (0x18, 5, NOTHING)] {
            for k in 0..n {
                let p = c + at + k * 4;
                let base = w.r32(c + 4);
                match w.r32(p) { 0 => w.w32(p, nothing), 1 if base != 0 => { let f = w.r32(base + at + k * 4); w.w32(p, f); } _ => {} }
            }
        }
        a += 4;
    }
}
/// Room for each class's objects: as many as the level says. (0x80031ca0)
pub fn open_classes(w: &mut impl Host) {
    let mut a = CLASSES;
    loop {
        let c = w.r32(a);
        if c == 0 { return; }
        let f = w.r32(c + 0x14);
        if f & 0x180_0000 != 0 {
            let mut n = w.i32(c + 12);
            if f & 0x100_0000 != 0 { let tag = w.r32(c); n = level::carried(w, tag); }
            if n >= 0 { w.set(c + 12, n); }
            let (n, size) = (w.i32(c + 12), w.r32(c + 8));
            if n > 0 {
                let p = w.call(if f & 0x80_0000 != 0 { 0x8001_95d8 } else { 0x8003_ec50 }, &[n as u32, size]);
                w.w32(c + 16, p);
            }
        }
        a += 4;
    }
}
/// (0x80031d88)
pub fn close_classes(w: &mut impl Host) {
    let mut a = CLASSES;
    loop {
        let c = w.r32(a);
        if c == 0 { return; }
        let (f, p) = (w.r32(c + 0x14), w.r32(c + 16));
        if f & 0x180_0000 != 0 { w.call(if f & 0x80_0000 != 0 { 0x8001_9690 } else { 0x8003_ecac }, &[p]); w.w32(c + 16, 0); }
        a += 4;
    }
}
/// Call one of the start and end functions of every class. (0x80031e74)
pub fn tell_classes(w: &mut impl Host, at: u32) {
    let mut a = CLASSES;
    loop { let c = w.r32(a); if c == 0 { return; } let f = w.r32(c + at + 0x18); w.call(f, &[0]); a += 4; }
}
/// (0x80045d24)
pub fn open_objects(w: &mut impl Host) {
    for (a, v) in [(0x8007_e160u32, 1), (0x8007_e428, 1), (0x8007_e158, 0), (0x8007_e15c, 0), (0x8007_e168, 0x1e), (0x8007_e16c, 0)] { w.w32(a, v); }
    w.call(0x8004_83b0, &[]);
}
/// (0x80045d64)
pub fn close_objects(w: &mut impl Host) { if w.r32(0x8007_e160) != 0 { w.call(0x8004_8404, &[]); w.w32(0x8007_e160, 0); } }
/// Object lists: placed ones by number, others by number and count, and the map's grid. (0x80045d90)
pub fn open_lists(w: &mut impl Host) -> u32 {
    const GRID: u32 = 0x8008_9cb8;
    let n = w.call(0x8002_77e8, &[]);
    if w.r32(0x8007_e164) != 0 { return 0; }
    w.w32(0x8007_e430, n.wrapping_add(0x1ff));
    for a in [0x8007_e42cu32, 0x8007_e594, 0x8007_e728, BUSY, 0x8007_e434] { w.w32(a, 0); }
    w.w32(0x8007_e438, GRID);
    let t = w.call(0x8001_9980, &[0x1ff]);
    w.w32(0x8007_e15c, t);
    if t == 0 { return 0xffff_fc1c; }
    let t = w.call(0x8001_99d0, &[n]);
    w.w32(0x8007_e158, t);
    if t == 0 { return 0xffff_fc1c; }
    for k in 0..0x400 {
        let p = GRID + k * 24;
        w.call(0x8001_8b24, &[p]);
        w.w16(p + 16, 0);
        w.w32(p + 12, 0);
        w.w32(p + 20, 0);
    }
    for p in [0x8008_75c4u32, 0x8008_75d0, 0x8009_06d0] { w.call(0x8001_8b24, &[p]); }
    w.w32(0x8007_e164, 1);
    0
}
/// (0x80045ea4)
pub fn close_lists(w: &mut impl Host) {
    if w.r32(0x8007_e164) == 0 { return; }
    w.call(0x8004_65d8, &[0x8004_6174]);
    w.call(0x8004_819c, &[]);
    let t = w.r32(0x8007_e158);
    if t != 0 {
        let n = w.i32(t);
        for k in 0..n.max(0) as u32 { let o = w.r32(t + 4 + k * 4); if o != 0 { w.call(0x8004_6174, &[o]); } }
    }
    w.call(0x8004_819c, &[]);
    for a in [0x8007_e158u32, 0x8007_e15c] { let t = w.r32(a); if t != 0 { w.call(0x8001_9a54, &[t]); w.w32(a, 0); } }
    w.w32(0x8007_e164, 0);
}
/// (0x80045f90)
pub fn get(w: &mut impl Host, n: u32) -> u32 { w.call(GET, &[n, 1]) }
/// (0x80045fb0)
pub fn free(w: &mut impl Host, p: u32) { if p != 0 { w.call(FREE, &[p]); } }
/// (0x8003badc)
pub fn get_some(w: &mut impl Host, n: i32) -> u32 { if n > 0 { w.call(0x8004_5f90, &[n as u32]) } else { 0 } }
/// (0x8003ca48)
pub fn free_some(w: &mut impl Host, p: u32) -> u32 { if p != 0 { w.call(0x8004_5fb0, &[p]); } 0 }
/// (0x8004288c)
pub fn no_speech(w: &mut impl Host) {
    for a in [0x8007_e3d8u32, 0x8007_e108, 0x8007_e10c, 0x8007_e114, 0x8007_e118, 0x8007_e110, 0x8007_e11c, 0x8007_e120, 0x8007_e124] { w.w32(a, 0); }
    let v = w.r32(0x8007_e014);
    w.w32(0x8007_e3d4, v);
}
/// (0x800428c4)
pub fn lift_start(w: &mut impl Host, o: u32, _: u32, d: u32) -> u32 { let (m, a) = (w.r32(d + 0x2c), w.r16(d + 0x34)); w.w16(o + 0x5c, a); w.w32(o + object::MODEL, m); 0 }
/// Rise until out of sight, then go. (0x80042938)
pub fn lift_update(w: &mut impl Host, o: u32) -> u32 {
    let v = w.i32(o + 0x60);
    if v == 0 { return 0; }
    if w.r32(BUSY) & 1 == 0 || w.i32(o + 0x30) > 0x32_0000 {
        let id = w.r32(o + object::ID);
        let s = w.push(0x18);
        w.w8(s + 0x10, 12); w.w8(s + 0x11, 0); w.w16(s + 0x12, 0); w.w32(s + 0x14, id);
        action::act(w, 0, id, s + 0x10);
        w.pop(0x18);
    } else { let t = w.i32(CLOCK).wrapping_sub(w.i32(o + object::TIME)); w.add(o + 0x30, v.wrapping_mul(t)); }
    0
}
/// (0x80031ae0)
pub fn turning_start(w: &mut impl Host, o: u32, _: u32, d: u32) -> u32 {
    let m = w.r32(d + 0x2c);
    w.call(0x8001_4fc8, &[o + 0x60, m]);
    w.w32(o + object::MODEL, o + 0x60);
    w.bits(o + object::FLAGS, 0, 0x1000_0000);
    0
}

/// Wait until the map reader is idle and hold it. (0x80043e4c)
pub fn hold_map(w: &mut impl Host, scratch: u32) {
    while !matches!(w.r32(0x8007_e12c), 0xffff_ffff | 0xffff_fffe) { w.call(0x8005_c430, &[u32::MAX]); }
    w.w32(0x8007_e3e0, scratch);
    if scratch == 0 { w.call(0x8001_f194, &[]); w.call(0x8001_f1ac, &[]); w.w32(0x8007_e5b0, 0); }
    if w.r32(MAP_STATE) != 1 { w.call(0x8004_4ff4, &[]); w.w32(MAP_STATE, 3); }
}
/// (0x80043ed8)
pub fn release_map(w: &mut impl Host) {
    if w.r32(MAP_STATE) != 1 {
        let running = w.r32(STOPPED) == 0;
        if running { w.w32(STOPPED, 1); }
        w.call(0x8004_5014, &[]);
        w.call(0x8004_3bec, &[]);
        if w.r32(0x8007_e3e0) == 0 {
            w.w32(0x8007_e5b0, 1);
            w.call(0x8004_3ff0, &[]);
            w.call(0x8009_a04c, &[]);
        }
        w.w32(MAP_STATE, 2);
        if running { w.w32(STOPPED, 0); }
    }
    w.w32(0x8007_e3e0, u32::MAX);
}
/// Read again the blocks whose memory was borrowed. (0x80043ff0)
pub fn reread_blocks(w: &mut impl Host) {
    for k in 0..9 {
        let a = 0x8008_8df4 + k * 8;
        if w.r32(BLOCK_BUFFERS + k * 4) >= w.r32(0x8007_e668) { continue; }
        let v = w.r32(a);
        w.w32(a, u32::MAX);
        w.w32(a + 4, 3);
        w.call(0x8004_33a8, &[k, v, 1]);
    }
}
/// (0x80043b14)
pub fn no_blocks(w: &mut impl Host) {
    for k in 0..9 { let a = 0x8008_8df4 + k * 8; w.w32(a + 4, 3); w.w32(a, u32::MAX); }
    for k in 0..25 { w.w32(0x8008_fcb8 + k * 4, u32::MAX); w.w32(0x8008_8230 + k * 4, u32::MAX); }
    for k in 0..0x100 { w.w8(0x8008_41a0 + k, 0xff); }
    for k in 0..9 { w.w32(0x8009_20c8 + k * 4, 0); }
    w.w32(0x8007_e6c8, 0);
    w.w32(0x8007_e618, 0);
}
/// (0x80043bec)
pub fn no_reads(w: &mut impl Host) { for a in [0x8007_e12cu32, 0x8007_e698, 0x8007_e55c] { w.w32(a, u32::MAX); } }
/// Open the map file: its header, two tables of blocks, and room for nine blocks. (0x80043c04)
pub fn open_map(w: &mut impl Host) {
    const HEADER: u32 = 0x8008_88e4;
    const TABLES: u32 = 0x8009_1090;
    w.w32(0x8007_e3e0, u32::MAX);
    w.w32(0x8007_e5b0, 0);
    w.call(0x8004_3bec, &[]);
    w.call(0x8004_3b14, &[]);
    let s = w.push(0x50);
    let name = level::world_name(w);
    level::join(w, s, name, 0x8007_e130);
    let disc = w.r32(0x8007_df38);
    let f = w.call(0x8001_db4c, &[s, disc]);
    w.pop(0x50);
    w.w32(MAP, f);
    w.bits(0x8008_82c0u32.wrapping_add(f.wrapping_mul(0x18)), 0, 0x10);
    fn read(w: &mut impl Host, to: u32, n: u32) { loop { let f = w.r32(MAP); if w.call(LOAD_CHECK, &[f, to, n]) as i32 >= 0 { return; } } }
    read(w, HEADER, 0x18);
    let (across, down, side) = (w.u16(HEADER + 2), w.u16(HEADER + 4), w.u16(HEADER + 6));
    let (columns, rows) = (across / side, down / side);
    for (k, v) in [side >> 6, columns, side >> 5, across >> 5, side >> 4, across >> 6, side >> 6, rows, side >> 4, down >> 6].into_iter().enumerate() { w.w32(0x8009_1068 + k as u32 * 4, v); }
    let n = columns * rows * 4;
    for k in 0..2 { let p = w.call(GET, &[n, 0]); w.w32(TABLES + k * 4, p); }
    w.call(0x8004_5034, &[]);
    let block = w.u16(HEADER + 10);
    w.call(0x8001_f138, &[block * 0x2400]);
    for k in 0..9 { let block = w.u16(HEADER + 10); let p = w.call(GET, &[block << 10, 3]); w.w32(BLOCK_BUFFERS + k * 4, p); }
    w.call(0x8001_f194, &[]);
    for k in 0..2 { let p = w.r32(TABLES + k * 4); read(w, p, n); }
    w.w32(MAP_STATE, 1);
}
/// (0x80043f7c)
pub fn close_map(w: &mut impl Host) {
    if !matches!(w.r32(MAP_STATE), 0 | 3) { w.call(0x8004_3e4c, &[0]); }
    let f = w.r32(MAP);
    w.call(0x8001_d828, &[f]);
    w.call(0x8001_f1c4, &[]);
    for a in [0x8009_1090u32, 0x8009_1094] { let p = w.r32(a); w.call(FREE, &[p]); }
    w.call(0x8004_5088, &[]);
    w.w32(MAP_STATE, 0);
}

/// Shape buffers: two, with every slot linked to the next. (0x800135dc)
pub fn empty_shapes(w: &mut impl Host) {
    const HEAD: u32 = 0x8007_e798;
    let (a, b) = (w.r32(0x8007_e704), w.r32(0x8007_e708));
    w.w32(0x8007_e6f8, 0);
    w.w32(0x8007_e6e0, 0);
    w.w32(0x8007_e58c, a);
    w.call(0x8005_da58, &[HEAD, 2]);
    w.call(0x8005_da58, &[HEAD + 4, 2]);
    w.w32(0x8007_e1fc, a);
    w.w32(0x8007_e200, b);
    w.w32(0x8007_e1f8, HEAD);
    for k in 0..w.i32(0x8007_e5e0).max(0) as u32 { for p in [a + k * 0x34, b + k * 0x34] { w.bits(p, 0xff_ffff, p + 0x34 & 0xff_ffff); } }
}
/// (0x800136b4)
pub fn open_shapes(w: &mut impl Host, n: i32) {
    w.set(0x8007_e5e0, (n + 1) / 2);
    for a in [0x8007_e704u32, 0x8007_e708] { let n = w.r32(0x8007_e5e0); let p = w.call(GET, &[(n + 1) * 0x34, 1]); w.w32(a, p); }
    empty_shapes(w);
    let v = w.call(0x8005_d4d4, &[]);
    w.w32(0x8007_e644, v);
}
/// (0x80013744)
pub fn close_shapes(w: &mut impl Host) { for a in [0x8007_e704u32, 0x8007_e708] { let p = w.r32(a); w.call(FREE, &[p]); } }
/// A ring of bytes; its size is a power of two. (0x80014100)
pub fn new_ring(w: &mut impl Host, least: i32) -> u32 {
    let mut n = 1;
    while n < least { n <<= 1; }
    let r = w.call(GET, &[20, 0]);
    for k in 0..5 { w.w32(r + k * 4, 0); }
    let p = w.call(GET, &[n as u32, 0]);
    w.w32(r, p);
    w.w32(r + 4, n as u32);
    w.w32(r + 8, n as u32 - 1);
    r
}
/// (0x800141bc)
pub fn free_ring(w: &mut impl Host, r: u32) { if r == 0 { return; } let p = w.r32(r); if p != 0 { w.call(FREE, &[p]); } w.call(FREE, &[r]); }
/// (0x800143d4)
pub fn skip_ring(w: &mut impl Host, r: u32, n: i32) -> i32 {
    let (from, mask) = (w.r32(r + 12), w.r32(r + 8));
    let n = n.min((w.r32(r + 16).wrapping_sub(from) & mask) as i32);
    w.w32(r + 12, from.wrapping_add(n as u32) & mask);
    n
}
/// (0x8001440c)
pub fn open_work(w: &mut impl Host) { w.call(0x8001_444c, &[0x2000]); }
/// (0x8001442c)
pub fn close_work(w: &mut impl Host) { w.call(0x8001_4474, &[]); }
/// (0x8001444c)
pub fn get_work(w: &mut impl Host, n: u32) { w.w32(0x8007_e244, n); let p = w.call(GET, &[n, 1]); w.w32(0x8007_e23c, p); }
/// (0x80014474)
pub fn free_work(w: &mut impl Host) { let p = w.r32(0x8007_e23c); w.call(FREE, &[p]); }
/// Cleared memory. (0x80013fac)
pub fn get_cleared(w: &mut impl Host, n: u32) -> u32 {
    let f = w.r32(0x8007_defc);
    let p = if f == 0 { w.call(0x8001_f3b4, &[n]) } else { w.call(f, &[n]) };
    if p != 0 { for k in 0..n { w.w8(p + k, 0); } }
    p
}
/// (0x80014024)
pub fn free_cleared(w: &mut impl Host, p: u32) -> u32 { let f = w.r32(0x8007_df00); if f == 0 { w.call(0x8001_f3d4, &[p]); 0 } else { w.call(f, &[p]) } }
/// Functions to get and free memory with, both or none. (0x8001406c)
pub fn set_memory(w: &mut impl Host, get: u32, free: u32) -> u32 {
    let now = w.r32(0x8007_defc) != 0 || w.r32(0x8007_df00) != 0;
    if (get == 0) != (free == 0) || get != 0 && now { return u32::MAX; }
    w.w32(0x8007_defc, get);
    w.w32(0x8007_df00, free);
    0
}
/// (0x8001f3b4)
pub fn get_plain(w: &mut impl Host, n: u32) -> u32 { w.call(GET, &[n, 1]) }
/// (0x8001f3d4)
pub fn free_plain(w: &mut impl Host, p: u32) { w.call(FREE, &[p]); }

/// Records of one size with a list of free ones. (0x800195d8)
pub fn new_records(w: &mut impl Host, count: i32, size: u32) -> u32 {
    let each = (size.wrapping_add(3) & !3) + 4;
    let n = (count as u32).wrapping_mul(each).wrapping_add(0x18);
    let r = w.call(GET, &[n, 0]);
    if r == 0 { return 0; }
    w.w32(r + 8, count as u32);
    w.w32(r + 12, count as u32);
    w.w32(r, size);
    w.w32(r + 4, n.wrapping_add(r));
    let mut next = 0;
    for k in 0..count.max(0) as u32 { let p = r + 20 + k * each; w.w32(p, next); next = p; }
    w.w32(r + 16, next);
    r
}
/// (0x80019690)
pub fn free_records(w: &mut impl Host, r: u32) { w.call(FREE, &[r]); }
/// Look through the free records. (0x80019704)
pub fn each_free(w: &mut impl Host, r: u32, f: u32, a: u32) -> u32 {
    let mut p = w.r32(r + 16);
    while p != 0 { if w.call(f, &[a, p + 4]) == 0 { return 0; } p = w.r32(p); }
    1
}
/// (0x80019924)
pub fn clear_numbers(w: &mut impl Host, t: u32) {
    if t == 0 { return; }
    for (a, v) in [(0, 1), (8, 0), (12, 0)] { w.w32(t + a, v); }
    for k in 0..w.r32(t + 4) { w.w32(t + 16 + k * 8, u32::MAX); w.w32(t + 20 + k * 8, k + 1); }
}
/// (0x80019980)
pub fn new_numbers(w: &mut impl Host, n: u32) -> u32 { let t = w.call(GET, &[n * 8 + 16, 0]); w.w32(t + 4, n); clear_numbers(w, t); t }
/// (0x800199d0)
pub fn new_places(w: &mut impl Host, n: i32) -> u32 { let t = w.call(GET, &[(n * 4 + 4) as u32, 0]); w.set(t, n); for k in 0..n.max(0) as u32 { w.w32(t + 4 + k * 4, 0); } t }
/// (0x80019a54)
pub fn free_places(w: &mut impl Host, t: u32) -> u32 { w.call(FREE, &[t]); 0 }
/// (0x80019bd8)
pub fn places(w: &mut impl Host, t: u32, out: u32) -> u32 { w.w32(out, t + 4); w.r32(t) }
/// One over depth, for the projection. (0x80019bec)
pub fn inverse_table(w: &mut impl Host) { for k in 0..0x800 { let v = w.call(0x8001_8384, &[0x1000_0000, 0x80_0000 + k * 0x1000]); w.w32(0x8007_f194 + k * 4, v); } }
/// (0x800198e0)
pub fn seed(w: &mut impl Host) -> u32 { w.r32(0x8007_e284) }
/// Start the random numbers. (0x80019868)
pub fn set_seed(w: &mut impl Host, v: u32) -> u32 {
    let old = w.r32(0x8007_e284);
    w.w32(0x8007_e280, 3);
    w.w32(0x8007_e27c, 0x14);
    w.w32(0x8007_e284, v);
    let mut s = v;
    for k in 0..0x14 { s = next_seed(s); w.w32(0x8007_f144 + k * 4, s); }
    old
}
fn next_seed(v: u32) -> u32 {
    let high = (((v as i32) >> 16) as u32).wrapping_mul(0x41a7);
    let n = (v & 0xffff).wrapping_mul(0x41a7).wrapping_add((high & 0x7fff) << 16).wrapping_add(((high as i32) >> 15) as u32);
    if (n as i32) < 0 { n.wrapping_add(0x8000_0001) } else { n }
}
/// (0x80019770)
pub fn step_seed(w: &mut impl Host, p: u32) -> u32 { let v = next_seed(w.r32(p)); w.w32(p, v); v }
/// (0x80016c88)
pub fn reset_projection(w: &mut impl Host) {
    w.w32(0x8007_e570, 0x4b0);
    w.w32(0x8007_e624, 0x110);
    for a in [0x8009_2f18u32, 0x8009_2ee8] { w.call(0x8001_8d84, &[a]); }
}
/// (0x80023e74)
pub fn open_effects(w: &mut impl Host) { let p = w.call(0x8001_95d8, &[300, 0x44]); w.w32(0x8007_e294, p); }
/// (0x80023e9c)
pub fn close_effects(w: &mut impl Host) { let p = w.r32(0x8007_e294); if p != 0 { w.call(0x8001_9690, &[p]); } }
/// (0x80024814)
pub fn open_tracks(w: &mut impl Host) { create::track_shapes(w); }
/// (0x80035320)
pub fn close_textures(w: &mut impl Host) {
    for a in [0x8007_e33cu32, 0x8007_e338] { let p = w.r32(a); if p != 0 { w.call(0x8003_52a4, &[p]); } }
    for a in [0x8007_e33cu32, 0x8007_e338, 0x8007_e330] { w.w32(a, 0); }
}
/// (0x800352a4)
pub fn free_textures(w: &mut impl Host, t: u32) {
    let t = if t == 0 { w.r32(0x8007_e330) } else { t };
    let mut k = 0;
    while k < w.u8(t) { let p = w.r32(t + 4 + k * 4); w.call(FREE, &[p]); k += 1; }
    w.call(FREE, &[t]);
}
/// Colour tables are handed out from the top. (0x8003528c)
pub fn take_palettes(w: &mut impl Host, n: u32) -> u32 { w.add(0x8007_e32c, (n as i32).wrapping_neg()) as u32 }
/// (0x800353ac)
pub fn open_textures(w: &mut impl Host, low: u32, high: u32) -> u32 {
    for a in [0x8007_e338u32, 0x8007_e33c, 0x8007_e330] { w.w32(a, 0); }
    if low != 0 { w.call(0x8003_5418, &[low]); let v = w.r32(0x8007_e330); w.w32(0x8007_e338, v); }
    let v = w.r32(0x8007_e338);
    w.w32(0x8007_e330, v);
    let r = w.call(0x8003_5418, &[high]);
    let v = w.r32(0x8007_e330);
    w.w32(0x8007_e33c, v);
    let v = w.r32(0x8007_e610);
    w.w32(0x8007_e340, v);
    level::high_textures(w);
    r
}
/// Panel fonts, lamps and texts. (0x80036f88)
pub fn open_panel(w: &mut impl Host) {
    const LAMP: u32 = 0x8007_5bdc;
    let s = w.push(8);
    w.w32(s, 0); w.w32(s + 4, 0);
    for (a, v) in [(0x8007_e0c4u32, u32::MAX), (0x8007_e0c0, 0), (0x8007_e0c8, u32::MAX), (0x8007_e0cc, 0)] { w.w32(a, v); }
    w.call(0x8005_17a0, &[]);
    let disc = w.r32(0x8007_df38);
    w.call(0x8001_ece0, &[0x8001_0a5c, disc, 0x8007_5b5c, s, 1]);
    w.call(0x8005_0ea8, &[0x8007_5b58]);
    w.call(0x8005_0b78, &[0]);
    let palette = w.call(0x8003_528c, &[2]);
    let name = w.r32(LAMP + 0x24);
    let disc = w.r32(0x8007_df38);
    w.call(0x8001_ece0, &[name, disc, s + 4, s, 1]);
    let p = w.r32(s + 4);
    w.call(0x8006_078c, &[p + 4, LAMP]);
    let (d, x, y) = (w.r32(LAMP + 12), w.u16(LAMP + 8), w.u16(LAMP + 10));
    let t = w.call(0x8003_5954, &[d, palette, x, y, 0]);
    w.w32(LAMP + 0x1c, t);
    w.call(0x8003_6204, &[t]);
    let c = w.r32(LAMP + 0x18);
    if c == 0 { w.w32(LAMP + 0x20, 0); } else {
        let (x, y) = (w.u16(LAMP + 20), w.u16(LAMP + 22));
        let t = w.call(0x8003_5954, &[c, palette + 1, x, y, 1]);
        w.w32(LAMP + 0x20, t);
        w.call(0x8003_6204, &[t]);
    }
    let (f, p) = (w.r32(0x8007_df2c), w.r32(s + 4));
    w.call(f, &[p]);
    w.w32(s + 4, 0);
    for (n, from, text, width) in [(12, 0x8007_5b64u32, 0x8008_3d38u32, 0x8008_3d08u32), (16, 0x8007_5b94, 0x8008_3da8, 0x8008_3d68)] {
        for k in 0..n {
            let v = w.r32(from + k * 4);
            let t = strings::by_number(w, v);
            w.w32(text + k * 4, t);
            let v = w.call(0x8005_19c8, &[t]);
            w.w32(width + k * 4, v);
        }
    }
    let t = strings::by_number(w, 0x126);
    let v = w.call(0x8005_19c8, &[t]);
    for (a, v) in [(0x8007_e0dcu32, v as i16), (0x8007_e0de, 14), (0x8007_e0da, 25), (0x8007_e0d8, 0xa0 - (v as i16 >> 1))] { w.w16(a, v as u16); }
    let f = w.r32(0x8007_5b5c);
    w.call(0x8005_19e8, &[f]);
    w.pop(8);
}
/// (0x80037320)
pub fn close_panel(w: &mut impl Host) {
    w.w32(0x8007_e0c0, 0);
    w.w32(0x8007_e0c4, u32::MAX);
    let (f, p) = (w.r32(0x8007_df2c), w.r32(0x8007_5b5c));
    w.call(f, &[p]);
    w.w32(0x8007_5b5c, 0);
}
/// (0x8009bfb8)
pub fn nothing_in_mission(_: &mut impl Host) {}
