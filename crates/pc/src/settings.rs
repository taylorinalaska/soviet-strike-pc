//! The player's choices, kept in `settings.txt` as lines of `name = value`. Unknown lines are kept out of the way: they are ignored
//! when read and dropped when the file is next written.
use crate::controls::{ACTIONS, COUNT};
use std::path::{Path, PathBuf};

/// The console's buttons in the order of their bits, with a name for the file, one for the screen, and what the game uses them for
/// when the player has not chosen another layout there.
pub const BUTTONS: [(u16, &str, &str); 14] = [
    (1 << 4, "up", "Forward"), (1 << 6, "down", "Backward"), (1 << 7, "left", "Rotate Left"), (1 << 5, "right", "Rotate Right"),
    (1 << 10, "l1", "Slide Left"), (1 << 11, "r1", "Slide Right"),
    (1 << 14, "cross", "Chaingun / Select"), (1 << 15, "square", "Hydra Rockets"), (1 << 13, "circle", "Hellfires"), (1 << 12, "triangle", "Wingtip / Back"),
    (1 << 8, "l2", "Cargo"), (1 << 9, "r2", "HUD"), (1, "select", "Camera"), (1 << 3, "start", "Start / SMFD"),
];
/// Names of keys are the window library's (`KeyW`, `ArrowUp`, `Space`), those of pad buttons the pad library's (`South`, `DPadUp`).
const KEYS: [&str; 14] = ["ArrowUp KeyW", "ArrowDown KeyS", "ArrowLeft KeyA", "ArrowRight KeyD", "KeyQ", "KeyE", "Space KeyX", "KeyC ControlLeft", "KeyV", "KeyF Backspace", "KeyR", "KeyH", "Tab", "Enter"];
const PADS: [&str; 14] = ["DPadUp LeftUp", "DPadDown LeftDown", "DPadLeft LeftLeft", "DPadRight LeftRight", "LeftTrigger", "RightTrigger", "South", "West", "East", "North", "LeftTrigger2", "RightTrigger2", "Select", "Start"];

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub full_screen: bool,
    pub window: [u32; 2],
    /// Drawn at the window's resolution, or 320 x 240 as on the console.
    pub sharp: bool,
    pub wide: bool,
    pub smooth_edges: bool,
    pub smooth_pictures: bool,
    pub wait_for_screen: bool,
    /// Percent.
    pub volume: u32,
    /// Stop while another window is in front.
    pub pause_behind: bool,
    pub keys: [Vec<String>; 14],
    pub pads: [Vec<String>; 14],
    /// Controls for mouse and keyboard, with these keys and pad buttons for `controls::ACTIONS`; else the console's, as above.
    pub modern: bool,
    /// Percent.
    pub mouse_speed: u32,
    pub acts: [Vec<String>; COUNT],
    pub pad_acts: [Vec<String>; COUNT],
}
impl Default for Settings {
    fn default() -> Settings {
        let names = |t: [&str; 14]| t.map(|s| s.split(' ').map(String::from).collect());
        let acts = |f: fn(&(&str, &'static str, &str, &'static str, &'static str)) -> &'static str| std::array::from_fn(|k| f(&ACTIONS[k]).split(' ').map(String::from).collect());
        Settings { full_screen: true, window: [1280, 720], sharp: true, wide: true, smooth_edges: true, smooth_pictures: false, wait_for_screen: true, volume: 100, pause_behind: true, keys: names(KEYS), pads: names(PADS), modern: true, mouse_speed: 100, acts: acts(|a| a.3), pad_acts: acts(|a| a.4) }
    }
}
impl Settings {
    /// What the game calls each of the console's buttons: the first key or pad button that stands for it.
    pub fn names(&self, pad: bool) -> Vec<(u16, String)> {
        let list = if pad { &self.pads } else { &self.keys };
        BUTTONS.iter().zip(list).map(|(b, l)| (b.0, l.first().map_or("?".into(), |n| if pad { pad_name(n) } else { short(n) }))).collect()
    }
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let Some((name, v)) = line.split('#').next().unwrap().split_once('=') else { continue };
            let (name, v) = (name.trim(), v.trim());
            let yes = |old: bool| match v { "yes" => true, "no" => false, _ => old };
            match name {
                "full_screen" => s.full_screen = yes(s.full_screen),
                "window" => if let Some((w, h)) = v.split_once('x') { if let (Ok(w), Ok(h)) = (w.trim().parse::<u32>(), h.trim().parse::<u32>()) { s.window = [w.clamp(320, 16384), h.clamp(240, 16384)]; } },
                "sharp" => s.sharp = yes(s.sharp),
                "wide" => s.wide = yes(s.wide),
                "smooth_edges" => s.smooth_edges = yes(s.smooth_edges),
                "smooth_pictures" => s.smooth_pictures = yes(s.smooth_pictures),
                "wait_for_screen" => s.wait_for_screen = yes(s.wait_for_screen),
                "pause_behind" => s.pause_behind = yes(s.pause_behind),
                "controls" => s.modern = v != "classic",
                "mouse_speed" => s.mouse_speed = v.parse().unwrap_or(s.mouse_speed).clamp(10, 400),
                "volume" => s.volume = v.parse().unwrap_or(s.volume).min(100),
                _ => {
                    let Some((kind, button)) = name.split_once('.') else { continue };
                    if let Some(k) = ACTIONS.iter().position(|a| a.0 == button) {
                        let list = v.split_whitespace().map(String::from).collect();
                        match kind { "fly" => s.acts[k] = list, "fly_pad" => s.pad_acts[k] = list, _ => {} }
                    }
                    let Some(k) = BUTTONS.iter().position(|b| b.1 == button) else { continue };
                    let list = v.split_whitespace().map(String::from).collect();
                    match kind { "key" => s.keys[k] = list, "pad" => s.pads[k] = list, _ => {} }
                }
            }
        }
        s
    }
    pub fn text(&self) -> String {
        let yes = |b: bool| if b { "yes" } else { "no" };
        let mut t = format!("# Soviet Strike settings. The game writes this file when they are changed in its menu (F10).\n\
            full_screen = {}\nwindow = {} x {}\n# yes: drawn at the resolution of the window; no: 320 x 240 as on the console\nsharp = {}\nwide = {}\nsmooth_edges = {}\nsmooth_pictures = {}\n\
            wait_for_screen = {}\nvolume = {}\npause_behind = {}\n# modern: mouse and keyboard (the \"fly\" lines); classic: the console's buttons on keys (the \"key\" lines)\ncontrols = {}\nmouse_speed = {}\n\n# Several keys or pad buttons for one thing are separated by spaces.\n",
            yes(self.full_screen), self.window[0], self.window[1], yes(self.sharp), yes(self.wide), yes(self.smooth_edges), yes(self.smooth_pictures), yes(self.wait_for_screen), self.volume, yes(self.pause_behind), if self.modern { "modern" } else { "classic" }, self.mouse_speed);
        for (kind, lists) in [("fly", &self.acts), ("fly_pad", &self.pad_acts)] { for (a, l) in ACTIONS.iter().zip(lists) { t += &format!("{kind}.{} = {}\n", a.0, l.join(" ")); } }
        t += "\n# Each button of the console's controller. The pad's are also used in menus.\n";
        for (kind, lists) in [("key", &self.keys), ("pad", &self.pads)] { for (b, l) in BUTTONS.iter().zip(lists) { t += &format!("{kind}.{} = {}\n", b.1, l.join(" ")); } }
        t
    }
    fn file(root: &Path) -> PathBuf { root.join("settings.txt") }
    pub fn load(root: &Path) -> Settings { std::fs::read_to_string(Self::file(root)).map(|t| Self::parse(&t)).unwrap_or_default() }
    pub fn save(&self, root: &Path) { if let Err(e) = std::fs::write(Self::file(root), self.text()) { eprintln!("settings not saved: {e}"); } }
    /// Console buttons for the keys or pad buttons that are down.
    pub fn buttons(lists: &[Vec<String>; 14], down: impl Fn(&str) -> bool) -> u16 { BUTTONS.iter().zip(lists).filter(|(_, l)| l.iter().any(|k| down(k))).fold(0, |v, (b, _)| v | b.0) }
    /// Give a key to a button alone; whatever had it loses it.
    pub fn bind(lists: &mut [Vec<String>], button: usize, key: &str) { for l in lists.iter_mut() { l.retain(|k| k != key); } lists[button] = vec![key.into()]; }
}
/// Pad buttons as they are marked on most pads for the PC.
pub fn pad_name(n: &str) -> String {
    match n {
        "South" => "A", "East" => "B", "West" => "X", "North" => "Y", "LeftTrigger" => "LB", "RightTrigger" => "RB", "LeftTrigger2" => "LT", "RightTrigger2" => "RT", "Select" => "View", "Start" => "Menu",
        "LeftThumb" => "Left Stick", "RightThumb" => "Right Stick", "LeftUp" => "Stick Up", "LeftDown" => "Stick Down", "LeftLeft" => "Stick Left", "LeftRight" => "Stick Right",
        _ => return if let Some(way) = n.strip_prefix("DPad") { format!("Pad {way}") } else { spoken(n) },
    }.into()
}
/// `KeyW` as `W`, `ArrowUp` as `Arrow Up`.
pub fn spoken(n: &str) -> String {
    let n = n.strip_prefix("Key").or(n.strip_prefix("Digit")).unwrap_or(n);
    let mut out = String::new();
    for c in n.chars() { if c.is_ascii_uppercase() && out.chars().last().is_some_and(|p| p.is_ascii_lowercase()) { out.push(' '); } out.push(c); }
    out
}
/// Short enough for the game's own screens.
pub fn short(n: &str) -> String {
    match n {
        "ControlLeft" | "ControlRight" => "Ctrl", "ShiftLeft" | "ShiftRight" => "Shift", "AltLeft" | "AltRight" => "Alt", "Backspace" => "Bksp", "Escape" => "Esc", "Delete" => "Del", "Insert" => "Ins",
        "MouseLeft" => "L Mouse", "MouseRight" => "R Mouse", "MouseMiddle" => "M Mouse", "WheelUp" => "Wheel Up", "WheelDown" => "Wheel Dn",
        "PageUp" => "PgUp", "PageDown" => "PgDn", "Comma" => ",", "Period" => ".", "Slash" => "/", "Backslash" => "\\", "Semicolon" => ";", "Quote" => "'", "Minus" => "-", "Equal" => "=",
        _ => { let n = n.strip_prefix("Arrow").unwrap_or(n); return if let Some(k) = n.strip_prefix("Numpad") { format!("Num{}", k.chars().take(3).collect::<String>()) } else { spoken(n) }; }
    }.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn written_settings_read_back() {
        let mut s = Settings { full_screen: false, window: [800, 600], volume: 35, wide: false, ..Default::default() };
        Settings::bind(&mut s.keys, 6, "KeyW");
        assert_eq!(s.keys[6], ["KeyW"]);
        assert_eq!(s.keys[0], ["ArrowUp"]);
        s.modern = false;
        s.mouse_speed = 150;
        Settings::bind(&mut s.acts, 11, "MouseRight");
        assert!(!s.acts[7].contains(&"MouseRight".to_string()));
        assert_eq!(Settings::parse(&s.text()), s);
        assert_eq!(Settings::parse("volume = loud\nwindow = 5\nkey.nothing = A\nrubbish"), Settings::default());
    }
}
