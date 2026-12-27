//! R3000A interpreter with branch and load delay slots.
use crate::Machine;

/// Return address that ends a call made from outside the guest.
pub(crate) const STOP: u32 = 0x1fbf_fff0;
impl Machine {
    #[inline] fn set(&mut self, i: u32, v: u32) { self.r[i as usize] = v; self.r[0] = 0; self.wr = i; }

    pub fn step(&mut self) {
        if self.cyc >= self.next_tick { self.tick(); }
        if self.istat & self.imask != 0 && self.sr & 0x401 == 0x401 && self.npc == self.pc.wrapping_add(4) {
            self.commit_load();
            self.interrupt();
        }
        let pc = self.pc;
        // The original steers by a heading it never set when a vehicle has nothing to turn to (0x8004a044).
        // While comparing it gets the value it had whenever seen, so that the result is defined.
        if pc == 0x8004_a080 && self.journal.is_some() { let sp = self.r[29]; self.write32(sp + 0x20, 0); }
        let ph = pc & 0x1fff_ffff;
        if ph < 0x100 && matches!(ph, 0xa0 | 0xb0 | 0xc0) { self.commit_load(); self.bios_call(ph); return; }
        if ph >= 0x80_0000 || pc & 3 != 0 { self.fail(format!("bad pc {pc:08x} ra {:08x}", self.r[31])); return; }
        let o = (ph & 0x1f_fffc) as usize;
        let i = u32::from_le_bytes(self.ram[o..o + 4].try_into().unwrap());
        self.pc = self.npc;
        self.npc = self.npc.wrapping_add(4);
        let began = self.cyc;
        self.cyc += 1;
        let pend = std::mem::replace(&mut self.ld, (0, 0));
        self.wr = 0;
        self.exec(pc, i, pend);
        if self.pace != 0 && self.cyc > began {
            let t = (self.cyc - began) * self.pace as u64 + self.pace_rest;
            self.cyc = began + t / 100;
            self.pace_rest = t % 100;
        }
        if pend.0 != 0 && pend.0 != self.wr && pend.0 != self.ld.0 { self.r[pend.0 as usize] = pend.1; }
    }
    pub(crate) fn commit_load(&mut self) {
        let (r, v) = std::mem::replace(&mut self.ld, (0, 0));
        if r != 0 { self.r[r as usize] = v; }
    }
    pub(crate) fn fail(&mut self, s: String) { if self.fault.is_none() { self.fault = Some(s); } }
    #[inline] fn branch(&mut self, pc: u32, imm: u32) { self.npc = pc.wrapping_add(4).wrapping_add(imm << 2); }
    fn call(&mut self, pc: u32, target: u32, link: u32) {
        self.set(link, pc.wrapping_add(8));
        self.npc = target;
        if let Some(t) = &mut self.trace { *t.entry(target).or_default() += 1; }
        if !self.hooks.is_empty() {
            let key = self.hook_key(target);
            if let Some(h) = self.hooks.get(&key).copied() {
                // Run the delay slot, then the native replacement, then return to the caller.
                let ret = pc.wrapping_add(8);
                self.hook_pending = Some((h, ret, key));
            }
        }
    }
    /// Both programs' overlays load at the same place; the first word there is their number.
    /// Functions of the front end's overlay are listed without the top bit (0x0009_7f44 and up).
    fn hook_key(&self, addr: u32) -> u32 { if addr >= 0x8009_7f44 && self.ram_r32(0x8009_7f44) != 5 { addr & 0x1fff_ffff } else { addr } }
    /// Call a function the way the game would: the native replacement if there is one.
    pub fn call_any(&mut self, addr: u32, args: &[u32]) -> u32 {
        let key = self.hook_key(addr | 0x8000_0000);
        let native = if self.trial.is_some() && self.recorded.is_none() { None } else { self.hooks.get(&key).copied() };
        let Some(h) = native else { let v = self.call_guest(addr, args); self.leave_if_stopped(); return v; };
        for (i, a) in args.iter().take(4).enumerate() { self.r[4 + i] = *a; }
        self.hook_addr = key;
        h(self);
        self.leave_if_stopped();
        self.r[2]
    }
    /// Native code may loop until original code or an interrupt changes something. Once the machine
    /// has stopped nothing changes any more, so leave all native code at once; `run_frame` catches this.
    fn leave_if_stopped(&self) { if self.fault.is_some() && self.trial.is_none() { std::panic::resume_unwind(Box::new(crate::Stopped)); } }
    /// Call guest code from the host and run it to completion.
    pub fn call_guest(&mut self, addr: u32, args: &[u32]) -> u32 {
        let save = (self.pc, self.npc, self.r[31]);
        for (i, a) in args.iter().take(4).enumerate() { self.r[4 + i] = *a; }
        self.r[31] = STOP;
        let addr = addr | 0x8000_0000;
        self.pc = addr;
        self.npc = addr.wrapping_add(4);
        self.nested += 1;
        let mut frame = self.frame;
        while self.pc != STOP && self.fault.is_none() {
            self.step();
            if self.frame != frame { frame = self.frame; self.between_frames(); }
            if self.trial.is_some_and(|end| self.cyc > end) { self.give_up_if_trial(); }
        }
        self.nested -= 1;
        // A trial with made-up answers from the library may go astray; that says nothing about the game.
        if self.trial.is_some() && self.fault.is_some() { self.fault = None; self.give_up_if_trial(); }
        self.commit_load();
        (self.pc, self.npc, self.r[31]) = save;
        self.r[2]
    }

    fn exec(&mut self, pc: u32, i: u32, pend: (u32, u32)) {
        let (rs, rt, rd, sh) = (i >> 21 & 31, i >> 16 & 31, i >> 11 & 31, i >> 6 & 31);
        let (s, t) = (self.r[rs as usize], self.r[rt as usize]);
        let imm = i as i16 as i32 as u32;
        let zi = i & 0xffff;
        let ea = s.wrapping_add(imm);
        macro_rules! align { ($m:expr) => { if ea & $m != 0 { self.fail(format!("unaligned access {ea:08x} at {pc:08x}")); return; } } }
        match i >> 26 {
            0 => match i & 63 {
                0 => self.set(rd, t << sh),
                2 => self.set(rd, t >> sh),
                3 => self.set(rd, (t as i32 >> sh) as u32),
                4 => self.set(rd, t << (s & 31)),
                6 => self.set(rd, t >> (s & 31)),
                7 => self.set(rd, (t as i32 >> (s & 31)) as u32),
                8 => self.npc = s,
                9 => self.call(pc, s, rd),
                12 => { self.syscall(); self.note_sr(); }
                13 => self.fail(format!("break {:x} at {pc:08x} ra {:08x}", i >> 6 & 0xfffff, self.r[31])),
                16 => self.set(rd, self.hi),
                17 => self.hi = s,
                18 => self.set(rd, self.lo),
                19 => self.lo = s,
                24 => { let p = (s as i32 as i64 * t as i32 as i64) as u64; self.lo = p as u32; self.hi = (p >> 32) as u32; self.cyc += 6; }
                25 => { let p = s as u64 * t as u64; self.lo = p as u32; self.hi = (p >> 32) as u32; self.cyc += 6; }
                26 => {
                    let (n, d) = (s as i32, t as i32);
                    if d == 0 { self.lo = if n >= 0 { !0 } else { 1 }; self.hi = s; }
                    else { self.lo = n.wrapping_div(d) as u32; self.hi = n.wrapping_rem(d) as u32; }
                    self.cyc += 30;
                }
                27 => { if t == 0 { self.lo = !0; self.hi = s } else { self.lo = s / t; self.hi = s % t } self.cyc += 30; }
                32 | 33 => self.set(rd, s.wrapping_add(t)),
                34 | 35 => self.set(rd, s.wrapping_sub(t)),
                36 => self.set(rd, s & t),
                37 => self.set(rd, s | t),
                38 => self.set(rd, s ^ t),
                39 => self.set(rd, !(s | t)),
                42 => self.set(rd, ((s as i32) < t as i32) as u32),
                43 => self.set(rd, (s < t) as u32),
                f => self.fail(format!("bad special {f} at {pc:08x}")),
            },
            1 => {
                let take = if rt & 1 == 0 { (s as i32) < 0 } else { s as i32 >= 0 };
                if rt & 0x1e == 0x10 {
                    if take { self.call(pc, pc.wrapping_add(4).wrapping_add(imm << 2), 31); } else { self.set(31, pc.wrapping_add(8)); }
                } else if take { self.branch(pc, imm); }
            }
            2 => self.npc = (pc & 0xf000_0000) | (i & 0x3ff_ffff) << 2,
            3 => self.call(pc, (pc & 0xf000_0000) | (i & 0x3ff_ffff) << 2, 31),
            4 => if s == t { self.branch(pc, imm) },
            5 => if s != t { self.branch(pc, imm) },
            6 => if s as i32 <= 0 { self.branch(pc, imm) },
            7 => if s as i32 > 0 { self.branch(pc, imm) },
            9 if rs == 29 && rt == 29 && self.frame_fill.is_some() && (imm as i32) < 0 => {
                // Testing for use of unset stack data: every new frame starts as junk.
                let (lo, hi) = ((ea & 0x1f_ffff) as usize, (s & 0x1f_ffff) as usize);
                let fill = self.frame_fill.unwrap();
                self.ram[lo..hi].fill(fill);
                self.set(rt, ea);
            }
            8 | 9 => self.set(rt, ea),
            10 => self.set(rt, ((s as i32) < imm as i32) as u32),
            11 => self.set(rt, (s < imm) as u32),
            12 => self.set(rt, s & zi),
            13 => self.set(rt, s | zi),
            14 => self.set(rt, s ^ zi),
            15 => self.set(rt, zi << 16),
            16 => match rs {
                0 => { let v = match rd { 12 => self.sr, 13 => self.cause | if self.istat & self.imask != 0 { 0x400 } else { 0 }, 14 => self.epc, 15 => 2, _ => 0 }; self.ld = (rt, v); }
                4 => match rd { 12 => { self.sr = t; self.note_sr(); } 13 => self.cause = t & 0x300, 14 => self.epc = t, _ => {} },
                16 => self.sr = self.sr & !0xf | self.sr >> 2 & 0xf,
                _ => self.fail(format!("bad cop0 at {pc:08x}")),
            },
            18 => if i >> 25 & 1 != 0 { self.cyc += self.gte.command(i) } else { match rs {
                0 => self.ld = (rt, self.gte.read_data(rd as usize)),
                2 => self.ld = (rt, self.gte.read_ctrl(rd as usize)),
                4 => self.gte.write_data(rd as usize, t),
                6 => self.gte.write_ctrl(rd as usize, t),
                _ => self.fail(format!("bad cop2 at {pc:08x}")),
            } },
            32 => { let v = self.read8(ea) as i8 as i32 as u32; self.ld = (rt, v) }
            33 => { align!(1); let v = self.read16(ea) as i16 as i32 as u32; self.ld = (rt, v) }
            35 => { align!(3); let v = self.read32(ea); self.ld = (rt, v) }
            36 => { let v = self.read8(ea) as u32; self.ld = (rt, v) }
            37 => { align!(1); let v = self.read16(ea) as u32; self.ld = (rt, v) }
            34 | 38 => {
                let cur = if pend.0 == rt { pend.1 } else { t };
                let w = self.read32(ea & !3);
                let n = (ea & 3) * 8;
                let v = if i >> 26 == 34 { let k = 24 - n; w << k | cur & ((1u64 << k) - 1) as u32 }
                    else { w >> n | cur & !(!0u32 >> n) };
                self.ld = (rt, v)
            }
            40 => self.write8(ea, t as u8),
            41 => { align!(1); self.write16(ea, t as u16) }
            43 => { align!(3); self.write32(ea, t) }
            42 => { let a = ea & !3; let k = 24 - (ea & 3) * 8; let m = self.read32(a); self.write32(a, t >> k | m & !(!0u32 >> k)) }
            46 => { let a = ea & !3; let n = (ea & 3) * 8; let m = self.read32(a); self.write32(a, t << n | m & ((1u64 << n) - 1) as u32) }
            50 => { align!(3); let v = self.read32(ea); self.gte.write_data(rt as usize, v) }
            58 => { align!(3); let v = self.gte.read_data(rt as usize); self.write32(ea, v) }
            o => self.fail(format!("bad opcode {o} at {pc:08x} ra {:08x}", self.r[31])),
        }
        // A hooked call: this instruction was its delay slot.
        if let Some((h, ret, at)) = self.hook_armed.take() {
            if pend.0 != 0 && pend.0 != self.wr { self.r[pend.0 as usize] = pend.1; }
            self.commit_load();
            self.hook_addr = at;
            h(self);
            self.pc = ret;
            self.npc = ret.wrapping_add(4);
        }
        self.hook_armed = self.hook_pending.take();
    }
}
