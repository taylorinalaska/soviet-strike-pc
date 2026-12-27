//! Differential testing: run an original function and its native replacement from the
//! same state and compare every byte they leave behind.
use crate::{Hook, Machine};
use std::{cell::RefCell, collections::{BTreeMap, HashMap}};

#[derive(Default, Clone)]
pub struct Stat { pub name: &'static str, pub calls: u64, pub skipped: u64, pub bad: u64, pub first: Option<String> }
/// How a native function is checked.
#[derive(Clone, Copy)]
pub struct Native { pub addr: u32, pub name: &'static str, pub f: Hook, pub returns: bool }

thread_local! {
    static TABLE: RefCell<HashMap<u32, Native>> = Default::default();
    static UNUSED: std::cell::Cell<Option<fn(&Machine, u32) -> bool>> = const { std::cell::Cell::new(None) };
    static LIBRARY: std::cell::Cell<Option<fn(&mut Machine, u32) -> u64>> = const { std::cell::Cell::new(None) };
    static STATS: RefCell<BTreeMap<u32, Stat>> = Default::default();
}
/// Tell the comparison which RAM addresses hold values that are written but never read.
pub fn ignore_unused(f: fn(&Machine, u32) -> bool) { UNUSED.with(|u| u.set(Some(f))); }
pub fn stats() -> BTreeMap<u32, Stat> { STATS.with(|s| s.borrow().clone()) }

/// Record a library call, or run it when nothing is recording.
fn library(m: &mut Machine) {
    let addr = m.hook_addr;
    if m.recorded.is_none() { m.give_up_if_trial(); return run_original(m, addr); }
    let a = [m.r[4], m.r[5], m.r[6], m.r[7]];
    m.r[2] = 0;
    let hash = LIBRARY.with(|l| l.get()).map_or(0, |f| f(m, addr));
    if m.recorded.as_ref().unwrap().len() > 100_000 { m.give_up_if_trial(); } // waits for something only an interrupt can end
    m.recorded.as_mut().unwrap().push((addr, a, hash));
}

impl Machine {
    /// Functions that reach the hardware. When a native function uses them, both versions are also
    /// run with these recorded, and the recordings compared. `imitate` does what later code relies
    /// on, sets v0, and returns a hash of the arguments that count and the data they point at.
    pub fn record_library(&mut self, list: &[u32], imitate: fn(&mut Machine, u32) -> u64) {
        LIBRARY.with(|l| l.set(Some(imitate)));
        for a in list { self.hooks.insert(*a, library); }
        LIBRARY_LIST.with(|l| l.borrow_mut().extend(list));
    }
    /// Replace original functions with native ones, without checking.
    pub fn install(&mut self, list: &[Native]) { for n in list { self.hooks.insert(n.addr, n.f); } }
    /// Check every call: the original's result is kept, the native one is only compared.
    pub fn install_checked(&mut self, list: &[Native]) {
        for n in list {
            TABLE.with(|t| t.borrow_mut().insert(n.addr, *n));
            STATS.with(|s| s.borrow_mut().insert(n.addr, Stat { name: n.name, ..Default::default() }));
            self.hooks.insert(n.addr, check);
        }
    }
    /// The drawing library: see `check_drawing`.
    pub fn install_drawing(&mut self, list: &[Native]) { self.install_checked(list); for n in list { self.hooks.insert(n.addr, check_drawing); } }
    /// Functions that work in another way than the original's: see `check_replaced`.
    pub fn install_sound(&mut self, list: &[Native]) { self.install_checked(list); for n in list { self.hooks.insert(n.addr, check_sound); } }
    pub fn install_replaced(&mut self, list: &[Native]) {
        self.install_checked(list);
        for n in list { self.hooks.insert(n.addr, check_replaced); }
    }
    fn undo(&mut self, j: &[(u32, u8)]) {
        for &(a, v) in j.iter().rev() { if a < 0x20_0000 { self.ram[a as usize] = v } else { self.scratch[(a & 0x3ff) as usize] = v } }
    }
    fn byte(&self, a: u32) -> u8 { if a < 0x20_0000 { self.ram[a as usize] } else { self.scratch[(a & 0x3ff) as usize] } }
    /// Final value of every byte written, leaving out the dead stack frame and the 16-byte
    /// argument save area the caller reserves for the callee.
    fn effect(&self, j: &[(u32, u8)], sp: u32) -> BTreeMap<u32, u8> {
        let sp = sp & 0x1fff_ffff;
        let mut first = HashMap::new();
        for &(a, old) in j { first.entry(a).or_insert(old); }
        first.into_iter().filter(|(a, old)| !(*a < sp + 16 && *a + 0x2000 > sp) && self.byte(*a) != *old).map(|(a, _)| (a, self.byte(a))).collect()
    }
}

/// Everything but memory that a trial run can change.
struct Regs { r: [u32; 32], hi: u32, lo: u32, pc: u32, npc: u32, ld: (u32, u32), wr: u32, gte: crate::gte::Gte, sr: u32, cyc: u64, nested: u32, armed: Option<(Hook, u32, u32)>, pending: Option<(Hook, u32, u32)> }
impl Regs {
    fn take(m: &Machine) -> Regs { Regs { r: m.r, hi: m.hi, lo: m.lo, pc: m.pc, npc: m.npc, ld: m.ld, wr: m.wr, gte: m.gte.clone(), sr: m.sr, cyc: m.cyc, nested: m.nested, armed: m.hook_armed, pending: m.hook_pending } }
    fn put(&self, m: &mut Machine) {
        (m.r, m.hi, m.lo, m.pc, m.npc, m.ld, m.wr) = (self.r, self.hi, self.lo, self.pc, self.npc, self.ld, self.wr);
        (m.gte, m.sr, m.cyc, m.nested, m.hook_armed, m.hook_pending) = (self.gte.clone(), self.sr, self.cyc, self.nested, self.armed, self.pending);
    }
}
thread_local! { static LIBRARY_LIST: std::cell::RefCell<std::collections::HashSet<u32>> = Default::default(); }
thread_local! { static AGAIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
struct GaveUp;
/// Cycles that the original may run with interrupts held back: two lines of the picture.
const LONG: u64 = 4300;
impl Machine {
    /// Bytes the original itself does not set reliably: it copies parts of structures it never
    /// filled in, so they hold whatever the stack held before. Found by running the original
    /// twice more with different junk in the unused stack and in every new frame. Leaves the machine as it was.
    fn junk_bytes(&mut self, addr: u32, before: &Regs, j2: &[(u32, u8)], sp: u32) -> std::collections::HashSet<u32> {
        let after = Regs::take(self);
        let result: Vec<(u32, u8)> = j2.iter().map(|&(a, _)| (a, self.byte(a))).collect();
        self.undo(j2);
        let (io, dead) = (self.touched_io, ((sp & 0x1f_ffff) as usize - 0x2000)..(sp & 0x1f_ffff) as usize);
        let stack = self.ram[dead.clone()].to_vec();
        let runs = [0x11u8, 0xee].map(|fill| {
            before.put(self);
            self.sr &= !1;
            self.ram[dead.clone()].fill(fill);
            self.frame_fill = Some(fill);
            self.journal = Some(vec![]);
            self.trial = Some(self.cyc + 20_000_000);
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_original(self, addr)));
            self.trial = None;
            self.frame_fill = None;
            self.fault = None;
            let j = self.journal.take().unwrap();
            let e = self.effect(&j, sp);
            self.undo(&j);
            e
        });
        self.ram[dead].copy_from_slice(&stack);
        self.undo(&result); // puts the kept result back
        after.put(self);
        self.touched_io = io;
        let [x, y] = runs;
        x.keys().chain(y.keys()).filter(|a| x.get(a) != y.get(a)).copied().collect()
    }
    /// Who wrote the first differing word in each version: (program counter, return address, byte).
    fn who_wrote(&mut self, n: &Native, before: &Regs, j2: &[(u32, u8)], word: u32) -> String {
        let after = Regs::take(self);
        let result: Vec<(u32, u8)> = j2.iter().map(|&(a, _)| (a, self.byte(a))).collect();
        self.undo(j2);
        let io = self.touched_io;
        let mut out = String::new();
        for native in [true, false] {
            before.put(self);
            self.sr &= !1;
            self.journal = Some(vec![]);
            self.watch = Some((word, vec![]));
            self.trial = Some(self.cyc + 20_000_000);
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| if native { (n.f)(self) } else { run_original(self, n.addr) }));
            self.trial = None;
            let list = self.watch.take().unwrap().1;
            out += if native { "native writes" } else { " original writes" };
            for (pc, ra, a) in list.iter().filter(|w| w.2 & 3 == word & 3).rev().take(4) { out += &format!(" {pc:x}<{ra:x}:{a:x}"); }
            let j = self.journal.take().unwrap();
            self.undo(&j);
        }
        self.undo(&result);
        after.put(self);
        self.touched_io = io;
        out
    }
    /// Whether native code runs only to be compared with the original.
    pub fn comparing(&self) -> bool { self.trial.is_some() }
    pub(crate) fn give_up_if_trial(&mut self) { if self.trial.is_some() { std::panic::resume_unwind(Box::new(GaveUp)); } }
}

/// Run the native version as a trial and undo it, then run the original, whose result stands.
/// If the trial reaches the hardware, only the original runs and the call counts as skipped.
/// Checked functions may call other checked functions: those are checked during the original's run.
fn check(m: &mut Machine) {
    if m.recorded.is_some() && LIBRARY_LIST.with(|l| l.borrow().contains(&m.hook_addr)) { return library(m); }
    let addr = m.hook_addr; // hooks take no address, so the call site says which one this is
    // While a long function runs again, what it calls has been compared, but not what interrupts call (they run with interrupts off).
    let again = AGAIN.with(|a| a.get());
    if m.trial.is_some() || again && m.sr & 1 != 0 { run_original(m, addr); return; }
    let n = TABLE.with(|t| t.borrow()[&addr]);
    let before = Regs::take(m);
    let (sp, tick, outer, outer_io) = (m.r[29], m.next_tick, m.journal.take(), m.touched_io);
    m.sr &= !1; // no interrupts while comparing
    m.next_tick = u64::MAX;
    m.journal = Some(vec![]);
    m.trial = Some(m.cyc + 20_000_000);
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (n.f)(m)));
    m.trial = None;
    let one = Trial::take(m, sp);
    m.undo(&one.j);
    before.put(m);
    let mut why = String::new();
    let mut skipped = false;
    match done {
        Err(e) if e.is::<GaveUp>() => {
            // Hardware work: compare with the library recorded, then let the original run for real,
            // with interrupts, keeping any outer journal.
            skipped = match recorded_check(m, &n, &before, sp) { Some(w) => { why = w; false } None => true };
            before.put(m);
            (m.next_tick, m.journal, m.touched_io) = (tick, outer, true);
            run_original(m, addr);
        }
        Err(e) => std::panic::resume_unwind(e),
        Ok(()) => {
            m.sr &= !1;
            m.journal = Some(vec![]);
            m.touched_io = false;
            run_original(m, addr);
            let j2 = m.journal.take().unwrap();
            if m.touched_io { why += "original used hardware, native did not; "; }
            why += &verdict(m, &n, &before, &one, &j2);
            m.next_tick = tick;
            if outer.is_none() && m.cyc - before.cyc > LONG {
                // Interrupts would have come in this time and been lost, so run it again with them.
                m.undo(&j2);
                before.put(m);
                (m.journal, m.touched_io) = (outer, outer_io);
                AGAIN.with(|a| a.set(true)); // what it calls has been compared
                run_original(m, addr);
                AGAIN.with(|a| a.set(again));
            } else {
                m.sr = before.sr;
                m.touched_io |= outer_io;
                m.journal = outer.map(|mut o| { o.extend(j2); o });
            }
        }
    }
    if m.fault.is_some() { return; } // stopped in the middle
    let r = before.r;
    STATS.with(|s| {
        let mut s = s.borrow_mut(); let s = s.get_mut(&addr).unwrap();
        s.calls += 1;
        s.skipped += skipped as u64;
        if !why.is_empty() { s.bad += 1; if s.first.is_none() { s.first = Some(format!("args {:x} {:x} {:x} {:x}: {why}", r[4], r[5], r[6], r[7])); } }
    });
}
/// Run the native version as a trial and undo it, then run the original with interrupts. The original also
/// writes things that only it needs, so this only asks that all the native version wrote is there, and the result.
fn check_replaced(m: &mut Machine) {
    if m.recorded.is_some() && LIBRARY_LIST.with(|l| l.borrow().contains(&m.hook_addr)) { return library(m); }
    let addr = m.hook_addr;
    if m.trial.is_some() || m.journal.is_some() { m.give_up_if_trial(); return run_original(m, addr); }
    let n = TABLE.with(|t| t.borrow()[&addr]);
    let before = Regs::take(m);
    let (sp, tick, io) = (m.r[29], m.next_tick, m.touched_io);
    m.sr &= !1;
    m.next_tick = u64::MAX;
    m.journal = Some(vec![]);
    m.trial = Some(m.cyc + 200_000_000);
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (n.f)(m)));
    m.trial = None;
    let one = Trial::take(m, sp);
    m.undo(&one.j);
    before.put(m);
    (m.next_tick, m.touched_io) = (tick, io);
    if let Err(e) = &done { if !e.is::<GaveUp>() { std::panic::resume_unwind(done.unwrap_err()); } }
    run_original(m, addr);
    if m.fault.is_some() { return; }
    let mut why = String::new();
    // With a function to call at the end, the original only starts the read here.
    let later = addr == 0x8001_e070 && before.r[7] != 0;
    if done.is_ok() && !later {
        for (a, v) in one.e.iter().filter(|(a, v)| m.byte(**a) != **v).take(4) { why += &format!("[{a:x}] want {:02x} got {v:02x}; ", m.byte(*a)); }
        if n.returns && one.v != m.r[2] { why += &format!("v0 want {:x} got {:x}; ", m.r[2], one.v); }
    }
    STATS.with(|s| {
        let mut s = s.borrow_mut(); let s = s.get_mut(&addr).unwrap();
        s.calls += 1;
        s.skipped += (done.is_err() || later) as u64;
        if !why.is_empty() { s.bad += 1; let r = before.r; if s.first.is_none() { s.first = Some(format!("args {:x} {:x} {:x} {:x}: {why}", r[4], r[5], r[6], r[7])); } }
    });
}
/// Compare drawing functions: run the native one on the graphics chip, put everything back, run the original, wait until it is done,
/// and compare the chip, the memory the native one wrote, and the result.
fn check_drawing(m: &mut Machine) {
    const DRAW_SYNC: u32 = 0x8005_d5ec;
    const PIXELS_SYNC: u32 = 0x8007_2868;
    let addr = m.hook_addr;
    if m.trial.is_some() || addr == DRAW_SYNC { return run_original(m, addr); }
    let n = TABLE.with(|t| t.borrow()[&addr]);
    let before = Regs::take(m);
    let sp = m.r[29];
    m.call_guest(DRAW_SYNC, &[0]);
    before.put(m);
    let (old, tick) = (m.gpu.clone(), m.next_tick);
    m.next_tick = u64::MAX;
    m.journal = Some(vec![]);
    m.trial = Some(m.cyc + 200_000_000);
    (n.f)(m);
    m.trial = None;
    let one = Trial::take(m, sp);
    let new = std::mem::replace(&mut m.gpu, old);
    m.undo(&one.j);
    before.put(m);
    m.next_tick = tick;
    // Interrupts show pictures and send textures; they wait until this is compared.
    let on = m.sr & 1;
    m.sr &= !1;
    run_original(m, addr);
    let v0 = m.r[2];
    m.call_guest(if addr == 0x8007_2828 { PIXELS_SYNC } else { DRAW_SYNC }, &[0]);
    m.r[2] = v0;
    m.sr |= on;
    if m.fault.is_some() { return; }
    let mut why = new.differs(&m.gpu).map_or(String::new(), |s| format!("native / original: {s}; "));
    for (a, v) in one.e.iter().filter(|(a, v)| m.byte(**a) != **v).take(4) { why += &format!("[{a:x}] want {:02x} got {v:02x}; ", m.byte(*a)); }
    if n.returns && one.v != v0 { why += &format!("v0 want {v0:x} got {:x}; ", one.v); }
    STATS.with(|s| {
        let mut s = s.borrow_mut(); let s = s.get_mut(&addr).unwrap();
        s.calls += 1;
        if !why.is_empty() { s.bad += 1; let r = before.r; if s.first.is_none() { s.first = Some(format!("args {:x} {:x} {:x} {:x}: {why}", r[4], r[5], r[6], r[7])); } }
    });
}
/// Compare sound functions the same way, by the sound chip. It plays nothing meanwhile.
fn check_sound(m: &mut Machine) {
    let addr = m.hook_addr;
    if m.trial.is_some() { return run_original(m, addr); }
    let n = TABLE.with(|t| t.borrow()[&addr]);
    let before = Regs::take(m);
    let sp = m.r[29];
    let (old, tick, sample) = (m.spu.clone(), m.next_tick, m.next_sample);
    m.next_tick = u64::MAX;
    m.journal = Some(vec![]);
    m.trial = Some(m.cyc + 200_000_000);
    (n.f)(m);
    m.trial = None;
    let one = Trial::take(m, sp);
    let new = std::mem::replace(&mut m.spu, old);
    m.undo(&one.j);
    before.put(m);
    m.next_tick = tick;
    m.next_sample = u64::MAX;
    let on = m.sr & 1;
    m.sr &= !1;
    run_original(m, addr);
    m.next_sample = sample;
    m.sr |= on;
    if m.fault.is_some() { return; }
    let mut why = new.differs(&m.spu).map_or(String::new(), |s| format!("native / original: {s}; "));
    for (a, v) in one.e.iter().filter(|(a, v)| m.byte(**a) != **v).take(4) { why += &format!("[{a:x}] want {:02x} got {v:02x}; ", m.byte(*a)); }
    if n.returns && one.v != m.r[2] { why += &format!("v0 want {:x} got {:x}; ", m.r[2], one.v); }
    STATS.with(|s| {
        let mut s = s.borrow_mut(); let s = s.get_mut(&addr).unwrap();
        s.calls += 1;
        if !why.is_empty() { s.bad += 1; let r = before.r; if s.first.is_none() { s.first = Some(format!("args {:x} {:x} {:x} {:x}: {why}", r[4], r[5], r[6], r[7])); } }
    });
}
/// What a trial run of the native version did.
struct Trial { j: Vec<(u32, u8)>, e: BTreeMap<u32, u8>, v: u32, g: crate::gte::Gte }
impl Trial { fn take(m: &mut Machine, sp: u32) -> Trial { let j = m.journal.take().unwrap(); Trial { e: m.effect(&j, sp), j, v: m.r[2], g: m.gte.clone() } } }

/// Differences between a native trial and the original, which has just run and left journal `j2`.
fn verdict(m: &mut Machine, n: &Native, before: &Regs, one: &Trial, j2: &[(u32, u8)]) -> String {
    let sp = before.r[29];
    let e2 = m.effect(j2, sp);
    let mut why = String::new();
    let junk = if one.e == e2 { Default::default() } else { m.junk_bytes(n.addr, before, j2, sp) };
    // Pointers to temporary data on the stack may differ; the data is gone after the call.
    let mut old = HashMap::new();
    for &(a, v) in one.j.iter().chain(j2) { old.entry(a).or_insert(v); }
    let word = |e: &BTreeMap<u32, u8>, a: u32| (0..4).fold(0u32, |w, k| { let b = (a & !3) + k; w | (*e.get(&b).or(old.get(&b)).unwrap_or(&m.byte(b)) as u32) << (8 * k) });
    let temporary = |v: u32| { let (v, sp) = (v & 0x1fff_ffff, sp & 0x1fff_ffff); v < sp && v + 0x2000 > sp };
    // The harness's own return address is not a value the game ever sees.
    let differs = |a: &u32| !junk.contains(a) && word(&e2, *a) != crate::cpu::STOP && !UNUSED.with(|f| f.get().is_some_and(|f| f(m, *a))) && !(temporary(word(&one.e, *a)) && temporary(word(&e2, *a)));
    let want: Vec<_> = e2.iter().filter(|(a, v)| one.e.get(a) != Some(v) && differs(a)).take(4).collect();
    let first = want.first().map(|w| *w.0);
    let extra: Vec<_> = one.e.iter().filter(|(a, _)| !e2.contains_key(a) && differs(a)).take(4).collect();
    for (a, v) in want { why += &format!("[{a:x}] want {v:02x} got {:02x?}; ", one.e.get(a)); }
    for (a, v) in &extra { why += &format!("[{a:x}] extra write {v:02x}; "); }
    let first = first.or(extra.first().map(|w| *w.0));
    if n.returns && one.v != m.r[2] { why += &format!("v0 want {:x} got {:x}; ", m.r[2], one.v); }
    // The transform matrix, offsets and screen distance stay set for later code.
    for k in (0..8).chain(24..27) { if one.g.read_ctrl(k) != m.gte.read_ctrl(k) { why += &format!("gte{k} want {:x} got {:x}; ", m.gte.read_ctrl(k), one.g.read_ctrl(k)); } }
    if let (Some(a), true) = (first, STATS.with(|s| s.borrow()[&n.addr].first.is_none())) { why += &m.who_wrote(n, before, j2, a); }
    why
}
/// Compare with library calls recorded. Leaves memory as it was; None if that was not enough.
fn recorded_check(m: &mut Machine, n: &Native, before: &Regs, sp: u32) -> Option<String> {
    let io = m.touched_io;
    let run = |m: &mut Machine, native: bool| {
        before.put(m);
        m.sr &= !1;
        m.next_tick = u64::MAX;
        m.recorded = Some(vec![]);
        m.journal = Some(vec![]);
        m.trial = Some(m.cyc + 40_000_000);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| if native { (n.f)(m) } else { run_original(m, n.addr) }));
        m.trial = None;
        if let Err(e) = r { if !e.is::<GaveUp>() { std::panic::resume_unwind(e); } let j = m.journal.take().unwrap(); m.undo(&j); m.recorded = None; return None; }
        Some((Trial::take(m, sp), m.recorded.clone().unwrap()))
    };
    let result = (|| {
        let (one, calls1) = run(m, true)?;
        m.undo(&one.j);
        let (two, calls2) = run(m, false)?;
        let mut why = String::new();
        if let Some(k) = (0..calls1.len().max(calls2.len())).find(|&k| calls1.get(k).map(|c| (c.0, c.2)) != calls2.get(k).map(|c| (c.0, c.2))) { why += &format!("library call {k}: want {:x?} got {:x?}; ", calls2.get(k), calls1.get(k)); }
        why += &verdict(m, n, before, &one, &two.j);
        m.undo(&two.j);
        Some(why)
    })();
    m.recorded = None;
    m.touched_io = io;
    before.put(m);
    result
}
fn run_original(m: &mut Machine, addr: u32) {
    let a = [m.r[4], m.r[5], m.r[6], m.r[7]];
    m.call_guest(addr, &a);
}
