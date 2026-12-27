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
    static STATS: RefCell<BTreeMap<u32, Stat>> = Default::default();
    static TARGET: RefCell<u32> = const { RefCell::new(0) };
}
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

fn check(m: &mut Machine) {
    // The interpreter calls hooks without an address, so the call site tells us which one.
    let addr = m.hook_addr;
    let n = TABLE.with(|t| t.borrow()[&addr]);
    let nested = TARGET.with(|t| std::mem::replace(&mut *t.borrow_mut(), addr)) != 0;
    if nested { // inside another comparison: just run the original
        run_original(m, addr);
        return;
    }
    let (r, hi, lo, gte, sr, cyc, tick) = (m.r, m.hi, m.lo, m.gte.clone(), m.sr, m.cyc, m.next_tick);
    m.sr &= !1; // no interrupts while comparing
    m.next_tick = u64::MAX;
    m.touched_io = false;
    // Native first, then undo it, then the original, whose result stands.
    m.journal = Some(vec![]);
    (n.f)(m);
    let j1 = m.journal.take().unwrap();
    let (e1, v1, io1, g1) = (m.effect(&j1, r[29]), m.r[2], m.touched_io, m.gte.clone());
    m.undo(&j1);
    (m.r, m.hi, m.lo, m.gte) = (r, hi, lo, gte);
    m.touched_io = false;
    m.journal = Some(vec![]);
    run_original(m, addr);
    let j2 = m.journal.take().unwrap();
    let e2 = m.effect(&j2, r[29]);
    let io = io1 || m.touched_io;
    let mut why = String::new();
    if e1 != e2 {
        for (a, v) in e2.iter().filter(|(a, v)| e1.get(a) != Some(v)).take(4) { why += &format!("[{a:x}] want {v:02x} got {:?}; ", e1.get(a)); }
        for (a, v) in e1.iter().filter(|(a, _)| !e2.contains_key(a)).take(4) { why += &format!("[{a:x}] extra write {v:02x}; "); }
    }
    if n.returns && v1 != m.r[2] { why += &format!("v0 want {:x} got {v1:x}; ", m.r[2]); }
    let _ = g1;
    m.sr = sr;
    m.next_tick = tick.max(cyc);
    TARGET.with(|t| *t.borrow_mut() = 0);
    STATS.with(|s| {
        let mut s = s.borrow_mut(); let s = s.get_mut(&addr).unwrap();
        s.calls += 1;
        if io { s.skipped += 1; return; }
        if !why.is_empty() { s.bad += 1; if s.first.is_none() { s.first = Some(format!("args {:x} {:x} {:x} {:x}: {why}", r[4], r[5], r[6], r[7])); } }
    });
}
fn run_original(m: &mut Machine, addr: u32) {
    let a = [m.r[4], m.r[5], m.r[6], m.r[7]];
    m.call_guest(addr, &a);
}
