//! Play without a window, as fast as possible: pcrun <project dir> <last frame> <picture every n frames, 0 never> <out dir> "<frame>:<hex buttons>,..."
//! The scripts are those of the reference machine's run.exe. SAVES= is the folder of saved games (else <out dir>/saves).
//! POKE="frame:addr[.size]=value,..." (hex; `*addr` follows a pointer) forces situations; goto=KIND/use/n moves the helicopter to an object;
//! `win` marks every mission as done, `lose=k` fails the campaign for reason k (from 1), `home` goes to the base.
use pc::{controls, settings::Settings, Pc};
use std::{fs, path::{Path, PathBuf}};
use strike::host::Host;
fn main() { pc::on_big_stack(play) }
fn play() {
    let a: Vec<String> = std::env::args().collect();
    let root = PathBuf::from(&a[1]);
    let frames: u64 = a[2].parse().unwrap();
    let every: u64 = a.get(3).map_or(0, |s| s.parse().unwrap());
    let out = PathBuf::from(a.get(4).map_or("shots", |s| s.as_str()));
    let pairs = |s: &str| -> Vec<(u64, String)> { s.split(',').filter(|k| !k.is_empty()).map(|k| { let (f, b) = k.split_once(':').unwrap(); (f.parse().unwrap(), b.to_string()) }).collect() };
    let keys: Vec<(u64, u16)> = pairs(a.get(5).map_or("", |s| s)).into_iter().map(|(f, b)| (f, u16::from_str_radix(&b, 16).unwrap())).collect();
    let pokes = pairs(&std::env::var("POKE").unwrap_or_default());
    fs::create_dir_all(&out).unwrap();
    let saves = std::env::var("SAVES").map_or(out.join("saves"), PathBuf::from);
    let mut pc = Pc::new(pc::open_disc(&root).unwrap(), saves).unwrap();
    // WORDS=keys or WORDS=pad shows the PC's texts.
    if let Ok(v) = std::env::var("WORDS") { pc.key_names = pc::settings::Settings::default().names(v == "pad"); }
    // HANDS="<frame>:<what>,..." plays with mouse and keyboard: +KeyW holds a key, -KeyW lets go, WheelDown (or another name) presses once,
    // swing=<angle in hex> turns the mouse, move=x/y and click=x/y point in a menu, end is the options' End Mission.
    let script = std::env::var("HANDS").ok().map(|s| pairs(&s));
    let settings = Settings::default();
    let (mut held, mut stale, mut place) = (std::collections::HashSet::new(), std::collections::HashSet::new(), controls::Place::Wait);
    pc.modern = script.is_some();
    pc.actions = controls::list(&settings);
    let mut ending = 0;
    let t = std::time::Instant::now();
    let dir = out.clone();
    let heard = std::rc::Rc::new(std::cell::RefCell::new(vec![]));
    let all = heard.clone();
    // FINE=1920x1080[e][p] also draws with the graphics card at that size (e smooth edges, p smooth pictures) and takes those pictures.
    let mut fine = std::env::var("FINE").ok().map(|s| {
        let n = s.trim_end_matches(['e', 'p']);
        let (w, h) = n.split_once('x').unwrap();
        let look = pc::render::Look { width: w.parse().unwrap(), height: h.parse().unwrap(), edges: s.contains('e'), pictures: s.contains('p') };
        pc.margin = look.margin();
        pc.gpu.record = Some(Default::default());
        let card = pc::render::find_card(&pc::render::instance(None), None, std::env::var("CARD").ok().as_deref()).unwrap();
        println!("card {:?}", card.get_info());
        pc::render::Renderer::new(&card, look).unwrap()
    });
    let mut spent = std::time::Duration::ZERO;
    let mut last: Vec<f64> = vec![];
    pc.run(move |p| {
        if let Some(r) = &mut fine {
            let t = std::time::Instant::now();
            r.draw(&std::mem::take(&mut p.gpu.record.as_mut().unwrap().events));
            r.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            spent += t.elapsed();
            if p.frame + 300 >= frames { last.push(t.elapsed().as_secs_f64() * 1000.0); }
            if every > 0 && p.frame % every == 0 { if let Some((0, y, false)) = p.gpu.shown() { let l = r.look(); save(&dir.join(format!("g{:06}.png", p.frame)), l.width as usize, l.height as usize, &r.grab((y / 240) as usize)); } }
            if p.frame + 1 == frames { last.sort_by(f64::total_cmp); println!("drawing took {:.2} ms a frame; the last 300: middle {:.2}, one in twenty over {:.2}, longest {:.2}", spent.as_secs_f64() * 1000.0 / frames as f64, last[last.len() / 2], last[last.len() * 19 / 20], last[last.len() - 1]); }
        }
        all.borrow_mut().append(&mut p.audio);
        if every > 0 && p.frame % every == 0 { shot(p, &dir.join(format!("f{:06}.png", p.frame))); }
        p.pad = keys.iter().rev().find(|k| k.0 <= p.frame).map_or(0, |k| k.1);
        let now = p.frame;
        if let Some(script) = &script {
            let at = p.whereabouts();
            if at != place { println!("frame {now}: {at:?}"); place = at; stale = held.clone(); }
            let mut once = controls::Once::default();
            for (_, s) in script.iter().filter(|s| s.0 == now) {
                let point = |s: &str| { let (x, y) = s.split_once('/').unwrap(); (x.parse().unwrap(), y.parse().unwrap()) };
                if let Some(k) = s.strip_prefix('+') { held.insert(k.to_string()); controls::press(&settings, place, k, false, &mut once); }
                else if let Some(k) = s.strip_prefix('-') { held.remove(k); }
                else if let Some(v) = s.strip_prefix("swing=") { once.swing += i64::from_str_radix(v, 16).unwrap() as i32; }
                else if let Some(v) = s.strip_prefix("move=") { let (x, y) = point(v); once.pointers.push(strike::pilot::Pointer::Move(x, y)); }
                else if let Some(v) = s.strip_prefix("click=") { let (x, y) = point(v); once.pointers.push(strike::pilot::Pointer::Click(x, y)); }
                else if s == "end" { ending = 8; }
                else { controls::press(&settings, place, s, false, &mut once); }
            }
            stale.retain(|k| held.contains(k));
            p.key_names = controls::names(&settings, place, false);
            p.use_hands(controls::hands(&settings, place, &held, &Default::default(), &stale), once);
            if ending > 0 { ending -= 1; p.pad = 9; }
        }
        for (_, c) in pokes.iter().filter(|c| c.0 == now) { poke(p, c); }
        p.frame < frames
    });
    shot(&pc, &out.join("last.png"));
    fs::write(out.join("ram.bin"), &pc.ram).unwrap();
    let wav = heard.take();
    println!("frame {} in {:.1?}, loud samples {}, prims {:?}", pc.frame, t.elapsed(), wav.iter().filter(|s: &&[i16; 2]| s[0].unsigned_abs() > 200).count(), pc.gpu.counts);
    let mut w = vec![]; let n = (wav.len() * 4) as u32;
    w.extend(b"RIFF"); w.extend((n + 36).to_le_bytes()); w.extend(b"WAVEfmt "); w.extend([16, 0, 0, 0, 1, 0, 2, 0]);
    w.extend(44100u32.to_le_bytes()); w.extend(176400u32.to_le_bytes()); w.extend([4, 0, 16, 0]); w.extend(b"data"); w.extend(n.to_le_bytes());
    for s in wav { w.extend(s[0].to_le_bytes()); w.extend(s[1].to_le_bytes()); }
    fs::write(out.join("audio.wav"), w).unwrap();
}
/// Objects in the two id tables: address, kind, description flags, position.
fn objects(m: &Pc) -> Vec<(u32, String, u32, [u32; 3])> {
    let r = |a: u32| u32::from_le_bytes(m.ram[(a & 0x1f_fffc) as usize..][..4].try_into().unwrap());
    let ram = |a: u32| a >= 0x8001_0000 && a < 0x8020_0000 && a & 3 == 0;
    let (perm, temp) = (r(0x8007_e158), r(0x8007_e15c));
    let mut list: Vec<u32> = (0..r(perm)).map(|k| r(perm + 4 + k * 4)).collect();
    list.extend((0..r(temp + 4)).filter(|k| r(temp + 16 + k * 8) != !0).map(|k| r(temp + 20 + k * 8)));
    list.into_iter().filter(|o| ram(*o) && ram(r(o + 12)) && ram(r(o + 16))).map(|o| {
        let kind = r(r(o + 12)).to_be_bytes().map(|b| if b.is_ascii_graphic() { b as char } else { '.' }).iter().collect();
        (o, kind, r(r(o + 16) + 0x20), [r(o + 0x2c), r(o + 0x30), r(o + 0x34)])
    }).collect()
}
fn poke(m: &mut Pc, c: &str) {
    if c == "win" {
        // Every mission of the campaign counts as done.
        let (n, t) = (m.r32(0x8008_8850), m.r32(0x8008_8854));
        for k in 0..n { m.w8(t + k * 4, 0); }
        println!("frame {}: {n} counters done", m.frame);
        return;
    }
    if let Some(k) = c.strip_prefix("lose=") {
        // The campaign has failed for reason number k, as mission action 0x38 does it.
        let (s, v) = (m.r32(0x8007_e6ec), m.r32(0x8007_52a4 + k.parse::<u32>().unwrap() * 4));
        m.w32(s + 0x14, v);
        println!("frame {}: lost, {v:x}", m.frame);
        return;
    }
    if c == "home" {
        let Some((o, kind, _, p)) = objects(m).into_iter().find(|o| o.1 == "ZONE" && o.2 & 0x80_0000 != 0) else { println!("no home"); return };
        println!("frame {}: home, {kind} {o:08x}", m.frame);
        for (a, v) in [(0x8008_3684, p[0]), (0x8008_3688, p[1] + 0x4_0000), (0x8008_368c, p[2]), (0x8008_36b8, 0), (0x8008_36bc, 0), (0x8008_36c0, 0)] { m.w32(a, v); }
        return;
    }
    let (what, v) = c.split_once('=').unwrap();
    if what == "goto" {
        let mut v = v.split('/');
        let (kind, want, n) = (v.next().unwrap(), v.next().unwrap().parse::<u32>().unwrap(), v.next().map_or(0, |n| n.parse().unwrap()));
        let Some((o, _, _, p)) = objects(m).into_iter().filter(|o| o.1 == kind && o.2 >> 29 == want).nth(n) else { println!("no {c}"); return };
        println!("frame {}: to {kind} {o:08x}", m.frame);
        m.w32(0x8008_3684, p[0]);
        m.w32(0x8008_3688, p[1] + 0x4_0000);
        m.w32(0x8008_368c, p[2]);
        for k in 0..3 { m.w32(0x8008_36b8 + k * 4, 0); } // stop
        return;
    }
    let (what, size) = what.split_once('.').unwrap_or((what, "4"));
    let hex = |s: &str| u32::from_str_radix(s, 16).unwrap();
    let a = match what.strip_prefix('*') { Some(p) => m.r32(hex(p)), None => hex(what) };
    match size { "1" => m.w8(a, hex(v) as u8), "2" => m.w16(a, hex(v) as u16), _ => m.w32(a, hex(v)) }
}
fn shot(p: &Pc, to: &Path) {
    let (w, h, d) = p.gpu.picture();
    save(to, w, h, &d);
}
fn save(to: &Path, w: usize, h: usize, d: &[u8]) {
    let mut e = png::Encoder::new(fs::File::create(to).unwrap(), w as u32, h as u32);
    e.set_color(png::ColorType::Rgb); e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(d).unwrap();
}
