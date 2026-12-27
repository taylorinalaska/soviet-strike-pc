//! Archives (.IDF): a chunk "IDLT" with a table of places and sizes, and a chunk "IDat" with the data.
//! The data is kept in sound memory (it was free room on the console) or in main memory.
//! An open archive: +0 place of the data, +4 function that stores it, +8 function that reads from it, +12 count, +16 table.
use crate::host::Host;

const GET: u32 = 0x8001_f210;
const FREE: u32 = 0x8001_f334;
/// Function that gives loaded files back.
const GIVE_BACK: u32 = 0x8007_df2c;
const COPY: u32 = 0x8007_1738;
const TO_SOUND: u32 = 0x8004_2324;
const FROM_SOUND: u32 = 0x8004_2414;
const TO_SHARED: u32 = 0x8004_2570;
const TO_SINGLE: u32 = 0x8004_250c;
const FROM_MEMORY: u32 = 0x8004_2618;
/// Sound memory set aside, its size, and where the next archive goes.
pub const SOUND_ROOM: u32 = 0x8007_e014;
const SOUND_SIZE: u32 = 0x19000;
const SOUND_NEXT: u32 = 0x8007_e3d4;
/// Where data read back from sound memory goes.
pub const READ_BUFFER: u32 = 0x8007_e024;
/// Sound library: transfer place and mode (get, set), write, read, wait.
const PLACE: u32 = 0x8006_e0ec;
const SET_PLACE: u32 = 0x8006_e0b0;
const MODE: u32 = 0x8006_e138;
const SET_MODE: u32 = 0x8006_e104;
const WRITE: u32 = 0x8006_e050;
const READ: u32 = 0x8006_dff0;
const WAIT: u32 = 0x8006_e17c;

/// Room taken: the size, plus the odd bytes once more.
fn room(n: u32) -> u32 { n.wrapping_add((n as i32 % 8) as u32) }
/// Keep data in sound memory. (0x80042324)
pub fn to_sound(w: &mut impl Host, data: u32, n: u32) -> u32 {
    if w.r32(0x8007_e10c) == 0 { w.w32(0x8007_e10c, 1); let a = w.r32(SOUND_ROOM); w.w32(SOUND_NEXT, a); }
    w.add(0x8007_e108, n as i32);
    let was = w.call(PLACE, &[]);
    let next = w.r32(SOUND_NEXT);
    let at = w.call(SET_PLACE, &[next]);
    let mode = w.call(MODE, &[]);
    w.call(SET_MODE, &[0]);
    w.w32(0x8007_e3d8, data);
    w.call(WRITE, &[data, n]);
    w.call(WAIT, &[1]);
    w.w32(0x8007_e3d8, 0);
    w.call(SET_MODE, &[mode]);
    w.call(SET_PLACE, &[was]);
    w.w32(SOUND_NEXT, at.wrapping_add(room(n)));
    at
}
/// Read data back from sound memory into the read buffer. (0x80042414)
pub fn from_sound(w: &mut impl Host, at: u32, n: u32, out: u32) -> u32 {
    w.w32(out, 0);
    let was = w.call(PLACE, &[]);
    let odd = at & 7;
    let (at, mut n) = (at - odd, n.wrapping_add(odd));
    w.call(SET_PLACE, &[at]);
    let mode = w.call(MODE, &[]);
    let (start, end) = (w.r32(SOUND_ROOM), at.wrapping_add(n));
    if start.wrapping_add(SOUND_SIZE) < end { n = n.wrapping_sub(start.wrapping_sub(end.wrapping_sub(SOUND_SIZE))); }
    let to = w.r32(READ_BUFFER);
    let got = w.call(READ, &[to, n]);
    w.w32(out, got);
    w.call(WAIT, &[1]);
    let to = w.r32(READ_BUFFER);
    w.call(SET_MODE, &[mode]);
    w.call(SET_PLACE, &[was]);
    to.wrapping_add(odd)
}
/// Keep data in main memory, in a block of its own. (0x8004250c)
pub fn to_single(w: &mut impl Host, data: u32, n: u32) -> u32 {
    if w.r32(0x8007_e124) == 0 { let p = w.call(GET, &[n, 1]); w.w32(0x8007_e120, p); w.w32(0x8007_e124, 1); }
    let to = w.r32(0x8007_e120);
    w.call(COPY, &[to, data, n]);
    w.r32(0x8007_e120)
}
/// Keep data in main memory, in a block shared by several archives. (0x80042570)
pub fn to_shared(w: &mut impl Host, data: u32, n: u32) -> u32 {
    if w.r32(0x8007_e11c) == 0 { let p = w.call(GET, &[0x2_5800, 1]); w.w32(0x8007_e118, p); w.w32(0x8007_e110, p); w.w32(0x8007_e11c, 1); }
    let to = w.r32(0x8007_e110);
    w.add(0x8007_e114, n as i32);
    w.call(COPY, &[to, data, n]);
    w.add(0x8007_e110, room(n) as i32);
    to
}
/// (0x80042618)
pub fn from_memory(w: &mut impl Host, at: u32, n: u32, out: u32) -> u32 { w.w32(out, n); at }
/// Open an archive. Kind 1: shared memory, 2: sound memory, 3: a block of its own. (0x80042624)
pub fn open(w: &mut impl Host, name: u32, kind: u32) -> u32 {
    let l = w.push(8);
    w.w32(l, 0); w.w32(l + 4, 0);
    let a = w.call(GET, &[0x14, 1]);
    for k in [12, 0, 16] { w.w32(a + k, 0); }
    let how = match kind { 1 => Some((TO_SHARED, FROM_MEMORY, 4)), 2 => Some((TO_SOUND, FROM_SOUND, 3)), 3 => Some((TO_SINGLE, FROM_MEMORY, 4)), _ => None };
    if let Some((store, read, place)) = how {
        w.w32(a + 4, store);
        w.w32(a + 8, read);
        let device = w.r32(0x8007_df38);
        w.call(0x8001_ece0, &[name, device, l, l + 4, place]);
    }
    let mut p = w.r32(l);
    let n = w.r32(l + 4);
    let end = p.wrapping_add(n);
    while p < end {
        match w.r32(p) {
            0x4944_4c54 => {
                let n = w.r32(p + 8);
                w.w32(a + 12, n);
                let t = w.call(GET, &[n << 3, 0]);
                w.w32(a + 16, t);
                w.call(COPY, &[t, p + 12, n << 3]);
            }
            0x4944_6174 => {
                let (n, store) = (w.r32(p + 4).wrapping_sub(8), w.r32(a + 4));
                let at = w.call(store, &[p + 8, n]);
                w.w32(a, at);
            }
            _ => {}
        }
        let n = w.r32(p + 4);
        p = p.wrapping_add(n);
    }
    let (f, p) = (w.r32(GIVE_BACK), w.r32(l));
    w.call(f, &[p]);
    w.pop(8);
    a
}
/// (0x800427f0)
pub fn close(w: &mut impl Host, a: u32) {
    let t = w.r32(a + 16);
    w.call(FREE, &[t]);
    // The original looks at the record again after giving it back.
    w.call(FREE, &[a]);
    if w.r32(a + 4) == TO_SHARED { let p = w.r32(0x8007_e118); if p != 0 { w.call(FREE, &[p]); w.w32(0x8007_e118, 0); } }
    if w.r32(a + 4) == TO_SINGLE { let p = w.r32(0x8007_e120); if p != 0 { w.call(FREE, &[p]); w.w32(0x8007_e120, 0); w.w32(0x8007_e124, 0); } }
}
/// Entry `k` of an archive, with at most `most` bytes read if that is given.
pub fn entry(w: &mut impl Host, a: u32, k: i32, most: Option<u32>) -> u32 {
    let e = w.r32(a + 16).wrapping_add((k * 8) as u32);
    let (start, from, f) = (w.r32(a), w.r32(e), w.r32(a + 8));
    let at = start.wrapping_add(from);
    let n = match most { Some(n) => n, None => w.r32(e + 4) };
    let out = w.push(8);
    w.w32(out, 0);
    let r = w.call(f, &[at, n, out]);
    w.pop(8);
    w.w32(0x8007_e028, 0);
    r
}
