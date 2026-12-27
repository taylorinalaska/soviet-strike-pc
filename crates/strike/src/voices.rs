//! Banks of instruments, and the voices that play them: which voice a new note gets, its pitch and volume, and handing all of it to
//! the chip once a tick. The library's player of note sequences is left out: the game has its own (music.rs) and never opens one.
//!
//! A bank header (.VH): "pBAV", version, +0x12 number of programs, +0x16 number of samples, +0x18 volume; at +0x20 128 programs of
//! 16 bytes (number of tones, volume, -, -, pan; +8 its place among the programs in use; +12, +14 the starts of two samples, written
//! here); then for each program in use 16 tones of 32 bytes (priority, echo, volume, pan, middle note, fine tuning, lowest and
//! highest note; +16 envelope; +22 sample); then the sizes of 256 samples, divided by 8.
use crate::{host::Host, soundchip};

/// What the chip gets at the next tick, 16 bytes for each voice, and which parts of it are new.
const NEXT: u32 = 0x8008_77e4;
const NEW: u32 = 0x8008_7964;
const VOICES: u32 = 0x8008_797c;
// Of a voice:
const SAMPLE: u32 = 0;
const AGE: u32 = 2;
const PITCH: u32 = 4;
const LEVEL: u32 = 6;
const NOTE: u32 = 12;
const SEQUENCE: u32 = 14;
const PLACE: u32 = 16;
const PROGRAM: u32 = 18;
const TONE: u32 = 20;
const BANK: u32 = 22;
const PRIORITY: u32 = 24;
const BUSY: u32 = 27;
/// Voices silent at each of the last 16 ticks, and which entry is the newest.
const SILENT: u32 = 0x8008_7e60;
const TICK: u32 = 0x8008_7e5c;
const START: [u32; 2] = [0x8008_8294, 0x8008_8298];
const ECHO: [u32; 2] = [0x8008_829c, 0x8008_82a0];
const STOP: [u32; 2] = [0x8009_7f3c, 0x8009_7f40];
const MONO: u32 = 0x8008_963c;
/// Set while the library works, since its tick can come at any time.
const LOCK: u32 = 0x8008_9c70;
const PROGRAMS_MAX: u32 = 0x8008_9c74;
/// The bank in use: programs, header and tones.
const PROGRAMS: u32 = 0x8008_9c98;
const HEADER: u32 = 0x8008_9ca0;
const TONES: u32 = 0x8008_9ca4;
const COUNT: u32 = 0x8009_1098;
/// The note being started: one byte or half for each value from here on.
const NOW: u32 = 0x8009_2118;
const N_BANK: u32 = NOW + 1;
const N_NOTE: u32 = NOW + 2;
const N_FINE: u32 = NOW + 3;
const N_VOLUME: u32 = NOW + 4;
const N_PAN: u32 = NOW + 5;
const N_PROGRAM: u32 = NOW + 6;
const N_PLACE: u32 = NOW + 7;
const P_VOLUME: u32 = NOW + 10;
const P_PAN: u32 = NOW + 11;
const N_TONE: u32 = NOW + 12;
const T_VOLUME: u32 = NOW + 13;
const T_PAN: u32 = NOW + 14;
const T_PRIORITY: u32 = NOW + 15;
const T_MIDDLE: u32 = NOW + 16;
const T_FINE: u32 = NOW + 17;
const T_LOW: u32 = NOW + 18;
const T_HIGH: u32 = NOW + 19;
const T_ECHO: u32 = NOW + 20;
const N_SEQUENCE: u32 = NOW + 22;
const N_SAMPLE: u32 = NOW + 24;
const N_VOICE: u32 = NOW + 26;
/// State of each of 16 banks (0 none, 1 ready, 2 waits for its samples), and tables of what belongs to it.
const STATE: u32 = 0x8009_2138;
const BANK_PROGRAMS: u32 = 0x8008_8b50;
const BANK_HEADER: u32 = 0x8008_8b90;
const BANK_TONES: u32 = 0x8008_8bf4;
const BANK_AFTER: u32 = 0x8009_7cfc;
const BANK_ROOM: u32 = 0x8009_74bc;
const BANK_SIZE: u32 = 0x8009_7478;
const BANKS: u32 = 0x8009_74b8;
/// Notes played without a sequence.
const NO_SEQUENCE: u32 = 0x21;
const SEQUENCES: u32 = 0x8009_68f0;
/// The sample number that stands for noise.
const NOISE: u32 = 0xff;

fn voice(k: u32) -> u32 { VOICES + k * 0x34 }
fn short(v: u32) -> i32 { v as i16 as i32 }
fn bits(k: u32) -> [u16; 2] { let b = 1u32 << (k & 31); [b as u16, (b >> 16) as u16] }

/// (0x80064118)
pub fn open(w: &mut impl Host) {
    soundchip::reset(w);
    for k in 0..24 * 8 { let v = w.r16(0x8007_ce24 + (k & 7) * 2); w.sound_write(k, v); }
    for k in 0..16 { let v = w.r16(0x8007_ce34 + k * 2); w.sound_write(0xc0 + k, v); }
    set_up(w, 24);
    for k in 0..0x200 { w.w32(0x8009_6970 + k * 4, 0); }
    w.w32(0x8009_4810, 0x3c);
    w.w32(0x8009_2114, 0);
    for (a, v) in [(0x54, 0), (0x58, !0), (0x5c, 0), (0x64, 0)] { w.w32(0x8007_ce00 + a, v); }
    let television = w.call(0x8005_fd98, &[]);
    w.w32(0x8007_ce60, television);
    w.w32(LOCK, 0);
}
fn set_up(w: &mut impl Host, voices: u32) {
    soundchip::set_busy(w, false);
    w.w16(0x8009_2110, 0);
    w.w16(0x8008_8bd0, 0);
    soundchip::share(w, 0x20, 0x8008_7ea4);
    for k in 0..0xc0 { w.w16(NEXT + k * 2, 0); }
    for k in 0..0x18 { w.w8(NEW + k, 0); }
    w.w16(BANKS, 0);
    for k in 0..16 { w.w8(STATE + k, 0); }
    let n = voices.min(24);
    w.w8(COUNT, n as u8);
    for k in 0..n {
        let v = voice(k);
        for a in (0..0x34).step_by(2) { if !matches!(a, 12 | 22 | 24 | 26 | 38 | 50) { w.w16(v + a, 0); } }
        for (a, x) in [(AGE, 0x18), (SEQUENCE, 0xffff), (TONE, 0xff)] { w.w16(v + a, x); }
        w.w8(v + BUSY, 0);
        w.w8(v + 10, 0x40);
        for (r, x) in [(3, 0x200), (2, 0x1000), (4, 0x80ff), (0, 0), (1, 0), (5, 0x4000)] { w.sound_write(k * 8 + r, x); }
        w.w16(N_VOICE, k as u16);
        let b = w.r16(STOP[1]);
        w.w16(STOP[1], b | bits(k)[1]);
    }
    for a in [0x8008_8904, 0x8008_8906] { w.w16(a, 0x3fff); }
    for a in [START[0], START[1], STOP[0], ECHO[0], ECHO[1], MONO] { w.w16(a, 0); }
    for a in [0x8008_88fc, 0x8008_8900] { w.w32(a, 0); }
    w.w8(0x8009_2ee4, 0);
    w.w16(PROGRAMS_MAX, 0x80);
    pass_on(w);
}
/// Room for sequences; the game asks for one and leaves it empty. (0x80064158)
pub fn set_table(w: &mut impl Host, at: u32, sequences: i32, parts: i32) {
    let (n, parts) = (short(sequences as u32), short(parts as u32));
    w.w16(0x8009_7170, n as u16);
    w.w16(0x8009_7474, parts as u16);
    for k in 0..n.max(0) as u32 {
        let t = at + k * parts as u32 * 0xac;
        w.w32(SEQUENCES + k * 4, t);
        for s in (0..parts.max(0) as u32).map(|p| t + p * 0xac) {
            for a in [0x90, 0x94, 0x98, 0x9c, 0xa0, 0xa4] { w.w32(s + a, 0); }
            for a in [0x3e, 0x40, 0x42, 0x44] { w.w16(s + a, 0); }
            for a in [0x74, 0x76, 0x78, 0x7a] { w.w16(s + a, 0x7f); }
            w.w8(s + 0x3c, 0xff);
            w.w8(s, 0);
        }
    }
}
/// The library's own clock, which the game leaves off: it calls `tick` itself. (0x80064748)
pub fn start_clock(_: &mut impl Host) {}
/// (0x80064788)
pub fn stop_clock(_: &mut impl Host) {}
/// How many voices this library may use. (0x80064c68)
pub fn reserve(w: &mut impl Host, n: u32) -> i32 {
    let n = n & 0xff;
    if n == 0 || n > 24 { return -1; }
    w.w8(COUNT, n as u8);
    n as i32
}
/// (0x80064ca0)
pub fn close_bank(w: &mut impl Host, bank: u32) {
    let b = bank & 0xffff;
    if b >= 16 || w.r8(STATE + b) != 1 { return; }
    let room = w.r32(BANK_ROOM + b * 4);
    soundchip::give_back(w, room);
    w.w8(STATE + b, 0);
    let n = w.r16(BANKS);
    w.w16(BANKS, n.wrapping_sub(1));
}
/// Take in a bank's header; -1 as its number means any. The samples are sent next. (0x80064d8c)
pub fn open_bank(w: &mut impl Host, header: u32, number: u32) -> i32 {
    if soundchip::busy(w) { return -1; }
    soundchip::set_busy(w, true);
    let number = short(number);
    let fail = |w: &mut _| { soundchip::set_busy(w, false); -1 };
    if number > 15 { return fail(w); }
    let b = if number == -1 { (0..16).find(|k| w.r8(STATE + k) == 0) } else { Some(number as u32).filter(|k| w.r8(STATE + k) == 0) };
    let count = |w: &mut _, d: i32| { let n = Host::r16(w, BANKS); Host::w16(w, BANKS, n.wrapping_add(d as u16)); };
    let Some(b) = b else { count(w, -1); return fail(w) };
    w.w8(STATE + b, 1);
    count(w, 1);
    let r = read_header(w, header, b);
    if r.is_none() { w.w8(STATE + b, 0); count(w, -1); return fail(w); }
    w.w8(STATE + b, 2);
    b as i32
}
fn read_header(w: &mut impl Host, header: u32, b: u32) -> Option<()> {
    w.w32(BANK_HEADER + b * 4, header);
    let (magic, version) = (w.r32(header), w.i32(header + 4));
    if magic >> 8 != 0x56_4142 { return None; }
    let programs = if magic & 0xff == 0x70 && version > 4 { 0x80 } else { 0x40 };
    w.w16(PROGRAMS_MAX, programs as u16);
    let used = w.u16(header + 0x12);
    if used > programs { return None; }
    let list = header + 0x20;
    w.w32(BANK_PROGRAMS + b * 4, list);
    let mut place = 0;
    for p in (0..programs).map(|k| list + k * 16) { w.w32(p + 8, place); if w.r8(p) != 0 { place += 1; } }
    let tones = list + programs * 16;
    w.w32(BANK_TONES + b * 4, tones);
    let samples = w.u8(header + 0x16);
    let sizes = tones + used * 0x200;
    let size: Vec<u32> = (0..=samples).map(|k| w.u16(sizes + k * 2) << if version > 4 { 3 } else { 2 }).collect();
    let total: u32 = size.iter().sum();
    w.w32(BANK_AFTER + b * 4, sizes + 0x200);
    let room = soundchip::take(w, total);
    if room == !0 || room + total > 0x8_0000 { return None; }
    w.w32(BANK_ROOM + b * 4, room);
    let mut end = 0;
    for (k, s) in size.into_iter().enumerate() {
        end += s;
        let k = k as u32;
        w.w16(list + k / 2 * 16 + 12 + (k & 1) * 2, ((room + end) >> 3) as u16);
    }
    w.w32(BANK_SIZE + b * 4, end);
    Some(())
}
/// (0x80065270)
pub fn send_samples(w: &mut impl Host, from: u32, bank: u32) -> i32 {
    let b = bank & 0xffff;
    if b >= 17 || w.r8(STATE + b) != 2 { soundchip::set_busy(w, false); return -1; }
    let (room, size) = (w.r32(BANK_ROOM + b * 4), w.r32(BANK_SIZE + b * 4));
    soundchip::set_mode(w, 0);
    soundchip::set_place(w, room);
    soundchip::send(w, from, size);
    w.w8(STATE + b, 1);
    short(bank)
}
/// (0x80065340)
pub fn samples_sent(w: &mut impl Host, wait: u32) -> i32 { short(soundchip::sent(w, wait)) }

/// Work with this program from here on.
fn choose(w: &mut impl Host, bank: u32, program: i32) -> bool {
    let b = bank & 0xffff;
    if b >= 16 || w.r8(STATE + b) != 1 || program >= w.i16(PROGRAMS_MAX) { return false; }
    let (programs, header, tones) = (w.r32(BANK_PROGRAMS + b * 4), w.r32(BANK_HEADER + b * 4), w.r32(BANK_TONES + b * 4));
    w.w32(PROGRAMS, programs); w.w32(HEADER, header); w.w32(TONES, tones);
    w.w8(N_BANK, b as u8);
    w.w8(N_PROGRAM, program as u8);
    let place = w.r8(programs.wrapping_add((program * 16) as u32) + 8);
    w.w8(N_PLACE, place);
    true
}
fn tone(w: &mut impl Host) -> u32 { (w.u8(N_PLACE) * 16 + w.u8(N_TONE)) * 32 + w.r32(TONES) }
fn use_program(w: &mut impl Host, program: i32) {
    let p = w.r32(PROGRAMS).wrapping_add((program * 16) as u32);
    for (to, from) in [(P_VOLUME, 1), (P_PAN, 4), (NOW, 0)] { let v = w.r8(p + from); w.w8(to, v); }
}
fn use_tone(w: &mut impl Host) {
    let t = tone(w);
    for (to, from) in [(T_PRIORITY, 0), (T_VOLUME, 2), (T_PAN, 3), (T_MIDDLE, 4), (T_FINE, 5), (T_ECHO, 1), (T_LOW, 6), (T_HIGH, 7)] { let v = w.r8(t + from); w.w8(to, v); }
}
/// A voice for the note: a silent one, else the least important, quietest, oldest. As many as there are voices means none.
fn find_voice(w: &mut impl Host) -> u32 {
    let n = w.u8(COUNT);
    let (mut least, mut quiet, mut old, mut pick) = (w.u8(T_PRIORITY) as i32, 0xffff, 0i32, n);
    let mut found = None;
    for k in 0..n {
        let v = voice(k);
        let (level, priority, age) = (w.u16(v + LEVEL), w.i16(v + PRIORITY), w.u16(v + AGE) as i32);
        if w.r8(v + BUSY) == 0 && level == 0 { found = Some(k); break; }
        if priority < least { (least, quiet, old, pick) = (priority, level, age, k); }
        else if priority == least && (level < quiet || level == quiet && age as i16 as i32 > old) {
            (quiet, old, pick) = (level, age, k);
        }
    }
    let k = found.unwrap_or(pick);
    if k < n {
        for k in 0..n { let a = voice(k) + AGE; let v = w.r16(a); w.w16(a, v.wrapping_add(1)); }
        let v = voice(k);
        w.w16(v + AGE, 0);
        let p = w.r8(T_PRIORITY) as u16;
        w.w16(v + PRIORITY, p);
        if w.r8(v + BUSY) == 2 { soundchip::noise_voices(w, 0, 0xff_ffff); }
    }
    k
}
/// Sixteenths of a half tone to pitch, by the library's table of one octave.
fn pitch(w: &mut impl Host, half_tones: i32, sixteenths: u32) -> u32 {
    let octave = half_tones / 12;
    let v = w.u16(0x8007_ce78u32.wrapping_add((half_tones % 12 * 32) as u32) + sixteenths * 2);
    let up = octave - 5;
    (if up < 0 { v >> (-up & 31) } else { v << up }) & 0xffff
}
fn pitch_of(w: &mut impl Host, note: u32, fine: u32) -> u32 {
    let t = tone(w);
    let s = ((fine & 0xffff) + w.u8(t + 5)) >> 3;
    let over = (s > 15) as u32;
    let half = short(over.wrapping_add(note).wrapping_add(0x3c).wrapping_sub(w.u8(t + 4)));
    pitch(w, half, s.wrapping_sub(over * 16) & 0xffff)
}
fn pan(sides: [u32; 2], pan: u32) -> [u32; 2] {
    let [l, r] = sides;
    if pan < 0x40 { [l, r.wrapping_mul(pan) / 0x3f] } else { [l.wrapping_mul(0x7f - pan) / 0x3f, r] }
}
fn balance(w: &mut impl Host, mut v: [u32; 2]) -> [u32; 2] {
    for a in [T_PAN, P_PAN, N_PAN] { v = pan(v, w.u8(a)); }
    if w.i16(MONO) == 1 { [v[0].max(v[1]); 2] } else { v }
}
/// Start voice `k` at the next tick.
fn begin(w: &mut impl Host, k: u32) {
    let echo = w.r8(T_ECHO) & 4 != 0;
    for (s, b) in bits(k).into_iter().enumerate() {
        let e = w.r16(ECHO[s]);
        w.w16(ECHO[s], if echo { e | b } else { e & !b });
        let on = w.r16(START[s]) | b;
        w.w16(START[s], on);
        let off = w.r16(STOP[s]);
        w.w16(STOP[s], off & !on);
    }
}
fn mark(w: &mut impl Host, k: u32, what: u8) { let v = w.r8(NEW + k); w.w8(NEW + k, v | what); }
/// Give the note's voice its volume and pitch.
fn play(w: &mut impl Host, pitch: u32) {
    let (volume, all) = (w.u8(N_VOLUME), w.r32(HEADER));
    let all = w.u8(all + 0x18);
    let v = (volume * all * 0x3fff / 0x3f01).wrapping_mul(w.u8(P_VOLUME)).wrapping_mul(w.u8(T_VOLUME)) / 0x3f01;
    let [l, r] = balance(w, [v, v]);
    let k = w.u16(N_VOICE);
    let n = NEXT + k * 16;
    w.w16(n, (l * l / 0x3fff) as u16);
    w.w16(n + 2, (r * r / 0x3fff) as u16);
    w.w16(n + 4, pitch as u16);
    mark(w, k, 7);
    w.w16(voice(k) + PITCH, pitch as u16);
    w.w8(voice(k) + BUSY, 1);
    begin(w, k);
}
/// Give the note's voice its sample and envelope.
fn set_sample(w: &mut impl Host) {
    let (k, sample) = (w.u16(N_VOICE), w.i16(N_SAMPLE));
    w.w16(NOW + 28, (k * 8) as u16);
    let own = w.u8(N_TONE) + w.u8(N_PLACE) * 16;
    w.w16(NOW + 30, own as u16);
    w.w16(voice(k) + LEVEL, 0x7fff);
    for t in 0..16 { w.bits(SILENT + t * 4, 1 << (k & 31), 0); }
    let p = w.r32(PROGRAMS).wrapping_add(((sample - 1) / 2 * 16) as u32) + if sample & 1 == 0 { 14 } else { 12 };
    let (start, t) = (w.r16(p), tone(w));
    let n = NEXT + k * 16;
    w.w16(n + 6, start);
    let (a, b, more) = (w.r16(t + 16), w.r16(t + 18), w.r16(0x8008_8bd0));
    w.w16(n + 8, a);
    w.w16(n + 10, b.wrapping_add(more));
    mark(w, k, 0x38);
}
/// Make voice `k` a noise.
fn play_noise(w: &mut impl Host, k: u32) {
    let s = w.u16(N_SEQUENCE);
    let s = w.r32(SEQUENCES + (s & 0xff) * 4).wrapping_add((s >> 8) * 0xac);
    let (p, t) = (w.u8(P_VOLUME), w.u8(T_VOLUME));
    let side = |w: &mut _, a: u32| Host::u16(w, s.wrapping_add(a)) * 0x81 * p / 0x7f * t / 0x7f;
    let v = [side(w, 0x74), side(w, 0x76)];
    let [l, r] = balance(w, v);
    let high = (w.r8(N_NOTE) as u16).wrapping_sub(w.r8(T_MIDDLE) as u16) & 0x3f;
    let c = w.sound_read(0xd5);
    w.sound_write(0xd5, c & 0xc0ff | high << 8);
    w.w16(NEXT + k * 16 + 2, r as u16);
    w.w16(NEXT + k * 16, l as u16);
    mark(w, k, 3);
    w.w16(voice(k) + PITCH, 10);
    for k in 0..w.u8(COUNT) { let a = voice(k) + BUSY; let v = w.r8(a); w.w8(a, v & 1); }
    w.w8(voice(k) + BUSY, 2);
    begin(w, k);
    for (s, b) in bits(k).into_iter().enumerate() { w.sound_write(0xca + s as u32, b); }
}
/// Stop voice `k` at the next tick; a noise at once.
fn end(w: &mut impl Host, k: u32) {
    let v = voice(k);
    let noise = w.u16(v + SAMPLE) == NOISE;
    w.w8(v + BUSY, 0);
    w.w16(v + PITCH, 0);
    if noise { w.sound_write(0xca, 0); w.sound_write(0xcb, 0); return; }
    w.w16(N_VOICE, k as u16);
    w.w16(v + SAMPLE, 0);
    for (s, b) in bits(k).into_iter().enumerate() {
        let off = w.r16(STOP[s]) | b;
        w.w16(STOP[s], off);
        let on = w.r16(START[s]);
        w.w16(START[s], on & !off);
    }
}
fn start_voice(w: &mut impl Host, k: u32, program: i32, note: u32) {
    let v = voice(k);
    w.w8(v + BUSY, 1);
    w.w16(v + AGE, 0);
    w.w16(v + SEQUENCE, NO_SEQUENCE as u16);
    let (bank, place, t, sample) = (w.u8(N_BANK), w.u8(N_PLACE), w.u8(N_TONE), w.r16(N_SAMPLE));
    for (a, x) in [(BANK, bank), (PLACE, place), (PROGRAM, program as u32), (NOTE, note), (TONE, t)] { w.w16(v + a, x as u16); }
    w.w16(v + SAMPLE, sample);
}
/// Volume and pan of a pair of volumes.
fn volume_pan(l: i32, r: i32) -> (i32, i32) {
    if l == r { (l, 0x40) } else if r < l { (l, (r << 6) / l) } else { (r, 0x7f - (l << 6) / r) }
}

/// Start all tones of a program that a note has: bank and program, note and fine tuning, volumes. The voices, four bits each. (0x80061498)
pub fn note_on(w: &mut impl Host, program: u32, note: u32, left: u32, right: u32) -> u32 {
    let (bank, program, note) = (short(program >> 8) as u32, (program & 0xff) as i32, note >> 8 & 0xffff);
    let (volume, pan) = volume_pan((left & 0xffff) as i32, (right & 0xffff) as i32);
    if !choose(w, bank, program) { return !0; }
    for (a, v) in [(N_NOTE, note), (N_FINE, 0), (N_VOLUME, volume as u32), (N_PAN, pan as u32)] { w.w8(a, v as u8); }
    use_program(w, program);
    w.w16(N_SEQUENCE, NO_SEQUENCE as u16);
    let header = w.r32(HEADER);
    if w.u8(N_PLACE) >= w.u16(header + 0x12) { return !0; }
    if volume == 0 { stop_notes(w, bank as i32, program, note); return 0; }
    let first = w.u8(N_PLACE) * 0x200 + w.r32(TONES);
    let key = w.r8(N_NOTE);
    let mut own = vec![];
    for k in 0..w.u8(NOW) { let t = first + k * 32; if w.r8(t + 6) <= key && key <= w.r8(t + 7) { own.push((k, w.r8(t + 22))); } }
    let mut result = 0;
    for (t, sample) in own {
        w.w16(N_SAMPLE, sample as u16);
        w.w8(N_TONE, t as u8);
        use_tone(w);
        let k = find_voice(w);
        w.w16(N_VOICE, k as u16);
        if k >= w.u8(COUNT) { continue; }
        start_voice(w, k, program, note);
        w.w8(voice(k) + 10, pan as u8);
        set_sample(w);
        if sample as u32 == NOISE { play_noise(w, k); }
        else {
            let half = short(w.u8(N_NOTE).wrapping_add(0x3c).wrapping_sub(w.u8(T_MIDDLE)));
            let fine = (w.u8(T_FINE) >> 3).min(15);
            let p = pitch(w, half, fine);
            play(w, p);
        }
        result = result << 4 | k;
    }
    result
}
/// (0x8006145c)
pub fn note_off(w: &mut impl Host, program: u32, note: u32) -> i32 { stop_notes(w, short(program >> 8), (program & 0xff) as i32, note >> 8 & 0xffff) }
fn stop_notes(w: &mut impl Host, bank: i32, program: i32, note: u32) -> i32 {
    let mut n = 0i8;
    for k in 0..w.u8(COUNT) {
        let v = voice(k);
        if w.i16(v + NOTE) == note as i32 && w.i16(v + PROGRAM) == program && w.i16(v + SEQUENCE) == NO_SEQUENCE as i32 && w.i16(v + BANK) == bank {
            end(w, k);
            n = n.wrapping_add(1);
        }
    }
    n as i32
}
/// Start one tone of a program: its voice, or -1. (0x80069b00)
pub fn tone_on(w: &mut impl Host, bank: u32, program: u32, tone: u32, note: u32, fine: u32, left: u32, right: u32) -> u32 {
    if w.r32(LOCK) == 1 { return !0; }
    w.w32(LOCK, 1);
    let r = one_tone(w, bank, short(program), tone, note, fine, short(left), short(right));
    w.w32(LOCK, 0);
    r.unwrap_or(!0)
}
fn one_tone(w: &mut impl Host, bank: u32, program: i32, number: u32, note: u32, fine: u32, left: i32, right: i32) -> Option<u32> {
    if !choose(w, bank, program) { return None; }
    w.w16(N_SEQUENCE, NO_SEQUENCE as u16);
    let (volume, pan) = volume_pan(left, right);
    for (a, v) in [(N_NOTE, note), (N_FINE, fine), (N_VOLUME, volume as u32), (N_PAN, pan as u32)] { w.w8(a, v as u8); }
    use_program(w, program);
    w.w8(N_TONE, number as u8);
    use_tone(w);
    let t = tone(w);
    let sample = w.u16(t + 22);
    w.w16(N_SAMPLE, sample as u16);
    if sample == 0 { return None; }
    let k = find_voice(w);
    if k == w.u8(COUNT) { return None; }
    w.w16(N_VOICE, k as u16);
    start_voice(w, k, program, note);
    w.w16(voice(k) + BANK, bank as u16);
    set_sample(w);
    if sample == NOISE { play_noise(w, k); } else { let p = pitch_of(w, note, fine); play(w, p); }
    Some(k)
}
fn is_own(w: &mut impl Host, k: u32, bank: u32, program: u32, note: u32) -> bool {
    let v = voice(k & 0xffff);
    k & 0xffff < 24 && w.i16(v + BANK) == short(bank) && w.i16(v + PROGRAM) == short(program) && w.i16(v + NOTE) == short(note)
}
/// Stop a tone, if it still has its voice. (0x80069ef0)
pub fn tone_off(w: &mut impl Host, k: u32, bank: u32, program: u32, tone: u32, note: u32) -> i32 {
    if w.r32(LOCK) == 1 { return -1; }
    let own = is_own(w, k, bank, program, note) && w.i16(voice(k & 0xffff) + TONE) == short(tone);
    if own { end(w, k & 0xffff); }
    w.w32(LOCK, 0);
    if own { 0 } else { -1 }
}
/// Change a tone's pitch. (0x8006a6b4)
pub fn bend(w: &mut impl Host, k: u32, bank: u32, program: u32, was: u32, _was_fine: u32, note: u32, fine: u32) -> i32 {
    if !is_own(w, k, bank, program, was) { return -1; }
    let k = k & 0xffff;
    choose(w, bank, short(program));
    w.w16(N_SEQUENCE, NO_SEQUENCE as u16);
    let t = w.r8(voice(k) + TONE);
    w.w8(N_TONE, t);
    w.w16(N_VOICE, k as u16);
    let p = pitch_of(w, note & 0xffff, fine);
    w.w16(NEXT + k * 16 + 4, p as u16);
    mark(w, k, 4);
    0
}
/// (0x8006aa68)
pub fn set_volume(w: &mut impl Host, k: u32, left: u32, right: u32) -> i32 {
    let k = k & 0xffff;
    if k >= 24 { return -1; }
    w.w16(NEXT + k * 16 + 2, right.wrapping_mul(0x81) as u16);
    w.w16(NEXT + k * 16, left.wrapping_mul(0x81) as u16);
    mark(w, k, 3);
    0
}
/// Hand everything new to the chip. The game calls this from its timer. (0x800614e4)
pub fn tick(w: &mut impl Host) {
    if w.r32(LOCK) == 1 { return; }
    w.w32(LOCK, 1);
    pass_on(w);
    w.w32(LOCK, 0);
}
fn pass_on(w: &mut impl Host) {
    let n = w.u8(COUNT);
    let t = (w.r32(TICK).wrapping_add(1)) & 15;
    w.w32(TICK, t);
    let mut silent = 0;
    for k in 0..n {
        let level = w.sound_read(k * 8 + 6);
        w.w16(voice(k) + LEVEL, level);
        if level == 0 { silent |= 1 << k; }
    }
    w.w32(SILENT + t * 4, silent);
    // A voice that was silent for so long is free again.
    if w.r8(0x8009_2ee4) == 0 {
        let long = (0..15).fold(!0, |a, t| a & w.r32(SILENT + t * 4));
        for k in (0..n).filter(|k| long >> k & 1 != 0) {
            let b = voice(k) + BUSY;
            if w.r8(b) == 2 { soundchip::noise_voices(w, 0, 0xff_ffff); }
            w.w8(b, 0);
        }
    }
    let off = [w.r16(STOP[0]), w.r16(STOP[1])];
    let on = [w.r16(START[0]) & !off[0], w.r16(START[1]) & !off[1]];
    for k in 0..24 {
        let new = w.r8(NEW + k);
        for (bit, first, count) in [(1, 0, 2), (4, 2, 1), (8, 3, 1), (0x10, 4, 2)] {
            if new & bit != 0 { for r in first..first + count { let v = w.r16(NEXT + k * 16 + r * 2); w.sound_write(k * 8 + r, v); } }
        }
        w.w8(NEW + k, 0);
    }
    for a in [STOP[0], STOP[1], START[0], START[1]] { w.w16(a, 0); }
    let echo = [w.r16(ECHO[0]), w.r16(ECHO[1])];
    for (r, v) in [(0xc6, off), (0xc4, on), (0xcc, echo)] { for s in 0..2 { w.sound_write(r + s as u32, v[s]); } }
}
