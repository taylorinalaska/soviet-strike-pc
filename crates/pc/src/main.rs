//! Soviet Strike for PC. soviet-strike.exe [folder with the disc, or the current one] [--frames n] [--window]
//!
//! The game runs on a thread of its own at its own pace. This one has the window: it draws what the game drew since last time, and
//! keeps the keys. F10 or Escape opens the options, Alt+Enter or F11 switches full screen.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use chips::gpu::Record;
use pc::{controls::{self, Hands, Once, Place}, options::{Options, Press, Then}, render::{self, Look, Pending, Renderer, Source}, settings::Settings, Pc};
use strike::pilot::Pointer;
use std::{collections::{HashSet, VecDeque}, path::{Path, PathBuf}, sync::{Arc, Condvar, Mutex}, time::{Duration, Instant}};
use winit::{application::ApplicationHandler, dpi::{PhysicalPosition, PhysicalSize}, event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent}, event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy},
    keyboard::{KeyCode, PhysicalKey}, window::{CursorGrabMode, Fullscreen, Window, WindowId}};

type Error = Box<dyn std::error::Error + Send + Sync>;
type Sound = Arc<Mutex<VecDeque<[i16; 2]>>>;
/// Longest wait of sound for the speakers, in samples (a tenth of a second and a bit), and the usual one, which covers late frames.
const SOUND_AHEAD: usize = 6000;
const SOUND_READY: usize = 2600;
/// How often the speakers ran out of sound while the game was running.
static SILENCES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// What is on the screen: nothing, one of the game's two pictures, or bytes (width, height, RGB).
#[derive(Default)]
enum Shown { #[default] Black, Fine(usize), Bytes(usize, usize, Vec<u8>) }
/// Between the two threads.
#[derive(Default)]
struct Shared {
    events: Pending,
    shown: Shown,
    /// What is held down and was done, the controls in use, and where the player is.
    hands: Hands,
    once: Once,
    modern: bool,
    place: Place,
    in_mission: bool,
    /// Frames for which the console's buttons for ending the mission are still held.
    ending: u32,
    /// The list of controls, extra picture on each side, whether the fine picture is wanted.
    actions: Vec<(String, String)>,
    margin: i32,
    /// New names for the buttons.
    names: Option<Vec<(u16, String)>>,
    sharp: bool,
    stopped: bool,
    closing: bool,
    fonts: Option<[Vec<u8>; 2]>,
    failed: Option<String>,
    frames: u64,
}
type Link = Arc<(Mutex<Shared>, Condvar)>;
/// The game thread has something new, or has ended.
#[derive(Debug, Clone, Copy)]
enum Note { Frame, End }

/// `soviet-strike.log` in the game's folder: a window program has no other place for its last words.
static LOG: Mutex<Option<std::fs::File>> = Mutex::new(None);
fn note(text: &str) {
    use std::io::Write;
    eprintln!("{text}");
    if let Some(f) = LOG.lock().unwrap_or_else(|e| e.into_inner()).as_mut() { let _ = writeln!(f, "{text}"); }
}
/// Warnings of the graphics and window libraries go to the error output.
struct Warnings;
impl log::Log for Warnings {
    fn enabled(&self, m: &log::Metadata) -> bool { m.level() <= log::Level::Warn }
    fn log(&self, r: &log::Record) { if self.enabled(r.metadata()) { note(&format!("{} {}: {}", r.level(), r.target(), r.args())); } }
    fn flush(&self) {}
}

fn main() {
    if log::set_logger(&Warnings).is_ok() { log::set_max_level(log::LevelFilter::Warn); }
    let a: Vec<String> = std::env::args().skip(1).collect();
    let number = |name: &str| a.iter().position(|x| x == name).and_then(|i| a.get(i + 1)).and_then(|s| s.parse::<u64>().ok());
    let limit = number("--frames");
    let root = a.first().filter(|s| !s.starts_with("--")).map_or_else(find_root, PathBuf::from);
    *LOG.lock().unwrap() = std::fs::File::create(root.join("soviet-strike.log")).ok();
    // The game's thread hands its failure over by itself; the window's thread would just be gone. Closing the game also unwinds, silently.
    std::panic::set_hook(Box::new(|p| {
        let text = p.payload().downcast_ref::<String>().cloned().or(p.payload().downcast_ref::<&str>().map(|s| s.to_string()));
        let Some(text) = text else { return };
        let place = p.location().map(|l| l.to_string()).unwrap_or_default();
        note(&format!("stopped at {place}: {text}\n{}", std::backtrace::Backtrace::force_capture()));
        if std::thread::current().name() == Some("main") { complain(&format!("The game had to stop.\n\n{text}\n\nDetails are in soviet-strike.log.")); }
    }));
    if let Err(e) = play(root, limit, a.iter().any(|x| x == "--window")) { complain(&e.to_string()); std::process::exit(1); }
}
/// The disc is in the current folder, or in the program's or one above it.
fn find_root() -> PathBuf {
    let here = PathBuf::from(".");
    let program = std::env::current_exe().unwrap_or_default();
    std::iter::once(here.as_path()).chain(program.ancestors().skip(1)).find(|p| p.join("rom").is_dir()).unwrap_or(&here).to_path_buf()
}
fn complain(text: &str) {
    eprintln!("{text}");
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        extern "system" { fn MessageBoxW(window: isize, text: *const u16, title: *const u16, kind: u32) -> i32; }
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        // SAFETY: both texts end with a zero and live until the box is closed.
        unsafe { MessageBoxW(0, wide(text).as_ptr(), wide("Soviet Strike").as_ptr(), 0x10); }
    }
}
fn play(root: PathBuf, limit: Option<u64>, window: bool) -> Result<(), Error> {
    let mut settings = Settings::load(&root);
    if window { settings.full_screen = false; }
    let events = EventLoop::<Note>::with_user_event().build()?;
    let link: Link = Default::default();
    // The game waits for its window.
    { let mut s = lock(&link); s.sharp = settings.sharp; s.stopped = true; }
    let sound: Sound = Default::default();
    let (mine, note, ring, folder) = (link.clone(), events.create_proxy(), sound.clone(), root.clone());
    let game = std::thread::Builder::new().stack_size(64 << 20).spawn(move || {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_game(&folder, &mine, &note, &ring)));
        let failed = match r {
            Ok(r) => r.err(),
            Err(e) => Some(e.downcast_ref::<String>().cloned().or(e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or("the game stopped".into())),
        };
        lock(&mine).failed = failed;
        let _ = note.send_event(Note::End);
    })?;
    let volume = Arc::new(std::sync::atomic::AtomicU32::new(settings.volume));
    let _speakers = start_sound(sound, volume.clone()).map_err(|e| eprintln!("no sound: {e}")).ok();
    let mut app = App { root, saved: settings.clone(), settings, limit, link: link.clone(), volume, view: None, options: None, keys: HashSet::new(), pads: gilrs::Gilrs::new().ok(), pad_was: HashSet::new(), with_pad: false, front: true, mouse: Default::default(), held: false, place: Place::Wait, stale: HashSet::new(), rest: 0.0, wheel: 0.0, start: Instant::now(), failed: None, drawn: 0 };
    events.run_app(&mut app)?;
    lock(&link).closing = true;
    link.1.notify_all();
    let _ = game.join();
    if app.settings != app.saved && limit.is_none() { app.settings.save(&app.root); }
    let failed = app.failed.or(lock(&link).failed.take());
    if limit.is_some() {
        let (t, n) = (app.start.elapsed().as_secs_f64(), lock(&link).frames);
        std::fs::write(app.root.join("shots/window.txt"), format!("{n} frames in {t:.2} s, {:.2} per second, {} shown, {} left out, {} silences\n", n as f64 / t, app.drawn, lock(&link).events.left_out, SILENCES.load(std::sync::atomic::Ordering::Relaxed)))?;
    }
    failed.map_or(Ok(()), |e| Err(e.into()))
}
fn lock(link: &Link) -> std::sync::MutexGuard<'_, Shared> { link.0.lock().unwrap_or_else(|e| e.into_inner()) }

/// The game, one frame each 59.8th of a second.
fn run_game(root: &Path, link: &Link, note: &EventLoopProxy<Note>, sound: &Sound) -> Result<(), String> {
    let mut pc = Pc::new(pc::open_disc(root)?, root.join("saves"))?;
    let font = |pc: &mut Pc, n: &str| pc.file(n).ok_or(format!("{n} is not on the disc"));
    lock(link).fonts = Some([font(&mut pc, "DATA\\OCRB7.PFN")?, font(&mut pc, "DATA\\OCRB10.PFN")?]);
    let frame = Duration::from_secs_f64(pc::TICKS_PER_FRAME as f64 / pc::TICKS_PER_SECOND as f64);
    let mut next = Instant::now();
    let (link, note, sound) = (link.clone(), note.clone(), sound.clone());
    pc.run(move |p| {
        { let mut r = sound.lock().unwrap(); r.extend(p.audio.drain(..)); while r.len() > SOUND_AHEAD { r.pop_front(); } }
        let mut s = lock(&link);
        if let Some(r) = &mut p.gpu.record { s.events.push(std::mem::take(&mut r.events)); }
        s.shown = match p.gpu.shown() {
            None => Shown::Black,
            Some((0, y @ (0 | 240), false)) if p.gpu.record.is_some() && p.gpu.size() == (320, 240) => Shown::Fine(y as usize / 240),
            Some(_) => { let (w, h, d) = p.gpu.picture(); Shown::Bytes(w, h, d) }
        };
        s.frames = p.frame;
        s.place = p.whereabouts();
        s.in_mission = s.place == Place::Flight;
        let _ = note.send_event(Note::Frame);
        let stopped = s.stopped && !s.closing;
        let mut s = link.1.wait_while(s, |s| s.stopped && !s.closing).unwrap_or_else(|e| e.into_inner());
        if stopped { next = Instant::now(); }
        p.modern = s.modern;
        let once = std::mem::take(&mut s.once);
        p.use_hands(s.hands, once);
        if s.ending > 0 { s.ending -= 1; p.pad = 1 | 1 << 3; }
        p.actions = s.actions.clone();
        p.margin = s.margin;
        if let Some(n) = s.names.take() { p.key_names = n; }
        let lost = std::mem::take(&mut s.events.lost);
        if lost || s.sharp != p.gpu.record.is_some() { p.gpu.record = s.sharp.then(Record::everything); }
        let closing = s.closing;
        drop(s);
        next += frame;
        let now = Instant::now();
        if next > now { std::thread::sleep(next - now); } else if now - next > Duration::from_millis(100) { next = now; }
        !closing
    });
    Ok(())
}

struct View { window: Arc<Window>, surface: wgpu::Surface<'static>, config: wgpu::SurfaceConfiguration, renderer: Renderer, modes: Vec<wgpu::PresentMode>,
    /// The surface must be set up (again) before the next picture; how often that was refused in a row.
    stale: bool, refused: u32 }
impl View {
    /// Set up the surface if it needs it. Windows can refuse while the window is changing between full screen and not; then it is asked
    /// again at the next picture.
    fn ready(&mut self) -> bool {
        if !self.stale { return true; }
        let device = &self.renderer.device;
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        self.surface.configure(device, &self.config);
        match pollster::block_on(scope.pop()) {
            None => { if self.refused > 0 { eprintln!("window ready after {} refusals", self.refused); } self.stale = false; self.refused = 0; true }
            Some(e) if self.refused > 300 => panic!("the window cannot be drawn in: {e}"),
            Some(_) => { self.refused += 1; self.window.request_redraw(); std::thread::sleep(Duration::from_millis(10)); false }
        }
    }
}
struct App {
    root: PathBuf,
    settings: Settings,
    /// As the file has them.
    saved: Settings,
    limit: Option<u64>,
    link: Link,
    volume: Arc<std::sync::atomic::AtomicU32>,
    view: Option<View>,
    options: Option<Options>,
    keys: HashSet<String>,
    pads: Option<gilrs::Gilrs>,
    pad_was: HashSet<String>,
    /// Was a pad used last? The game's texts name its buttons then.
    with_pad: bool,
    /// Is this window the one in front?
    front: bool,
    mouse: PhysicalPosition<f64>,
    /// Is the mouse held for flying? Where the player was, and what is held since before that.
    held: bool,
    place: Place,
    stale: HashSet<String>,
    /// Part of a turn and of a step of the wheel not used yet.
    rest: f64,
    wheel: f32,
    start: Instant,
    failed: Option<String>,
    drawn: u64,
}
impl App {
    fn look(&self, size: PhysicalSize<u32>) -> Look {
        let (w, h) = (size.width.max(1), size.height.max(1));
        // The largest picture that fits: 4:3, or as wide as the window up to about 3:1.
        let width = |h: u32| if self.settings.wide { w.clamp(h * 4 / 3, h * 3) } else { h * 4 / 3 };
        let h = if width(h) > w { w * 3 / 4 } else { h }.max(1);
        Look { width: width(h).max(1), height: h, edges: self.settings.smooth_edges, pictures: self.settings.smooth_pictures }
    }
    fn open(&mut self, at: &ActiveEventLoop) -> Result<View, Error> {
        let mut a = Window::default_attributes().with_title("Soviet Strike").with_inner_size(PhysicalSize::new(self.settings.window[0], self.settings.window[1])).with_min_inner_size(PhysicalSize::new(320, 240));
        if self.settings.full_screen { a = a.with_fullscreen(Some(Fullscreen::Borderless(None))); }
        let window = Arc::new(at.create_window(a)?);
        let instance = render::instance(None);
        let surface = instance.create_surface(window.clone())?;
        let card = render::find_card(&instance, Some(&surface), card_of_screen(&window).as_deref()).map_err(|e| e.to_string())?;
        let size = window.inner_size();
        let renderer = Renderer::new(&card, self.look(size)).map_err(|e| e.to_string())?;
        let can = surface.get_capabilities(&card);
        let mut config = surface.get_default_config(&card, size.width.max(1), size.height.max(1)).ok_or("the graphics card cannot show this window")?;
        // The game's colours are already as the screen wants them.
        if let Some(f) = can.formats.iter().find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm)) { config.format = *f; }
        config.desired_maximum_frame_latency = 1;
        let mut v = View { window, surface, config, renderer, modes: can.present_modes, stale: true, refused: 0 };
        self.fit(&mut v);
        Ok(v)
    }
    /// Make the surface and picture match the window and settings.
    fn fit(&self, v: &mut View) {
        let size = v.window.inner_size();
        if size.width == 0 || size.height == 0 { return; }
        use wgpu::PresentMode::*;
        let wanted: &[wgpu::PresentMode] = if self.settings.wait_for_screen { &[Mailbox, Fifo] } else { &[Immediate, Mailbox, Fifo] };
        let (w, h, mode) = (size.width, size.height, wanted.iter().copied().find(|m| v.modes.contains(m)).unwrap_or(Fifo));
        if (v.config.width, v.config.height, v.config.present_mode) != (w, h, mode) { v.stale = true; }
        v.config.width = w; v.config.height = h; v.config.present_mode = mode;
        let look = self.look(size);
        v.renderer.change(look);
        let mut s = lock(&self.link);
        s.margin = if self.settings.sharp { look.margin() } else { 0 };
        s.sharp = self.settings.sharp;
    }
    fn apply(&mut self) {
        self.volume.store(self.settings.volume, std::sync::atomic::Ordering::Relaxed);
        let Some(mut v) = self.view.take() else { return };
        if v.window.fullscreen().is_some() != self.settings.full_screen { v.window.set_fullscreen(self.settings.full_screen.then_some(Fullscreen::Borderless(None))); }
        self.fit(&mut v);
        v.window.request_redraw();
        self.view = Some(v);
    }
    /// Let the game run or stop, and give it the buttons.
    fn steer(&mut self) {
        let open = self.options.as_ref().is_some_and(|o| o.open);
        let behind = !self.front && self.settings.pause_behind && self.limit.is_none();
        let mut s = lock(&self.link);
        if s.place != self.place { self.place = s.place; self.stale = self.keys.union(&self.pad_was).cloned().collect(); }
        self.stale.retain(|k| self.keys.contains(k) || self.pad_was.contains(k));
        s.hands = if open || behind { Default::default() } else { controls::hands(&self.settings, self.place, &self.keys, &self.pad_was, &self.stale) };
        s.modern = self.settings.modern;
        s.stopped = open || behind;
        s.names = Some(controls::names(&self.settings, self.place, self.with_pad));
        s.actions = controls::list(&self.settings);
        drop(s);
        self.link.1.notify_all();
        let flying = self.settings.modern && self.place == Place::Flight && self.front && !open;
        let Some(v) = &self.view else { return };
        // The arrow is there wherever it can point at something.
        v.window.set_cursor_visible(!flying && (open || !self.settings.full_screen || self.settings.modern && self.place != Place::Wait));
        // A test run leaves the user's mouse alone.
        if flying != self.held && (self.limit.is_none() || std::env::var_os("HOLD_MOUSE").is_some()) {
            let done = if flying { v.window.set_cursor_grab(CursorGrabMode::Locked).or_else(|_| v.window.set_cursor_grab(CursorGrabMode::Confined)) } else { v.window.set_cursor_grab(CursorGrabMode::None) };
            if done.is_ok() { self.held = flying; }
        }
    }
    fn act(&mut self, at: &ActiveEventLoop, p: Press) {
        let Some(o) = &mut self.options else { return };
        let old = self.settings.clone();
        let then = o.press(&mut self.settings, p);
        if self.settings != old { self.apply(); }
        match then { Then::Quit => return at.exit(), Then::EndMission => { lock(&self.link).ending = 8; self.close_options(); } Then::Close => self.close_options(), Then::Stay => {} }
        self.redraw();
    }
    fn close_options(&mut self) {
        if let Some(o) = &mut self.options { o.open = false; }
        self.save();
        // Keys still down belong to the menu.
        self.keys.clear();
        self.steer();
    }
    fn save(&mut self) { if self.settings != self.saved && self.limit.is_none() { self.settings.save(&self.root); self.saved = self.settings.clone(); } }
    fn toggle_options(&mut self) {
        let Some(o) = &mut self.options else { return };
        if o.open { self.close_options(); } else { let m = lock(&self.link).in_mission; o.show(m); self.steer(); }
        self.redraw();
    }
    /// Something was pressed, by its name; the wheel's steps come as presses too.
    fn pressed(&mut self, name: &str, pad: bool) {
        let mut s = lock(&self.link);
        if !s.stopped { controls::press(&self.settings, self.place, name, pad, &mut s.once); }
    }
    /// A mouse button or the wheel, for a key asked for in the options. True if it was used so.
    fn bind_mouse(&mut self, name: &str) -> bool {
        let Some(o) = &mut self.options else { return false };
        if !o.wants_key() || !self.settings.modern { return false; }
        o.bind(&mut self.settings, Some(name));
        self.keys.clear();
        self.redraw();
        true
    }
    fn redraw(&self) { if let Some(v) = &self.view { v.window.request_redraw(); } }
    fn key(&mut self, at: &ActiveEventLoop, code: KeyCode, down: bool, repeat: bool) {
        let name = format!("{code:?}");
        let alt = self.keys.contains("AltLeft") || self.keys.contains("AltRight");
        if down { self.with_pad = false; if !repeat { self.keys.insert(name.clone()); } } else { self.keys.remove(&name); return self.steer(); }
        if !repeat && (code == KeyCode::F11 || code == KeyCode::Enter && alt) { self.keys.remove("Enter"); self.settings.full_screen ^= true; self.apply(); self.save(); return self.steer(); }
        let Some(o) = &mut self.options else { return };
        if o.wants_key() {
            if !repeat { o.bind(&mut self.settings, (code != KeyCode::Escape).then_some(&name)); self.keys.clear(); self.redraw(); }
            return;
        }
        if !repeat && code == KeyCode::F10 { return self.toggle_options(); }
        if o.open {
            if o.wants_pad() { if code == KeyCode::Escape { o.bind(&mut self.settings, None); } return self.redraw(); }
            let p = match code {
                KeyCode::ArrowUp | KeyCode::KeyW => Press::Up, KeyCode::ArrowDown | KeyCode::KeyS => Press::Down, KeyCode::ArrowLeft | KeyCode::KeyA => Press::Left, KeyCode::ArrowRight | KeyCode::KeyD => Press::Right,
                KeyCode::Enter | KeyCode::Space if !repeat => Press::Yes, KeyCode::Escape | KeyCode::Backspace if !repeat => Press::No, _ => return,
            };
            return self.act(at, p);
        }
        // In the game's own menus this key goes back, and only from the top of them to the options.
        let back = self.settings.modern && !matches!(self.place, Place::Flight | Place::Top);
        if !repeat && code == KeyCode::Escape && !back { return self.toggle_options(); }
        if !repeat { self.pressed(&name, false); }
        self.steer();
    }
    fn look_at_pads(&mut self, at: &ActiveEventLoop) {
        let Some(g) = &mut self.pads else { return };
        while g.next_event().is_some() {}
        let now: HashSet<String> = g.gamepads().flat_map(|(_, p)| pad_buttons(&p)).collect();
        if now == self.pad_was { return; }
        let new: Vec<String> = now.difference(&self.pad_was).cloned().collect();
        self.pad_was = now;
        if !new.is_empty() { self.with_pad = true; }
        if let Some(o) = &mut self.options { if o.open {
            if o.wants_pad() { if let Some(n) = new.first() { o.bind(&mut self.settings, Some(n)); self.redraw(); } return; }
            for n in new {
                let p = match n.as_str() { "DPadUp" | "LeftUp" => Press::Up, "DPadDown" | "LeftDown" => Press::Down, "DPadLeft" | "LeftLeft" => Press::Left, "DPadRight" | "LeftRight" => Press::Right, "South" => Press::Yes, "East" | "Mode" => Press::No, _ => continue };
                self.act(at, p);
            }
            return;
        } if new.iter().any(|n| n == "Mode") { return self.toggle_options(); } }
        for n in &new { self.pressed(n, true); }
        self.steer();
    }
    fn draw(&mut self) {
        let Some(v) = &mut self.view else { return };
        v.renderer.catch_up();
        let (events, bytes, fine) = {
            let mut s = lock(&self.link);
            let (mut bytes, mut fine) = (None, None);
            match &s.shown { Shown::Black => {} Shown::Fine(k) => fine = Some(*k), Shown::Bytes(w, h, d) => bytes = Some((*w, *h, d.clone())) }
            (s.events.take(), bytes, fine)
        };
        v.renderer.draw(&events);
        if !v.ready() { return; }
        use wgpu::CurrentSurfaceTexture::*;
        let picture = match v.surface.get_current_texture() {
            Success(t) | Suboptimal(t) => t,
            Lost | Outdated => { v.stale = true; v.window.request_redraw(); return; }
            _ => return,
        };
        let source = match (&bytes, fine) { (Some((w, h, d)), _) => Source::Bytes(*w, *h, d, !self.settings.sharp), (_, Some(k)) => Source::Fine(k), _ => Source::Black };
        let over = self.options.as_ref().filter(|o| o.open).map(|o| o.draw(&self.settings));
        v.renderer.present(&picture.texture.create_view(&Default::default()), v.config.format, [v.config.width, v.config.height], source, over.as_deref());
        v.window.pre_present_notify();
        v.renderer.show(picture);
        self.drawn += 1;
    }
    /// The mouse in the 320 x 240 picture.
    fn mouse_place(&self) -> (f32, f32) {
        let Some(v) = &self.view else { return (-1.0, -1.0) };
        let (w, h) = (v.config.width as f32, v.config.height as f32);
        let k = (w / 320.0).min(h / 240.0);
        ((self.mouse.x as f32 - (w - 320.0 * k) / 2.0) / k, (self.mouse.y as f32 - (h - 240.0 * k) / 2.0) / k)
    }
}
impl ApplicationHandler<Note> for App {
    fn resumed(&mut self, at: &ActiveEventLoop) {
        if self.view.is_some() { return; }
        match self.open(at) { Ok(v) => { self.view = Some(v); self.steer(); } Err(e) => { self.failed = Some(e.to_string()); at.exit(); } }
    }
    fn user_event(&mut self, at: &ActiveEventLoop, n: Note) {
        if let Note::End = n { return at.exit(); }
        if self.options.is_none() {
            if let Some([small, large]) = lock(&self.link).fonts.take() { self.options = Options::new(&small, &large).map_err(|e| eprintln!("no options menu: {e}")).ok(); }
        }
        self.look_at_pads(at);
        if lock(&self.link).place != self.place { self.steer(); }
        if self.limit.is_some_and(|n| lock(&self.link).frames >= n) { return at.exit(); }
        // A window out of sight is not redrawn, but its picture must stay up to date.
        if let Some(v) = self.view.as_mut().filter(|v| v.window.is_minimized() == Some(true)) { v.renderer.catch_up(); let e = lock(&self.link).events.take(); return v.renderer.draw(&e); }
        self.redraw();
    }
    fn about_to_wait(&mut self, at: &ActiveEventLoop) {
        // While the game is stopped nothing else looks at the pads.
        let stopped = lock(&self.link).stopped;
        if stopped { self.look_at_pads(at); }
        at.set_control_flow(if stopped { winit::event_loop::ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(15)) } else { winit::event_loop::ControlFlow::Wait });
    }
    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, e: DeviceEvent) {
        let DeviceEvent::MouseMotion { delta: (x, _) } = e else { return };
        if !self.held { return; }
        // A thirteenth of a degree for the smallest movement.
        let turn = x * 57000.0 * self.settings.mouse_speed as f64 / 100.0 + self.rest;
        self.rest = turn.fract();
        lock(&self.link).once.swing += turn as i32;
    }
    fn window_event(&mut self, at: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        match e {
            WindowEvent::CloseRequested => at.exit(),
            WindowEvent::RedrawRequested => self.draw(),
            WindowEvent::Resized(size) => {
                if size.width == 0 || size.height == 0 { return; }
                if !self.settings.full_screen { self.settings.window = [size.width, size.height]; }
                if let Some(mut v) = self.view.take() { self.fit(&mut v); v.window.request_redraw(); self.view = Some(v); }
            }
            WindowEvent::Focused(f) => { self.front = f; if !f { self.keys.clear(); } self.steer(); }
            WindowEvent::KeyboardInput { event, .. } => if let PhysicalKey::Code(c) = event.physical_key { self.key(at, c, event.state == ElementState::Pressed, event.repeat); },
            WindowEvent::CursorMoved { position, .. } => {
                self.mouse = position;
                let (x, y) = self.mouse_place();
                if let Some(o) = &mut self.options { if o.open { if o.point(x, y) { self.redraw(); } return; } }
                if self.settings.modern && matches!(self.place, Place::Map | Place::Top | Place::Menu | Place::Writing) {
                    // Only the newest place counts.
                    let l = &mut lock(&self.link).once.pointers;
                    if let Some(Pointer::Move(..)) = l.last() { l.pop(); }
                    l.push(Pointer::Move(x as i32, y as i32));
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.wheel += match delta { MouseScrollDelta::LineDelta(_, y) => y, MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0 };
                while self.wheel.abs() >= 1.0 {
                    let up = self.wheel > 0.0;
                    self.wheel -= self.wheel.signum();
                    let name = if up { "WheelUp" } else { "WheelDown" };
                    if self.bind_mouse(name) { self.wheel = 0.0; return; }
                    if self.options.as_ref().is_some_and(|o| o.open) { self.act(at, if up { Press::Up } else { Press::Down }); } else { self.pressed(name, false); }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let name = match button { MouseButton::Left => "MouseLeft", MouseButton::Right => "MouseRight", MouseButton::Middle => "MouseMiddle", MouseButton::Back => "MouseBack", MouseButton::Forward => "MouseForward", _ => return };
                if state == ElementState::Released { self.keys.remove(name); return self.steer(); }
                if self.bind_mouse(name) { return; }
                let (x, y) = self.mouse_place();
                if self.options.as_ref().is_none_or(|o| !o.open) {
                    if !self.settings.modern { return; }
                    self.with_pad = false;
                    self.keys.insert(name.into());
                    if button == MouseButton::Left && matches!(self.place, Place::Map | Place::Top | Place::Menu | Place::Writing) { lock(&self.link).once.pointers.push(Pointer::Click(x as i32, y as i32)); }
                    self.pressed(name, false);
                    return self.steer();
                }
                let b = button;
                let Some(o) = &mut self.options else { return };
                if o.waiting.is_some() || !matches!(b, MouseButton::Left | MouseButton::Right) { return; }
                if b == MouseButton::Right { self.act(at, Press::No); } else if o.point(x, y) { self.act(at, Press::Yes); }
            }
            _ => {}
        }
    }
}
/// The name of the graphics card that the window's screen is connected to.
#[cfg(windows)]
fn card_of_screen(window: &Window) -> Option<String> {
    #[repr(C)]
    struct Device { size: u32, name: [u16; 32], text: [u16; 128], flags: u32, id: [u16; 128], key: [u16; 128] }
    #[link(name = "user32")]
    extern "system" { fn EnumDisplayDevicesW(device: *const u16, number: u32, out: *mut Device, flags: u32) -> i32; }
    let text = |t: &[u16]| String::from_utf16_lossy(t.split(|c| *c == 0).next().unwrap_or(&[]));
    let screen = window.current_monitor()?.name()?;
    (0..32).find_map(|n| {
        let mut d = Device { size: std::mem::size_of::<Device>() as u32, name: [0; 32], text: [0; 128], flags: 0, id: [0; 128], key: [0; 128] };
        // SAFETY: the struct is laid out as DISPLAY_DEVICEW and knows its size.
        let ok = unsafe { EnumDisplayDevicesW(std::ptr::null(), n, &mut d, 0) } != 0;
        (ok && text(&d.name) == screen).then(|| text(&d.text))
    })
}
#[cfg(not(windows))]
fn card_of_screen(_: &Window) -> Option<String> { None }
fn pad_buttons(p: &gilrs::Gamepad) -> Vec<String> {
    use gilrs::{Axis, Button::*};
    let mut v: Vec<String> = [DPadUp, DPadRight, DPadDown, DPadLeft, Start, Select, Mode, South, East, West, North, LeftTrigger, RightTrigger, LeftTrigger2, RightTrigger2, LeftThumb, RightThumb].into_iter().filter(|b| p.is_pressed(*b)).map(|b| format!("{b:?}")).collect();
    for (name, x, y) in [("Left", Axis::LeftStickX, Axis::LeftStickY), ("Right", Axis::RightStickX, Axis::RightStickY)] {
        let (x, y) = (p.value(x), p.value(y));
        for (on, way) in [(y > 0.5, "Up"), (y < -0.5, "Down"), (x < -0.5, "Left"), (x > 0.5, "Right")] { if on { v.push(format!("{name}{way}")); } }
    }
    v
}
fn start_sound(ring: Sound, volume: Arc<std::sync::atomic::AtomicU32>) -> Result<cpal::Stream, Box<dyn std::error::Error>> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let dev = cpal::default_host().default_output_device().ok_or("no output device")?;
    let cfg = dev.default_output_config()?;
    if cfg.sample_format() != cpal::SampleFormat::F32 { return Err("unsupported sample format".into()); }
    let cfg: cpal::StreamConfig = cfg.into();
    let (ch, step) = (cfg.channels as usize, 44100.0 / cfg.sample_rate.0 as f64);
    let (mut pos, mut a, mut b, mut running) = (0.0f64, [0f32; 2], [0f32; 2], false);
    let s = dev.build_output_stream(&cfg, move |out: &mut [f32], _: &_| {
        let loud = volume.load(std::sync::atomic::Ordering::Relaxed) as f32 / 100.0;
        let mut r = ring.lock().unwrap();
        // The clocks of the game and the speakers differ a little: play up to 0.5 % faster or slower, so that the store stays as it should be.
        let step = step * (1.0 + (r.len() as f64 / SOUND_READY as f64 - 1.0).clamp(-1.0, 1.0) * 0.005);
        if !running && r.len() >= SOUND_READY { running = true; }
        for f in out.chunks_mut(ch) {
            pos += step;
            while pos >= 1.0 { pos -= 1.0; a = b; 
                let next = if running { r.pop_front() } else { None };
                if running && next.is_none() { running = false; SILENCES.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
                b = next.map_or(b.map(|x| x * 0.995), |s| s.map(|x| x as f32 / 32768.0));
            }
            for (i, o) in f.iter_mut().enumerate() { *o = if i < 2 { (a[i] + (b[i] - a[i]) * pos as f32) * loud } else { 0.0 }; }
        }
    }, |e| eprintln!("sound: {e}"), None)?;
    s.play()?;
    Ok(s)
}
