//! Files. The original read them from the disc in the background; here a read is done when the call returns.
//!
//! An open file is one of 50 records of 24 bytes: state (0 free, 1 ready, +0x100 at its end), place on the disc
//! in bytes, size, position (counted from the start of the disc) and kind (1, or 0x11 to be told when it is read).
use crate::host::Host;

const OPEN: u32 = 0x8008_82b0;
const COUNT: u32 = 50;
const END: u32 = 0x100;
/// List of places to look in: per set, kinds of place, their paths (+0x20) and how many (+0x40); number of sets at +0x20.
const PLACES: u32 = 0x8007_df40;
/// Functions that give and take back memory for whole files.
const TAKE: u32 = 0x8007_df30;
// Results below zero.
const NOT_READY: i32 = -2;
const NOT_FOUND: i32 = -5;
const BAD_KIND: i32 = -6;
const BAD_SET: i32 = -8;
const BAD_FILE: i32 = -9;
const TOO_MANY: i32 = -10;
const AT_END: i32 = -14;
const BUSY: i32 = -15;
const BAD_CALL: i32 = -17;
const NO_MEMORY: i32 = -22;

fn text(w: &mut impl Host, mut p: u32) -> String { let mut s = String::new(); if p != 0 { while w.r8(p) != 0 { s.push(w.r8(p) as char); p += 1; } } s }
fn is_open(w: &mut impl Host, f: u32) -> bool { f < COUNT && w.r32(OPEN + f * 24) != 0 }

/// Make files usable: functions that give and take back memory, and the places to look in. (0x8001d674)
pub fn start(w: &mut impl Host, take: u32, give: u32, places: u32) -> i32 {
    if (take == 0) != (give == 0) { return BAD_CALL; }
    let (take, give) = if take == 0 { (0x8001_d23c, 0x8001_d270) } else { (take, give) };
    w.w32(TAKE, take);
    w.w32(TAKE - 4, give);
    for f in 0..COUNT { w.w32(OPEN + f * 24, 0); }
    // Of the four kinds of place only the first is there.
    for k in 0..4 { w.w32(0x8009_10a0 + k * 4, (k != 0) as u32); }
    w.w32(0x8007_df34, 1);
    w.w32(PLACES, if places == 0 { 0x8007_4e3c } else { places });
    0
}
/// (0x8001d7d4)
pub fn stop(w: &mut impl Host) -> i32 {
    if w.r32(0x8007_df34) != 1 { return -1; }
    w.w32(TAKE, 0x8001_d23c);
    w.w32(TAKE - 4, 0x8001_d270);
    w.w32(0x8007_df34, 0);
    0
}
/// Where an open file is on the disc, and its size.
pub fn place(w: &mut impl Host, f: u32) -> (u32, u32) { let r = OPEN + f * 24; (w.r32(r + 4), w.r32(r + 8)) }
/// One path from a folder and a name, written the way the disc has it: capitals, no version number, "\" between.
pub fn join(folder: &str, name: &str) -> String {
    let apart = |c: Option<char>| c.is_some_and(|c| !"\\/:;.".contains(c));
    let mut s = folder.to_string();
    if apart(folder.chars().last()) && apart(name.chars().next()) { s.push('\\'); }
    s += name;
    s = s.to_uppercase().replace('/', "\\");
    s.retain(|c| matches!(c, '!' | '*' | '-'..='<' | '?' | 'A'..='Z' | '\\' | '_'));
    if let Some(k) = s.rfind(':') { s = s[k + 1..].to_string(); }
    if let Some(k) = s.find(';') { s.truncate(k); }
    s.trim_start_matches('\\').trim_end_matches('.').to_string()
}
/// Find a file in the disc's directory (ISO 9660): its place in bytes and its size. `sector` gives 2048 bytes.
pub fn find_on_disc(sector: &mut dyn FnMut(u32) -> [u8; 2048], path: &str) -> Option<(u32, u32)> {
    let word = |b: &[u8], k: usize| u32::from_le_bytes(b[k..k + 4].try_into().unwrap());
    let root = sector(16);
    let (mut at, mut size) = (word(&root, 156 + 2), word(&root, 156 + 10));
    let mut parts = path.split('\\').peekable();
    while let Some(part) = parts.next() {
        let folder = parts.peek().is_some();
        let mut found = None;
        'search: for s in 0..size.div_ceil(2048) {
            let b = sector(at + s);
            let mut k = 0;
            while k < 2048 && b[k] != 0 {
                let n = b[k + 32] as usize;
                let name = String::from_utf8_lossy(&b[k + 33..k + 33 + n]);
                let name = name.split(';').next().unwrap().trim_end_matches('.');
                if (b[k + 25] & 2 != 0) == folder && name.eq_ignore_ascii_case(part) { found = Some((word(&b, k + 2), word(&b, k + 10))); break 'search; }
                k += b[k] as usize;
            }
        }
        (at, size) = found?;
    }
    Some((at * 2048, size))
}

/// Open a file from one place. (0x8001d964)
pub fn open_in(w: &mut impl Host, name: u32, kind: i32, folder: u32) -> i32 {
    if w.r32(0x8007_df34) != 1 { return NOT_READY; }
    let mut f = 0;
    while w.r32(OPEN + f * 24) != 0 { f += 1; if f == COUNT { return TOO_MANY; } }
    let mut kind = kind.unsigned_abs();
    if matches!(kind & 15, 2..=4) { kind = 1; }
    if kind != 1 && kind != 0x11 { return BAD_KIND; }
    let path = join(&text(w, folder), &text(w, name));
    let Some((at, size)) = w.find_file(&path) else { return NOT_FOUND };
    for (k, v) in [1, at, size, at, kind].into_iter().enumerate() { w.w32(OPEN + f * 24 + k as u32 * 4, v); }
    f as i32
}
/// Open a file from the first place of a set that has it. (0x8001db4c)
pub fn open(w: &mut impl Host, name: u32, set: i32) -> i32 {
    if w.r32(0x8007_df34) != 1 { return NOT_READY; }
    let sets = w.r32(PLACES);
    if set < 0 || set >= w.i32(sets + 0x20) { return BAD_SET; }
    let p = w.r32(sets + set as u32 * 4);
    let mut r = NOT_FOUND;
    for k in 0..w.i32(p + 0x40).max(0) as u32 {
        let (kind, folder) = (w.i32(p + k * 4), w.r32(p + 0x20 + k * 4));
        let f = open_in(w, name, kind, folder);
        if f >= 0 { return f; }
        if !matches!(f, NOT_FOUND | BAD_KIND) { r = f; }
    }
    r
}
/// Go to a place counted from the start (0), here (1) or the end (2); 3 only asks where it is. (0x8001dd78)
pub fn seek(w: &mut impl Host, f: u32, by: i32, how: u32) -> i32 {
    if !is_open(w, f) { return BAD_FILE; }
    let r = OPEN + f * 24;
    let (start, size, now) = (w.i32(r + 4), w.i32(r + 8), w.i32(r + 12));
    let to = match how & 7 { 0 => by, 1 => now - start + by, 2 => size + by, 3 => return now - start, _ => -start }.clamp(0, size);
    w.set(r + 12, start + to);
    w.w32(r, if to >= size { 1 | END } else { 1 });
    to
}
/// Read the next bytes, and tell the function given how many came. (0x8001e070)
pub fn read(w: &mut impl Host, f: u32, to: u32, n: i32, tell: u32) -> i32 {
    if !is_open(w, f) { return BAD_FILE; }
    let r = OPEN + f * 24;
    let (state, start, size, now) = (w.r32(r), w.i32(r + 4), w.i32(r + 8), w.i32(r + 12));
    if state & END != 0 { return AT_END; }
    if now - start >= size { w.w32(r, 1 | END); return AT_END; }
    let n = n.min(size - (now - start)).max(0);
    w.read_file(now as u32, to, n as u32);
    w.set(r + 12, now + n);
    w.w32(r, 1);
    if tell != 0 { w.call(tell, &[n as u32, 0]); }
    n
}
/// The same without telling anyone; the original waited for it here. (0x8001e404)
pub fn read_now(w: &mut impl Host, f: u32, to: u32, n: i32) -> i32 { read(w, f, to, n, 0) }
/// (0x8001d828)
pub fn close(w: &mut impl Host, f: u32) -> i32 {
    if !is_open(w, f) { return BAD_FILE & 0xff; }
    let r = OPEN + f * 24;
    let state = w.u8(r) as i32;
    if matches!(state, 2 | 3) { return BUSY; }
    w.w32(r, 0);
    state
}
/// Read a whole file and close it. (0x8001eb18)
pub fn read_all(w: &mut impl Host, f: u32, to: u32, got: u32) -> i32 {
    if to == 0 { return BAD_CALL; }
    if !is_open(w, f) { return BAD_FILE; }
    let size = w.i32(OPEN + f * 24 + 8);
    let n = read(w, f, to, size, 0);
    close(w, f);
    if got != 0 { w.set(got, n); }
    n
}
/// Open by set, or by kind of place if below zero; the file and its size.
fn open_either(w: &mut impl Host, name: u32, set: i32) -> Option<(u32, u32)> {
    let f = if set < 0 { open_in(w, name, -set, 0x8007_df3c) } else { open(w, name, set) } as u32;
    if is_open(w, f) { Some((f, w.r32(OPEN + f * 24 + 8))) } else { None }
}
/// Load a file to a given place. (0x8001ec00)
pub fn load(w: &mut impl Host, name: u32, set: i32, to: u32, got: u32) -> i32 {
    if to == 0 { return BAD_CALL; }
    match open_either(w, name, set) { None => NOT_FOUND, Some((_, 0)) => -1, Some((f, _)) => read_all(w, f, to, got) }
}
/// Load a file into memory of its own, whose address goes to `at`. (0x8001ece0)
pub fn load_new(w: &mut impl Host, name: u32, set: i32, at: u32, got: u32, place: u32) -> i32 {
    match open_either(w, name, set) {
        None => NOT_FOUND,
        Some((_, 0)) => -1,
        Some((f, size)) => {
            let take = w.r32(TAKE);
            let p = w.call(take, &[size, place]);
            w.w32(at, p);
            if p == 0 { NO_MEMORY } else { read_all(w, f, p, got) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::join;
    #[test]
    fn paths() {
        assert_eq!(join("\\Data\\", "crim/map.res;1"), "DATA\\CRIM\\MAP.RES");
        assert_eq!(join("data", "x."), "DATA\\X");
        assert_eq!(join("", "\\FEND.OVL"), "FEND.OVL");
    }
}
