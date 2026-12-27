//! Adapters: read a function's inputs from original memory, call the native version, write the result back.
use psx::{compare::Native, Machine};
use std::{cell::OnceCell, rc::Rc};
use strike::{clip, host::{Arg, Host, Ret}, math::{self, Tables}};

/// The machine seen as the surroundings of ported code.
struct World<'a>(&'a mut Machine);
thread_local! { static TABLES: OnceCell<Rc<Tables>> = const { OnceCell::new() }; }
/// Places on the disc are counted with the two seconds before its first sector, as the film code expects.
const LEAD_IN: u32 = 150 * 2048;
impl Host for World<'_> {
    fn r8(&mut self, a: u32) -> u8 { self.0.read8(a) }
    fn r16(&mut self, a: u32) -> u16 { self.0.read16(a) }
    fn r32(&mut self, a: u32) -> u32 { self.0.read32(a) }
    fn w8(&mut self, a: u32, v: u8) { self.0.write8(a, v) }
    fn w16(&mut self, a: u32, v: u16) { self.0.write16(a, v) }
    fn w32(&mut self, a: u32, v: u32) { self.0.write32(a, v) }
    fn call(&mut self, f: u32, args: &[u32]) -> u32 {
        // The callee may store its first four arguments just above its return point.
        let room = (args.len().max(4) as u32 * 4 + 7) & !7;
        let sp = self.push(room);
        for (k, v) in args.iter().enumerate().skip(4) { self.0.write32(sp + k as u32 * 4, *v); }
        let r = self.0.call_any(f, args);
        self.pop(room);
        r
    }
    fn push(&mut self, bytes: u32) -> u32 { self.0.r[29] -= bytes; self.0.r[29] }
    fn pop(&mut self, bytes: u32) { self.0.r[29] += bytes; }
    fn gte_ctl(&mut self, i: usize, v: u32) { self.0.gte.write_ctrl(i, v) }
    fn gte_put(&mut self, i: usize, v: u32) { self.0.gte.write_data(i, v) }
    fn gte_get(&mut self, i: usize) -> u32 { self.0.gte.read_data(i) }
    fn gte_run(&mut self, op: u32) { self.0.gte.command(op); }
    fn find_file(&mut self, path: &str) -> Option<(u32, u32)> { files::find_on_disc(&mut |s| self.0.cd.disc.sector(s)[24..24 + 2048].try_into().unwrap(), path).map(|(at, n)| (at + LEAD_IN, n)) }
    fn read_file(&mut self, at: u32, to: u32, bytes: u32) {
        let at = at - LEAD_IN;
        let mut done = 0;
        while done < bytes {
            let (s, from) = ((at + done) / 2048, (at + done) % 2048);
            let b = self.0.cd.disc.sector(s);
            let n = (2048 - from).min(bytes - done);
            for k in 0..n { self.0.write8(to + done + k, b[(24 + from + k) as usize]); }
            done += n;
        }
    }
    fn raw_sector(&mut self, at: u32, n: u32) -> [u8; 2352] { self.0.cd.disc.sector((at - LEAD_IN) / 2048 + n) }
    fn play_samples(&mut self, s: Vec<[i16; 2]>) { self.0.cd.play(s) }
    fn samples_left(&mut self) -> bool { self.0.cd.left() }
    fn stop_samples(&mut self) { self.0.cd.stop() }
    fn finish_uploads(&mut self) { if !self.0.comparing() { self.call(0x8005_d5ec, &[0]); } }
    fn decoded(&mut self) -> &mut std::collections::VecDeque<u8> { &mut self.0.decoded }
    fn interrupt(&mut self, f: u32) { if !self.0.comparing() { self.call(f, &[]); } }
    fn screen_send(&mut self, words: &[u32]) { for v in words { self.0.gpu.gp0(*v); } self.0.gpu.take_cost(); }
    fn screen_control(&mut self, word: u32) { self.0.gpu.gp1(word) }
    fn screen_take(&mut self) -> u32 { self.0.gpu.read() }
    fn random(&mut self) -> u32 { self.0.random() }
    fn sound_read(&mut self, reg: u32) -> u16 { self.0.spu.read(reg * 2) }
    fn sound_write(&mut self, reg: u32, v: u16) { self.0.spu.write(reg * 2, v) }
    fn sound_send(&mut self, data: &[u8]) { for b in data.chunks_exact(4) { self.0.spu.dma_write(u32::from_le_bytes(b.try_into().unwrap())); } }
    fn sound_take(&mut self, bytes: u32) -> Vec<u8> { (0..bytes / 4).flat_map(|_| self.0.spu.dma_read().to_le_bytes()).collect() }
    fn load_save(&mut self, name: &str) -> Option<Vec<u8>> { std::fs::read(self.0.saves.join(name)).ok() }
    /// The new file takes the old one's place only once it is complete.
    fn store_save(&mut self, name: &str, bytes: &[u8]) -> bool {
        let (new, old) = (self.0.saves.join(format!("{name}.new")), self.0.saves.join(name));
        std::fs::create_dir_all(&self.0.saves).and_then(|_| std::fs::write(&new, bytes)).and_then(|_| std::fs::rename(&new, &old)).is_ok()
    }
    /// The tables never change after loading, so read them once.
    fn tables(&mut self) -> Rc<Tables> {
        TABLES.with(|t| t.get_or_init(|| {
            let p = self.r32(0x8007_df10);
            Rc::new(Tables { sine: (0..1025).map(|k| self.i32(0x8007_2d98 + k * 4)).collect(), length: (0..128 * 64 + 64).map(|k| self.r16(p + k * 2)).collect() })
        }).clone())
    }
}
/// A function's arguments: four registers, then the stack.
fn args(m: &mut Machine) -> [u32; 12] { let sp = m.r[29]; std::array::from_fn(|k| if k < 4 { m.r[4 + k] } else { m.ram_r32(sp + k as u32 * 4) }) }

// Pure functions take and return plain values, so these write the results where the original does.
mod pure {
    use super::*;
    /// Options follow the command as further arguments, so they start at the caller's second slot.
    pub fn command(w: &mut impl Host, what: u32, a: u32, b: u32, c: u32) -> u32 {
        let sp = w.push(0);
        for (k, v) in [a, b, c].into_iter().enumerate() { w.w32(sp + 4 + k as u32 * 4, v); }
        sound::command(w, what, sp + 4)
    }
    pub fn new_engine(w: &mut impl Host, a: u32, b: u32, c: u32, d: u32) -> u32 {
        let sp = w.push(0);
        for (k, v) in [a, b, c, d].into_iter().enumerate() { w.w32(sp + k as u32 * 4, v); }
        music::new_engine(w, sp)
    }
    /// The values follow as further arguments.
    pub fn format(w: &mut impl Host, to: u32, pattern: u32, a: u32, b: u32) -> i32 {
        let sp = w.push(0);
        w.w32(sp + 8, a); w.w32(sp + 12, b);
        strings::format(w, to, pattern, sp + 8)
    }
    pub fn sin_cos(w: &mut impl Host, v: u32, s: u32, c: u32) { let r = w.tables().sin_cos(v); w.set(s, r.0); w.set(c, r.1); }
    pub fn rotate(w: &mut impl Host, v: u32, x: u32, y: u32) { let p = (w.i32(x), w.i32(y)); let r = w.tables().rotate(v, p.0, p.1); w.set(x, r.0); w.set(y, r.1); }
    pub fn line_side(w: &mut impl Host, x: i32, y: i32, ox: i32, oy: i32, a: u32) -> i32 { w.tables().line_side(x, y, ox, oy, a) }
    pub fn length(w: &mut impl Host, x: i32, y: i32) -> i32 { w.tables().length(x, y) }
    pub fn div_unsigned(_: &mut impl Host, n: u32, d: u32) -> u32 { math::div_unsigned(n, d) }
    pub fn div(_: &mut impl Host, n: i32, d: i32) -> i32 { math::div(n, d) }
    pub fn sqrt(_: &mut impl Host, v: u32) -> u32 { math::sqrt(v) }
    pub fn line_visible(_: &mut impl Host, a: i32, b: i32, c: i32, d: i32) -> bool { clip::line_visible((a, b), (c, d), clip::SCREEN) }
}
use strike::*;
macro_rules! natives { ($($addr:literal $m:ident::$f:ident($($k:literal)*) $ret:literal;)*) => { &[$(Native {
    addr: $addr, name: stringify!($f), returns: $ret,
    f: { fn h(m: &mut Machine) { let _v = args(m); let r = Ret::ret($m::$f(&mut World(m) $(, Arg::arg(_v[$k]))*)); if $ret { m.r[2] = r; } } h },
}),*] } }
/// Disc access, which works in another way than the original's. In both programs.
pub const REPLACED: &[Native] = natives! {
    0x8001d964 files::open_in(0 1 2) true;
    0x8001db4c files::open(0 1) true;
    0x8001dd78 files::seek(0 1 2) true;
    0x8001e070 files::read(0 1 2 3) true;
    0x8001e404 files::read_now(0 1 2) true;
    0x8001d828 files::close(0) true;
    0x8001eb18 files::read_all(0 1 2) true;
    0x8001ec00 files::load(0 1 2 3) true;
    0x8001ece0 files::load_new(0 1 2 3 4) true;
};
/// The drawing library. `NATIVE=draw` compares it with the original by what is in video memory afterwards.
pub const DRAWING: &[Native] = natives! {
    0x8005d14c screen::reset(0) true;
    0x8005d3bc screen::set_debug(0) true;
    0x8005d4d4 screen::chip() true;
    0x8005d550 screen::show(0) false;
    0x8005d5ec screen::sync(0) true;
    0x8005d780 screen::clear(0 1 2 3) true;
    0x8005d814 screen::load(0 1) true;
    0x8005d878 screen::store(0 1) true;
    0x8005d8dc screen::shift(0 1 2) true;
    0x8005da58 screen::empty_list(0 1) true;
    0x8005daf0 screen::draw_one(0) false;
    0x8005db50 screen::draw_list(0) false;
    0x8005e2d4 screen::make_settings(0 1) false;
    0x8005dbc4 screen::use_settings(0) true;
    0x8005dc88 screen::settings(0) true;
    0x8005dcc0 screen::use_display(0) true;
    0x8005e0e4 screen::display(0) true;
};
/// The picture decoder, compared by the pixels it makes, also with `NATIVE=draw`.
pub const DECODER: &[Native] = natives! {
    0x8007267c pictures::reset(0) false;
    0x800727ac pictures::put(0 1) false;
    0x80072828 pictures::take(0 1) false;
};
/// The rest of it. The chip's own version of these has nothing to compare with.
pub const DECODER_WAITS: &[Native] = natives! {
    0x80072848 pictures::codes_done(0) true;
    0x80072868 pictures::pixels_done(0) true;
    0x80072888 pictures::on_codes(0) true;
    0x800728ac pictures::on_pixels(0) true;
};
/// The sound library, compared with NATIVE=draw too, by what is in the sound chip afterwards.
pub const SOUND: &[Native] = natives! {
    0x8006c1a0 soundchip::share(0 1) true;
    0x8006c1f4 soundchip::take(0) true;
    0x8006c7bc soundchip::give_back(0) false;
    0x8006d4a8 soundchip::echo_voices(0 1) true;
    0x800657d0 soundchip::no_echo() false;
    0x8006d67c soundchip::alarm(0) true;
    0x8006d7ac soundchip::alarm_place(0) true;
    0x8006d854 soundchip::key(0 1) false;
    0x8006df5c soundchip::status(0) true;
    0x8006d8cc soundchip::set_voice(0) false;
    0x8006e294 soundchip::set_volume(0) false;
    0x80061218 soundchip::set_loudness(0 1) false;
    0x80061158 soundchip::loudness(0) false;
    0x8006e050 soundchip::send(0 1) true;
    0x8006dff0 soundchip::fetch(0 1) true;
    0x8006e0b0 soundchip::set_place(0) true;
    0x8006e0ec soundchip::place() true;
    0x8006e104 soundchip::set_mode(0) true;
    0x8006e138 soundchip::mode() true;
    0x8006e234 soundchip::on_sent(0) true;
    0x80064118 voices::open() false;
    0x80064158 voices::set_table(0 1 2) false;
    0x80064c68 voices::reserve(0) true;
    0x80064ca0 voices::close_bank(0) false;
    0x80064d8c voices::open_bank(0 1) true;
    0x80065270 voices::send_samples(0 1) true;
    0x80061498 voices::note_on(0 1 2 3) true;
    0x8006145c voices::note_off(0 1) true;
    0x80069b00 voices::tone_on(0 1 2 3 4 5 6) true;
    0x80069ef0 voices::tone_off(0 1 2 3 4) true;
    0x8006a6b4 voices::bend(0 1 2 3 4 5 6) true;
    0x8006aa68 voices::set_volume(0 1 2) true;
    0x800614e4 voices::tick() false;
};
/// The rest of it: nothing to compare.
pub const SOUND_WAITS: &[Native] = natives! {
    0x8006e17c soundchip::sent(0) true;
    0x80064748 voices::start_clock() false;
    0x80064788 voices::stop_clock() false;
    0x80065340 voices::samples_sent(0) true;
};
/// Recordings, and the start of the disc: these work the sound output directly, so they are not run when comparing.
pub const DIRECT: &[Native] = natives! {
    0x800201b8 program::run() false;
    0x80071758 program::random() true;
    0x80071738 program::copy(0 1 2) true;
    0x80060870 program::start_transforms() false;
    0x8005fd98 program::television() true;
    0x8004ee58 program::speech_room() true;
    0x8001d674 files::start(0 1 2) true;
    0x8001d7d4 files::stop() true;
    0x800567f4 recording::play(0 1 2) false;
    0x80056884 recording::play_named(0 1) false;
    0x800568c0 recording::step() false;
    0x8005660c recording::stop() false;
    0x0009e800 recording::start_music() false;
    0x0009e76c recording::stop_music() false;
    0x000a3138 card::size() true;
    0x000a3140 card::open(0 1) true;
    0x000a3128 card::close() false;
    0x000a31f8 card::start() false;
    0x000a32b4 card::stop() false;
    0x000a32dc card::state() true;
    0x000a3644 card::format() true;
    0x000a3760 card::find(0) true;
    0x000a3938 card::has_room(0) true;
    0x000a380c card::read(0 1 2) true;
    0x000a3d2c card::write(0 1 2 3) true;
    0x000a1d8c card::busy() true;
    0x000a1e00 card::failed() true;
};
/// In both programs.
pub const COMMON: &[Native] = natives! {
    0x80017fd4 pure::sin_cos(0 1 2) false;
    0x8001a814 pure::rotate(0 1 2) false;
    0x8001a290 pure::line_side(0 1 2 3 4) true;
    0x80018ce8 pure::length(0 1) true;
    0x8001832c pure::div_unsigned(0 1) true;
    0x80018384 pure::div(0 1) true;
    0x800182e0 pure::sqrt(0) true;
    0x8003a680 nearest::closer(0 1) true;
    0x800436d8 land::map_layer(0 1 2) true;
    0x80043150 land::cell_centre(0 1 2) false;
    0x8001602c light::shade(0 1 2) true;
    0x80016198 light::plain_colour(0 1) true;
    0x80018cc8 list::remove(0) false;
    0x80018a14 list::push_front(0 1) false;
    0x800189f0 list::push_front(0 1) false;
    0x80018a54 list::push_before(0 1) false;
    0x80018a34 list::push_back(0 1) false;
    0x800263ac list::find_pair(0 1 2 3) true;
    0x80042e98 list::delete_entry(0 1) false;
    0x8003a78c list::insert_record(0 1 2) false;
    0x8003a88c list::delete_record(0 1) false;
    0x80019ba4 list::permanent(0 1) true;
    0x80019b5c list::temporary(0 1) true;
    0x800197f8 list::random() true;
    0x800179f4 pad::update(0 1 2) false;
    0x8001744c pad::queue(0 1) true;
    0x80017b20 pad::dequeue(0 1 2) true;
    0x8005a254 song::next_time(0 1) true;
    0x8005a5b0 song::skip_step(0) false;
    0x80059ba8 song::section_on(0) true;
    0x8001aa9c matrix::use_matrix(0 1 2) false;
    0x8001ab8c matrix::use_inverse(0 1 2) false;
    0x8001af30 matrix::rotate_point(0 1 2) false;
    0x8001afd0 matrix::transform_point(0 1 2) false;
    0x8001ad78 matrix::rotate_points(0 1 2 3) false;
    0x80019cfc matrix::reciprocal(0) true;
    0x80019d88 matrix::reciprocal_signed(0) true;
    0x80019e90 matrix::length_squared(0) true;
    0x80019ee0 matrix::normalize(0) true;
    0x8001a550 matrix::cross(0 1 2) false;
    0x8001a614 matrix::add_scaled(0 1 2 3) false;
    0x80018dbc matrix::identity(0) false;
    0x80018ecc matrix::axis_rotation(0 1 2) false;
    0x8001907c matrix::from_angles(0 1 2 3) false;
    0x80019044 matrix::set_row(0 1 2) false;
    0x80019004 matrix::get_row(0 1 2) false;
    0x80018de8 matrix::copy(0 1) false;
    0x80017008 matrix::project(0 1) false;
    0x80017294 matrix::project_points(0 1 2 3 4) true;
    0x8001713c matrix::project_points_3d(0 1 2 3 4 5) true;
    0x80019c5c matrix::project_sizes(0 1 2 3) false;
    0x80014498 model::scratch_reset() false;
    0x800144ac model::scratch(0) true;
    0x80015070 model::set_angles(0 1) false;
    0x800150a8 model::set_position(0 1) false;
    0x80015018 model::add_angles(0 1) false;
    0x80015170 model::update_centre(0 1) false;
    0x80016d88 model::to_view(0 1) false;
    0x80015220 model::place_in_view(0 1 2) false;
    0x800154b0 model::project_flat(0) true;
    0x80015388 model::project_3d(0) true;
    0x800150d0 model::plain_order(0) false;
    0x8001650c model::draw_model(0 1) true;
    0x80015f70 model::draw_faces(0) false;
    0x800155c8 model::shape(0 1) true;
    0x80015d6c model::paint(0 1) false;
    0x800168fc model::draw_piece(0 1 2) false;
    0x80013e5c draw::blend_rect(0 1) false;
    0x80013efc draw::flat_quad(0 1) false;
    0x80050b94 draw::image_palette(0) true;
    0x80050c38 draw::image_quad_at(0 1 2 3) false;
    0x80050dbc draw::image_part(0 1 2 3 4 5 6) false;
    0x80050b78 draw::text_colour(0) false;
    0x80051b10 draw::move_pen(0 1) false;
    0x80050c10 draw::pixels_per_unit(0) true;
    0x80051008 draw::draw_glyphs_normally() false;
    0x800519e8 draw::use_font(0) false;
    0x80051494 draw::compare_codes(0 1) true;
    0x80051568 draw::glyph(0) true;
    0x8005147c draw::next_char(0) true;
    0x800515e4 draw::text(0) false;
    0x80051810 draw::measure(0 1 2 3 4 5) false;
    0x80051990 draw::width_of(0 1) true;
    0x800519c8 draw::width(0) true;
    0x80051768 draw::text_at(0 1 2) false;
    0x800506fc draw::text_centred_by(0 1 2 3) false;
    0x800506a8 draw::text_centred(0 1 2) false;
    0x800373a8 draw::text_shadowed(0 1 2 3 4) false;
    0x80035d0c texture::ground_page(0 1) true;
    0x80035954 texture::page_for(0 1 2 3 4) true;
    0x80017be4 motion::turn_towards(0 1 2 3 4 5) true;
    0x80017f00 motion::move_towards(0 1 2 3 4 5) false;
    0x800180a4 motion::direction_of(0 1) true;
    0x80029fa4 motion::waypoint_distance(0 1 2) true;
    0x8002a000 motion::waypoint_heading(0 1 2) true;
    0x80029f50 motion::cruise_speed(0) true;
    0x8002a08c motion::is_kind_nine(0) true;
    0x80029ed4 motion::surface_direction(0) true;
    0x8003d4dc motion::advance(0 1 2 3) false;
    0x8003ea7c motion::drive(0 1 2) false;
    0x80044cc8 object::block_model(0 1) true;
    0x80044d34 object::streamed_model(0 1 2) true;
    0x8003ba70 object::refresh_model(0) true;
    0x8003b3e4 object::load_size(0 1) true;
    0x80048030 object::widest(0) true;
    0x80047d94 object::grid_remove(0) false;
    0x80047bc0 object::grid_add(0) false;
    0x80047fa8 object::grid_move(0) false;
    0x80047b84 object::retire(0) false;
    0x800480d4 object::free_later(0) false;
    0x80046174 object::destroy(0) false;
    0x8003b538 object::prepare(0) true;
    0x8003b574 object::prepare_part(0) false;
    0x800466a4 object::for_each(0 1 2) true;
    0x8003b88c object::update(0) false;
    0x80046774 object::update_awake(0) true;
    0x800467bc object::update_awake_near(0) true;
    0x80031eec object::sweep(0 1 2) false;
    0x800322b8 object::sweep_against(0) true;
    0x80033620 object::search_visit(0) true;
    0x8004857c object::draw_behind(0) false;
    0x8003aa64 object::locate_model(0 1 2) true;
    0x8003ca6c object::locate(0 1 2) true;
    0x80034d0c object::locate_middle(0 1 2) true;
    0x80031edc object::nothing() true;
    0x8004655c object::clear_highlight(0) false;
    0x80046418 object::part_named(0 1) true;
    0x80030e00 object::other_solid(0 1) true;
    0x800312d0 object::near_mark(0) true;
    0x80024564 object::can_target(0 1) true;
    0x80034c64 object::report_pickup(0 1) false;
    0x80031870 object::spin(0) true;
    0x80040934 object::animate(0 1 2) true;
    0x8003736c object::wrap16(0) true;
    0x800334cc sweep::search_cell(0 1) true;
    0x8003314c sweep::search(0) true;
    0x8003239c sweep::hit_test(0) true;
    0x8003a0d4 nearest::offer(0 1 2 3) false;
    0x800498a0 nearest::offer_enemy(0) true;
    0x8003a92c nearest::set_loudness(0) false;
    0x8003a268 nearest::update() false;
    0x800409c0 effect::think(0) true;
    0x80040cf0 effect::travel(0) true;
    0x800413b4 effect::draw(0) true;
    0x8003aa9c object::attach_point(0 1 2 3 4) true;
    0x8003ace8 object::attach_point_2(0 1 2 3 4) true;
    0x8003638c object::draw_with_parts(0) true;
    0x80014888 model::load_textures(0) true;
    0x8003ce1c motion::step_forward(0 1 2 3) false;
    0x800142ec list::ring_read(0 1 2) true;
    0x8002650c list::next_message(0 1) true;
    0x800194f4 camera::transpose(0 1) false;
    0x80018f9c camera::invert(0 1) false;
    0x80016cd8 camera::move_to(0) false;
    0x80016e40 camera::move_forward(0) false;
    0x80016f04 camera::place(0 1 2 3) false;
    0x800296ec route::kind(0) true;
    0x8003d6e8 route::set_wait(0 1) false;
    0x8003d744 route::clear_wait(0 1) false;
    0x8002973c route::blocked(0) true;
    0x800298dc route::next_step(0) false;
    0x8003dfb0 route::follow(0 1 2) false;
    0x8003dd18 route::travel(0 1) false;
    0x8003fa34 shot::fly(0) true;
    0x8003ee3c shot::think(0 1 2 3) true;
    0x8003f774 shot::trail(0) false;
    0x8003fc3c shot::hit_ground(0) true;
    0x8003fab4 shot::land_hit(0) false;
    0x80040858 effect::start(0 1 2 3 4 5 6 7 8 9 10) true;
    0x80040540 effect::create(0) true;
    0x80040838 effect::create(0) true;
    0x8004021c effect::scatter(0 1) true;
    0x80040520 effect::scatter(0 1) true;
    0x800196b0 spawn::take(0) true;
    0x800196e0 spawn::give(0 1) false;
    0x80023f00 spawn::give_model(0) false;
    0x80019a74 spawn::new_id(0 1) true;
    0x80019b04 spawn::free_id(0 1) false;
    0x80019a30 spawn::set_permanent(0 1 2) false;
    0x80045fd4 spawn::allocate(0) true;
    0x800460a4 spawn::free(0) true;
    0x80046138 spawn::join(0 1) false;
    0x800464bc spawn::detach(0) false;
    0x8003b7b4 spawn::set_up(0 1) true;
    0x80027868 spawn::model_number(0 1) true;
    0x8004626c spawn::create(0 1 2 3) true;
    0x80046208 spawn::add(0 1 2 3) true;
    0x80047b34 spawn::enter(0) false;
    0x8004813c spawn::enter_list(0) false;
    0x8003b694 spawn::drop_model(0) false;
    0x8004819c spawn::free_waiting() false;
    0x80033ff4 vehicle::think(0) true;
    0x800341f0 vehicle::patrol(0) true;
    0x8003a9dc vehicle::damage(0 1 2) false;
    0x80034b50 vehicle::target(0 1) true;
    0x80049b94 vehicle::armed_think(0) true;
    0x80049c04 vehicle::armed_patrol(0) true;
    0x800456f4 vehicle::aim(0) true;
    0x8004c0b0 vehicle::fire(0 1 2) true;
    0x800245d8 vehicle::in_sight(0 1 2) true;
    0x80036bf8 vehicle::rotate(0) true;
    0x8003c67c vehicle::place(0) true;
    0x8003ca90 vehicle::part_place(0 1 2 3) true;
    0x8003cc94 vehicle::draw(0) true;
    0x8003cb5c vehicle::shadows(0) false;
    0x800330f0 sweep::visit_near(0 1 2 3 4 5 6 7) false;
    0x8002cb1c player::gauge(0 1 2) true;
    0x8002cb38 player::status_field(0 1 2) true;
    0x8003056c player::set_hover() false;
    0x800305ec player::release_load() false;
    0x8002d300 player::engine_sound() false;
    0x8002f280 player::engine_volume() false;
    0x8002d610 player::finish_message() false;
    0x8002d6a0 player::burn_fuel() false;
    0x8002f194 player::rescue_steps() false;
    0x80030e28 player::look_at(0) true;
    0x80014204 list::ring_write(0 1 2) true;
    0x80026414 list::pairs_size(0) true;
    0x8002644c list::send_message(0 1) true;
    0x80042f20 list::sort_falling(0) false;
    0x80043038 list::sort_rising(0) false;
    0x800514bc list::search(0 1 2 3 4) true;
    0x80017890 pad::binding(0 1 2 3) true;
    0x80017a38 pad::poll(0 1) true;
    0x8001f470 pad::raw_buttons(0) true;
    0x8001f4e0 pad::buttons(0) true;
    0x8001f764 pad::replayed(0 1) true;
    0x8005a130 song::play(0 1) true;
    0x80037224 draw::gauge_colour(0 1 2) true;
    0x8002be04 flight::think(0) true;
    0x80030750 flight::read_controls() false;
    0x8002bf44 flight::steer(0) true;
    0x8002ccb4 flight::move_by(0) false;
    0x8002fc8c flight::hook() false;
    0x8002f424 flight::winch() false;
    0x8002ea38 flight::landing() false;
    0x8002da5c flight::crash() false;
    0x8002e1ac flight::break_up() false;
    0x80030234 flight::fire() false;
    0x8002d2a8 flight::stop_gun() false;
    0x8002c4c4 flight::draw(0) true;
    0x80046450 flight::last_part(0) true;
    0x80046474 flight::take_last_part(0) true;
    0x8003d100 flight::angles_between(0 1 2) false;
    0x80013778 draw::flush() false;
    0x80013c7c draw::outline(0 1) false;
    0x80048430 view::list_seen() false;
    0x800489b0 view::collect(0 1 2 3) false;
    0x8003b658 view::drop_models(0) true;
    0x80046804 view::update_objects() false;
    0x8001a130 view::set_length(0 1) false;
    0x800444c0 view::follow() false;
    0x80043758 view::choose_blocks(0) false;
    0x800440a8 view::stream(0 1 2) true;
    0x80036328 view::new_texture_frame() false;
    0x800450d0 ground::prepare_textures() false;
    0x800198ec sequence::random_below(0) true;
    0x8001a008 sequence::set_length(0 1) false;
    0x8001b070 sequence::from_polar(0 1 2 3) false;
    0x80042210 sequence::begin(0 1 2 3 4) true;
    0x800422cc sequence::run_all() false;
    0x80041b9c sequence::run(0) true;
    0x8003aee8 object::attach_point_3(0 1 2 3 4) true;
    0x80028d68 timer::tick() false;
    0x80028e68 timer::calm_music() false;
    0x80028ec0 timer::count_down() false;
    0x8002b148 timer::run_events(0 1 2 3 4) true;
    0x8002af60 timer::run_events_at(0 1 2 3 4 5) true;
    0x8004d3cc timer::check_areas() false;
    0x8004d86c timer::check_area(0) false;
    0x8004da40 timer::crossed(0 1 2) true;
    0x8004d314 timer::check_zones() false;
    0x800465b0 timer::clear_highlights() false;
    0x800465d8 timer::visit_all(0) false;
    0x80013424 tension::measure() false;
    0x80038564 tension::reset() false;
    0x80038570 tension::add_threat(0) true;
    0x80038828 tension::report() false;
    0x800134ac tension::place_listener() false;
    0x80038240 panel::face(0) true;
    0x80050720 panel::number(0 1 2) true;
    0x80050638 panel::text_right(0 1 2) false;
    0x80051438 panel::named_text(0 1 2) false;
    0x80037470 panel::compass_box() false;
    0x800374ac panel::compass() false;
    0x800376b0 panel::draw() false;
    0x80038170 panel::next_caller() false;
    0x80038284 panel::sprite(0 1 2) false;
    0x8001fea4 pure::format(0 1 2 3) true;
    0x80024dcc pure::command(0 1 2 3) true;
    0x800266a0 sound::playing(0) true;
    0x80026658 sound::new_playing() true;
    0x8004e0d8 sound::volumes(0 1 2) true;
    0x8002af3c action::act(0 1 2) true;
    0x8002ae98 action::aim(0 1 2) true;
    0x8002ac74 action::act_on(0 1 2) true;
    0x80028f98 action::countdown(0 1) true;
    0x800290a8 action::counter(0 1) true;
    0x8004d454 action::zone(0 1) true;
    0x8002a74c action::mission(0 1) true;
    0x80028eac action::keep_music(0) false;
    0x80028ea0 action::music() true;
    0x80028024 action::placed_id(0) true;
    0x800291a8 action::count_group(0 1 2 3) false;
    0x80029444 action::named_group(0) true;
    0x800294a8 action::count_named(0 1 2) false;
    0x800297e0 junction::change(0 1 2) true;
    0x80029b3c junction::join(0 1) true;
    0x80029ec4 junction::id_of(0) true;
    0x80029b90 junction::leave(0 1) true;
    0x8003ea04 junction::leave_all(0) false;
    0x80029c3c junction::step_before(0 1) true;
    0x80029cf0 junction::step_after(0 1) true;
    0x80029da4 junction::waypoint(0 1 2 3) false;
    0x8002a1bc junction::step_position(0 1 2) false;
    0x8002a1a8 junction::is_junction(0) true;
    0x8002a16c junction::number(0) true;
    0x8002a0a0 junction::set_choice(0 1 2) true;
    0x8002a448 junction::choose(0) true;
    0x8002a610 junction::choose_leader(0 1) true;
    0x8002a210 junction::follows(0 1) true;
    0x8002a244 junction::skip_pause(0) true;
    0x8002a264 junction::lower_pace(0) false;
    0x8003d7a4 junction::give_way(0 1 2) true;
    0x8004b774 weapon::delay(0) true;
    0x8004b5d4 weapon::rest(0) true;
    0x8004bfdc weapon::refill(0 1) false;
    0x8004c4e0 weapon::next_barrel(0) true;
    0x8004c56c weapon::part_number(0 1) true;
    0x8004c114 weapon::gun_of_kind(0 1) true;
    0x8004c154 weapon::fire(0 1) true;
    0x8003cf10 weapon::step_along(0 1 2) false;
    0x8003d1c0 weapon::angles_of(0 1) false;
    0x8004c59c weapon::launch(0) false;
    0x8003eec0 weapon::add_shot(0 1 2 3 4 5 6 7 8 9 10 11) true;
    0x8003f638 weapon::lure(0 1 2 3 4) false;
    0x8003f68c weapon::is_missile(0) true;
    0x8003f6a8 weapon::lure_one(0 1) true;
    0x800337d0 weapon::visit_big(0 1 2 3 4 5 6) true;
    0x8003f438 weapon::blast(0 1 2 3 4) false;
    0x8003f4d0 weapon::blast_one(0 1) true;
    0x80024348 weapon::best_target(0 1 2 3 4 5) true;
    0x800244bc weapon::compare_threat(0 1) true;
    0x8004a930 weapon::keep_target(0 1 2) true;
    0x8003efc4 weapon::home(0) true;
    0x8003d5e0 combat::move_back(0 1 2 3) false;
    0x8003ebd4 combat::back_off(0 1 2) false;
    0x80024044 combat::think_again(0) false;
    0x8002404c combat::choose_order(0 1) false;
    0x800240d4 combat::notice(0 1) false;
    0x80024234 combat::forget(0) false;
    0x80024248 combat::look_round(0 1 2 3 4) true;
    0x800242a8 combat::noticeable(0 1) true;
    0x80049e08 combat::think(0) true;
    0x80049f14 combat::shoot(0) false;
    0x8004a044 combat::drive(0) false;
    0x8004adf8 combat::steer(0 1 2 3 4 5 6 7) false;
    0x8004aa88 combat::meet(0 1 2) true;
    0x800277b4 person::animation_name(0) true;
    0x8001234c person::find_animation(0 1) true;
    0x800123ac person::animation(0 1) true;
    0x80012054 person::play_next(0 1) true;
    0x80011f84 person::play(0 1) true;
    0x800120ac person::animate(0) false;
    0x800121cc person::face(0 1) false;
    0x8001250c person::picture(0 1 2) true;
    0x80012478 person::picture_own(0 1 2) true;
    0x80012724 person::frame(0 1 2 3) true;
    0x80034d5c person::draw(0) true;
    0x8002441c person::friend_landed(0 1) true;
    0x800243b4 person::distance(0 1) true;
    0x80024460 person::compare_distance(0 1) true;
    0x800343a8 person::think(0) true;
    0x800400fc effect::set_up(0 1 2) true;
    0x80014fc8 model::set_up(0 1) false;
    0x80018d84 model::unit(0) false;
    0x8003ecf8 shot::set_up(0 1 2) true;
    0x80048294 object::tell(0 1 2 3) true;
    0x8003aa20 object::landed(0 1 2) false;
    0x800369d8 object::drop(0) true;
    0x8003689c object::swing(0) true;
    0x80033ef8 vehicle::meet(0 1 2) true;
    0x80049b68 vehicle::speeds(0 1 2) true;
    0x8004dbe4 sound::level(0 1) true;
    0x8004dc0c sound::set_level(0 1 2) false;
    0x8004dc34 sound::fixed(0 1 2) true;
    0x8004dc3c sound::channel_volumes(0 1 2) true;
    0x8004dca8 sound::scaled(0 1) true;
    0x80023ec4 spawn::take_model(0) true;
    0x8004d520 timer::check_zone(0) false;
    0x8004d4dc timer::rouse(0) true;
    0x80058a64 music::random(0) true;
    0x80058a9c music::between(0 1) true;
    0x80058620 music::chunk(0 1 2 3) true;
    0x800588b4 music::after_chunk(0) true;
    0x800584a0 music::part_kind(0) true;
    0x80058418 music::free_player(0 1) true;
    0x800583b4 music::find(0 1 2) true;
    0x80058354 music::section(0 1 2) true;
    0x80057320 music::state(0 1 2) true;
    0x80058d50 music::queue_full(0) true;
    0x80058c84 music::queue_add(0 1) true;
    0x80058d00 music::queue_take(0 1) true;
    0x800570d4 music::start(0 1 2 3 4) false;
    0x8005715c music::start_now(0) false;
    0x80057444 music::follow(0 1 2 3 4) false;
    0x800574c0 music::follow_none(0 1 2) false;
    0x80057168 music::leave(0 1 2) false;
    0x800574f0 music::mix(0 1 2 3) false;
    0x80057260 music::pause(0 1) false;
    0x800572a0 music::resume(0 1) false;
    0x80057604 music::leave_all(0) false;
    0x800572e8 music::hush(0 1 2) false;
    0x80057d08 music::hush_paused(0) false;
    0x80057d88 music::end_notes(0 1 2 3) false;
    0x800584f4 music::add_note(0 1) true;
    0x80057fb0 music::prepare(0 1 2) false;
    0x800579ec music::seek(0 1) false;
    0x80057b24 music::advance(0) true;
    0x800576e8 music::update(0) false;
    0x80059db0 music::curve(0 1 2) true;
    0x80059c28 music::begin(0 1 2 3) false;
    0x80059cf8 music::catch_up(0 1 2) true;
    0x80059e78 music::end_own_notes(0) false;
    0x80059d70 music::finish(0) false;
    0x800580a0 music::pass_on(0 1) false;
    0x80059a60 music::strike(0 1) false;
    0x8005a59c music::rewind(0) false;
    0x80059ed8 music::steps_start(0 1 2 3 4) false;
    0x8005a048 music::steps_seek(0 1 2) true;
    0x8005a104 music::steps_stop(0) false;
    0x8005a274 music::choose_note(0 1) true;
    0x80058ddc music::track_set(0 1) false;
    0x80059944 music::take_track(0) true;
    0x800599a0 music::free_track(0 1) false;
    0x8005902c music::long_number(0 1 2) true;
    0x80058de8 music::track_begin(0 1) true;
    0x80058e4c music::track_again(0 1) true;
    0x800598c8 music::track_message(0 1 2) false;
    0x80058e7c music::track_play(0 1 2) true;
    0x80059230 music::tracks_start(0 1 2 3 4) false;
    0x80059618 music::tracks_load(0 1) true;
    0x80059324 music::tracks_seek(0 1 2) true;
    0x80059414 music::tracks_stop(0) false;
    0x80059490 music::tracks_play(0 1) true;
    0x8004f4c8 sound::random(0) true;
    0x8004f500 sound::between(0 1) true;
    0x8004f534 sound::any_pitch(0) true;
    0x8004ffd4 sound::pitch(0 1) true;
    0x8004f58c sound::bend(0 1) true;
    0x8004e304 sound::master(0) true;
    0x8004e324 sound::set_master(0 1) false;
    0x800274a4 sound::set_effects_level(0) false;
    0x80027498 sound::music_level() true;
    0x80027414 sound::set_music_level(0) true;
    0x8002733c sound::fill_curve() false;
    0x8004e55c sound::note(0 1) true;
    0x80025d38 sound::note(0 1) true;
    0x8004e86c sound::play_once(0 1 2 3) false;
    0x8004e1d0 sound::free_voice() true;
    0x8004e9ec sound::take_voice() true;
    0x8004ea18 sound::free(0) false;
    0x8004ea30 sound::voice_on(0 1 2 3 4) false;
    0x8004eb38 sound::voice_off(0) false;
    0x8004eb94 sound::voice_change(0 1 2 3) false;
    0x800259a4 sound::placed(0 1 2 3 4) true;
    0x80025ab8 sound::heard(0 1 2 3 4 5 6 7) true;
    0x80026624 sound::approach(0) true;
    0x800266e0 sound::rotor_start(0) false;
    0x800268dc sound::rotor_stop() false;
    0x80026970 sound::rotor_change(0) false;
    0x80026b5c sound::rotor_wander() false;
    0x800271f0 sound::noise(0 1 2) false;
    0x800260e4 sound::music_start(0) false;
    0x80026238 sound::music_change(0) false;
    0x80027500 sound::special_over(0) false;
    0x8002703c sound::music_fade() false;
    0x80027568 sound::duck() false;
    0x800275d8 sound::unduck() false;
    0x8005001c sound::speaking() true;
    0x8004e298 sound::run_library() false;
    0x80024bf4 sound::update() false;
    0x8002534c sound::queued(0 1) false;
    0x80026698 sound::forget(0) false;
    0x8004b290 texture::unpack(0 1) true;
    0x80039988 texture::decode(0 1 2 3) true;
    0x80039ca8 texture::codes_taken() false;
    0x80039d04 texture::picture_ready() false;
    0x800433a8 blocks::load(0 1 2) false;
    0x800431a8 blocks::loaded(0) false;
    0x80044db8 blocks::set_textures(0 1) false;
    0x80044f94 blocks::drop_sounds(0) false;
    0x80044c20 blocks::prepare_models(0) false;
    0x800144cc blocks::prepare_model(0 1 2 3) true;
    0x80014b44 blocks::prepare_face(0 1) true;
    0x8002c724 object::place_hanging(0 1 2 3) true;
    0x80030d58 object::hook(0) false;
    0x8003b70c object::each_part(0 1 2) false;
    0x8003f408 object::protect(0 1) true;
    0x8002473c object::may_be_hit(0) true;
    0x8003f198 shot::hit(0 1 2) false;
    0x8003f208 shot::explode_on(0 1 2 3 4) true;
    0x8004bd78 weapon::refill_matching(0 1 2) false;
    0x8004be34 weapon::exchange(0 1 2 3) false;
    0x8004be88 weapon::set_type(0 1 2) false;
    0x8003dae0 route::take(0 1) false;
    0x8003e8b8 route::is_nearest(0 1) true;
    0x8003e960 route::stand_on(0 1) true;
    0x8003e5c8 route::keep_place(0) false;
    0x8004991c vehicle::message(0 1 2 3) true;
    0x8002402c vehicle::set_aim(0 1) false;
    0x800278a8 person::last_sequence(0 1) true;
    0x80033960 person::message(0 1 2 3) true;
    0x8004a67c combat::boat_think(0) true;
    0x8004a814 combat::jet_think(0) true;
    0x8003e444 route::keep_up(0) false;
    0x80029f10 route::lift(0) true;
    0x8003da68 route::quit(0) true;
    0x8002a044 route::heading_to(0 1 2) true;
    0x80049690 vehicle::sort_by_depth(0 1 2) false;
    0x800498e4 vehicle::remove(0) true;
    0x80045c38 vehicle::turret_meet(0 1 2 3) true;
    0x80045618 vehicle::turret_remove(0) true;
    0x8004565c vehicle::turret_message(0 1 2 3) true;
    0x800429e4 vehicle::ground_shadow(0 1) false;
    0x80033ec0 person::remove(0) true;
    0x80036b18 person::guard_message(0 1 2 3) true;
    0x80036c34 person::guard_meet(0 1 2) true;
    0x8003f134 shot::hit_large(0 1 2) false;
    0x8003f164 shot::hit_medium(0 1 2) false;
    0x8001a714 matrix::move_along(0 1 2 3) false;
    0x8001a784 matrix::rough_distance(0 1) true;
    0x8001a97c matrix::rough_length(0) true;
    0x8001a9f4 matrix::rough_normalize(0) true;
    0x8001b17c matrix::flat_distance(0 1) true;
    0x8003d450 matrix::turn_vector(0 1) false;
    0x8003d39c matrix::turned_distance(0 1 2) true;
    0x80015330 model::set_view(0 1) false;
    0x80016868 model::project_piece(0 1) true;
    0x80016a38 model::draw_loose(0 1 2 3) true;
    0x80038a00 wreck::break_up(0) true;
    0x80038d50 wreck::burst(0) true;
    0x80038d8c wreck::set_up(0 1 2) false;
    0x80039270 wreck::remove(0) true;
    0x800393c4 wreck::think(0) true;
    0x800394b4 wreck::draw(0) true;
    0x800392a4 wreck::land_puff(0 1) false;
    0x80024758 object::in_sight_box(0 1) true;
    0x80024340 object::always() true;
    0x8004bcf8 object::idle() false;
    0x8001fe8c object::idle() false;
    0x8003ca7c object::no_speed(0 1 2) true;
    0x8003bb04 object::repair(0 1) false;
    0x8003bb90 object::message(0 1 2 3) true;
    0x8002f308 player::turn_winch() false;
    0x8002c6fc player::speed(0 1 2) true;
    0x80031384 player::over_pad() true;
    0x80031990 player::load_hits(0 1 2) true;
    0x8002d440 player::fly_to_place(0) false;
    0x8002c104 player::damage_smoke() false;
    0x80031550 player::board(0) false;
    0x8003159c player::leave_board(0) false;
    0x80031414 player::count_passengers() false;
    0x8002b93c player::message(0 1 2 3) true;
    0x80044f38 blocks::layer_two(0) true;
    0x800444b4 blocks::set_reader(0) false;
    0x80037de4 speech::changed(0 1) false;
    0x80037e94 speech::picture(0) true;
    0x80051368 strings::by_number(0) true;
    0x800513b0 strings::at(0 1 2) false;
    0x80051954 strings::measure(0 1 2 3 4) false;
    0x800517a0 strings::clear() false;
    0x80050e54 strings::font(0) false;
    0x80050e78 strings::drawer(0) false;
    0x80051020 strings::no_drawer() false;
    0x80051030 strings::line(0 1 2 3 4) true;
    0x800511c4 strings::boxed(0 1 2 3) true;
    0x8005053c strings::start(0) false;
    0x800505f4 strings::stop() false;
    0x800507c4 strings::palette(0 1 2) false;
    0x80050ea8 strings::load_font(0) false;
    0x80051b48 strings::fix_size(0) false;
    0x80051b74 strings::finish_sending() false;
    0x80051ba8 strings::send(0 1) false;
    0x80051bfc strings::images_to(0 1 2 3 4) false;
    0x80017390 bindings::hold() true;
    0x800173a0 bindings::resume() true;
    0x80018b24 bindings::new_list(0) true;
    0x800173c4 bindings::controller(0 1) true;
    0x800174cc bindings::find(0 1) true;
    0x800175ac bindings::state_at(0 1 2) true;
    0x8001761c bindings::new_set(0) true;
    0x80017744 bindings::reset(0) false;
    0x80017788 bindings::attached(0 1) true;
    0x800177c8 bindings::attach(0 1) true;
    0x8001784c bindings::detach(0 1) true;
    0x80050068 bindings::use_layout(0) true;
    0x800502a4 bindings::start(0 1) true;
    0x800503d8 bindings::stop(0) false;
    0x80013d34 draw::line(0 1 2) false;
    0x80013dbc draw::rect(0 1) false;
    0x80022d94 draw::picture(0) false;
    0x80036204 texture::lock(0) true;
    0x80036294 texture::unlock(0 1) true;
    0x80035f54 texture::release(0) false;
    0x80027614 level::forget(0) true;
    0x80027660 level::no_name() false;
    0x8002766c level::find_chunks(0) true;
    0x8002773c level::read_chunks() true;
    0x800277a4 level::past(0 1 2) true;
    0x800277e8 level::placed_count() true;
    0x80027858 level::weapons() true;
    0x800278ec level::type_byte(0 1) true;
    0x80027930 level::join(0 1 2) true;
    0x80027974 level::read_carried(0) true;
    0x80027988 level::read_world(0) true;
    0x80027ad4 level::resource_tag(0) true;
    0x80027af0 level::world_name() true;
    0x80027b14 level::read_types(0) true;
    0x80027be0 level::resource(0 1 2) true;
    0x80027c10 level::resource_extra(0 1 2) true;
    0x80027c40 level::type_models() false;
    0x80027e74 level::describe_part(0 1 2) false;
    0x80027f0c level::describe_placed(0 1 2) false;
    0x80028088 level::read_placed(0) true;
    0x800280c0 level::read_terrain(0) true;
    0x800280fc level::read_uses(0) true;
    0x80028110 level::read_events(0) true;
    0x80028138 level::read_paths(0) true;
    0x800281b8 level::read_path_points(0) true;
    0x800281d8 level::read_junctions(0) true;
    0x800281f8 level::read_junction_paths(0) true;
    0x80028218 level::read_zone_objects(0) true;
    0x80028250 level::read_zones(0) true;
    0x800282a0 level::read_countdowns(0) true;
    0x800282d8 level::read_counters(0) true;
    0x80028310 level::read_areas(0) true;
    0x80028360 level::read_area_events(0) true;
    0x80028398 level::read_sequences(0) true;
    0x800283d0 level::read_light(0) true;
    0x80028418 level::read_weapons(0) true;
    0x8002849c level::read_first_scripts(0) true;
    0x800284b8 level::read_scripts(0) true;
    0x800284d4 level::read_camera_paths(0) true;
    0x800284e8 level::read_camera_points(0) true;
    0x800284fc level::read_groups(0) true;
    0x80028510 level::read_group_members(0) true;
    0x80028524 level::load_sounds(0) false;
    0x800285e0 level::load() true;
    0x800286bc level::unload() true;
    0x80028744 level::player_scripts(0) true;
    0x80028868 level::make_placed(0 1) true;
    0x80028b14 level::make_all() true;
    0x80028c18 level::nothing_1() true;
    0x80028c20 level::nothing_2() true;
    0x80028c28 level::nothing_3() true;
    0x800296dc level::nothing_4() false;
    0x800296e4 level::nothing_5() false;
    0x80028c30 level::terrain() true;
    0x80028c40 level::carried(0) true;
    0x80028ca8 level::counter_done(0) true;
    0x80028cf4 level::all_done() true;
    0x80029328 level::each_in_group(0 1 2) false;
    0x800295c8 level::each_named(0 1 2) false;
    0x80029bf8 level::leave_junction(0) true;
    0x8004d184 level::no_areas() false;
    0x8004d194 level::start_zones() false;
    0x8004d284 level::start_areas() false;
    0x80036ce4 level::load_resources(0 1) true;
    0x80036d1c level::free_resources(0) false;
    0x80036d44 level::find_resource(0 1 2) true;
    0x80036ddc level::resource_data(0 1 2 3) true;
    0x80036e30 level::resource_word(0 1 2 3) true;
    0x80036c84 level::compare_names(0 1) true;
    0x80036c68 level::compare_names_too(0 1) true;
    0x80036e70 level::find_named(0 1) true;
    0x80036f28 level::named_resource(0 1 2) true;
    0x80044de4 level::place_textures(0 1) false;
    0x80035390 level::low_textures() false;
    0x8003536c level::high_textures() false;
    0x800125c8 level::prepare_mesh(0) false;
    0x80031e30 level::class(0) true;
    0x80014fa0 level::set_light(0) false;
    0x8001edd8 memory::set_up(0 1 2) false;
    0x8001f0f0 memory::set_up_main() false;
    0x8001ee44 memory::free_total(0) true;
    0x8001ee80 memory::free_largest(0) true;
    0x8001eecc memory::take(0 1) true;
    0x8001ef64 memory::take_high(0 1) true;
    0x8001f018 memory::give_back(0) false;
    0x8001f120 memory::no_scratch() true;
    0x8001f138 memory::take_scratch(0) false;
    0x8001f194 memory::empty_scratch() false;
    0x8001f1ac memory::forget_most() false;
    0x8001f1c4 memory::free_scratch() false;
    0x8001f1f0 memory::end() false;
    0x8001f210 memory::get(0 1) true;
    0x8001f334 memory::free(0) true;
    0x8003ec50 create::new_pool(0 1) true;
    0x8003ecac create::free_pool(0) false;
    0x8003ecd0 create::from_pool(0) true;
    0x8004b8d4 create::open_weapons() false;
    0x8004b94c create::close_weapons() false;
    0x8003b0e8 create::first_mount(0) true;
    0x8003b194 create::mount_count(0) true;
    0x8003b244 create::exit_count(0) true;
    0x8003b2f4 create::first_point(0 1) true;
    0x8004b9f0 create::arm(0 1 2) false;
    0x8004b978 create::arm_all(0 1 2) false;
    0x8004bb7c create::add_weapon(0 1 2 3 4) false;
    0x8004bc44 create::set_up_weapon(0 1 2 3 4) false;
    0x8004bd00 create::add_mount(0 1) false;
    0x8004bf44 create::refill(0 1) false;
    0x8004bfa0 create::refill_one(0) false;
    0x8002b2a8 create::me() true;
    0x800497b4 create::set_player(0) false;
    0x800497c8 create::swap_player(0) false;
    0x800497dc create::restore_player() false;
    0x8002b2b8 create::helicopter(0 1 2 3) true;
    0x8002b818 create::louder(0) true;
    0x8002b870 create::quieter(0) true;
    0x8002b8d8 create::end_helicopter(0 1 2 3) true;
    0x8002c6a0 create::crashed_on(0 1 2) true;
    0x8002c9e8 create::arm_helicopter(0 1 2) true;
    0x8002cb58 create::attempts_left(0 1 2) true;
    0x8002cb74 create::rotor(0 1 2) true;
    0x8003726c create::weapon_panel(0 1) false;
    0x8003dcbc create::set_up_motion(0) false;
    0x800497f0 create::vehicle(0 1 2) true;
    0x80049b48 create::arm_vehicle(0 1 2) true;
    0x80023fa4 create::set_up_track(0 1 2 3) false;
    0x80023f28 create::track_shapes() false;
    0x80048340 create::call_method(0) false;
    0x8004837c create::call_method_of_all(0 1 2) false;
    0x800483b0 create::open_messages() true;
    0x80048404 create::close_messages() false;
    0x8003a080 create::no_sounds_playing() false;
    0x8003ee94 create::copy_speed(0 1 2) true;
    0x800441f4 create::start_view(0 1) false;
    0x800443a8 create::reset_view() false;
    0x80044464 create::next_view() false;
    0x8004448c create::keep_view() false;
    0x800444a0 create::restore_view() false;
    0x80011a30 game::stop_clock(0) false;
    0x80011a40 game::frame() false;
    0x80011d6c game::menu_frame() false;
    0x80020000 game::count_frame() true;
    0x80020074 game::start_frames() false;
    0x80020130 game::each_frame(0) true;
    0x80020150 game::frame_function() true;
    0x8002017c game::no_frame_function(0) true;
    0x800201a8 game::end_frames() false;
    0x80011e88 game::open(0) false;
    0x80011f2c game::close(0) false;
    0x800127ec game::open_mission() false;
    0x80012764 game::nothing_1() false;
    0x8001276c game::nothing_2() false;
    0x80014fc0 game::nothing_3() false;
    0x80016cd0 game::nothing_4() false;
    0x80024834 game::nothing_5() false;
    0x80031ee4 game::nothing_6() true;
    0x80012774 game::judge() false;
    0x80012850 game::close_mission() false;
    0x80012880 game::open_level() false;
    0x80012910 game::close_level() false;
    0x80012e88 game::load() false;
    0x80012f48 game::unload() false;
    0x80012fc4 game::main_loop() false;
    0x80013520 game::play(0) false;
    0x80030be0 game::choose_message() false;
    0x80030d2c game::mark_quit(0) false;
    0x80031b34 game::stop_film() false;
    0x80031bb0 game::complete_classes() false;
    0x80031ca0 game::open_classes() false;
    0x80031d88 game::close_classes() false;
    0x80031e74 game::tell_classes(0) false;
    0x80045d24 game::open_objects() false;
    0x80045d64 game::close_objects() false;
    0x80045d90 game::open_lists() true;
    0x80045ea4 game::close_lists() false;
    0x80045f90 game::get(0) true;
    0x80045fb0 game::free(0) false;
    0x8003badc game::get_some(0) true;
    0x8003ca48 game::free_some(0) true;
    0x8004288c game::no_speech() false;
    0x800428c4 game::lift_start(0 1 2) true;
    0x80042938 game::lift_update(0) true;
    0x80031ae0 game::turning_start(0 1 2) true;
    0x80043e4c game::hold_map(0) false;
    0x80043ed8 game::release_map() false;
    0x80043ff0 game::reread_blocks() false;
    0x80043b14 game::no_blocks() false;
    0x80043bec game::no_reads() false;
    0x80043c04 game::open_map() false;
    0x80043f7c game::close_map() false;
    0x800135dc game::empty_shapes() false;
    0x800136b4 game::open_shapes(0) false;
    0x80013744 game::close_shapes() false;
    0x80014100 game::new_ring(0) true;
    0x800141bc game::free_ring(0) false;
    0x800143d4 game::skip_ring(0 1) true;
    0x8001440c game::open_work() false;
    0x8001442c game::close_work() false;
    0x8001444c game::get_work(0) false;
    0x80014474 game::free_work() false;
    0x80013fac game::get_cleared(0) true;
    0x80014024 game::free_cleared(0) true;
    0x8001406c game::set_memory(0 1) true;
    0x8001f3b4 game::get_plain(0) true;
    0x8001f3d4 game::free_plain(0) false;
    0x800195d8 game::new_records(0 1) true;
    0x80019690 game::free_records(0) false;
    0x80019704 game::each_free(0 1 2) true;
    0x80019924 game::clear_numbers(0) false;
    0x80019980 game::new_numbers(0) true;
    0x800199d0 game::new_places(0) true;
    0x80019a54 game::free_places(0) true;
    0x80019bd8 game::places(0 1) true;
    0x80019bec game::inverse_table() false;
    0x800198e0 game::seed() true;
    0x80019868 game::set_seed(0) true;
    0x80019770 game::step_seed(0) true;
    0x80016c88 game::reset_projection() false;
    0x80023e74 game::open_effects() false;
    0x80023e9c game::close_effects() false;
    0x80024814 game::open_tracks() false;
    0x80035320 game::close_textures() false;
    0x800352a4 game::free_textures(0) false;
    0x8003528c game::take_palettes(0) true;
    0x800353ac game::open_textures(0 1) true;
    0x80036f88 game::open_panel() false;
    0x80037320 game::close_panel() false;
    0x80042324 archive::to_sound(0 1) true;
    0x80042414 archive::from_sound(0 1 2) true;
    0x8004250c archive::to_single(0 1) true;
    0x80042570 archive::to_shared(0 1) true;
    0x80042618 archive::from_memory(0 1 2) true;
    0x80042624 archive::open(0 1) true;
    0x800427f0 archive::close(0) false;
    0x800204b8 pause::set_call(0) false;
    0x800202ac pause::read_entries(0 1 2) false;
    0x800204c4 pause::open() false;
    0x8002056c pause::load(0) false;
    0x80020664 pause::free_entries() false;
    0x800206b4 pause::unload() false;
    0x800206dc pause::close() false;
    0x800206fc pause::stage(0 1) true;
    0x80020824 pause::picture_number() true;
    0x800208ac pause::next_page() false;
    0x80020928 pause::choose(0 1) false;
    0x800209fc pause::random(0) true;
    0x80020a34 pause::map_point(0 1 2 3) false;
    0x80020b68 pause::mark(0) false;
    0x80020bcc pause::mark_of_mission(0) false;
    0x80020c6c pause::mark_coloured(0 1) false;
    0x80020cec pause::unknown() false;
    0x80020da0 pause::group_marks(0) false;
    0x80020e94 pause::mission_marks(0) false;
    0x80020fa0 pause::call_marks(0) false;
    0x80023920 pause::text(0) true;
    0x8002398c pause::end_text() false;
    0x800210a0 pause::draw_briefing(0) false;
    0x80021340 pause::draw_title(0) false;
    0x800213ac pause::show_plain() false;
    0x800215a0 pause::play_film() false;
    0x80021810 pause::stop_recording() false;
    0x8002183c pause::buttons() false;
    0x80021b88 pause::is_open(0 1) true;
    0x80021cf4 pause::count_open(0) false;
    0x80021d88 pause::count_all_open(0 1) false;
    0x80021e08 pause::stop_pressed() true;
    0x80021e3c pause::enter() false;
    0x80021f70 pause::leave() false;
    0x80022034 pause::cut(0 1 2) false;
    0x8002208c pause::draw_state(0 1 2) false;
    0x8002223c pause::draw_list(0) false;
    0x8002247c pause::draw_map() false;
    0x80022624 pause::start_call() false;
    0x80022754 pause::update_call() false;
    0x80022860 pause::title_width() true;
    0x800228d4 pause::draw() false;
    0x80022b1c pause::call_name(0 1) false;
    0x80022b58 pause::get_buffers() false;
    0x80022ba0 pause::free_buffers() false;
    0x80022be4 pause::helicopter_picture(0 1 2 3 4) false;
    0x80023094 pause::clear_dark(0) false;
    0x80023040 pause::read(0 1) true;
    0x80023180 pause::decode(0 1) false;
    0x8002320c pause::load_briefing_picture() false;
    0x80023240 pause::load_pictures() false;
    0x800232d8 pause::draw_helicopter() false;
    0x800233b0 pause::draw_edges() false;
    0x80023548 pause::draw_frame() false;
    0x80023798 pause::draw_background() false;
    0x80023998 pause::open_common(0) false;
    0x80023a38 pause::close_common() false;
    0x80023ab4 pause::open_level(0 1) false;
    0x80023af4 pause::close_level() false;
    0x80023b3c pause::load_picture() false;
    0x80023b64 pause::draw_picture() false;
    0x80023bd8 pause::diamond(0 1 2) false;
    0x80023c40 pause::square(0 1 2) false;
    0x80023c8c pause::triangle(0 1 2) false;
    0x80023cf4 pause::shape_at(0 1 2 3) false;
    0x80023e10 pause::copy_text(0 1) false;
    0x80051310 strings::find_char(0 1) true;
    0x80038514 speech::was_said(0) true;
    0x80013bac draw::quad_outline(0 1) false;
    0x80025cf8 bank::take(0) true;
    0x80025d18 bank::give_back(0) false;
    0x80025d58 bank::open(0) true;
    0x80025e54 bank::close() true;
    0x80025ea8 bank::open_songs(0 1) true;
    0x8002600c bank::close_songs() false;
    0x80044fc0 film::start_decoder() false;
    0x80044ff4 film::pause_decoder() false;
    0x80045014 film::restart_decoder() false;
    0x80045034 film::open_decoder() false;
    0x80045088 film::close_decoder() false;
    0x80044268 film::take(0 1) true;
    0x80044288 film::give_back(0) false;
    0x8002cc34 film::show(0 1 2) true;
    0x80036374 kinds::plain(0 1 2) true;
    0x8003685c kinds::building(0 1 2) true;
    0x80036934 kinds::moving(0 1 2) true;
    0x800369a4 kinds::push(0 1 2) true;
    0x80036b8c kinds::speed(0 1 2) true;
    0x80036bb8 kinds::light_building(0 1 2) true;
    0x800317e4 kinds::jointed(0 1 2) true;
    0x800455c0 kinds::turret(0 1 2) true;
    0x8004563c kinds::arm_turret(0 1 2) true;
    0x80033d74 kinds::arm_person(0 1 2) true;
    0x80034ce0 kinds::person_speed(0 1 2) true;
    0x80033d94 kinds::person(0 1 2) true;
    0x80037ef0 speech::caption(0) false;
    0x80038000 speech::say(0 1) false;
    0x80038550 speech::forget_tension() false;
    0x800389f0 speech::clear_counts() true;
    0x80036084 texture::release_area(0 1 2 3) true;
    0x80035234 texture::take_first(0) true;
    0x80035094 texture::load_level_page() true;
    0x80035210 texture::free_level_page() true;
    0x800418c0 effect::open() true;
    0x80041b44 effect::close() true;
    0x800428dc effect::order(0 1 2 3) true;
    0x8003a5e4 sound::stop_all() false;
    0x80031670 player::take_passenger(0) true;
    0x80030b64 player::show_parts() false;
    0x80030ba4 player::hide_parts() false;
    0x8002d89c player::step_aside() false;
    0x8002483c driver::reset() false;
    0x800249b0 driver::open() false;
    0x80024b54 driver::close() false;
    0x800265bc driver::step() true;
    0x8004dac0 driver::clear_state() false;
    0x8004db58 driver::reset_channels() false;
    0x8004dce8 driver::sent() false;
    0x8004dcf8 driver::read_back(0 1 2) false;
    0x8004dd88 driver::arrived(0 1 2) true;
    0x8004dedc driver::load_bank(0 1 2 3 4 5) true;
    0x8004e194 driver::reset_voices() false;
    0x8004e20c driver::start() true;
    0x8004e268 driver::stop() true;
    0x8004e2dc driver::set_volume(0) false;
    0x8004e344 driver::open_banks(0 1 2) true;
    0x8004e4bc driver::close_banks() true;
    0x8004e704 driver::name_sound(0 1) false;
    0x8004e77c driver::name_sounds() false;
    0x8004eca0 driver::open_slots(0) false;
    0x8004ed18 driver::close_slots() false;
    0x8004ed6c driver::silence_speech() false;
    0x8004edac driver::add_slot(0 1 2) false;
    0x8004ee7c driver::load_speech(0 1 2) true;
    0x8004ef8c driver::forget_speech(0 1) false;
    0x8004efc4 driver::empty_slots() false;
    0x8004effc driver::has_speech(0 1) true;
    0x8004f03c driver::play_speech(0 1 2 3) true;
    0x8004f0dc driver::set_up_voice() false;
    0x8004f170 driver::speak(0 1 2) false;
    0x8004f268 driver::take_slot(0) true;
    0x8004f448 driver::find_slot(0 1) true;
    0x8004f630 driver::set_notes(0) false;
    0x8004ff34 driver::set_note(0 1 2 3 4 5) false;
    0x80050040 driver::silence() false;
    0x80058570 music::option(0 1 2 3) true;
    0x800569d4 pure::new_engine(0 1 2 3) true;
    0x80056b70 music::end_engine(0) false;
    0x80056c10 music::add_song(0 1 2) true;
    0x80056fc0 music::remove_song(0 1) false;
    0x800580d0 music::make_players(0 1 2 3) false;
    0x80058254 music::from_pool(0) true;
    0x80058290 music::end_players(0) false;
    0x80058488 music::new_number() true;
    0x80058760 music::form(0 1 2 3) true;
    0x8005890c music::forms(0 1) true;
    0x80058b28 music::times(0 1) true;
    0x80058b80 music::scaled(0 1) true;
    0x80058c08 music::ratio(0 1) true;
    0x80058c60 music::new_queue(0) false;
    0x80058d70 music::empty_queue(0) false;
    0x80056938 music::end_plain(0 1) false;
    0x80058d7c music::end_kind_1(0 1) false;
    0x800599a8 music::end_track(0 1) false;
    0x80059a00 music::end_kind_2(0 1) false;
    0x8005a60c music::end_kind_3(0 1) false;
    0x8005a664 music::end_step_player(0 1) false;
    0x8005a6bc music::end_kind_4(0 1) false;
    0x80058dd4 music::new_track(0) false;
    0x80059a58 music::set_output(0 1) false;
    0x80059e6c music::next_due(0) true;
    0x80059ea4 music::new_step_player(0 1) false;
    0x80059084 music::new_track_player(0 1 2) false;
    0x8005914c music::end_track_player(0 1) false;
    0x80030a24 film::after_crash() false;
    0x8001b584 startup::open_screens(0 1) false;
    0x8001b908 startup::fade_out() false;
    0x800200bc startup::next_frame() false;
    0x8001f3f4 startup::open_pads(0) false;
    0x8001f448 startup::close_pads() false;
    0x8001f530 startup::open_recorded(0) false;
    0x8001f5f0 startup::end_recorded() false;
    0x8001f610 startup::recorded(0 1) true;
    0x8001fed4 startup::open_sound_memory() true;
    0x8001fefc startup::open(0) true;
    0x8001ffa0 startup::close(0) true;
    0x80011e1c startup::open_program() false;
    0x80011e60 startup::close_program() false;
    0x800442a8 startup::open_disc() false;
    0x80044444 startup::before_reads() false;
    0x80040018 startup::nothing() false;
    0x8001f79c strings::format(0 1 2) true;
    0x8003956c decoder::open_tables() false;
    0x800395ec decoder::close_tables() false;
    0x8004b5c4 decoder::forget_tables() false;
    0x8004b46c decoder::make_tables(0 1) true;
    0x8003963c decoder::start() false;
    0x8003977c decoder::restart() false;
    0x8003969c decoder::set_depth(0 1) false;
    0x800396c0 decoder::set_size(0 1) false;
    0x80039740 decoder::open(0 1) false;
    0x8003979c decoder::stop() false;
    0x800397fc decoder::pause() false;
    0x80039c58 decoder::wait_codes() true;
    0x80039cb4 decoder::wait_pixels() true;
    0x8004aed4 decoder::pause_when(0) false;
    0x8004aef0 decoder::pause_after(0) true;
    0x8004af14 decoder::unpack_some(0 1) true;
    0x80039a5c decoder::show(0 1 2 3 4 5 6) true;
    0x80051d50 movie::column_ready() false;
    0x80051e54 movie::picture(0 1 2) false;
    0x800521c8 movie::picture_in_columns(0 1 2) false;
    0x800524b0 movie::next_picture(0 1 2) false;
    0x800524f4 movie::swap() false;
    0x80052588 movie::leave_on_first() false;
    0x80052610 movie::use_24_bits() false;
    0x80052628 movie::use_15_bits() false;
    0x8005263c movie::picture_bytes() true;
    0x80052644 movie::close_picture() false;
    0x800526c0 movie::open_picture(0 1 2 3 4 5 6 7) true;
    0x80052998 movie::clock_at(0) true;
    0x80052a34 movie::send(0 1 2) false;
    0x80052b3c movie::sent() false;
    0x80052bc4 movie::left_waiting(0) true;
    0x80052c38 movie::right_waiting(0) true;
    0x80052cac movie::eighth_played() false;
    0x80052e4c movie::set_voice(0 1 2) false;
    0x80052f24 movie::tick() true;
    0x80052f68 movie::play() false;
    0x800530b8 movie::set_format(0) false;
    0x800530cc movie::run_clock() false;
    0x800530e0 movie::hold_clock() false;
    0x800530f4 movie::clock() true;
    0x80053198 movie::due(0) true;
    0x80053344 movie::add_sound(0) false;
    0x80053714 movie::empty_sound() false;
    0x80053778 movie::silence_voices() false;
    0x800537d8 movie::close_sound() false;
    0x80053874 movie::sound_memory() true;
    0x8005387c movie::sound_bytes() true;
    0x80053884 movie::open_sound(0 1 2 3 4 5 6) true;
    0x800540b4 movie::show(0 1 2 3 4) false;
    0x80054208 movie::keep(0) false;
    0x800542d4 movie::put_back(0) false;
    0x800543a0 movie::no_frame() false;
    0x800543a8 movie::show_over(0 1 2) false;
    0x8005472c movie::show_story() false;
    0x80014cb4 light::set_scene(0) false;
    0x80035418 texture::lay_out(0) false;
    0x80056904 film::place_of_clip(0 1 2) false;
    0x8005691c music::plain(0) true;
    0x80056930 music::plain_kind() true;
    0x8005698c music::free_object(0 1) false;
    0x800569ac music::get_object(0) true;
    0x800569cc music::nothing() false;
    0x800517c8 strings::forget_all() false;
    0x80060f30 console::angle_of(0 1) true;
    0x8006078c console::picture_parts(0 1) false;
    0x8005fefc console::draw_place(0 1 2 3 4) true;
    0x8005ffbc console::show_place(0 1 2 3 4) true;
    0x8005fff8 console::texture_page(0 1 2 3) true;
    0x8005e27c screen::make_mode(0 1 2 3 4) false;
};
/// Only while the gameplay overlay is loaded.
pub const GAME: &[Native] = natives! {
    0x80097f48 pure::line_visible(0 1 2 3) true;
    0x8009c1d8 land::map_cell(0 1) true;
    0x8009c170 land::map_texture(0 1) true;
    0x8009a748 land::load_height(0 1 2 3) false;
    0x8009a7a8 land::load_texture(0 1 2 3) false;
    0x8009accc land::height(0 1) true;
    0x8009b1e8 land::clearance(0) true;
    0x8009bfc0 land::cell_light(0 1) true;
    0x8009c050 land::set_cell_light(0 1 2) false;
    0x8009c0e0 land::cell_texture(0 1) true;
    0x8009b5c8 land::over_cosine(0 1) true;
    0x8009b64c land::flat_distance(0 1) true;
    0x8009b7b0 land::ray_to_ground(0 1 2 3) true;
    0x8009bdf4 land::screen_to_ground(0 1 2) false;
    0x8009b608 motion::heading_between(0 1) true;
    0x8009aa0c effect::light_ground(0 1 2) false;
    0x8009831c ground::find_view() false;
    0x80098840 ground::list_patches() false;
    0x80098d00 ground::draw() false;
    0x80099f38 ground::cell_height(0 1) true;
    0x8009a04c ground::reload_blocks() false;
    0x8009a24c ground::fade_light() false;
    0x8009a310 ground::find_centre() true;
    0x8009a3cc ground::move_window(0 1) false;
    0x8009a80c ground::reload_cell(0 1) false;
    0x8009a8b8 ground::highest(0 1 2) true;
    0x8009b228 ground::slope(0 1 2) true;
    0x8009b34c ground::side_lengths(0 1 2 3 4) false;
    0x8009b714 ground::seen_offset(0 1) true;
    0x80098204 level::light_ramp(0) false;
    0x8009bfb8 game::nothing_in_mission() false;
};
/// Only while the front end's overlay is loaded. Both overlays share their addresses, so these are
/// listed without the top bit.
pub const FEND: &[Native] = natives! {
    0x00098e70 menu::file_entry(0 1) true;
    0x000983bc menu::new_typed(0 1 2 3 4 5) false;
    0x000984e4 menu::new_typed_by_number(0 1 2 3 4 5) false;
    0x0009855c menu::typed_phase(0) true;
    0x00098568 menu::step_typed(0) false;
    0x00098650 menu::draw_typed(0) false;
    0x0009875c menu::show_clip(0 1) false;
    0x000987f0 menu::step_clips() false;
    0x00098ec0 menu::load_picture(0 1) false;
    0x0009b77c menu::load_pictures() false;
    0x00099094 menu::menu() true;
    0x000990bc menu::choice() true;
    0x000990ec menu::page() true;
    0x00099168 menu::draw_help() false;
    0x000993c4 menu::draw_brackets() false;
    0x000999e0 menu::draw_back(0) false;
    0x00099d34 menu::draw_names() false;
    0x00099dc8 menu::draw_menus() false;
    0x00099f4c menu::draw_page() false;
    0x00099f84 menu::draw_clips() false;
    0x0009a0b4 menu::draw_badge() false;
    0x0009a184 menu::draw() false;
    0x0009a5dc menu::pick(0 1) false;
    0x0009a6a8 menu::menu_event(0) false;
    0x0009a7f4 menu::choice_event(0) false;
    0x0009a910 menu::next_event(0) true;
    0x0009a974 menu::events() false;
    0x0009b04c menu::pressed() true;
    0x0009badc menu::set_state(0) false;
    0x0009bce4 pages::reveal(0 1) false;
    0x0009bd18 pages::try_password(0 1 2) true;
    0x0009bf04 pages::mission_password(0 1) false;
    0x0009bf54 pages::letter_number(0) true;
    0x0009bfc8 pages::open_view() false;
    0x0009c00c pages::draw_view() false;
    0x0009c12c pages::draw_enter() false;
    0x0009c3a4 pages::enter_event(0) true;
    0x0009c738 pages::open_enter() false;
    0x0009c79c pages::close_enter() false;
    0x0009c7dc pages::open_weapons() false;
    0x0009c8c4 pages::close_weapons() false;
    0x0009ca5c pages::draw_weapons() false;
    0x0009cd68 pages::weapons_event(0) true;
    0x0009d05c pages::draw_controls() false;
    0x0009d5e8 pages::controls_event(0) true;
    0x0009d794 pages::open_controls() false;
    0x0009d7d8 pages::close_controls() false;
    0x0009d918 pages::volume_step(0) true;
    0x0009d7f0 pages::volume(0) true;
    0x0009d89c pages::volume_level(0) true;
    0x0009d948 pages::draw_level(0 1) false;
    0x0009da74 pages::draw_volume() false;
    0x0009dbcc pages::volume_event(0) true;
    0x0009df30 pages::open_volume() false;
    0x0009df68 pages::close_volume() false;
    0x0009dfd8 pages::next_item() false;
    0x0009e1dc pages::play(0) false;
    0x0009e2f4 pages::open_story() false;
    0x0009e5f8 pages::draw_story() false;
    0x0009e980 pages::credit_kind(0) true;
    0x0009ea50 pages::add_credit(0 1 2) true;
    0x0009eaac pages::new_credit_group(0) true;
    0x0009c90c draw::picture_stretched(0) false;
    0x0009eb0c credits::lay_out() false;
    0x0009ed2c credits::draw_screen(0) false;
    0x0009f04c credits::draw_credits() false;
    0x0009f144 credits::open_credits() false;
    0x0009f330 credits::credits_event(0) true;
    0x0009e944 credits::close_credits() false;
    0x0009e528 credits::reset_story() false;
    0x0009f3c4 saves::sums(0 1 2) false;
    0x0009f434 saves::set_sums() false;
    0x0009f490 saves::check_sums(0 1) true;
    0x0009f53c saves::open_saves() false;
    0x0009f5f0 saves::close_saves() false;
    0x0009f638 saves::draw_saves() false;
    0x000a0240 saves::show_saves(0) true;
    0x000a0278 saves::tell(0) false;
    0x000a02d8 saves::offer_format() true;
    0x000a0418 saves::look() true;
    0x000a06a4 saves::set_slot(0) false;
    0x000a06b4 saves::step_slot(0 1) false;
    0x000a0720 saves::next_slot(0 1) false;
    0x000a07e0 saves::read_file() true;
    0x000a0844 saves::load_page() false;
    0x000a0b78 saves::write_file(0) true;
    0x000a0c88 saves::may_replace() true;
    0x000a0d14 saves::save_game() true;
    0x000a11e0 saves::save_page() false;
    0x00098fec front::intro() false;
    0x000a1574 front::title_picture(0 1 2 3 4) false;
    0x00098a18 front::close_film() false;
    0x00098b1c front::open_film() false;
    0x0009b6bc front::load_fonts() false;
    0x0009ab38 front::message() false;
    0x0009b81c front::start() false;
    0x0009b9f4 front::stop() false;
    0x0009b088 front::run() false;
    0x000a18d8 front::front_end(0) false;
};
/// Messages are tables of (key, value) ended by a zero key, sent through a ring buffer and two
/// work buffers. The value beside the zero key is whatever was on the caller's stack.
pub fn after_end_mark(m: &Machine, a: u32) -> bool {
    let r = |p: u32| m.ram_r32(p);
    let queue = r(0x8007_e5a4);
    let inside = |base: u32, size: u32| a.wrapping_sub(base & 0x1f_ffff) < size;
    let (ring, size) = (r(queue), r(queue + 4));
    let word = a & !3;
    // The ring wraps, so the word before its first one is its last.
    let key = if word == ring & 0x1f_ffff { ring + size - 4 } else { 0x8000_0000 | word - 4 };
    (inside(ring, size) || inside(r(0x8007_e5ac), 0x200) || inside(r(0x8007_e778), 0x200)) && r(key) == 0
}

/// The last byte of each note that the music engine remembers is copied along but means nothing.
fn note_padding(m: &Machine, a: u32) -> bool {
    let r = |p: u32| m.ram_r32(p);
    let e = r(0x8007_e518);
    if e >> 24 != 0x80 { return false; }
    (0..r(e + 8).min(32)).any(|k| {
        let song = r(e + 12 + k * 4);
        let d = a.wrapping_sub(r(song + 0x14) & 0x1f_ffff);
        let at = (d % 0x1dc).wrapping_sub(0x38);
        d < r(song + 0x10).min(64) * 0x1dc && at < 0x180 && at % 12 == 11
    })
}
pub fn unused(m: &Machine, a: u32) -> bool { after_end_mark(m, a) || note_padding(m, a) }

/// Graphics library functions that are recorded instead of run during a comparison:
/// VSync, DrawSync, ClearImage, LoadImage, StoreImage, MoveImage, ClearOTagR, DrawOTag and the screen settings.
pub const LIBRARY: &[u32] = &[0x8005c430, 0x8005d5ec, 0x8005d780, 0x8005d814, 0x8005d878, 0x8005d8dc, 0x8005da58, 0x8005db50, 0x8005dcc0, 0x8005dbc4, 0x8005d550,
    // Decoder, sound library, random numbers.
    0x8007267c, 0x800727ac, 0x80072828, 0x80072848, 0x80061498, 0x8006145c, 0x80069b00, 0x80069ef0, 0x8006a6b4, 0x8006aa68, 0x800614e4, 0x8006df5c, 0x80071758,
    // Waits for the decoder, which only an interrupt can end.
    0x80039c58, 0x80039cb4,
    // Disc: find a place in a file, read.
    0x8001dd78, 0x8001e070,
    // Films and recordings: next frame, play a film, start, step and stop a recording.
    0x800524b0, 0x800540b4, 0x80056884, 0x800568c0, 0x8005660c, 0x800567f4,
    // Picture decoder: start, size, decode, stop.
    0x8003977c, 0x800396c0, 0x80039a5c, 0x800397fc, 0x80039740, 0x8003979c,
    // Sound memory: write, read, wait.
    0x8006e050, 0x8006dff0, 0x8006e17c,
    // Sound: table, start, end, speech voice, volume, no echo, banks (close, header, samples, wait), room, key, voice, callback.
    0x80064158, 0x80064748, 0x80064788, 0x80064c68, 0x80061218, 0x800657d0, 0x80064ca0, 0x80064d8c, 0x80065270, 0x80065340, 0x8006c1f4, 0x8006d854, 0x8006d8cc,
    // Files: open, close. Start and stop of graphics, a single shape, pads, interrupts, cards, echo, sound memory, transforms.
    0x8001db4c, 0x8001d828, 0x8005d14c, 0x8005daf0, 0x8005c210, 0x8005c220, 0x8005c230, 0x8005c624, 0x8005c260, 0x8005c120, 0x8005c110, 0x8005c130,
    0x8005c0e0, 0x8005c280, 0x8005c2a0, 0x80064118, 0x8006c1a0, 0x80060870, 0x8005c140, 0x8005c6b4,
    // Films: decoder and sound unit callbacks, waits, echo, levels, screens; sound interrupts.
    0x80072868, 0x80072888, 0x800728ac, 0x8006d67c, 0x8006d7ec, 0x8006d7ac, 0x8006d4a8, 0x8006e294, 0x8006e234, 0x8006e104, 0x8006e0b0, 0x8005e0e4, 0x8005dc88,
    // Counter; in the menus: stop and start the credits' music.
    0x8005c350, 0x0009e76c, 0x0009e800];
/// Stand in for a library call: do what the game waits for, and hash what it would send.
pub fn imitate(m: &mut Machine, f: u32) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    let (a, b, c) = (m.r[4], m.r[5], m.r[6]);
    // Rectangles may be on the stack, so they count by content.
    match f {
        0x8005_d780 | 0x8005_d814 | 0x8005_d878 | 0x8005_d8dc => { (m.ram_r32(a), m.ram_r32(a + 4)).hash(&mut h); (if matches!(f, 0x8005_d878 | 0x8005_d814) { 0 } else { b }, if matches!(f, 0x8005_d780 | 0x8005_d8dc) { c } else { 0 }).hash(&mut h); }
        0x8005_da58 => (a, b).hash(&mut h),
        0x8005_24b0 | 0x8005_40b4 | 0x8005_67f4 => (a, b, c).hash(&mut h),
        0x8005_6884 => (a, b).hash(&mut h),
        0x8003_96c0 => (a, b).hash(&mut h),
        0x8003_9a5c => { (a, b, c, m.r[7]).hash(&mut h); for k in 0..3 { m.ram_r32(m.r[29] + 16 + k * 4).hash(&mut h); } }
        0x8005_68c0 | 0x8005_660c | 0x8003_977c | 0x8003_979c | 0x8003_97fc | 0x0009_e76c | 0x0009_e800 => {}
        0x8001_dd78 => (a, b, c).hash(&mut h),
        // A buffer on the stack may be anywhere.
        0x8001_e070 => (a, if b & 0x1f_f000 >= 0x1f_e000 { 0 } else { b }, c).hash(&mut h),
        0x8006_e050 | 0x8006_dff0 | 0x8003_9740 | 0x8007_27ac | 0x8007_2828 | 0x8006_145c => (a, b).hash(&mut h),
        0x8006_1498 => (a, b, c, m.r[7]).hash(&mut h),
        0x8005_c220 | 0x8005_c230 | 0x8005_c624 | 0x8005_c260 | 0x8005_c130 | 0x8005_c0e0 | 0x8005_c280 | 0x8006_4118 | 0x8006_0870 | 0x8005_c140 => {}
        0x8001_db4c => { let mut p = a; loop { let c = m.read8(p); c.hash(&mut h); p += 1; if c == 0 { break; } } b.hash(&mut h); }
        0x8005_c210 => (a, b, c, m.r[7]).hash(&mut h),
        0x8006_c1a0 => (a, b).hash(&mut h),
        0x8005_daf0 => for k in 1..=(m.ram_r32(a) >> 24).min(9) { let v = m.ram_r32(a + k * 4); (if matches!(k, 3 | 7 | 9) { v & 0xffff } else { v }).hash(&mut h); },
        0x8006_4748 | 0x8006_4788 | 0x8006_57d0 => {}
        0x8006_1218 | 0x8006_4d8c | 0x8006_5270 | 0x8006_d854 => (a, b).hash(&mut h),
        // The fields that the game sets; the others are left over from other code.
        0x8006_d8cc => for k in [0, 4, 8, 0x14, 0x1c, 0x24, 0x28, 0x2c, 0x30, 0x34, 0x38] { let v = m.ram_r32(a + k); (if matches!(k, 0x14 | 0x38) { v & 0xffff } else { v }).hash(&mut h); },
        0x8006_e294 => (m.ram_r32(a), m.ram_r32(a + 4)).hash(&mut h),
        0x8006_d4a8 => (a, b).hash(&mut h),
        0x8005_e0e4 | 0x8005_dc88 => {}
        0x8006_4158 | 0x8006_aa68 => (a, b, c).hash(&mut h),
        0x8006_9b00 | 0x8006_a6b4 | 0x8006_9ef0 => { (a, b, c, m.r[7]).hash(&mut h); for k in 0..if f == 0x8006_9ef0 { 1 } else { 3 } { m.ram_r32(m.r[29] + 16 + k * 4).hash(&mut h); } }
        0x8006_14e4 | 0x8007_1758 | 0x8003_9c58 | 0x8003_9cb4 => {}
        _ => a.hash(&mut h),
    }
    match f {
        // Nothing is read back, so what is read must not depend on where the buffer is.
        0x8005_d878 => { let size = m.ram_r32(a + 4); for k in 0..((size & 0xffff) * (size >> 16) / 2).min(0x4_0000) { m.write32(b + k * 4 & !3, 0x739c_0001); } }
        // The interrupt after the last column of a film's picture.
        0x8007_2868 => { m.r[2] = 0; let p = m.read32(0x8007_e1a4); if p != 0 { m.write32(p + 0x11c, 1); } }
        0x8007_2888 | 0x8007_28ac | 0x8006_d7ec | 0x8006_d4a8 | 0x8006_e234 | 0x8005_c6b4 => m.r[2] = 0x4321,
        0x8005_e0e4 | 0x8005_dc88 => { for k in 0..if f == 0x8005_e0e4 { 5 } else { 23 } { m.write32(a + k * 4, 0); } m.r[2] = a; }
        0x8007_1758 => m.r[2] = (m.recorded.as_ref().map_or(0, |r| r.len()) as u32 * 7919 + 12345) & 0x7fff,
        0x8003_9c58 | 0x8003_9cb4 => m.r[2] = 1,
        0x8006_e050 | 0x8006_dff0 => m.r[2] = b.min(0x7f000),
        0x8006_e17c | 0x8006_5340 => m.r[2] = 1,
        0x8001_db4c => m.r[2] = 5,
        // Headers are used at once: make every size in them 8.
        0x8001_e070 if c <= 16 => { for k in 0..c / 4 { m.write32(b + k * 4, 0x8_0008); } m.r[2] = 0; }
        0x8001_d828 => m.r[2] = 1,
        0x8006_c1f4 => m.r[2] = 0x2000,
        0x8007_2848 | 0x8006_df5c | 0x8006_9b00 => m.r[2] = 0,
        // The screen switch that the vertical blank interrupt would do.
        0x8005_c430 if a == !0 => m.r[2] = m.recorded.as_ref().map_or(0, |r| r.len()) as u32,
        0x8005_c430 => m.write32(0x8007_e634, 0),
        0x8005_c350 => m.r[2] = 4321,
        0x8005_da58 => {
            for k in 1..b { m.write32(a + k * 4, a + k * 4 - 4 & 0xff_ffff); }
            m.write32(a, 0x7_c5a8);
            m.r[2] = a;
        }
        0x8005_db50 => {
            let mut p = a & 0x1f_ffff;
            for _ in 0..20_000 {
                let tag = m.ram_r32(0x8000_0000 | p);
                for k in 0..=tag >> 24 { m.ram_r32(0x8000_0000 | (p + k * 4 & 0x1f_fffc)).hash(&mut h); }
                if tag & 0xff_ffff == 0xff_ffff { break; }
                p = tag & 0x1f_fffc;
            }
        }
        0x8005_d814 => {
            let size = m.ram_r32(a + 4);
            for k in 0..((size & 0xffff) * (size >> 16) / 2).min(0x4_0000) { m.ram_r32(b + k * 4 & !3).hash(&mut h); }
        }
        _ => {}
    }
    h.finish()
}
