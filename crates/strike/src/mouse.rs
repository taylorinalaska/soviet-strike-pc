//! The mouse in the front end, and passwords typed on the keyboard. The host gives what the mouse did (`Host::pointer`); here it finds
//! its place on the page and becomes one of the events that the menus know. (For the map of a mission see `pause::point`.)
use crate::{draw::width, host::Host, menu::{self, *}, pages, pilot::Pointer, saves, strings};

/// Kinds of pages.
const ENTER_PASSWORD: u32 = 1;
const SAVE: u32 = 2;
const LOAD: u32 = 3;
const WEAPONS: u32 = 4;
const CONTROLS: u32 = 5;
const VOLUME: u32 = 6;
const ROW: u32 = 0x800a_4ae4;
const VOLUME_ROW: u32 = 0x800a_4c64;

fn kind(w: &mut impl Host) -> (u32, u32) { let p = page(w); (p, if p == 0 { !0 } else { w.r32(p) }) }
/// Is a password being written, or the name of a saved game?
pub fn writing(w: &mut impl Host) -> bool {
    let (p, k) = kind(w);
    w.i32(STATE) == ON_PAGE && match k { ENTER_PASSWORD => editing(w, p) == 1, SAVE => saves::naming(w), _ => false }
}
/// The menu whose name is there.
fn name_at(w: &mut impl Host, x: i32, y: i32) -> Option<u32> {
    if !(24..43).contains(&y) { return None; }
    (0..3).find(|k| { let (left, n) = (w.i32(LEFTS + k * 4), w.r32(NAMES + k * 4)); let s = strings::by_number(w, n); let wide = width(w, s); (left - 8..left + wide + 8).contains(&x) })
}
fn row_at(w: &mut impl Host, x: i32, y: i32) -> Option<u32> {
    let m = menu::menu(w);
    let (n, k) = (w.i32(m), w.r32(MENU));
    let left = w.i32(LEFTS + k * 4);
    let row = (y - 42).div_euclid(12);
    ((left - 8..left + 110).contains(&x) && (0..n).contains(&row)).then_some(row as u32)
}
/// Rows of a page that can be changed, and the row's choice at the mouse.
fn part_at(w: &mut impl Host, kind: u32, x: i32, y: i32) -> Option<u32> {
    if !(0x28..0x10e).contains(&x) { return None; }
    match kind { WEAPONS => (0..2).find(|k| (0x3f + k * 12..0x4b + k * 12).contains(&y)), VOLUME => (0..2).find(|k| (0x60 + k * 27..0x78 + k * 27).contains(&y)), _ => { let _ = w; None } }.map(|k| k as u32)
}
fn start_editing(w: &mut impl Host, page: u32, kind: u32, row: u32) {
    if editing(w, page) != 1 {
        let e = w.push(8);
        w.w32(e, YES);
        let f = w.r32(page + 8);
        w.call(f, &[e]);
        w.pop(8);
    }
    w.w32(if kind == WEAPONS { ROW } else { VOLUME_ROW }, row);
}
/// The event that something done with the mouse stands for, 0 for none.
pub fn event(w: &mut impl Host, what: Pointer) -> u32 {
    let state = w.i32(STATE);
    let (p, kind) = kind(w);
    let changing = matches!(kind, WEAPONS | CONTROLS | VOLUME);
    match what {
        Pointer::Back => {
            // Leaving a page keeps what was chosen there.
            if state == ON_PAGE && changing { w.w32(p + 20, 0); }
            BACK
        }
        Pointer::Wheel(n) => {
            // These lists move by the events that repeat while a button is held.
            if state == ON_PAGE && matches!(kind, SAVE | LOAD) { return if n > 0 { LAST_LETTER } else { NEXT_LETTER }; }
            let along = state == PICK_MENU || state == ON_PAGE && changing;
            match (along, n > 0) { (true, true) => RIGHT, (true, false) => LEFT, (false, true) => DOWN, (false, false) => UP }
        }
        Pointer::Move(x, y) | Pointer::Click(x, y) => {
            let click = matches!(what, Pointer::Click(..));
            match state {
                PICK_MENU | PICK_CHOICE => {
                    if let Some(k) = name_at(w, x, y) {
                        let new = k != w.r32(MENU);
                        if state == PICK_MENU || click {
                            if new { blip(w, 1); pick(w, k, KEEP); }
                            if click && state == PICK_CHOICE { return if new { let m = menu::menu(w); if w.i32(m) < 2 { set_state(w, PICK_MENU as u32); YES } else { 0 } } else { BACK }; }
                            return if click { YES } else { 0 };
                        }
                        return 0;
                    }
                    if state == PICK_CHOICE {
                        let Some(k) = row_at(w, x, y) else { return if click { BACK } else { 0 } };
                        let m = menu::menu(w);
                        if w.r32(m + 4) != k { blip(w, 1); pick(w, KEEP, k); }
                        return if click { YES } else { 0 };
                    }
                    // The line of help says that the mission can begin.
                    if click && y >= 196 { START } else { 0 }
                }
                ON_PAGE => {
                    if matches!(kind, SAVE | LOAD) { return match saves::point(w, y, kind == LOAD) { Some(false) => 0, _ => if click { YES } else { 0 } }; }
                    if !click {
                        if editing(w, p) == 1 { if let Some(k) = part_at(w, kind, x, y) { w.w32(if kind == WEAPONS { ROW } else { VOLUME_ROW }, k); } }
                        return 0;
                    }
                    if let Some(k) = name_at(w, x, y) {
                        w.w32(p + 20, 0);
                        set_state(w, PICK_MENU as u32);
                        pick(w, k, KEEP);
                        return YES;
                    }
                    if y >= 196 && (kind == 0 || changing) { w.w32(p + 20, 0); return START; }
                    match kind {
                        WEAPONS => match part_at(w, kind, x, y) { Some(k) => { start_editing(w, p, kind, k); RIGHT } None => 0 },
                        VOLUME => {
                            let Some(k) = part_at(w, kind, x, y) else { return 0 };
                            start_editing(w, p, kind, k);
                            pages::set_level(w, k, (x - 0xaf + 4).div_euclid(8) + (x >= 0xaf) as i32);
                            0
                        }
                        CONTROLS => 0,
                        _ => YES,
                    }
                }
                _ => YES,
            }
        }
    }
}
/// A letter (or 8 for the backspace key) for the password or the name: written where the mark is, which moves on.
pub fn letter(w: &mut impl Host, c: u8) -> u32 {
    // The letters by number are A to Z and the full stop, which stands for nothing.
    let n = match c { b'A'..=b'Z' => (c - b'A') as u32, 8 => 26, _ => return 0 };
    if !writing(w) { return 0; }
    let (_, k) = kind(w);
    if k == ENTER_PASSWORD { pages::type_letter(w, n); } else { saves::type_letter(w, n); }
    if n == 26 { LEFT } else { RIGHT }
}
