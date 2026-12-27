//! Interactive music: songs made of sections that follow one another on request. A section is
//! played by one or more players, each reading either chance-driven steps (see `song`) or
//! ordinary note tracks. Song data is in big-endian chunks (four-letter tag, size, content).
//!
//! Engine: songs (count +8, list +0xc), players (count +0x8c, list +0x90), queue of sections to
//! start (+0x94), start-now flag (+0x120), playing sections (count +0x124, list +0x128).
//! Song: id, data (+4), state (+0xc), sections (count +0x10, records +0x14), note output
//! (+0x18, argument +0x1c), volume (+0x20), pan (+0x21).
//! Player: see the constants below; its functions come from a table of (adjustment, address) pairs.
use crate::{host::Host, song};

/// So far ahead that it never comes.
const NEVER: u32 = 0x8a6_d800;
const QUEUE: u32 = 0x94;
const START_NOW: u32 = 0x120;
const PLAYING: u32 = 0x124;
// Sections.
const SECTION: u32 = 0x1dc;
const STATE: u32 = 0xc;
const DUE: u32 = 0x10;
const LEAVE_AT: u32 = 0x14;
const LOOPS: u32 = 0x18;
const LENGTH: u32 = 0x1c;
const NOW: u32 = 0x28;
const TEMPO: u32 = 0x2c;
const PART_TICK: u32 = 0x30;
const NOTES: u32 = 0x34;
const NOTES_DUE: u32 = 0x1b8;
const FOLLOWER: u32 = 0x1bc;
const HOW: u32 = 0x1c0;
const PARTS: u32 = 0x1c4;
const PLAYERS: u32 = 0x1cc;
const AT_END: u32 = 0x1d4;
// Section states.
const OVER: u32 = 1;
const QUEUED: u32 = 2;
const RUNNING: u32 = 3;
const LEAVING: u32 = 4;
const LEAVING_NOW: u32 = 5;
// Song states.
const PAUSING: u32 = 6;
const PAUSED: u32 = 7;
// Player functions.
const START: u32 = 0x1c;
const SEEK: u32 = 0x24;
const STOP: u32 = 0x2c;
const PLAY: u32 = 0x34;

const PLAYER: &[u8; 4] = b"CCom";
const STEPS: &[u8; 4] = b"GPCD";
const TRACKS: &[u8; 4] = b"MPCD";

fn be32(w: &mut impl Host, p: u32) -> u32 { (0..4).fold(0, |v, k| v << 8 | w.u8(p + k)) }
fn be16(w: &mut impl Host, p: u32) -> u32 { w.u8(p) << 8 | w.u8(p + 1) }
fn function(w: &mut impl Host, player: u32, which: u32, args: &[u32]) -> u32 {
    let t = w.r32(player);
    let by = w.i16(t + which - 4) as u32;
    let f = w.r32(t + which);
    let mut all = vec![player.wrapping_add(by)];
    all.extend(args);
    w.call(f, &all)
}
fn list(w: &mut impl Host, count: u32, items: u32) -> Vec<u32> { let n = w.r32(count); let p = w.r32(items); (0..n).map(|k| p + k * 4).collect() }

/// (0x80058a64)
pub fn random(w: &mut impl Host, n: i32) -> i32 { let r = w.call(0x8007_1758, &[]); (r as i32 & 0x7fff).wrapping_mul(n) >> 15 }
/// From `a` to `b`, both included. (0x80058a9c)
pub fn between(w: &mut impl Host, a: i32, b: i32) -> i32 { a + random(w, b - (a - 1)) }

/// The nth chunk with a tag (any, if 0) inside a chunk; its size goes to `size`. (0x80058620)
pub fn chunk(w: &mut impl Host, p: u32, tag: u32, nth: u32, size: u32) -> u32 {
    if size != 0 { w.w32(size, 0); }
    let end = be32(w, p + 4).wrapping_add(p + 8);
    let (mut q, mut n) = (p + 12, 0);
    while q < end {
        let long = be32(w, q + 4);
        if tag == 0 || be32(w, q) == tag {
            if n == nth { if size != 0 { w.w32(size, long + 8); } return q; }
            n += 1;
        }
        q = q.wrapping_add(long + 8 + (long & 1));
    }
    0
}
/// (0x800588b4)
pub fn after_chunk(w: &mut impl Host, p: u32) -> u32 { let q = be32(w, p + 4).wrapping_add(p + 8); q.wrapping_add(q & 1) }
/// Kind of player a part needs. (0x800584a0)
pub fn part_kind(w: &mut impl Host, part: u32) -> u32 { let p = chunk(w, part, u32::from_be_bytes(*PLAYER), 0, 0); be32(w, p + 8) }
/// (0x80058418)
pub fn free_player(w: &mut impl Host, e: u32, kind: u32) -> u32 {
    for p in list(w, e + 0x8c, e + 0x90) { let p = w.r32(p); if w.r32(p + 8) == 0 && w.r32(p + 4) == kind { return p; } }
    0
}
/// (0x800583b4)
pub fn find(w: &mut impl Host, e: u32, id: u32, which: u32) -> u32 {
    for k in 0..w.r32(e + 8) {
        let s = w.r32(e + 12 + k * 4);
        if w.r32(s) == id { if which != 0 { w.w32(which, k); } return s; }
    }
    0
}
/// (0x80058354)
pub fn section(w: &mut impl Host, e: u32, id: u32, k: u32) -> u32 { let s = find(w, e, id, 0); if s == 0 { 0 } else { w.r32(s + 0x14).wrapping_add(k.wrapping_mul(SECTION)) } }
/// State of a section. The original can also hand out other details, which nothing asks for. (0x80057320)
pub fn state(w: &mut impl Host, e: u32, id: u32, k: u32) -> u32 { let s = section(w, e, id, k); if s == 0 { 0 } else { w.r32(s + STATE) } }

/// (0x80058d50)
pub fn queue_full(w: &mut impl Host, q: u32) -> bool { let m = w.r32(q + 0x80); w.r32(q + 0x84) == w.r32(q + 0x88).wrapping_sub(1) & m }
/// (0x80058c84)
pub fn queue_add(w: &mut impl Host, q: u32, v: u32) -> u32 {
    if queue_full(w, q) { return !0; }
    let (at, m) = (w.r32(q + 0x84), w.r32(q + 0x80));
    w.w32(q + at * 4, v);
    w.w32(q + 0x84, at.wrapping_add(1) & m);
    0
}
/// (0x80058d00)
pub fn queue_take(w: &mut impl Host, q: u32, out: u32) -> u32 {
    let at = w.r32(q + 0x88);
    if w.r32(q + 0x84) == at { w.w32(out, 0); return !0; }
    let (v, m) = (w.r32(q + at * 4), w.r32(q + 0x80));
    w.w32(out, v);
    w.w32(q + 0x88, at.wrapping_add(1) & m);
    0
}

/// Queue a section that is not playing; `f(arg)` is called when it ends. (0x800570d4)
pub fn start(w: &mut impl Host, e: u32, id: u32, k: u32, f: u32, arg: u32) {
    let s = section(w, e, id, k);
    if s == 0 || w.r32(s + STATE) != OVER { return; }
    prepare(w, e, s, 1);
    queue_add(w, e + QUEUE, s);
    w.w32(s + NOW, 0);
    w.w32(s + AT_END, f);
    w.w32(s + AT_END + 4, arg);
}
/// (0x8005715c)
pub fn start_now(w: &mut impl Host, e: u32) { w.w32(e + START_NOW, 1); }
/// Choose what follows a section, and how: from its start (1, 3) or from the same place (2, 4);
/// 3 and 4 wait for an exit point when asked to leave. (0x80057444)
pub fn follow(w: &mut impl Host, e: u32, id: u32, k: u32, next: u32, how: u32) {
    let s = section(w, e, id, k);
    if s == 0 { return; }
    let n = section(w, e, id, next);
    if n != 0 { w.w32(s + FOLLOWER, n); w.w32(s + HOW, how); }
}
/// (0x800574c0)
pub fn follow_none(w: &mut impl Host, e: u32, id: u32, k: u32) { let s = section(w, e, id, k); if s != 0 { w.w32(s + FOLLOWER, 0); w.w32(s + HOW, 0); } }
/// Leave a section, at once or at its next exit point. (0x80057168)
pub fn leave(w: &mut impl Host, e: u32, id: u32, k: u32) {
    let s = section(w, e, id, k);
    if s == 0 || w.r32(s + STATE) == OVER { return; }
    if w.r32(s + HOW).wrapping_sub(3) >= 2 { w.w32(s + STATE, LEAVING_NOW); return; }
    let data = w.r32(s + 8);
    let now = w.r32(s + NOW);
    let exit = (0..be16(w, data + 0x1c)).map(|k| be32(w, data + 0x1e + k * 4)).find(|&t| now < t);
    w.w32(s + LEAVE_AT, exit.unwrap_or(now.wrapping_add(NEVER)));
    w.w32(s + STATE, LEAVING);
}
/// Volume and pan of a song; negative values change nothing. (0x800574f0)
pub fn mix(w: &mut impl Host, e: u32, id: u32, volume: i32, pan: i32) {
    let s = find(w, e, id, 0);
    if s == 0 { return; }
    if volume >= 0 { w.w8(s + 0x20, volume as u8); }
    if pan >= 0 { w.w8(s + 0x21, pan as u8); }
}
/// (0x80057260)
pub fn pause(w: &mut impl Host, e: u32, id: u32) { let s = find(w, e, id, 0); if s != 0 && w.r32(s + STATE) == RUNNING { w.w32(s + STATE, PAUSING); } }
/// (0x800572a0)
pub fn resume(w: &mut impl Host, e: u32, id: u32) { let s = find(w, e, id, 0); if s != 0 && w.r32(s + STATE).wrapping_sub(PAUSING) < 2 { w.w32(s + STATE, RUNNING); } }
/// (0x80057604)
pub fn leave_all(w: &mut impl Host, e: u32) {
    if e == 0 { return; }
    let mut k = 0;
    while k < w.i32(e + 8) {
        let s = w.r32(e + 12 + k as u32 * 4);
        if w.r32(s + 0x14) != 0 { let mut j = 0; while j < w.i32(s + 0x10) { let id = w.r32(s); follow_none(w, e, id, j as u32); leave(w, e, id, j as u32); j += 1; } }
        k += 1;
    }
}
/// (0x800572e8)
pub fn hush(w: &mut impl Host, e: u32, id: u32, k: u32) { let s = section(w, e, id, k); if s != 0 { end_notes(w, s, 0, 1, 0); } }
/// (0x80057d08)
pub fn hush_paused(w: &mut impl Host, s: u32) {
    if w.r32(s + STATE) != PAUSING { return; }
    let first = w.r32(s + 0x14);
    for k in 0..w.r32(s + 0x10) { end_notes(w, first + k * SECTION, 0, 1, 0); }
    w.w32(s + STATE, PAUSED);
}
/// End the notes of one player, or of all (0): those that are due, or every one if `all`. With
/// `again`, notes are struck again instead. (0x80057d88)
pub fn end_notes(w: &mut impl Host, s: u32, owner: u32, all: u32, again: u32) {
    let now = w.r32(s + NOW);
    w.w32(s + NOTES_DUE, now.wrapping_add(NEVER));
    let r = w.push(0x30);
    let mut k = 0;
    while k < w.i32(s + NOTES) {
        let n = s + 0x38 + k as u32 * 12;
        let (whose, end) = (w.r32(n), w.r32(n + 4));
        let due = if all != 0 || now >= end { owner == 0 || whose == owner } else { whose == owner && again != 0 };
        if due {
            for (at, v) in [(0, w.r8(n + 8) | if again != 0 { 0x90 } else { 0x80 }), (1, w.r8(n + 9)), (2, w.r8(n + 10))] { w.w8(r + 0x10 + at, v); }
            let song = w.r32(s);
            let (f, arg) = (w.r32(song + 0x18), w.r32(song + 0x1c));
            w.call(f, &[r + 0x10, arg]);
            if again == 0 {
                let left = w.add(s + NOTES, -1);
                if left > 0 { crate::list::copy(w, s + 0x38 + left as u32 * 12, n, 3); }
                continue;
            }
        }
        let first = w.r32(n + 4).min(w.r32(s + NOTES_DUE));
        w.w32(s + NOTES_DUE, first);
        k += 1;
    }
    w.pop(0x30);
}
/// Remember a sounding note so that it can be ended. (0x800584f4)
pub fn add_note(w: &mut impl Host, s: u32, note: u32) -> i32 {
    let n = w.i32(s + NOTES);
    if n >= 32 { return -1; }
    w.set(s + NOTES, n + 1);
    crate::list::copy(w, note, s + 0x38 + n as u32 * 12, 3);
    let first = w.r32(note + 4).min(w.r32(s + NOTES_DUE));
    w.w32(s + NOTES_DUE, first);
    0
}

/// Give each part of a section a player. (0x80057fb0)
pub fn prepare(w: &mut impl Host, e: u32, s: u32, fresh: u32) {
    w.w32(s + PLAYERS + 4, 0);
    for part in list(w, s + PARTS, s + PARTS + 4) {
        let part = w.r32(part);
        let kind = part_kind(w, part);
        let p = free_player(w, e, kind);
        if p == 0 { continue; }
        let (n, players) = (w.r32(s + PLAYERS + 4), w.r32(s + PLAYERS));
        w.w32(players + n * 4, p);
        let song = w.r32(s);
        function(w, p, START, &[song, s, part, fresh]);
        w.add(s + PLAYERS + 4, 1);
    }
    w.w32(s + STATE, QUEUED);
}
/// (0x800579ec)
pub fn seek(w: &mut impl Host, s: u32, mut t: u32) {
    let long = w.r32(s + LENGTH);
    let rest = |a: u32| a.checked_rem(long).unwrap_or(a);
    if long <= t { let v = w.r32(s + NOW).wrapping_sub(t); t = rest(t); w.w32(s + NOW, v.wrapping_add(t)); }
    let now = w.r32(s + NOW);
    if long <= now { w.w32(s + NOW, rest(now)); }
    let mut due = NEVER;
    for p in list(w, s + PLAYERS + 4, s + PLAYERS) { let p = w.r32(p); due = due.min(function(w, p, SEEK, &[0, t])); }
    w.w32(s + DUE, due);
    w.w32(s + STATE, RUNNING);
}
/// Advance a section by one tick; returns its time. (0x80057b24)
pub fn advance(w: &mut impl Host, s: u32) -> u32 {
    let part = w.r32(s + PART_TICK).wrapping_add(w.r32(s + TEMPO));
    let now = w.r32(s + NOW).wrapping_add(part >> 16);
    w.w32(s + NOW, now);
    w.w32(s + PART_TICK, part & 0xffff);
    if w.r32(s + NOTES_DUE) <= now { end_notes(w, s, 0, 0, 0); }
    if w.r32(s + STATE) == LEAVING_NOW { w.w32(s + STATE, OVER); }
    let (long, leave) = (w.r32(s + LENGTH), w.r32(s + LEAVE_AT));
    let mut t = now;
    if long <= now { w.w32(s + STATE, OVER); t = long; } else if leave <= now && w.r32(s + STATE) == LEAVING { w.w32(s + STATE, OVER); t = leave; }
    if w.r32(s + STATE) == OVER { t = t.wrapping_sub(1); }
    if w.r32(s + DUE) <= t {
        let mut due = now.wrapping_add(NEVER);
        for p in list(w, s + PLAYERS + 4, s + PLAYERS) { let p = w.r32(p); due = due.min(function(w, p, PLAY, &[t])); }
        w.w32(s + DUE, due);
    }
    if w.r32(s + STATE) == OVER {
        for at in list(w, s + PLAYERS + 4, s + PLAYERS) { let p = w.r32(at); function(w, p, STOP, &[]); w.w32(at, 0); }
        w.w32(s + PLAYERS + 4, 0);
        t = t.wrapping_add(1);
    }
    t
}
/// One tick of everything. (0x800576e8)
pub fn update(w: &mut impl Host, e: u32) {
    for k in 0..w.r32(e + 8) { let s = w.r32(e + 12 + k * 4); if w.r32(s + STATE) == PAUSING { hush_paused(w, s); } }
    if w.r32(e + QUEUE + 0x84) != w.r32(e + QUEUE + 0x88) {
        let r = w.push(0x40);
        while queue_take(w, e + QUEUE, r + 0x10) == 0 {
            let (s, n) = (w.r32(r + 0x10), w.i32(e + PLAYING));
            if s != 0 && w.r32(s + STATE) == QUEUED && n < 32 { w.set(e + PLAYING, n + 1); w.w32(e + PLAYING + 4 + n as u32 * 4, s); }
        }
        w.pop(0x40);
    }
    let now = w.r32(e + START_NOW);
    let (mut k, mut n) = (0, w.r32(e + PLAYING));
    while k < n {
        let at = e + PLAYING + 4 + k * 4;
        let old = w.r32(at);
        if w.r32(old + STATE) == QUEUED && now != 0 { seek(w, old, 0); w.w32(old + LOOPS, 0); }
        let song = w.r32(old);
        k += 1;
        if w.r32(song + STATE) == PAUSED { continue; }
        let t = advance(w, old);
        if w.r32(old + STATE) != OVER { continue; }
        let f = w.r32(old + AT_END);
        if f != 0 { let arg = w.r32(old + AT_END + 4); w.call(f, &[arg]); }
        let s = w.r32(old + FOLLOWER);
        if s == old { w.add(s + LOOPS, 1); }
        w.w32(at, s);
        if s == 0 {
            k -= 1;
            n -= 1;
            let last = w.add(e + PLAYING, -1) as u32;
            let v = w.r32(e + PLAYING + 4 + last * 4);
            w.w32(at, v);
            continue;
        }
        if w.r32(old + HOW) == 0 { continue; }
        prepare(w, e, s, (s != old) as u32);
        let from = match w.r32(old + HOW) { 1 | 3 => 0, 2 | 4 => t, _ => continue };
        let v = w.r32(old + NOW).wrapping_sub(t).wrapping_add(from);
        w.w32(s + NOW, v);
        let v = w.r32(old + PART_TICK);
        w.w32(s + PART_TICK, v);
        seek(w, s, from);
    }
    w.w32(e + START_NOW, 0);
}

// Players: in use (+8), silent (+0xc), song (+0x10), section (+0x14), part (+0x18), its common
// settings (+0x1c), next time (+0x20), repeats (+0x24), finished (+0x28), other output (+0x2c),
// one note at a time (+0x30), pan last seen (+0x34), volume from it (+0x35), transposition
// (+0x36), own settings (+0x38), data (+0x3c).

/// Value of a curve made of straight pieces, given by its place in the song data. (0x80059db0)
pub fn curve(w: &mut impl Host, p: u32, v: u32, at: u32) -> u32 {
    if at == 0 { return v; }
    let song = w.r32(p + 0x10);
    let c = w.r32(song + 4).wrapping_add(at);
    for k in 0..w.u8(c) {
        let q = c + 1 + k * 4;
        let x = w.u8(q);
        if v as i32 <= x as i32 {
            let slope = be16(w, q + 2) as i16 as i32;
            let r = (slope.wrapping_mul(v.wrapping_sub(x) as i32) >> 8).wrapping_add(w.u8(q + 1) as i32) as u32;
            return if r < 0x80 { r } else { (slope >> 31) as u32 & 0x7f };
        }
    }
    v
}
/// What both kinds of player do to start. (0x80059c28)
pub fn begin(w: &mut impl Host, p: u32, song: u32, s: u32, part: u32) {
    for (at, v) in [(0x10, song), (0x14, s), (0x18, part), (8, 1)] { w.w32(p + at, v); }
    let c = chunk(w, part, u32::from_be_bytes(*PLAYER), 0, 0) + 8;
    w.w32(p + 0x1c, c);
    w.w32(p + 0x28, 0);
    let f = w.u8(c + 7);
    w.w32(p + 0x24, f & 2);
    w.w32(p + 0x30, f & 1);
    let pan = w.r8(song + 0x21);
    w.w8(p + 0x34, pan);
    let at = be32(w, c + 8);
    let v = curve(w, p, pan as u32, at);
    w.w8(p + 0x35, v as u8);
    let up = w.r8(c + 12);
    w.w32(p + 0x20, 0);
    w.w8(p + 0x36, up);
}
/// Run silently for `t` ticks, then for real up to the present. (0x80059cf8)
pub fn catch_up(w: &mut impl Host, p: u32, base: u32, t: u32) -> u32 {
    if t != 0 {
        w.w32(p + 12, 1);
        let v = function(w, p, PLAY, &[base.wrapping_add(t)]);
        w.w32(p + 0x20, v);
        w.w32(p + 12, 0);
    }
    let s = w.r32(p + 0x14);
    let now = w.r32(s + NOW);
    let v = function(w, p, PLAY, &[now]);
    w.w32(p + 0x20, v);
    v
}
/// (0x80059e78)
pub fn end_own_notes(w: &mut impl Host, p: u32) { let s = w.r32(p + 0x14); end_notes(w, s, p, 1, 0); }
/// (0x80059d70)
pub fn finish(w: &mut impl Host, p: u32) { if w.r32(p + 8) != 0 { end_own_notes(w, p); } w.w32(p + 8, 0); }
/// Pass on a message that is not a note. (0x800580a0)
pub fn pass_on(w: &mut impl Host, song: u32, message: u32) { let (f, arg) = (w.r32(song + 0x18), w.r32(song + 0x1c)); w.call(f, &[message, arg]); }
/// Strike a note: player, end time (+4), channel (+8), key (+9), volume (+10). (0x80059a60)
pub fn strike(w: &mut impl Host, p: u32, note: u32) {
    song::section_on(w, p);
    let v = w.u8(p + 0x35);
    if v != 0x7f { let n = w.u8(note + 10) * v; w.w8(note + 10, ((n >> 7) + (n & 0x7f > 0x3f) as u32) as u8); }
    if w.r32(p + 0x30) != 0 { end_own_notes(w, p); }
    if w.r8(note + 10) == 0 || w.r32(p + 12) != 0 { return; }
    let mut key = w.u8(note + 9) as i32 + w.i8(p + 0x36);
    while key < 0 { key += 12; }
    while key >= 0x80 { key -= 12; }
    w.w8(note + 9, key as u8);
    let s = w.r32(p + 0x14);
    if add_note(w, s, note) < 0 { return; }
    let r = w.push(0x28);
    for (at, v) in [(0, w.r8(note + 8) | 0x90), (1, w.r8(note + 9)), (2, w.r8(note + 10))] { w.w8(r + 0x10 + at, v); }
    let song = w.r32(p + 0x10);
    pass_on(w, song, r + 0x10);
    w.pop(0x28);
}

// Chance-driven steps.

/// (0x8005a59c)
pub fn rewind(w: &mut impl Host, p: u32) { w.w32(p + 0x40, 0); let d = w.r32(p + 0x3c); w.w32(p + 0x44, d + 12); }
/// (0x80059ed8)
pub fn steps_start(w: &mut impl Host, p: u32, song: u32, s: u32, part: u32, fresh: u32) {
    function(w, p, STOP, &[]);
    begin(w, p, song, s, part);
    let c = chunk(w, part, u32::from_be_bytes(*STEPS), 0, 0) + 8;
    w.w32(p + 0x38, c);
    let data = w.r32(song + 4).wrapping_add(be32(w, c + 5));
    w.w32(p + 0x3c, data);
    rewind(w, p);
    w.w32(p + 0x48, 0);
    if fresh != 0 {
        let r = w.push(0x30);
        let v = w.r8(c) | 0xc0;
        w.w8(r + 0x10, v);
        let v = w.r8(c + 2);
        w.w8(r + 0x11, v);
        let f = w.r32(p + 0x2c);
        w.call(f, &[song, r + 0x10]);
        w.pop(0x30);
    }
    let v = w.r8(song + 0x20);
    w.w8(p + 0x50, v);
    let at = be32(w, c + 9);
    let v = curve(w, p, v as u32, at);
    w.w8(p + 0x51, v as u8);
}
/// (0x8005a048)
pub fn steps_seek(w: &mut impl Host, p: u32, base: u32, t: u32) -> u32 {
    let d = w.r32(p + 0x3c);
    let long = be32(w, d);
    let (mut base, mut rest) = (base, t);
    if long < t { rest = t.checked_rem(long).unwrap_or(t); w.w32(p + 0x28, 1); base = base.wrapping_add(t - rest); }
    let v = song::next_time(w, p, base);
    w.w32(p + 0x20, v);
    let v = catch_up(w, p, base, rest);
    w.w32(p + 0x20, v);
    v
}
/// (0x8005a104)
pub fn steps_stop(w: &mut impl Host, p: u32) { finish(w, p); w.w32(p + 0x3c, 0); }
/// Decide whether a step sounds, and which of its notes. (0x8005a274)
pub fn choose_note(w: &mut impl Host, p: u32, note: u32) -> bool {
    let step = w.r32(p + 0x44);
    let (chance, f, n) = (w.u8(step + 2), w.r8(step + 3), w.u8(step + 4));
    let own = w.r32(p + 0x38);
    let mut under = false;
    let sounds = if w.r32(p + 0x4c) != 0 { true } else {
        let song = w.r32(p + 0x10);
        let volume = w.i8(song + 0x20);
        if w.u8(p + 0x50) as i32 != volume {
            w.w8(p + 0x50, volume as u8);
            let at = be32(w, own + 9);
            let v = curve(w, p, volume as u32, at);
            w.w8(p + 0x51, v as u8);
        }
        let level = w.u8(p + 0x51);
        match f & 3 {
            0 | 1 => level != 0 && random(w, 100) < (chance * level >> 7) as i32,
            2 => level >= chance,
            _ => { under = true; level < chance }
        }
    };
    w.w32(p + 0x4c, 0);
    if !sounds { return false; }
    let mut c = step + 5;
    let pick = random(w, 100) as i8;
    let mut sum = 0u8;
    for _ in 0..n {
        sum = sum.wrapping_add(w.r8(c));
        if pick <= sum as i8 { if f & 1 != 0 && !under { w.w32(p + 0x4c, 1); } break; }
        c += if w.r8(c + 7) & 0x80 == 0 { 11 } else { 8 };
    }
    w.w32(note, p);
    let (a, b) = (be16(w, c + 3), be16(w, c + 5));
    let long = between(w, a as i32, b as i32) as u32;
    let v = w.r32(p + 0x20).wrapping_add(long);
    w.w32(note + 4, v);
    let v = w.r8(own);
    w.w8(note + 8, v);
    let (a, b) = (w.u8(c + 1), w.u8(c + 2));
    let v = between(w, a as i32, b as i32);
    w.w8(note + 10, v as u8);
    let key = w.r8(c + 7);
    w.w8(note + 9, key);
    let key = if key & 0x80 != 0 { key & 0x7f } else {
        let at = be32(w, c + 7);
        if at == 0 { let (a, b) = (w.u8(own + 3), w.u8(own + 4)); between(w, a as i32, b as i32) as u8 } else {
            // A table of keys with their chances, relative to a base key.
            let song = w.r32(p + 0x10);
            let t = w.r32(song + 4).wrapping_add(at);
            let mut q = t + 2;
            let pick = random(w, 100) as i8;
            let mut sum = 0u8;
            for _ in 0..w.u8(t + 1) { sum = sum.wrapping_add(w.r8(q)); if pick <= sum as i8 { break; } q += 2; }
            w.r8(t).wrapping_add(w.r8(q + 1))
        }
    };
    w.w8(note + 9, key);
    true
}

// Note tracks. A track: state (+4), player (+8), next time (+0xc), start (+0x10), place (+0x14),
// last status byte (+0x18).

/// (0x80058ddc)
pub fn track_set(w: &mut impl Host, t: u32, data: u32) { w.w32(t + 16, data); w.w32(t + 20, data); }
/// (0x80059944)
pub fn take_track(w: &mut impl Host, p: u32) -> u32 {
    for t in list(w, 0x8007_e1e8, 0x8007_e1e4) { let t = w.r32(t); if w.r32(t + 8) == 0 { w.w32(t + 8, p); return t; } }
    0
}
/// (0x800599a0)
pub fn free_track(w: &mut impl Host, _: u32, t: u32) { w.w32(t + 8, 0); }
/// Number in 7-bit pieces, highest first; how many goes to `used`. (0x8005902c)
pub fn long_number(w: &mut impl Host, _: u32, mut p: u32, used: u32) -> u32 {
    let first = p;
    let mut b = w.u8(p);
    let mut v = b & 0x7f;
    while b & 0x80 != 0 { p += 1; b = w.u8(p); v = v << 7 | b & 0x7f; }
    if used != 0 { w.w32(used, p - first + 1); }
    v
}
/// (0x80058de8)
pub fn track_begin(w: &mut impl Host, t: u32, now: u32) -> u32 {
    let r = w.push(0x28);
    let p = w.r32(t + 20);
    let v = now.wrapping_add(long_number(w, t, p, r + 0x10));
    w.w32(t + 12, v);
    w.w32(t + 4, RUNNING);
    let p = p + w.r32(r + 0x10);
    w.w32(t + 20, p);
    w.pop(0x28);
    v
}
/// (0x80058e4c)
pub fn track_again(w: &mut impl Host, t: u32, now: u32) -> u32 { let p = w.r32(t + 16); w.w32(t + 20, p); track_begin(w, t, now) }
/// (0x800598c8)
pub fn track_message(w: &mut impl Host, p: u32, m: u32, end: u32) {
    if w.r8(m) >> 4 != 9 {
        let (f, song) = (w.r32(p + 0x2c), w.r32(p + 0x10));
        w.call(f, &[song, m]);
        return;
    }
    let r = w.push(0x28);
    let n = r + 0x10;
    w.w32(n, p);
    w.w32(n + 4, end);
    for (at, v) in [(8, w.r8(m) & 15), (9, w.r8(m + 1)), (10, w.r8(m + 2))] { w.w8(n + at, v); }
    strike(w, p, n);
    w.pop(0x28);
}
/// Everything on a track due by `now`; returns its next time and whether it has ended. (0x80058e7c)
pub fn track_play(w: &mut impl Host, t: u32, now: u32, ended: u32) -> u32 {
    let r = w.push(0x30);
    let (m, used) = (r + 0x10, r + 0x14);
    w.w32(ended, 0);
    let mut p = w.r32(t + 20);
    let mut lasts = 0;
    while w.r32(t + 4) == RUNNING && now >= w.r32(t + 12) {
        let mut status = w.r8(p);
        if status & 0x80 != 0 { w.w8(t + 0x18, status); p += 1; } else { status = w.r8(t + 0x18); }
        if status == 0xff { w.w32(t + 4, OVER); w.w32(ended, 1); break; }
        let n = match status >> 4 { 8..=11 | 14 => 2, 12 | 13 => 1, _ => break };
        w.w8(m, status);
        for k in 0..n { let v = w.r8(p); w.w8(m + 1 + k, v); p += 1; }
        if status >> 4 == 9 { lasts = long_number(w, t, p, used).max(1); p += w.r32(used); }
        let (player, at) = (w.r32(t + 8), w.r32(t + 12));
        track_message(w, player, m, at.wrapping_add(lasts));
        let v = long_number(w, t, p, used);
        p += w.r32(used);
        w.add(t + 12, v as i32);
        w.w32(t + 20, p);
    }
    w.pop(0x30);
    w.r32(t + 12)
}
/// (0x80059230)
pub fn tracks_start(w: &mut impl Host, p: u32, song: u32, s: u32, part: u32, _: u32) {
    if w.r32(p + 8) != 0 { function(w, p, STOP, &[]); }
    begin(w, p, song, s, part);
    let c = chunk(w, part, u32::from_be_bytes(*TRACKS), 0, 0) + 8;
    w.w32(p + 0x38, c);
    let data = w.r32(song + 4).wrapping_add(be32(w, c));
    w.w32(p + 0x3c, data);
    let long = tracks_load(w, p, data);
    w.w32(p + 0x84, long);
}
/// Find the tracks in a block of data; returns its length in ticks. (0x80059618)
pub fn tracks_load(w: &mut impl Host, p: u32, data: u32) -> u32 {
    const INFO: u32 = u32::from_be_bytes(*b"GInf");
    const FORM: u32 = u32::from_be_bytes(*b"FORM");
    const TRACK: u32 = u32::from_be_bytes(*b"EAMT");
    const NOTES: u32 = u32::from_be_bytes(*b"TDat");
    w.w32(p + 0x3c, data);
    let end = data.wrapping_add(be32(w, data + 4)) + 8;
    let mut long = 0xffff;
    let mut q = data + 12;
    while q < end { if be32(w, q) == INFO { long = be32(w, q + 16); break; } q = after_chunk(w, q); }
    w.w32(p + 0x40, 0);
    let mut q = data + 12;
    while q < end {
        if be32(w, q) == FORM && be32(w, q + 8) == TRACK {
            let (last, mut c) = (after_chunk(w, q), q + 12);
            while c < last {
                if be32(w, c) == NOTES {
                    let t = take_track(w, p);
                    if t == 0 { return long; }
                    track_set(w, t, c + 8);
                    let n = w.add(p + 0x40, 1) as u32;
                    w.w32(p + 0x40 + n * 4, t);
                    break;
                }
                c = after_chunk(w, c);
            }
        }
        q = after_chunk(w, q);
    }
    long
}
/// (0x80059324)
pub fn tracks_seek(w: &mut impl Host, p: u32, base: u32, t: u32) -> u32 {
    w.w32(p + 0x20, NEVER);
    for k in 0..w.r32(p + 0x40) { let k = w.r32(p + 0x44 + k * 4); let v = track_begin(w, k, 0).min(w.r32(p + 0x20)); w.w32(p + 0x20, v); }
    let long = w.r32(p + 0x84);
    let (mut base, mut rest) = (base, t);
    if long <= t { rest = t.checked_rem(long).unwrap_or(t); base = base.wrapping_add(t - rest); }
    let v = catch_up(w, p, base, rest);
    w.w32(p + 0x20, v);
    v
}
/// (0x80059414)
pub fn tracks_stop(w: &mut impl Host, p: u32) {
    finish(w, p);
    for k in 0..w.r32(p + 0x40) { let t = w.r32(p + 0x44 + k * 4); free_track(w, p, t); w.w32(p + 0x44 + k * 4, 0); }
    w.w32(p + 0x40, 0);
    w.w32(p + 0x3c, 0);
}
/// (0x80059490)
pub fn tracks_play(w: &mut impl Host, p: u32, now: u32) -> u32 {
    let r = w.push(0x40);
    while w.r32(p + 0x20) <= now {
        w.w32(p + 0x20, now.wrapping_add(NEVER));
        if w.r32(p + 0x28) != 0 && w.r32(p + 0x24) == 0 { break; }
        let sooner = |w: &mut _, v: u32| { let v = v.min(Host::r32(w, p + 0x20)); Host::w32(w, p + 0x20, v); };
        let (mut over, mut last) = (true, 0);
        for k in 0..w.r32(p + 0x40) {
            let t = w.r32(p + 0x44 + k * 4);
            let v = track_play(w, t, now, r + 0x10);
            if w.r32(r + 0x10) == 0 { over = false; sooner(w, v); } else { last = last.max(v); }
        }
        if over {
            w.w32(p + 0x28, 1);
            if w.r32(p + 0x24) != 0 { for k in 0..w.r32(p + 0x40) { let t = w.r32(p + 0x44 + k * 4); let v = track_again(w, t, last); sooner(w, v); } }
        }
    }
    w.pop(0x40);
    w.r32(p + 0x20)
}
