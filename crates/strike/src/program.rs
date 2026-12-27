//! The program as a whole, and small things that came from the console's library.
use crate::{host::Host, startup};

/// File names of the two halves of the program: menus and game. A digit in both says which build they are of.
const MENUS: u32 = 0x8007_4e78;
const GAME: u32 = 0x8007_4e84;
/// What the menus chose, for the game.
const CHOICE: u32 = 0x8007_4e60;
/// Where both are loaded.
const PLACE: u32 = 0x8005_a714;

/// Menus, game, and again, for ever. The halves are still loaded, since their data is used where they put it. (0x800201b8)
pub fn run(w: &mut impl Host) {
    for k in 0..2 { let v = w.r8(0x8007_df84 + k); w.w8(MENUS + 4 + k, v); w.w8(GAME + 4 + k, v); }
    w.call(0x8001_f0f0, &[]);
    loop {
        startup::open_program(w);
        for (name, start) in [(MENUS, 0x800a_18d8), (GAME, 0x8001_3520)] {
            let got = w.push(0x10);
            let (device, place) = (w.r32(0x8007_df38), w.r32(PLACE));
            w.call(0x8001_ec00, &[name, device, place, got]);
            w.pop(0x10);
            w.call(start, &[CHOICE]);
        }
        startup::close_program(w);
    }
}
/// 0 to 32767. (0x80071758)
pub fn random(w: &mut impl Host) -> u32 { w.random() }
/// (0x80071738)
pub fn copy(w: &mut impl Host, to: u32, from: u32, n: i32) -> u32 { for k in 0..n.max(0) as u32 { let v = w.r8(from + k); w.w8(to + k, v); } to }
/// Transform unit as at the start: depth scales, distance of the eye, fog, middle of the picture. (0x80060870)
pub fn start_transforms(w: &mut impl Host) { for (i, v) in [(29, 0x155), (30, 0x100), (26, 1000), (27, 0xffff_ef9e), (28, 0x140_0000), (24, 0), (25, 0)] { w.gte_ctl(i, v); } }
/// Kind of television: 0 with 60 pictures a second. (0x8005fd98)
pub fn television(w: &mut impl Host) -> u32 { w.r32(0x8007_c60c) }
/// Room of a slot for speech. (0x8004ee58)
pub fn speech_room(w: &mut impl Host) -> u32 { let s = w.call(0x8004_f268, &[0]); w.r32(s + 16) }
