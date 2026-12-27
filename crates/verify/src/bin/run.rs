//! Headless runner: run.exe <project dir> <frames> [shot every N] [out dir] [input script]
//! Env: LOAD=state file to start from, SAVE=state file to write at the end, CDLOG=1.
//! NATIVE=check compares native code with the original; NATIVE=use runs the native code (gameplay states only).
//! NATIVE=draw compares only the drawing library and picture decoder, by the pictures they make. OLDDRAW=1 with NATIVE=use keeps the original ones.
//! It compares the sound library too, by the state of the sound chip; OLDSOUND=1 keeps the original one.
//! PACE=percent changes how long original instructions take (100 is normal), to see what depends on speed.
//! POKE="frame:change,..." forces situations. Changes: `addr=value` (hex; `addr.1` or `addr.2` for
//! bytes or halves, `*addr` to follow a pointer) and `goto=KIND/use[/n]`, which moves the helicopter to the
//! nth object of that kind with that use number. `win` marks every mission as done, `lose=k` fails the campaign for reason k (from 1), `home` goes to the base. WHERE=1 lists such objects at the end.
//! Input script: "frame:hexbuttons,..." each held until the next entry.
use psx::{cd::Disc, Machine};
use std::{fs, path::Path};
/// Stops the machine at the last frame, even inside a call from native code.
const END: &str = "end";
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
    // CARD=none|blank|new (not formatted)|file. A file is written back at the end.
    let card = std::env::var("CARD").ok();
    match card.as_deref() {
        None => {}
        Some("none") => m.bios.cards[0] = None,
        Some("new") => m.bios.cards[0] = Some(vec![0; 128 * 1024]),
        Some("blank") => m.bios.cards[0] = Some(psx::bios::blank_card()),
        Some(p) => m.bios.cards[0] = Some(fs::read(p).unwrap_or_else(|_| psx::bios::blank_card())),
    }
    if let Ok(p) = std::env::var("PACE") { m.pace = p.parse().unwrap(); }
    if std::env::var("TRACE").is_ok() { m.trace = Some(Default::default()); }
    m.saves = std::env::var("SAVES").map_or(out.join("saves"), Into::into);
    match std::env::var("NATIVE").as_deref() {
        Ok("check") => { psx::compare::ignore_unused(verify::unused); m.record_library(verify::LIBRARY, verify::imitate); m.install_replaced(verify::REPLACED); m.install_checked(verify::COMMON); m.install_checked(verify::GAME); m.install_checked(verify::FEND); }
        Ok("draw") => { m.install_drawing(verify::DRAWING); m.install_drawing(verify::DECODER); m.install_sound(verify::SOUND); }
        Ok("use") => { if std::env::var("OLDDRAW").is_err() { m.install(verify::DRAWING); m.install(verify::DECODER); m.install(verify::DECODER_WAITS); } if std::env::var("OLDSOUND").is_err() { m.install(verify::SOUND); m.install(verify::SOUND_WAITS); } m.install(verify::REPLACED); m.install(verify::DIRECT); m.install(verify::COMMON); m.install(verify::GAME); m.install(verify::FEND); }
        _ => {}
    }
    let pokes: Vec<(u64, String)> = std::env::var("POKE").map_or(vec![], |s| s.split(',').filter(|k| !k.is_empty()).map(|k| { let (f, b) = k.split_once(':').unwrap(); (f.parse().unwrap(), b.to_string()) }).collect());
    let t = std::time::Instant::now();
    // Total of loud samples, and all sound.
    let heard = std::rc::Rc::new(std::cell::RefCell::new((0u64, vec![])));
    let (start, h, dir) = (m.frame, heard.clone(), out.to_path_buf());
    m.between = Some(Box::new(move |m| {
        let mut h = h.borrow_mut();
        h.0 += m.audio.iter().filter(|s| s[0].unsigned_abs() > 200).count() as u64;
        h.1.append(&mut m.audio);
        if every > 0 && m.frame > start && m.frame % every == 0 { shot(m, &dir.join(format!("f{:06}.png", m.frame))); }
        if m.frame >= frames && m.fault.is_none() { m.fault = Some(END.into()); return; }
        m.pad[0] = keys.iter().rev().find(|k| k.0 <= m.frame).map_or(0, |k| k.1);
        let now = m.frame;
        for (_, c) in pokes.iter().filter(|p| p.0 == now) { poke(m, c); }
    }));
    m.between_frames();
    while m.fault.is_none() { m.run_frame(); }
    m.between = None;
    m.fault.take_if(|f| f == END);
    let (loud, wav) = heard.take();
    if std::env::var("WHERE").is_ok() { for (o, kind, d, p) in objects(&m) { println!("object {o:08x} {kind} use {} flags {d:08x} at {:x} {:x} {:x}", d >> 29, p[0], p[1], p[2]); } }
    let who = m.ram_r32(0x8007_5b24);
    if who >> 24 == 0x80 { println!("armour {}", m.ram_r32(who + 0x28) as i16); }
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
    if let Some(p) = card.filter(|p| !matches!(p.as_str(), "none" | "new" | "blank")) { fs::write(p, m.bios.cards[0].as_ref().unwrap()).unwrap(); }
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
/// Objects in the two id tables: address, kind, description flags, position.
fn objects(m: &Machine) -> Vec<(u32, String, u32, [u32; 3])> {
    let r = |a: u32| m.ram_r32(a);
    let ram = |a: u32| a >= 0x8001_0000 && a < 0x8020_0000 && a & 3 == 0;
    let (perm, temp) = (r(0x8007_e158), r(0x8007_e15c));
    let mut list: Vec<u32> = (0..r(perm)).map(|k| r(perm + 4 + k * 4)).collect();
    list.extend((0..r(temp + 4)).filter(|k| r(temp + 16 + k * 8) != !0).map(|k| r(temp + 20 + k * 8)));
    list.into_iter().filter(|o| ram(*o) && ram(r(o + 12)) && ram(r(o + 16))).map(|o| {
        let kind = r(r(o + 12)).to_be_bytes().map(|b| if b.is_ascii_graphic() { b as char } else { '.' }).iter().collect();
        (o, kind, r(r(o + 16) + 0x20), [r(o + 0x2c), r(o + 0x30), r(o + 0x34)])
    }).collect()
}
fn poke(m: &mut Machine, c: &str) {
    if c == "win" {
        // Every mission of the campaign counts as done.
        let (n, t) = (m.ram_r32(0x8008_8850), m.ram_r32(0x8008_8854));
        for k in 0..n { m.write8(t + k * 4, 0); }
        println!("frame {}: {n} counters done", m.frame);
        return;
    }
    if let Some(k) = c.strip_prefix("lose=") {
        // The campaign has failed for reason number k, as mission action 0x38 does it.
        let (s, v) = (m.ram_r32(0x8007_e6ec), m.ram_r32(0x8007_52a4 + k.parse::<u32>().unwrap() * 4));
        m.write32(s + 0x14, v);
        println!("frame {}: lost, {v:x}", m.frame);
        return;
    }
    if c == "home" {
        let Some((o, kind, _, p)) = objects(m).into_iter().find(|o| o.1 == "ZONE" && o.2 & 0x80_0000 != 0) else { println!("no home"); return };
        println!("frame {}: home, {kind} {o:08x}", m.frame);
        for (a, v) in [(0x8008_3684, p[0]), (0x8008_3688, p[1] + 0x4_0000), (0x8008_368c, p[2]), (0x8008_36b8, 0), (0x8008_36bc, 0), (0x8008_36c0, 0)] { m.write32(a, v); }
        return;
    }
    let (what, v) = c.split_once('=').unwrap();
    if what == "goto" {
        let mut v = v.split('/');
        let (kind, want, n) = (v.next().unwrap(), v.next().unwrap().parse::<u32>().unwrap(), v.next().map_or(0, |n| n.parse().unwrap()));
        let Some((o, _, _, p)) = objects(m).into_iter().filter(|o| o.1 == kind && o.2 >> 29 == want).nth(n) else { println!("no {c}"); return };
        println!("frame {}: to {kind} {o:08x}", m.frame);
        m.write32(0x8008_3684, p[0]);
        m.write32(0x8008_3688, p[1] + 0x4_0000);
        m.write32(0x8008_368c, p[2]);
        for k in 0..3 { m.write32(0x8008_36b8 + k * 4, 0); } // stop
        return;
    }
    let (what, size) = what.split_once('.').unwrap_or((what, "4"));
    let hex = |s: &str| u32::from_str_radix(s, 16).unwrap();
    let a = match what.strip_prefix('*') { Some(p) => m.ram_r32(hex(p)), None => hex(what) };
    match size { "1" => m.write8(a, hex(v) as u8), "2" => m.write16(a, hex(v) as u16), _ => m.write32(a, hex(v)) }
}
fn shot(m: &Machine, p: &Path) {
    let (w, h, d) = m.gpu.picture();
    let mut e = png::Encoder::new(fs::File::create(p).unwrap(), w as u32, h as u32);
    e.set_color(png::ColorType::Rgb); e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(&d).unwrap();
}
