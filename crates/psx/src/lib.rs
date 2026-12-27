//! Reference PS1 machine with a high-level BIOS. Runs the original executable so
//! that native Rust replacements can be compared against it.
pub mod bios;
pub mod compare;
pub mod bus;
pub mod cd;
pub mod cpu;
pub mod gpu;
pub mod gte;
pub mod mdec;
pub mod spu;

pub const CPU_HZ: u64 = 33_868_800;
pub const LINES: u64 = 263;
pub const LINE_CYC: u64 = 2153; // 33868800 / 59.82 / 263
pub type Hook = fn(&mut Machine);

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Machine {
    pub r: [u32; 32],
    pub hi: u32,
    pub lo: u32,
    pub pc: u32,
    pub npc: u32,
    pub sr: u32,
    pub cause: u32,
    pub epc: u32,
    pub(crate) ld: (u32, u32),
    pub(crate) wr: u32,
    pub ram: Vec<u8>,
    pub scratch: Vec<u8>,
    pub gte: gte::Gte,
    pub gpu: gpu::Gpu,
    pub spu: spu::Spu,
    pub cd: cd::Cd,
    pub mdec: mdec::Mdec,
    pub dma: bus::Dma,
    pub timers: [bus::Timer; 3],
    pub istat: u32,
    pub imask: u32,
    pub cyc: u64,
    /// Time each instruction takes, in percent of the normal; 0 is also normal. For timing experiments.
    #[serde(skip)]
    pub pace: u32,
    #[serde(skip)]
    pub(crate) pace_rest: u64,
    pub(crate) next_tick: u64,
    pub(crate) next_line: u64,
    pub(crate) next_sample: u64,
    pub line: u64,
    pub frame: u64,
    pub bios: bios::Bios,
    /// Buttons per port, active high, in the controller's own bit order.
    pub pad: [u16; 2],
    #[serde(skip)]
    pub audio: Vec<[i16; 2]>,
    #[serde(skip)]
    pub hooks: std::collections::HashMap<u32, Hook>,
    #[serde(skip)]
    pub(crate) hook_addr: u32,
    #[serde(skip)]
    pub(crate) hook_pending: Option<(Hook, u32, u32)>,
    #[serde(skip)]
    pub(crate) hook_armed: Option<(Hook, u32, u32)>,
    /// Set when the program did something the machine cannot run.
    pub fault: Option<String>,
    /// Recent changes to the interrupt enable bit: (cycle, pc, ra, sr).
    pub sr_log: std::collections::VecDeque<(u64, u32, u32, u32)>,
    /// While set, every RAM or scratchpad write records (address, old byte) so it can be undone.
    #[serde(skip)]
    pub journal: Option<Vec<(u32, u8)>>,
    /// Set if code under comparison touched a hardware register.
    #[serde(skip)]
    pub touched_io: bool,
    /// Trial run of a native function: give up (by unwinding) on any hardware or BIOS access,
    /// or once this cycle count is passed.
    #[serde(skip)]
    pub trial: Option<u64>,
    /// While set, new stack frames are filled with this byte.
    #[serde(skip)]
    pub frame_fill: Option<u8>,
    /// Debugging: writes to this RAM word are listed as (program counter, return address, value).
    #[serde(skip)]
    pub watch: Option<(u32, Vec<(u32, u32, u32)>)>,
    /// While set, graphics library calls are recorded here instead of being run:
    /// (function, arguments, hash of the data they point at).
    #[serde(skip)]
    pub recorded: Option<Vec<(u32, [u32; 4], u64)>>,
    #[serde(skip)]
    pub trace: Option<std::collections::HashMap<u32, u64>>,
    /// Work between frames: input, picture, sound. Native code may call original code that waits
    /// for buttons over many frames, so this also runs in the middle of such calls.
    #[serde(skip)]
    pub between: Option<Box<dyn FnMut(&mut Machine)>>,
    /// Pixels that native code decoded.
    #[serde(skip)]
    pub decoded: std::collections::VecDeque<u8>,
    /// Folder of saved games that native code reads and writes.
    #[serde(skip)]
    pub saves: std::path::PathBuf,
    /// How many calls from native to original code are open. The state can only be saved at 0.
    #[serde(skip)]
    pub nested: u32,
}

/// Unwinds native code after the machine stopped.
pub(crate) struct Stopped;

impl Machine {
    pub fn new(exe: &[u8], disc: cd::Disc) -> Self {
        let w = |o: usize| u32::from_le_bytes(exe[o..o + 4].try_into().unwrap());
        let (pc, dst, len) = (w(0x10), w(0x18), w(0x1c) as usize);
        let mut ram = vec![0u8; 0x20_0000];
        let d = (dst & 0x1f_ffff) as usize;
        ram[d..d + len].copy_from_slice(&exe[0x800..0x800 + len]);
        let mut r = [0; 32];
        r[29] = 0x801f_ff00;
        r[30] = r[29];
        Machine {
            r, hi: 0, lo: 0, pc, npc: pc + 4, sr: 0x4000_0401, cause: 0, epc: 0, ld: (0, 0), wr: 0,
            ram, scratch: vec![0; 1024], gte: Default::default(), gpu: gpu::Gpu::new(), spu: spu::Spu::new(),
            cd: cd::Cd::new(disc), mdec: Default::default(), dma: Default::default(), timers: Default::default(),
            istat: 0, imask: 0, cyc: 0, pace: 0, pace_rest: 0, next_tick: 0, next_line: LINE_CYC, next_sample: 768, line: 0, frame: 0,
            bios: Default::default(), pad: [0; 2], audio: vec![], hooks: Default::default(), hook_addr: 0, hook_pending: None, hook_armed: None, fault: None, sr_log: Default::default(), trace: None, journal: None, touched_io: false, trial: None, frame_fill: None, watch: None, recorded: None, between: None, saves: Default::default(), decoded: Default::default(), nested: 0,
        }
    }
    pub(crate) fn note_sr(&mut self) { if self.sr_log.len() == 12 { self.sr_log.pop_front(); } self.sr_log.push_back((self.cyc, self.pc, self.r[31], self.sr)); }
    pub fn save(&self) -> Vec<u8> { bincode::serialize(self).expect("state") }
    /// Restore a saved state, keeping the disc, hooks, folder of saves and any pending audio.
    pub fn load(&mut self, b: &[u8]) -> Result<(), String> {
        let mut m: Machine = bincode::deserialize(b).map_err(|e| e.to_string())?;
        std::mem::swap(&mut m.cd.disc, &mut self.cd.disc);
        std::mem::swap(&mut m.hooks, &mut self.hooks);
        std::mem::swap(&mut m.saves, &mut self.saves);
        *self = m;
        Ok(())
    }
    /// Run until the next vertical blank, or a fault, then do the work between frames.
    pub fn run_frame(&mut self) {
        let f = self.frame;
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| while self.frame == f && self.fault.is_none() { self.step(); }));
        if let Err(e) = done { if !e.is::<Stopped>() { std::panic::resume_unwind(e); } }
        self.between_frames();
    }
    pub fn between_frames(&mut self) {
        let Some(mut f) = self.between.take() else { return };
        f(self);
        self.between = Some(f);
    }
}
