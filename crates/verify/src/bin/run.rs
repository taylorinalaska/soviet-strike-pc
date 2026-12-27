//! Headless runner: run.exe <project dir> <frames> [shot every N] [out dir] [input script]
//! Env: LOAD=state file to start from, SAVE=state file to write at the end, CDLOG=1.
//! NATIVE=check compares native code with the original; NATIVE=use runs the native code (gameplay states only).
//! Input script: "frame:hexbuttons,..." each held until the next entry.
use psx::{cd::Disc, Machine};
use std::{fs, path::Path};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let root = Path::new(&a[1]);
    let frames: u64 = a[2].parse().unwrap();
    let every: u64 = a.get(3).map_or(0, |s| s.parse().unwrap());
    let out = Path::new(a.get(4).map_or("shots", |s| s.as_str()));
    let keys: Vec<(u64, u16)> = a.get(5).map_or(vec![], |s| s.split(',').filter(|k| !k.is_empty()).map(|k| { let (f, b) = k.split_once(':').unwrap(); (f.parse().unwrap(), u16::from_str_radix(b, 16).unwrap()) }).collect());
    fs::create_dir_all(out).unwrap();
    let exe = fs::read(root.join("extracted/SLUS_000.61")).unwrap();
    let disc = Disc::open(&root.join("rom/Soviet Strike (Track 1).bin"), Some(&root.join("rom/Soviet Strike (Track 2).bin"))).unwrap();
    let mut m = Machine::new(&exe, disc);
    m.cd.logging = std::env::var("CDLOG").is_ok();
    m.bios.cards[0] = Some(vec![0; 128 * 1024]);
    if let Ok(p) = std::env::var("LOAD") { m.load(&fs::read(p).unwrap()).unwrap(); }
    if std::env::var("TRACE").is_ok() { m.trace = Some(Default::default()); }
    match std::env::var("NATIVE").as_deref() {
        Ok("check") => { m.install_checked(verify::COMMON); m.install_checked(verify::GAME); }
        Ok("use") => { m.install(verify::COMMON); m.install(verify::GAME); }
        _ => {}
    }
    let t = std::time::Instant::now();
    let mut loud = 0u64;
    let mut wav = vec![];
    while m.frame < frames && m.fault.is_none() {
        m.pad[0] = keys.iter().rev().find(|k| k.0 <= m.frame).map_or(0, |k| k.1);
        m.run_frame();
        loud += m.audio.iter().filter(|s| s[0].unsigned_abs() > 200).count() as u64;
        wav.append(&mut m.audio);
        if every > 0 && m.frame % every == 0 { shot(&m, &out.join(format!("f{:06}.png", m.frame))); }
    }
    println!("frame {} in {:.1?}, pc {:08x} ra {:08x}, loud samples {loud}, prims {:?}", m.frame, t.elapsed(), m.pc, m.r[31], m.gpu.counts);
    // Likely call chain: stack words that point just after a call instruction.
    let (mpc, msp, mra) = m.main_state();
    let mut bt = vec![mpc, mra];
    for k in 0..400 {
        let v = m.ram_r32(msp + k * 4);
        if v & 0xffe0_0003 == 0x8000_0000 && v > 0x8001_0000 && (m.ram_r32(v - 8) >> 26 == 3 || m.ram_r32(v - 8) & 0xfc00_003f == 9) { bt.push(v - 8); }
    }
    println!("{}", m.irq_state());
    for l in &m.sr_log { println!("srlog {} pc {:x} ra {:x} sr {:x}", l.0, l.1, l.2, l.3); }
    println!("stack {:x?}", &bt[..bt.len().min(18)]);
    if let Some(f) = &m.fault { println!("FAULT {f}"); }
    for (a, s) in psx::compare::stats() { println!("{a:08x} {:<14} calls {:>8} skipped {:>5} bad {:>6} {}", s.name, s.calls, s.skipped, s.bad, s.first.unwrap_or_default()); }
    if !m.bios.unknown.is_empty() { println!("unknown bios {:x?}", m.bios.unknown); }
    if !m.bios.tty.is_empty() { println!("tty: {}", &m.bios.tty[..m.bios.tty.len().min(3000)]); }
    let n = m.cd.log.len();
    for l in m.cd.log.iter().skip(n.saturating_sub(70)) { println!("{l}"); }
    if let Ok(p) = std::env::var("SAVE") { fs::write(p, m.save()).unwrap(); }
    shot(&m, &out.join("last.png"));
    if let Some(t) = &m.trace { let mut v: Vec<_> = t.iter().collect(); v.sort(); fs::write(out.join("trace.tsv"), v.iter().map(|(a, n)| format!("{a:08x}\t{n}\n")).collect::<String>()).unwrap(); }
    fs::write(out.join("ram.bin"), &m.ram).unwrap();
    let mut w = vec![]; let n = (wav.len() * 4) as u32;
    w.extend(b"RIFF"); w.extend((n + 36).to_le_bytes()); w.extend(b"WAVEfmt "); w.extend([16, 0, 0, 0, 1, 0, 2, 0]);
    w.extend(44100u32.to_le_bytes()); w.extend(176400u32.to_le_bytes()); w.extend([4, 0, 16, 0]); w.extend(b"data"); w.extend(n.to_le_bytes());
    for s in wav { w.extend(s[0].to_le_bytes()); w.extend(s[1].to_le_bytes()); }
    fs::write(out.join("audio.wav"), w).unwrap();
}
fn shot(m: &Machine, p: &Path) {
    let (w, h, d) = m.gpu.picture();
    let mut e = png::Encoder::new(fs::File::create(p).unwrap(), w as u32, h as u32);
    e.set_color(png::ColorType::Rgb); e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(&d).unwrap();
}
