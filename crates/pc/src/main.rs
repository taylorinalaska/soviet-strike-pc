//! Soviet Strike for PC. soviet-strike.exe [folder with the disc, or the current one] [--frames n]
//! Esc quits.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use minifb::{Key, Scale, ScaleMode, Window, WindowOptions};
use pc::Pc;
use std::{cell::RefCell, collections::VecDeque, path::PathBuf, rc::Rc, sync::{Arc, Mutex}, time::{Duration, Instant}};

type Error = Box<dyn std::error::Error>;
const KEYS: [(Key, u16); 18] = [
    (Key::Up, 1 << 4), (Key::Right, 1 << 5), (Key::Down, 1 << 6), (Key::Left, 1 << 7),
    (Key::Enter, 1 << 3), (Key::Tab, 1), (Key::RightShift, 1), (Key::Space, 1 << 14), (Key::Z, 1 << 14),
    (Key::X, 1 << 13), (Key::C, 1 << 15), (Key::V, 1 << 12), (Key::Q, 1 << 10), (Key::E, 1 << 11),
    (Key::Key1, 1 << 8), (Key::Key3, 1 << 9), (Key::A, 1 << 10), (Key::D, 1 << 11),
];
/// Longest wait of sound for the speakers, in samples (a tenth of a second and a bit).
const SOUND_AHEAD: usize = 6000;

fn main() {
    pc::on_big_stack(|| {
        let a: Vec<String> = std::env::args().skip(1).collect();
        let root = a.first().filter(|s| !s.starts_with("--")).map_or(PathBuf::from("."), PathBuf::from);
        let limit = a.iter().position(|x| x == "--frames").and_then(|i| a.get(i + 1)).and_then(|s| s.parse().ok());
        if let Err(e) = play(root, limit) { eprintln!("{e}"); std::process::exit(1); }
    });
}
fn play(root: PathBuf, limit: Option<u64>) -> Result<(), Error> {
    let mut pc = Pc::new(pc::open_disc(&root)?, root.join("saves"))?;
    let mut win = Window::new("Soviet Strike", 960, 720, WindowOptions { resize: true, scale: Scale::X1, scale_mode: ScaleMode::AspectRatioStretch, ..Default::default() })?;
    let ring: Arc<Mutex<VecDeque<[i16; 2]>>> = Default::default();
    let _sound = start_sound(ring.clone()).map_err(|e| eprintln!("no sound: {e}")).ok();
    let mut pads = gilrs::Gilrs::new().ok();
    let frame = Duration::from_secs_f64(pc::TICKS_PER_FRAME as f64 / pc::TICKS_PER_SECOND as f64);
    let start = Instant::now();
    let mut next = start;
    let failed: Rc<RefCell<Option<Error>>> = Default::default();
    let fault = failed.clone();
    pc.run(move |p| {
        { let mut r = ring.lock().unwrap(); if r.len() < SOUND_AHEAD { r.extend(p.audio.drain(..)); } else { p.audio.clear(); } }
        if let Err(e) = show(&mut win, p) { *fault.borrow_mut() = Some(e); return false; }
        next += frame;
        let now = Instant::now();
        if next > now { std::thread::sleep(next - now); } else if now - next > Duration::from_millis(100) { next = now; }
        p.pad = KEYS.iter().filter(|k| win.is_key_down(k.0)).fold(0, |b, k| b | k.1);
        if let Some(g) = &mut pads { while g.next_event().is_some() {} for (_, d) in g.gamepads() { p.pad |= gamepad(&d); } }
        win.is_open() && !win.is_key_down(Key::Escape) && limit.is_none_or(|n| p.frame < n)
    });
    if let Some(e) = failed.take() { return Err(e); }
    if limit.is_some() { let t = start.elapsed().as_secs_f64(); std::fs::write(root.join("shots/window.txt"), format!("{} frames in {t:.2} s, {:.2} per second\n", pc.frame, pc.frame as f64 / t))?; }
    Ok(())
}
/// The console showed every picture size at 4:3, so centre each one on the same canvas.
fn show(win: &mut Window, p: &Pc) -> Result<(), Error> {
    let (w, h, d) = p.gpu.picture();
    let (cw, ch) = (w.max(320), if h > 240 { 480 } else { 240 });
    let mut px = vec![0u32; cw * ch];
    let (ox, oy) = ((cw - w) / 2, (ch - h.min(ch)) / 2);
    for y in 0..h.min(ch) { for x in 0..w { let o = (y * w + x) * 3; px[(y + oy) * cw + x + ox] = (d[o] as u32) << 16 | (d[o + 1] as u32) << 8 | d[o + 2] as u32; } }
    Ok(win.update_with_buffer(&px, cw, ch)?)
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
