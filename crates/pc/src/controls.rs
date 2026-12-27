//! Mouse and keyboard: what the player holds down, and what that means where the game is now.
//!
//! In flight every key has an action of its own (`ACTIONS`). In menus the same keyboard works as menus do everywhere, so its keys
//! there are fixed. The classic controls are the console's buttons on keys, the same everywhere.
use crate::settings::{short, Settings, BUTTONS};
use std::collections::HashSet;
use strike::pilot::Pointer;

/// Where the player is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Place {
    /// Films, titles, loading: a key can only go on.
    #[default] Wait,
    Flight,
    /// The map of a mission, and a call from the crew over it.
    Map, Call,
    /// The front end: the top of its menus, further down, and writing a password.
    Top, Menu, Writing,
}
pub const COUNT: usize = 15;
/// Name in the settings file, in the options, on the game's own page, and the usual keys and pad buttons.
pub const ACTIONS: [(&str, &str, &str, &str, &str); COUNT] = [
    ("forward", "Forward", "Forward", "KeyW ArrowUp", "LeftUp DPadUp"), ("back", "Backward", "Backward", "KeyS ArrowDown", "LeftDown DPadDown"),
    ("left", "Slide Left", "Slide Left", "KeyA", "LeftLeft DPadLeft"), ("right", "Slide Right", "Slide Right", "KeyD", "LeftRight DPadRight"),
    ("turn_left", "Turn Left", "Turn Left", "ArrowLeft", "RightLeft"), ("turn_right", "Turn Right", "Turn Right", "ArrowRight", "RightRight"),
    ("fire", "Fire", "Fire", "MouseLeft ControlLeft", "RightTrigger2"), ("guns", "Chaingun", "Chaingun", "MouseRight Space", "LeftTrigger2"),
    ("next_weapon", "Next Weapon", "Next", "WheelDown KeyX", "RightTrigger"), ("previous_weapon", "Previous Weapon", "Previous", "WheelUp KeyZ", "LeftTrigger"),
    ("last_weapon", "Last Weapon Used", "Last Used", "KeyQ", "North"), ("cargo", "Drop Cargo", "Drop Cargo", "KeyE KeyF", "South"),
    ("map", "Map", "Map", "Tab KeyM Enter", "Start"), ("camera", "Camera", "Camera", "KeyC KeyV", "RightThumb Select"), ("hud", "HUD", "HUD", "KeyH", "West"),
];
const FORWARD: usize = 0;
const FIRE: usize = 6;
const NEXT: usize = 8;
const CARGO: usize = 11;

const SELECT: u16 = 1;
const START: u16 = 1 << 3;
const UP: u16 = 1 << 4;
const RIGHT: u16 = 1 << 5;
const DOWN: u16 = 1 << 6;
const LEFT: u16 = 1 << 7;
const L2: u16 = 1 << 8;
const R2: u16 = 1 << 9;
const L1: u16 = 1 << 10;
const R1: u16 = 1 << 11;
const TRIANGLE: u16 = 1 << 12;
const CIRCLE: u16 = 1 << 13;
const CROSS: u16 = 1 << 14;
const SQUARE: u16 = 1 << 15;
const ARROWS: [(&str, u16); 4] = [("ArrowUp", UP), ("ArrowDown", DOWN), ("ArrowLeft", LEFT), ("ArrowRight", RIGHT)];
const LETTERS: [(&str, u16); 4] = [("KeyW", UP), ("KeyS", DOWN), ("KeyA", LEFT), ("KeyD", RIGHT)];
/// The first key for a button is the one that texts name.
const IN_MENU: [(&str, u16); 9] = [("Enter", CROSS), ("NumpadEnter", CROSS), ("Escape", TRIANGLE), ("Backspace", TRIANGLE), ("Space", START), ("KeyX", SQUARE), ("KeyQ", L1), ("KeyE", R1), ("Tab", SELECT)];
/// Only a name: the one question that asks for this button (formatting) takes the usual key too, see saves.rs.
const CALLED: [(&str, u16); 1] = [("Enter", CIRCLE)];
/// At the top of the menus the usual key begins the game; going down opens a menu.
const AT_TOP: [(&str, u16); 7] = [("Enter", START), ("NumpadEnter", START), ("Space", START), ("ArrowDown", CROSS), ("KeyS", CROSS), ("Escape", TRIANGLE), ("Tab", SELECT)];
const ON_MAP: [(&str, u16); 12] = [("Digit1", CROSS), ("Digit2", SQUARE), ("Enter", SQUARE), ("Space", SQUARE), ("Digit3", TRIANGLE), ("Digit4", CIRCLE), ("Tab", START), ("KeyM", START), ("Escape", START), ("Backspace", START), ("KeyH", R2), ("KeyC", SELECT)];
const GO_ON: [&str; 6] = ["Enter", "NumpadEnter", "Space", "Escape", "Backspace", "MouseLeft"];

/// What is held down, for the game.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Hands { pub pad: u16, pub ahead: i32, pub side: i32, pub turn: i32, pub fire: bool, pub guns: bool }
/// What was done once, kept until the game takes it.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Once { pub step: i32, pub choose: u32, pub last: bool, pub swing: i32, pub pointers: Vec<Pointer>, pub letters: Vec<u8> }

fn is(list: &[String], on: &HashSet<String>) -> bool { list.iter().any(|k| on.contains(k)) }
/// `keys` and `pad`: names of the keys and mouse buttons, and of the pad's buttons, held down now. `stale`: those held since before the
/// game came to this place; they count again once let go, except that the helicopter flies on.
pub fn hands(s: &Settings, place: Place, keys: &HashSet<String>, pad: &HashSet<String>, stale: &HashSet<String>) -> Hands {
    if !s.modern { return Hands { pad: Settings::buttons(&s.keys, |k| keys.contains(k)) | Settings::buttons(&s.pads, |k| pad.contains(k)), ..Default::default() }; }
    let fresh = |all: &HashSet<String>| -> HashSet<String> { all.difference(stale).cloned().collect() };
    let (new, new_pad) = (fresh(keys), fresh(pad));
    if place == Place::Flight {
        let held = |k: usize| if k < FIRE { is(&s.acts[k], keys) || is(&s.pad_acts[k], pad) } else { is(&s.acts[k], &new) || is(&s.pad_acts[k], &new_pad) };
        let way = |a: usize, b: usize| held(a) as i32 - held(b) as i32;
        let pad = [(CARGO, L2), (CARGO + 1, START), (CARGO + 2, SELECT), (CARGO + 3, R2)].into_iter().filter(|b| held(b.0)).fold(0, |v, b| v | b.1);
        return Hands { pad, ahead: way(FORWARD, 1), side: way(3, 2), turn: way(5, 4), fire: held(FIRE), guns: held(FIRE + 1) };
    }
    let table = |t: &[(&str, u16)]| t.iter().filter(|k| new.contains(k.0)).fold(0, |v, k| v | k.1);
    let by_pad = Settings::buttons(&s.pads, |k| new_pad.contains(k));
    let go_on = |button: u16| if GO_ON.iter().any(|k| new.contains(*k)) { button } else { 0 };
    let pad = by_pad | match place {
        Place::Wait => go_on(CROSS),
        Place::Call => go_on(START),
        Place::Map => table(&ARROWS) | table(&LETTERS) | table(&ON_MAP),
        // Letters belong to the password there, and so does the backspace key.
        Place::Writing => table(&ARROWS) | table(&IN_MENU[..3]),
        Place::Top => table(&ARROWS) | table(&LETTERS) | table(&AT_TOP),
        _ => table(&ARROWS) | table(&LETTERS) | table(&IN_MENU),
    };
    Hands { pad, ..Default::default() }
}
/// A key, mouse button, step of the wheel or pad button was pressed.
pub fn press(s: &Settings, place: Place, name: &str, pad: bool, once: &mut Once) {
    if !s.modern { return; }
    let acts = if pad { &s.pad_acts } else { &s.acts };
    match place {
        Place::Flight => match acts.iter().position(|l| l.iter().any(|k| k == name)) {
            Some(NEXT) => once.step += 1,
            Some(k) if k == NEXT + 1 => once.step -= 1,
            Some(k) if k == NEXT + 2 => once.last = true,
            Some(_) => {}
            None => if let Some(n) = name.strip_prefix("Digit").and_then(|n| n.parse().ok()).filter(|n| (1..5).contains(n)) { once.choose = n; }
        },
        Place::Writing if !pad => match name.as_bytes() { [b'K', b'e', b'y', c] => once.letters.push(*c), _ => if name == "Backspace" { once.letters.push(8); } },
        Place::Map | Place::Top | Place::Menu | Place::Writing => match name { "WheelUp" => once.pointers.push(Pointer::Wheel(-1)), "WheelDown" => once.pointers.push(Pointer::Wheel(1)), "MouseRight" => once.pointers.push(Pointer::Back), _ => {} },
        _ => {}
    }
}
/// What the game's texts call the console's buttons here.
pub fn names(s: &Settings, place: Place, with_pad: bool) -> Vec<(u16, String)> {
    if !s.modern || with_pad { return s.names(with_pad); }
    let table: &[(&str, u16)] = match place { Place::Map | Place::Call => &ON_MAP, Place::Top => &AT_TOP, _ => &IN_MENU };
    BUTTONS.iter().map(|b| (b.0, table.iter().chain(&ARROWS).chain(&IN_MENU).chain(&CALLED).find(|k| k.1 == b.0).map_or(String::new(), |k| short(k.0)))).collect()
}
/// The game's own list of controls.
pub fn list(s: &Settings) -> Vec<(String, String)> {
    let mut v = vec![("Turn".to_string(), "Mouse".to_string())];
    v.extend(ACTIONS.iter().zip(&s.acts).map(|(a, k)| (a.2.into(), k.first().map_or("-".into(), |k| short(k)))));
    v.insert(9, ("Weapon".into(), "1-4".into()));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    fn set(s: &str) -> HashSet<String> { s.split_whitespace().map(String::from).collect() }
    #[test]
    fn flying_and_menus() {
        let s = Settings::default();
        let none = set("");
        let h = hands(&s, Place::Flight, &set("KeyW KeyD MouseLeft Tab"), &none, &none);
        assert_eq!(h, Hands { pad: START, ahead: 1, side: 1, turn: 0, fire: true, guns: false });
        // The same keys in a menu.
        assert_eq!(hands(&s, Place::Menu, &set("KeyW Enter"), &none, &none).pad, UP | CROSS);
        assert_eq!(hands(&s, Place::Top, &set("Enter"), &none, &none).pad, START);
        // Keys held while the map opens do nothing there; back in flight only flying goes on.
        assert_eq!(hands(&s, Place::Map, &set("KeyW Tab"), &none, &set("KeyW Tab")).pad, 0);
        assert_eq!(hands(&s, Place::Flight, &set("KeyW MouseLeft"), &none, &set("KeyW MouseLeft")), Hands { ahead: 1, ..Default::default() });
        assert_eq!(hands(&s, Place::Writing, &set("KeyW"), &none, &none).pad, 0);
        assert_eq!(hands(&s, Place::Flight, &none, &set("LeftUp RightTrigger2"), &none), Hands { ahead: 1, fire: true, ..Default::default() });
        let classic = Settings { modern: false, ..s };
        assert_eq!(hands(&classic, Place::Flight, &set("KeyW Space"), &none, &none).pad, UP | CROSS);
    }
    #[test]
    fn wheel_and_numbers() {
        let s = Settings::default();
        let mut o = Once::default();
        for n in ["WheelDown", "WheelDown", "WheelUp", "Digit3", "KeyQ", "Digit9"] { press(&s, Place::Flight, n, false, &mut o); }
        assert_eq!(o, Once { step: 1, choose: 3, last: true, ..Default::default() });
        let mut o = Once::default();
        for n in ["KeyA", "Backspace"] { press(&s, Place::Writing, n, false, &mut o); }
        assert_eq!(o.letters, [b'A', 8]);
    }
}
