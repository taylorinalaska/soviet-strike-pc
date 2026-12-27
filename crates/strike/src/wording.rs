//! Texts for a game without a console: the player's own keys instead of the console's buttons, and files instead of memory cards.
//!
//! `Host::key_name` says what the player calls a button. A host that has no names (the reference machine) keeps the original's texts.
use crate::{draw::{self, *}, host::Host, panel, strings};

/// Bits of the console's buttons.
const SELECT: u16 = 1;
const UP: u16 = 1 << 4;
const RIGHT: u16 = 1 << 5;
const DOWN: u16 = 1 << 6;
const LEFT: u16 = 1 << 7;
const L2: u16 = 1 << 8;
const R2: u16 = 1 << 9;
pub const START: u16 = 1 << 3;
pub const L1: u16 = 1 << 10;
pub const R1: u16 = 1 << 11;
pub const TRIANGLE: u16 = 1 << 12;
pub const CIRCLE: u16 = 1 << 13;
pub const CROSS: u16 = 1 << 14;
pub const SQUARE: u16 = 1 << 15;

/// Whole texts, by number and the original's words. A text that a mod has changed stays as it is.
const TEXTS: [(u32, &str, &str); 13] = [
    (0x57, "Format Memory Card!", "Create a Save File!"), (0x58, "Press Circle to Format", "Press {o} to Create"), (0x59, "Press  ^  to Cancel", "Press {^} to Cancel"),
    (0x5a, "Formatting Card\u{85}", "Creating File\u{85}"), (0x5b, "Checking Memory Card\u{85}", "Checking Saved Games\u{85}"), (0x5c, "Memory Card Not Found!", "Save File Not Found!"),
    (0x5d, "Unformatted Card Found!", "No Save File Found!"), (0x5e, "Memory Card Must Be", "A Save File Must Be"), (0x5f, "Formatted to Load or", "Created to Load or"),
    (0x63, "Memory Card", "Computer"), (0x65, "Memory Card Is Full", "The Disk Is Full"), (0x6d, "While Formatting Card", "While Creating File"),
    (0x54, "Press Triangle to Exit", "Press {^} to Exit"),
];
/// Parts of texts that name buttons.
const PARTS: [(&str, &str); 6] = [("Press X ", "Press {x} "), (", X to ", ", {x} to "), ("L/R to ", "{l}/{r} to "), ("Press Start ", "Press {s} "), ("L1 -", "{l} -"), ("R1 -", "{r} -")];
const MARKS: [(&str, u16); 7] = [("{x}", CROSS), ("{o}", CIRCLE), ("{^}", TRIANGLE), ("{q}", SQUARE), ("{l}", L1), ("{r}", R1), ("{s}", START)];

/// Text `k` in other words, if any.
pub fn reword(k: u32, text: &str, name: impl Fn(u16) -> String) -> Option<String> {
    let mut t = TEXTS.iter().find(|t| (t.0, t.1) == (k, text)).map_or(text.to_string(), |t| t.2.to_string());
    if (0x47..0x95).contains(&k) { for (a, b) in PARTS { t = t.replace(a, b); } }
    for (mark, button) in MARKS { if t.contains(mark) { t = t.replace(mark, &name(button)); } }
    (t != text).then_some(t)
}
/// The address of text `k` as it is to be shown; `s` has the original's.
pub fn shown(w: &mut impl Host, k: u32, s: u32) -> u32 {
    if !(0x47..0x95).contains(&k) || w.key_name(CROSS).is_none() { return s; }
    let mut text = String::new();
    let mut p = s;
    loop { let c = w.r8(p); if c == 0 { break; } text.push(c as char); p += 1; }
    let names: Vec<(u16, String)> = MARKS.iter().map(|m| (m.1, w.key_name(m.1).unwrap_or_default())).collect();
    match reword(k, &text, |b| names.iter().find(|n| n.0 == b).unwrap().1.clone()) { Some(t) => w.keep_text(k, &t), None => s }
}
const GAP: i32 = 12;
/// The keys' names, how wide each and its text are, and where the line begins.
fn pause_places(w: &mut impl Host, items: [(u16, u32); 4]) -> (Vec<u32>, Vec<(i32, i32)>, i32) {
    let keys: Vec<u32> = items.iter().enumerate().map(|(k, i)| { let n = w.key_name(i.0).unwrap_or_default(); w.keep_text(500 + k as u32, &n) }).collect();
    let sizes: Vec<(i32, i32)> = keys.iter().zip(&items).map(|(k, i)| (width(w, *k), width(w, i.1))).collect();
    let x = 160 - (sizes.iter().map(|s| s.0 + s.1 + 8).sum::<i32>() + 3 * GAP) / 2;
    (keys, sizes, x)
}
/// Which part of that line is at `x`; `texts` are those beside the keys.
pub fn pause_key_at(w: &mut impl Host, texts: [u32; 4], x: i32) -> Option<usize> {
    let buttons = [CROSS, SQUARE, TRIANGLE, CIRCLE];
    let (_, sizes, mut left) = pause_places(w, std::array::from_fn(|k| (buttons[k], texts[k])));
    sizes.iter().position(|(a, b)| { let wide = a + b + 8 + GAP; let on = (left - GAP / 2..left - GAP / 2 + wide).contains(&x); left += wide; on })
}
/// The bottom line of the pause screen: each key in a box before its text. `held` for a key pressed or asked for, None for one of no
/// use now. False if there are no names.
pub fn pause_keys(w: &mut impl Host, items: [(u16, u32, bool, Option<bool>); 4]) -> bool {
    const Y: i32 = 0xd2;
    if w.key_name(CROSS).is_none() { return false; }
    let (keys, sizes, mut x) = pause_places(w, items.map(|i| (i.0, i.1)));
    for ((key, (wide, label)), (_, text, on, held)) in keys.into_iter().zip(sizes).zip(items) {
        let r = w.push(8);
        for (o, v) in [(0, x - 2), (2, Y), (4, wide + 3), (6, 12)] { w.w16(r + o, v as u16); }
        if let Some(h) = held { draw::outline(w, if h { 0x20_f040 } else { 0xa0_7030 }, r); }
        w.pop(8);
        text_colour(w, if held == Some(true) { 6 } else { 5 });
        text_at(w, key, x, Y);
        text_colour(w, if on { 6 } else { 5 });
        text_at(w, text, x + wide + 6, Y);
        x += wide + label + 8 + GAP;
    }
    true
}

/// The list on the controls page, instead of the picture of a console's controller: what each key does in this layout (0 to 4).
/// The order of the game's layout tables at 800a4200.
pub fn controls(w: &mut impl Host, layout: u32) {
    let (turn, slide) = if matches!(layout, 2 | 3) { ([L1, R1], [LEFT, RIGHT]) } else { ([LEFT, RIGHT], [L1, R1]) };
    // Chaingun, hydras, hellfires, wingtips.
    let fire = if matches!(layout, 1 | 3) { [CIRCLE, CROSS, TRIANGLE, SQUARE] } else { [CROSS, SQUARE, CIRCLE, TRIANGLE] };
    let jink = [("Jink L", 510), ("Jink R", 511)].map(|(t, k)| w.keep_text(k, t));
    let named = |w: &mut _, k: u32| strings::by_number(w, k);
    let rows: [(u32, u16); 14] = [
        (named(w, 0x42), UP), (named(w, 0x43), DOWN), (named(w, 0x45), turn[0]), (named(w, 0x46), turn[1]), (jink[0], slide[0]), (jink[1], slide[1]), (named(w, 0x4d), L2),
        (named(w, 0x44), fire[0]), (named(w, 0x4a), fire[1]), (named(w, 0x4b), fire[2]), (named(w, 0x49), fire[3]), (named(w, 0x4c), R2), (named(w, 0x4f), SELECT), (named(w, 0x4e), START),
    ];
    for (k, (text, button)) in rows.into_iter().enumerate() {
        let (x, y) = (48 + k as i32 / 7 * 120, 94 + k as i32 % 7 * 13);
        text_colour(w, 5);
        text_at(w, text, x, y);
        let n = w.key_name(button).unwrap_or_default();
        let n = w.keep_text(480 + k as u32, &n);
        text_colour(w, 4);
        panel::text_right(w, n, x + 104, y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn words() {
        let name = |b: u16| match b { CROSS => "Space", L1 => "Q", R1 => "E", TRIANGLE => "F", START => "Enter", _ => "V" }.to_string();
        let r = |k, t| reword(k, t, name);
        assert_eq!(r(0x53, "L/R to Change, X to Select").unwrap(), "Q/E to Change, Space to Select");
        assert_eq!(r(0x59, "Press  ^  to Cancel").unwrap(), "Press F to Cancel");
        assert_eq!(r(0x90, "Press Start for Crimea").unwrap(), "Press Enter for Crimea");
        assert_eq!(r(0x57, "Format Memory Card!").unwrap(), "Create a Save File!");
        assert_eq!(r(0x57, "A mod's own text"), None);
        assert_eq!(r(0x82, "Load/Save"), None);
    }
}
