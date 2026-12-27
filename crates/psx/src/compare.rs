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
    static STATS: RefCell<BTreeMap<u32, Stat>> = Default::default();
}
/// Tell the comparison which RAM addresses hold values that are written but never read.
pub fn ignore_unused(f: fn(&Machine, u32) -> bool) { UNUSED.with(|u| u.set(Some(f))); }
pub fn stats() -> BTreeMap<u32, Stat> { STATS.with(|s| s.borrow().clone()) }

impl Machine {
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
struct Regs { r: [u32; 32], hi: u32, lo: u32, pc: u32, npc: u32, ld: (u32, u32), wr: u32, gte: crate::gte::Gte, sr: u32, cyc: u64, armed: Option<(Hook, u32, u32)>, pending: Option<(Hook, u32, u32)> }
impl Regs {
    fn take(m: &Machine) -> Regs { Regs { r: m.r, hi: m.hi, lo: m.lo, pc: m.pc, npc: m.npc, ld: m.ld, wr: m.wr, gte: m.gte.clone(), sr: m.sr, cyc: m.cyc, armed: m.hook_armed, pending: m.hook_pending } }
    fn put(&self, m: &mut Machine) {
        (m.r, m.hi, m.lo, m.pc, m.npc, m.ld, m.wr) = (self.r, self.hi, self.lo, self.pc, self.npc, self.ld, self.wr);
        (m.gte, m.sr, m.cyc, m.hook_armed, m.hook_pending) = (self.gte.clone(), self.sr, self.cyc, self.armed, self.pending);
    }
}
struct GaveUp;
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
    pub(crate) fn give_up_if_trial(&mut self) { if self.trial.is_some() { std::panic::resume_unwind(Box::new(GaveUp)); } }
}

/// Run the native version as a trial and undo it, then run the original, whose result stands.
/// If the trial reaches the hardware, only the original runs and the call counts as skipped.
/// Checked functions may call other checked functions: those are checked during the original's run.
fn check(m: &mut Machine) {
    let addr = m.hook_addr; // hooks take no address, so the call site says which one this is
    if m.trial.is_some() { run_original(m, addr); return; }
    let n = TABLE.with(|t| t.borrow()[&addr]);
    let before = Regs::take(m);
    let (sp, tick, outer, outer_io) = (m.r[29], m.next_tick, m.journal.take(), m.touched_io);
    m.sr &= !1; // no interrupts while comparing
    m.next_tick = u64::MAX;
    m.journal = Some(vec![]);
    m.trial = Some(m.cyc + 20_000_000);
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (n.f)(m)));
    m.trial = None;
    let j1 = m.journal.take().unwrap();
    let (e1, v1, g1) = (m.effect(&j1, sp), m.r[2], m.gte.clone());
    m.undo(&j1);
    before.put(m);
    let mut why = String::new();
    let mut skipped = false;
    match done {
        Err(e) if e.is::<GaveUp>() => {
            // Hardware work: let it run for real, with interrupts, keeping any outer journal.
            (m.next_tick, m.journal, m.touched_io) = (tick, outer, true);
            run_original(m, addr);
            skipped = true;
        }
        Err(e) => std::panic::resume_unwind(e),
        Ok(()) => {
            m.sr &= !1;
            m.journal = Some(vec![]);
            m.touched_io = false;
            run_original(m, addr);
            let j2 = m.journal.take().unwrap();
            let e2 = m.effect(&j2, sp);
            if m.touched_io { why += "original used hardware, native did not; "; }
            let junk = if e1 == e2 { Default::default() } else { m.junk_bytes(addr, &before, &j2, sp) };
            // Pointers to temporary data on the stack may differ; the data is gone after the call.
            let mut old = HashMap::new();
            for &(a, v) in j1.iter().chain(&j2) { old.entry(a).or_insert(v); }
            let word = |e: &BTreeMap<u32, u8>, a: u32| (0..4).fold(0u32, |w, k| { let b = (a & !3) + k; w | (*e.get(&b).or(old.get(&b)).unwrap_or(&m.byte(b)) as u32) << (8 * k) });
            let temporary = |v: u32| { let (v, sp) = (v & 0x1fff_ffff, sp & 0x1fff_ffff); v < sp && v + 0x2000 > sp };
            // The harness's own return address is not a value the game ever sees.
            let differs = |a: &u32| !junk.contains(a) && word(&e2, *a) != crate::cpu::STOP && !UNUSED.with(|f| f.get().is_some_and(|f| f(m, *a))) && !(temporary(word(&e1, *a)) && temporary(word(&e2, *a)));
            let want: Vec<_> = e2.iter().filter(|(a, v)| e1.get(a) != Some(v) && differs(a)).take(4).collect();
            let first = want.first().map(|w| *w.0);
            let extra: Vec<_> = e1.iter().filter(|(a, _)| !e2.contains_key(a) && differs(a)).take(4).collect();
            for (a, v) in want { why += &format!("[{a:x}] want {v:02x} got {:02x?}; ", e1.get(a)); }
            for (a, v) in &extra { why += &format!("[{a:x}] extra write {v:02x}; "); }
            let first = first.or(extra.first().map(|w| *w.0));
            if n.returns && v1 != m.r[2] { why += &format!("v0 want {:x} got {v1:x}; ", m.r[2]); }
            // The transform matrix, offsets and screen distance stay set for later code.
            for k in (0..8).chain(24..27) { if g1.read_ctrl(k) != m.gte.read_ctrl(k) { why += &format!("gte{k} want {:x} got {:x}; ", m.gte.read_ctrl(k), g1.read_ctrl(k)); } }
            if let (Some(a), true) = (first, STATS.with(|s| s.borrow()[&addr].first.is_none())) { why += &m.who_wrote(&n, &before, &j2, a); }
            m.sr = before.sr;
            m.next_tick = tick;
            m.touched_io |= outer_io;
            m.journal = outer.map(|mut o| { o.extend(j2); o });
        }
    }
    let r = before.r;
    STATS.with(|s| {
        let mut s = s.borrow_mut(); let s = s.get_mut(&addr).unwrap();
        s.calls += 1;
        s.skipped += skipped as u64;
        if !why.is_empty() { s.bad += 1; if s.first.is_none() { s.first = Some(format!("args {:x} {:x} {:x} {:x}: {why}", r[4], r[5], r[6], r[7])); } }
    });
}
fn run_original(m: &mut Machine, addr: u32) {
    let a = [m.r[4], m.r[5], m.r[6], m.r[7]];
    m.call_guest(addr, &a);
}
