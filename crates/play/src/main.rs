//! Development window. play.exe [project dir] [--native] [--state file] [--frames n]
//! F5 saves a state, F9 loads it, Esc quits.
use minifb::{Key, Scale, ScaleMode, Window, WindowOptions};
use psx::{cd::Disc, Machine};
use std::{collections::VecDeque, fs, path::PathBuf, sync::{Arc, Mutex}, time::{Duration, Instant}};

const KEYS: [(Key, u16); 18] = [
    (Key::Up, 1 << 4), (Key::Right, 1 << 5), (Key::Down, 1 << 6), (Key::Left, 1 << 7),
    (Key::Enter, 1 << 3), (Key::Tab, 1), (Key::RightShift, 1), (Key::Space, 1 << 14), (Key::Z, 1 << 14),
    (Key::X, 1 << 13), (Key::C, 1 << 15), (Key::V, 1 << 12), (Key::Q, 1 << 10), (Key::E, 1 << 11),
    (Key::Key1, 1 << 8), (Key::Key3, 1 << 9), (Key::A, 1 << 10), (Key::D, 1 << 11),
];
/// A freshly formatted 128 KiB memory card.
fn blank_card() -> Vec<u8> {
    let mut c = vec![0u8; 128 * 1024];
    c[0] = b'M'; c[1] = b'C'; c[127] = 0x0e;
    for i in 1..16 { let f = &mut c[i * 128..(i + 1) * 128]; f[0] = 0xa0; f[8] = 0xff; f[9] = 0xff; f[127] = 0xa0; }
    for i in 16..36 { let f = &mut c[i * 128..(i + 1) * 128]; f[..4].fill(0xff); f[8] = 0xff; f[9] = 0xff; }
    let (a, b) = c.split_at_mut(63 * 128); b[..128].copy_from_slice(&a[..128]);
    c
}
/// Stops the machine when the window closes, even inside a call from native code.
const CLOSED: &str = "closed";
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let opt = |n: &str| a.iter().position(|x| x == n).and_then(|i| a.get(i + 1)).cloned();
    let root = PathBuf::from(a.first().filter(|s| !s.starts_with("--")).cloned().unwrap_or(".".into()));
    let limit: Option<u64> = opt("--frames").map(|s| s.parse()).transpose()?;
    let exe = fs::read(root.join("extracted/SLUS_000.61")).map_err(|e| format!("extracted/SLUS_000.61: {e}. Run tools/extract_disc.py first."))?;
    let disc = Disc::open(&root.join("rom/Soviet Strike (Track 1).bin"), Some(&root.join("rom/Soviet Strike (Track 2).bin")))?;
    let mut m = Machine::new(&exe, disc);
    let card = root.join("saves/card1.mcd");
    fs::create_dir_all(root.join("saves"))?;
    m.bios.cards[0] = Some(fs::read(&card).ok().filter(|c| c.len() == 128 * 1024).unwrap_or_else(blank_card));
    if let Some(s) = opt("--state") { m.load(&fs::read(s)?)?; }
    if a.iter().any(|x| x == "--native") { m.install(verify::COMMON); m.install(verify::GAME); m.install(verify::FEND); }

    let mut win = Window::new("Soviet Strike (development build)", 960, 720, WindowOptions { resize: true, scale: Scale::X1, scale_mode: ScaleMode::AspectRatioStretch, ..Default::default() })?;
    let ring: Arc<Mutex<VecDeque<[i16; 2]>>> = Default::default();
    let _sound = start_sound(ring.clone()).map_err(|e| eprintln!("no sound: {e}")).ok();
    let mut pads = gilrs::Gilrs::new().ok();
    let frame = Duration::from_secs_f64(psx::LINES as f64 * psx::LINE_CYC as f64 / psx::CPU_HZ as f64);
    let quick = root.join("saves/quick.st");
    let (mut next, mut shown, t0) = (Instant::now(), 0u64, Instant::now());
    let count = std::rc::Rc::new(std::cell::Cell::new(0));
    let counted = count.clone();
    let mut each = move |m: &mut Machine| -> Result<bool, Box<dyn std::error::Error>> {
        { let mut r = ring.lock().unwrap(); if r.len() < 8192 { r.extend(m.audio.drain(..)); } else { m.audio.clear(); } }
        if std::mem::take(&mut m.bios.card_dirty) { if let Some(c) = &m.bios.cards[0] { fs::write(&card, c)?; } }
        let (w, h, d) = m.gpu.picture();
        // The console shows every picture mode at 4:3, so centre each one on the same canvas.
        let (cw, ch) = (w.max(320), if h > 240 { 480 } else { 240 });
        let mut px = vec![0u32; cw * ch];
        let (ox, oy) = ((cw - w) / 2, (ch - h.min(ch)) / 2);
        for y in 0..h.min(ch) { for x in 0..w { let o = (y * w + x) * 3; px[(y + oy) * cw + x + ox] = (d[o] as u32) << 16 | (d[o + 1] as u32) << 8 | d[o + 2] as u32; } }
        win.update_with_buffer(&px, cw, ch)?;
        shown += 1;
        counted.set(shown);
        next += frame;
        let now = Instant::now();
        if next > now { std::thread::sleep(next - now); } else if now - next > Duration::from_millis(100) { next = now; }
        let mut b = 0u16;
        for (k, v) in KEYS { if win.is_key_down(k) { b |= v; } }
        if let Some(g) = &mut pads { while g.next_event().is_some() {} for (_, p) in g.gamepads() { b |= gamepad(&p); } }
        m.pad[0] = b;
        if m.nested == 0 {
            if win.is_key_pressed(Key::F5, minifb::KeyRepeat::No) { fs::write(&quick, m.save())?; }
            if win.is_key_pressed(Key::F9, minifb::KeyRepeat::No) { if let Ok(s) = fs::read(&quick) { m.load(&s)?; } }
        }
        Ok(win.is_open() && !win.is_key_down(Key::Escape) && limit.is_none_or(|n| shown < n))
    };
    m.between = Some(Box::new(move |m| match each(m) {
        Ok(true) => {}
        Ok(false) => { m.fault.get_or_insert(CLOSED.into()); }
        Err(e) => { m.fault.get_or_insert(e.to_string()); }
    }));
    while m.fault.is_none() { m.run_frame(); }
    if m.fault.as_deref() != Some(CLOSED) { return Err(format!("the game stopped: {}", m.fault.unwrap()).into()); }
    if limit.is_some() { let n = count.get(); println!("{n} frames in {:.2?}, {:.1} per second", t0.elapsed(), n as f64 / t0.elapsed().as_secs_f64()); }
    Ok(())
}
fn gamepad(p: &gilrs::Gamepad) -> u16 {
    use gilrs::{Axis, Button as B};
    let mut v = 0;
    for (b, k) in [(B::DPadUp, 4), (B::DPadRight, 5), (B::DPadDown, 6), (B::DPadLeft, 7), (B::Start, 3), (B::Select, 0), (B::South, 14), (B::East, 13), (B::West, 15), (B::North, 12),
        (B::LeftTrigger, 10), (B::RightTrigger, 11), (B::LeftTrigger2, 8), (B::RightTrigger2, 9)] { if p.is_pressed(b) { v |= 1 << k; } }
    let (x, y) = (p.value(Axis::LeftStickX), p.value(Axis::LeftStickY));
    if y > 0.5 { v |= 1 << 4 } if x > 0.5 { v |= 1 << 5 } if y < -0.5 { v |= 1 << 6 } if x < -0.5 { v |= 1 << 7 }
    v
}
fn start_sound(ring: Arc<Mutex<VecDeque<[i16; 2]>>>) -> Result<cpal::Stream, Box<dyn std::error::Error>> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let dev = cpal::default_host().default_output_device().ok_or("no output device")?;
    let cfg = dev.default_output_config()?;
    if cfg.sample_format() != cpal::SampleFormat::F32 { return Err("unsupported sample format".into()); }
    let cfg: cpal::StreamConfig = cfg.into();
    let (ch, step) = (cfg.channels as usize, 44100.0 / cfg.sample_rate.0 as f64);
    let (mut pos, mut a, mut b) = (0.0f64, [0f32; 2], [0f32; 2]);
    let s = dev.build_output_stream(&cfg, move |out: &mut [f32], _: &_| {
        let mut r = ring.lock().unwrap();
        for f in out.chunks_mut(ch) {
            pos += step;
            while pos >= 1.0 { pos -= 1.0; a = b; b = r.pop_front().map_or(b.map(|x| x * 0.995), |s| s.map(|x| x as f32 / 32768.0)); }
            for (i, o) in f.iter_mut().enumerate() { *o = if i < 2 { a[i] + (b[i] - a[i]) * pos as f32 } else { 0.0 }; }
        }
    }, |e| eprintln!("sound: {e}"), None)?;
    s.play()?;
    Ok(s)
}
