//! Reading a level file: chunks of tag and size, each handed to its reader, which mostly notes
//! where its table lies. The tables are used in place for the whole mission.
use crate::{action, host::Host, list, object::{FLAGS, KIND}};

const LOAD: u32 = 0x8001_ece0;
const DISC: u32 = 0x8007_df38;
/// Function that frees memory.
const FREE: u32 = 0x8007_df2c;
/// Tag, reader, chunk; 26 of them.
const READERS: u32 = 0x8007_5134;
const FILE_NAME: u32 = 0x8007_e058;
const FILE: u32 = 0x8007_e29c;
const FILE_SIZE: u32 = 0x8007_e2a0;
const RESOURCES: u32 = 0x8007_e2c0;
/// Resource numbers used by the level: number and tag.
const USES: u32 = 0x8008_87e4;
const CARRIED: u32 = 0x8008_87e8;
const BLOCKS: u32 = 0x8008_87ec;
const TYPE_GROUPS: u32 = 0x8008_87f0;
const TYPE_FIRST: u32 = 0x8008_87f4;
const TYPES: u32 = 0x8008_87f8;
const TYPE: u32 = 0x8008_87fc;
const TERRAIN: u32 = 0x8008_8800;
const PLACED: u32 = 0x8008_8804;
const PATHS: u32 = 0x8008_8814;
const WORLD: u32 = 0x8008_8834;
const ZONES: u32 = 0x8008_8838;
const COUNTERS: u32 = 0x8008_8850;
const AREAS: u32 = 0x8008_8858;
const WEAPONS: u32 = 0x8008_8870;
const SCRIPTS: u32 = 0x8008_8874;
const FIRST_SCRIPT: u32 = 0x8008_8878;
const MODEL: u32 = 0x4233_444d; // MD3B
const MESH: u32 = 0x4232_4441; // AD2B
const SETTINGS: u32 = 0x8007_e6ec;

/// (0x80027614)
pub fn forget(w: &mut impl Host, name: u32) -> u32 {
    for a in [0x8007_e2a4u32, 0x8007_e2b0, 0x8007_e2bc, 0x8007_e2b4, 0x8007_e2b8, 0x8007_e2a8] { w.w32(a, 0); }
    w.w32(0x8007_e2ac, 4);
    w.w32(FILE_NAME, name);
    for a in (0..0xa0).step_by(4) { w.w32(USES + a, 0); }
    0
}
/// (0x80027660)
pub fn no_name(w: &mut impl Host) { w.w32(FILE_NAME, 0); }
/// Note where each chunk is. (0x8002766c)
pub fn find_chunks(w: &mut impl Host, start: u32) -> u32 {
    let mut p = start;
    loop {
        let size = w.r32(start + 4);
        if past(w, start, p, size) { return 0; }
        let tag = w.r32(p);
        for k in 0..26 { if w.r32(READERS + k * 12) == tag { w.w32(READERS + k * 12 + 8, p); break; } }
        // The world chunk holds the others, after its names.
        let n = if tag == 0x5752_4c44 { 0x74 } else { w.r32(p + 4) };
        p = p.wrapping_add(n);
    }
}
/// (0x8002773c)
pub fn read_chunks(w: &mut impl Host) -> u32 {
    for k in 0..26 {
        let (f, p) = (w.r32(READERS + k * 12 + 4), w.r32(READERS + k * 12 + 8));
        let r = w.call(f, &[p]);
        if r != 0 { return r; }
    }
    0
}
/// (0x800277a4)
pub fn past(_: &mut impl Host, start: u32, p: u32, size: u32) -> bool { size <= p.wrapping_sub(start) }
/// How many objects the level places. (0x800277e8)
pub fn placed_count(w: &mut impl Host) -> u32 {
    let k = (0..26).find(|k| w.r32(READERS + k * 12) == 0x4f42_4a54).unwrap_or(26);
    let p = w.r32(READERS + k * 12 + 8);
    w.r32(p + 4).wrapping_sub(12) / 0x24
}
/// (0x80027858)
pub fn weapons(w: &mut impl Host) -> u32 { w.r32(WEAPONS) }
/// (0x800278ec)
pub fn type_byte(w: &mut impl Host, o: u32, k: u32) -> u32 {
    let (g, first) = (w.r32(o), w.r32(TYPE_FIRST));
    let n = w.u16(first.wrapping_add(g * 2));
    let t = w.r32(TYPE);
    w.u8(t.wrapping_add(n.wrapping_add(k).wrapping_mul(0x18)) + 0x20)
}
/// Join two strings. (0x80027930)
pub fn join(w: &mut impl Host, out: u32, a: u32, b: u32) -> u32 {
    let mut q = out;
    for mut p in [a, b] { loop { let c = w.r8(p); w.w8(q, c); if c == 0 { break; } p += 1; q += 1; } }
    out
}
/// (0x80027974)
pub fn read_carried(w: &mut impl Host, p: u32) -> u32 { w.w32(CARRIED, p.wrapping_add(12)); 0 }
/// The world: load its models, their textures and its resources. (0x80027988)
pub fn read_world(w: &mut impl Host, p: u32) -> u32 {
    w.w32(WORLD, p);
    if w.r8(p + 12) == 0 { return 2; }
    let s = w.push(0x40);
    let disc = w.r32(DISC);
    join(w, s, p + 12, 0x8007_e05c);
    let a = w.call(LOAD, &[s, disc, s + 0x30, s + 0x34, 0]) as i32;
    join(w, s, p + 12, 0x8007_e064);
    let b = w.call(LOAD, &[s, disc, s + 0x38, s + 0x34, 0]) as i32;
    if a >= 0 && b >= 0 {
        let (models, textures) = (w.r32(s + 0x30), w.r32(s + 0x38));
        let list = models.wrapping_add(w.r32(models + 4));
        w.call(0x8004_4de4, &[list, textures]);
        let f = w.r32(FREE);
        w.call(f, &[textures]);
        w.call(0x8004_4db8, &[models, list]);
        w.call(0x8004_4c20, &[models]);
        w.w32(BLOCKS, models);
    }
    join(w, s, p + 12, 0x8007_e06c);
    let r = w.call(0x8003_6ce4, &[s, 1]);
    w.w32(RESOURCES, r);
    w.pop(0x40);
    0
}
/// (0x80027ad4)
pub fn resource_tag(w: &mut impl Host, k: u32) -> u32 { let t = w.r32(USES); w.r32(t.wrapping_add(k.wrapping_mul(8)) + 4) }
/// (0x80027af0)
pub fn world_name(w: &mut impl Host) -> u32 {
    let p = w.r32(WORLD);
    if p != 0 { w.w32(0x8007_e07c, p + 12); }
    w.r32(0x8007_e07c)
}
/// Object types: a table of the first type of each group, then 0x18-byte types. (0x80027b14)
pub fn read_types(w: &mut impl Host, p: u32) -> bool {
    let groups = w.u16(p + 0x16);
    let t = p + 0x18 + (groups + 1 & 0xfffe) * 2;
    let size = w.r32(p + 4);
    let n = size.wrapping_sub(t - p) / 0x18;
    for (a, v) in [(TYPE_FIRST, p + 0x18), (TYPE_GROUPS, groups), (TYPE, t), (TYPES, n)] { w.w32(a, v); }
    let bad = t + n * 0x18 - p != size;
    if !bad { w.call(0x8002_7c40, &[]); }
    bad
}
/// (0x80027be0)
pub fn resource(w: &mut impl Host, tag: u32, k: u32, size: u32) -> u32 { let r = w.r32(RESOURCES); w.call(0x8003_6ddc, &[r, tag, k.wrapping_add(1), size]) }
/// (0x80027c10)
pub fn resource_extra(w: &mut impl Host, tag: u32, k: u32, out: u32) -> u32 { let r = w.r32(RESOURCES); w.call(0x8003_6e30, &[r, tag, k.wrapping_add(1), out]) }
/// Replace the types' model numbers by models. (0x80027c40)
pub fn type_models(w: &mut impl Host) {
    let s = w.push(0x10);
    for k in 0..w.r32(TYPES) {
        let p = w.r32(TYPE) + k * 0x18;
        let v = w.r32(p + 4);
        let n = v as i16 as i32;
        let mut model = 0;
        if n < 0 {
            match resource_tag(w, v >> 16) {
                MESH => {
                    w.w16(p + 0x16, (v >> 16) as u16);
                    for j in 0..k {
                        let q = w.r32(TYPE) + j * 0x18;
                        let t = w.i16(q + 0x16) as u32;
                        if resource_tag(w, t) == MESH && n == w.i16(q + 10) {
                            model = w.r32(q + 4);
                            for a in [0x12, 0x14] { let x = w.r16(q + a); w.w16(p + a, x); }
                            break;
                        }
                    }
                    if model == 0 {
                        model = w.call(0x8002_7be0, &[MESH, (-1 - n) as u32, s]);
                        w.call(0x8001_25c8, &[model]);
                        let e = w.call(0x8002_7c10, &[MESH, (-1 - n) as u32, s]);
                        w.w16(p + 0x12, (e >> 16) as u16);
                        w.w16(p + 0x14, e as u16);
                    }
                }
                MODEL => { let b = w.r32(BLOCKS); model = w.call(0x8004_4cc8, &[n as u32, b]); }
                _ => {}
            }
        }
        w.w32(p + 4, model);
        w.w16(p + 10, v as u16);
    }
    w.pop(0x10);
}
/// What a new object is told that does not depend on its place.
fn describe(w: &mut impl Host, record: u32, kind: u32, out: u32) {
    w.w32(out + 0x30, record);
    let (n, model) = (w.u8(kind + 8), w.r32(kind + 4));
    w.w32(out + 0x28, n);
    w.w32(out + 0x2c, model);
    for (a, b) in [(0x34, 10), (0x36, 12), (0x38, 14), (0x3a, 16), (0x3c, 0x12), (0x3e, 0x14), (0x40, 0x16)] { let v = w.r16(kind + b); w.w16(out + a, v); }
}
/// Description of a part that goes with another object. (0x80027e74)
pub fn describe_part(w: &mut impl Host, record: u32, kind: u32, out: u32) { for a in 0..10 { w.w32(out + a * 4, 0); } describe(w, record, kind, out); }
/// Description of an object at its place in the level. (0x80027f0c)
pub fn describe_placed(w: &mut impl Host, record: u32, kind: u32, out: u32) {
    let (x, y, z) = (w.u16(record + 0x14) << 9, w.u16(record + 0x16) << 9, 0x1ff_ffff - ((w.u16(record + 0x18) << 9) as i32));
    w.set_vec(out, [x as i32, y as i32, z]);
    if y == 0 { let h = w.call(0x8009_accc, &[x, y, z as u32]); w.w32(out + 4, h); }
    let turn = w.u16(record + 0x1c);
    for a in 4..10 { w.w32(out + a * 4, 0); }
    w.w32(out + 12, turn << 16);
    describe(w, record, kind, out);
}
/// (0x80028088)
pub fn read_placed(w: &mut impl Host, p: u32) -> u32 { let n = w.r32(p + 4).wrapping_sub(12) / 0x24; w.w32(PLACED + 4, p + 12); w.w32(PLACED, n); 0 }
/// (0x800280c0)
pub fn read_terrain(w: &mut impl Host, p: u32) -> bool { let bad = w.r32(p + 4) != 0x38; w.w32(TERRAIN, if bad { 0 } else { p }); bad }
/// (0x800280fc)
pub fn read_uses(w: &mut impl Host, p: u32) -> u32 { w.w32(USES, p.wrapping_add(12)); 0 }
/// (0x80028110)
pub fn read_events(w: &mut impl Host, p: u32) -> u32 { let n = w.r32(p + 4).wrapping_sub(12) >> 3; w.w32(0x8008_8810, p + 12); w.w32(0x8008_880c, n); 0 }
/// (0x80028138)
pub fn read_paths(w: &mut impl Host, p: u32) -> u32 {
    let n = w.r32(p + 12);
    w.w32(PATHS, n);
    w.w32(PATHS + 4, p + 16);
    for k in 0..n { w.w16(p + 16 + k * 16 + 14, k as u16); }
    0
}
fn table(w: &mut impl Host, at: u32, p: u32) -> u32 { let n = w.r32(p.wrapping_add(12)); w.w32(at, n); w.w32(at + 4, p.wrapping_add(16)); n }
/// The same, with no table when it is empty.
fn optional(w: &mut impl Host, at: u32, p: u32) -> u32 { if table(w, at, p) == 0 { w.w32(at + 4, 0); } 0 }
/// (0x800281b8)
pub fn read_path_points(w: &mut impl Host, p: u32) -> u32 { table(w, 0x8008_881c, p); 0 }
/// (0x800281d8)
pub fn read_junctions(w: &mut impl Host, p: u32) -> u32 { table(w, 0x8008_8824, p); 0 }
/// (0x800281f8)
pub fn read_junction_paths(w: &mut impl Host, p: u32) -> u32 { table(w, 0x8008_882c, p); 0 }
/// (0x80028218)
pub fn read_zone_objects(w: &mut impl Host, p: u32) -> u32 { let n = w.u16(p + 12); w.w32(0x8008_8840, n); w.w32(0x8008_8844, if n == 0 { 0 } else { p + 14 }); 0 }
/// (0x80028250)
pub fn read_zones(w: &mut impl Host, p: u32) -> u32 { optional(w, ZONES, p); w.call(0x8004_d194, &[]); 0 }
/// (0x800282a0)
pub fn read_countdowns(w: &mut impl Host, p: u32) -> u32 { optional(w, 0x8008_8848, p) }
/// (0x800282d8)
pub fn read_counters(w: &mut impl Host, p: u32) -> u32 { optional(w, COUNTERS, p) }
/// (0x80028310)
pub fn read_areas(w: &mut impl Host, p: u32) -> u32 { optional(w, AREAS, p); w.call(0x8004_d284, &[]); 0 }
/// (0x80028360)
pub fn read_area_events(w: &mut impl Host, p: u32) -> u32 { optional(w, 0x8008_8860, p) }
/// (0x80028398)
pub fn read_sequences(w: &mut impl Host, p: u32) -> u32 { optional(w, 0x8008_8868, p) }
/// (0x800283d0)
pub fn read_light(w: &mut impl Host, p: u32) -> u32 {
    let l = if p != 0 { p + 12 } else { 0x8007_526c };
    w.call(0x8009_8204, &[l]);
    w.call(0x8001_4fa0, &[l]);
    0
}
/// Weapon types: replace model numbers by models. (0x80028418)
pub fn read_weapons(w: &mut impl Host, p: u32) -> u32 {
    if p == 0 { return 0; }
    for k in 0..w.i32(p + 12).max(0) as u32 {
        let q = p + 16 + k * 0x2c;
        w.w32(q, 0);
        let n = w.i16(q + 4);
        if n < 0 { let b = w.r32(BLOCKS); let m = w.call(0x8004_4cc8, &[n as u32, b]); w.w32(q, m); }
    }
    w.w32(WEAPONS, p + 12);
    0
}
/// (0x8002849c)
pub fn read_first_scripts(w: &mut impl Host, p: u32) -> u32 { if p != 0 { w.w32(FIRST_SCRIPT, p + 12); } 0 }
/// (0x800284b8)
pub fn read_scripts(w: &mut impl Host, p: u32) -> u32 { if p != 0 { w.w32(SCRIPTS, p + 12); } 0 }
/// (0x800284d4)
pub fn read_camera_paths(w: &mut impl Host, p: u32) -> u32 { w.w32(0x8007_e6d8, p.wrapping_add(12)); 0 }
/// (0x800284e8)
pub fn read_camera_points(w: &mut impl Host, p: u32) -> u32 { w.w32(0x8007_e6a4, p.wrapping_add(12)); 0 }
/// (0x800284fc)
pub fn read_groups(w: &mut impl Host, p: u32) -> u32 { w.w32(0x8008_8880, p.wrapping_add(12)); 0 }
/// (0x80028510)
pub fn read_group_members(w: &mut impl Host, p: u32) -> u32 { w.w32(0x8008_887c, p.wrapping_add(12)); 0 }
/// Load the sounds of a part of the level. (0x80028524)
pub fn load_sounds(w: &mut impl Host, part: u32) {
    let s = w.push(0x48);
    w.w32(s + 0x40, 0);
    let name = world_name(w);
    w.call(0x8001_fea4, &[s, 0x8007_e080, name, part + 0x31]);
    w.call(0x8004_3e4c, &[0]);
    let disc = w.r32(DISC);
    let n = w.call(LOAD, &[s, disc, s + 0x40, s + 0x44, 3]) as i32;
    let p = w.r32(s + 0x40);
    if n > 0 && p != 0 && p != 0xffff_fff4 { w.call(0x8002_4dcc, &[9, 2, 1, 5, p + 12, 6, 1, 0]); }
    w.call(0x8004_3ed8, &[]);
    w.pop(0x48);
}
/// Load the level file. (0x800285e0)
pub fn load(w: &mut impl Host) -> u32 {
    w.call(0x8004_d184, &[]);
    if w.r32(FILE_NAME) == 0 { w.call(0x8001_fe8c, &[0x8001_0790]); w.call(0x8007_1688, &[u32::MAX]); }
    w.w32(WORLD, 0);
    w.w32(FILE, 0);
    let (name, disc) = (w.r32(FILE_NAME), w.r32(DISC));
    let mut r = w.call(LOAD, &[name, disc, FILE, FILE_SIZE, 0]);
    if r as i32 >= 0 && r == w.r32(FILE_SIZE) {
        let p = w.r32(FILE);
        if w.r32(p) == 0x5645_5253 && w.r32(p + 12) == 5 {
            r = w.call(0x8002_766c, &[p + 16]);
            if r == 0 { return 0; }
        }
    }
    w.call(0x8002_86bc, &[]);
    r
}
/// (0x800286bc)
pub fn unload(w: &mut impl Host) -> u32 {
    let r = w.r32(RESOURCES);
    w.call(0x8003_6d1c, &[r]);
    let (f, b) = (w.r32(FREE), w.r32(BLOCKS));
    w.call(f, &[b]);
    let p = w.r32(FILE);
    if p != 0 { w.call(0x8001_f334, &[p]); w.w32(FILE, 0); }
    for k in 0..26 { w.w32(READERS + 8 + k * 12, 0); }
    0
}
/// The weapons the player's helicopter carries: list of weapon numbers, by the chosen load. (0x80028744)
pub fn player_scripts(w: &mut impl Host, count: u32) -> u32 {
    let m = w.r32(SETTINGS);
    let v = w.u8(m + 2);
    let (list, mut n) = match v & 12 { 4 => (0x8007_5288, 3), 0 => (0x8007_5278, 3), 8 => (0x8007_5298, 3), _ => (0x8007_e088u32, 1) };
    if v & 3 != 3 { w.w8(list + n * 4, [5, 6, 7][(v & 3) as usize]); n += 1; }
    w.w32(count, n);
    list
}
/// Make a placed object with all its parts, and give them their weapons. (0x80028868)
pub fn make_placed(w: &mut impl Host, record: u32, out: u32) -> u32 {
    let group = w.r32(record);
    let first = w.r32(TYPE_FIRST) + group * 2;
    let start = w.u16(first);
    let end = if group.wrapping_add(1) < w.r32(TYPE_GROUPS) { w.u16(first + 2) } else { w.r32(TYPES) };
    let s = w.push(0x50);
    let id = action::placed_id(w, record);
    let mut own = id;
    let mut k = start;
    loop {
        let kind = w.r32(TYPE) + k * 0x18;
        w.call(if own == id { 0x8002_7f0c } else { 0x8002_7e74 }, &[record, kind, s]);
        let tag = w.r32(kind);
        let class = w.call(0x8003_1e30, &[tag]);
        if class != 0 {
            let made = w.call(0x8004_626c, &[class, id, own, s]);
            let scripts = w.r32(FIRST_SCRIPT);
            if scripts != 0 && list::by_id(w, made) != 0 {
                let at = w.u16(scripts + 4 + k * 2);
                let mut p = 0;
                let n = if w.r32(kind) == 0x4845_4c4f { p = w.call(0x8002_8744, &[s + 0x48]); w.r32(s + 0x48) }
                    else if k < w.r32(TYPES).wrapping_sub(1) { w.u16(scripts + 6 + k * 2) - at }
                    else { let t = w.r32(SCRIPTS); w.r32(t) - at };
                if n != 0 {
                    if p == 0 { p = w.r32(SCRIPTS) + (at + 1) * 4; }
                    for j in 0..(n as i32).max(0) as u32 { w.call(0x8004_8294, &[made, 0x38, p + j * 4, 0]); }
                    w.call(0x8004_8294, &[made, 0x38, 0, 0]);
                }
            }
            if own == id { own = 0; }
        }
        k += 1;
        if k >= end { break; }
    }
    w.pop(0x50);
    if out != 0 { w.w32(out, id); }
    0
}
/// Make everything the level places. (0x80028b14)
pub fn make_all(w: &mut impl Host) -> u32 {
    w.call(0x8002_8524, &[0]);
    let s = w.push(0x10);
    let mut p = w.r32(PLACED + 4);
    let mut k = 0;
    let mut r = 0;
    while k < w.r32(PLACED) {
        w.w32(s, 0);
        w.call(0x8002_8868, &[p, s]);
        let id = w.r32(s);
        let o = list::by_id(w, id);
        if w.r32(p + 16) & 1 == 0 {
            // Not there at the start: put it to sleep.
            w.w8(s + 8, 7); w.w8(s + 9, 0); w.w16(s + 10, 0);
            let kind = w.r32(o.wrapping_add(KIND));
            let f = w.r32(kind.wrapping_add(0x40));
            r = w.call(f, &[o, 0x14, s + 8, 0]);
            if r != 0 { break; }
        }
        k += 1;
        p += 0x24;
    }
    w.pop(0x10);
    r
}
/// (0x80028c18)
pub fn nothing_1(_: &mut impl Host) -> u32 { 0 }
/// (0x80028c20)
pub fn nothing_2(_: &mut impl Host) -> u32 { 0 }
/// (0x80028c28)
pub fn nothing_3(_: &mut impl Host) -> u32 { 0 }
/// (0x800296dc)
pub fn nothing_4(_: &mut impl Host) {}
/// (0x800296e4)
pub fn nothing_5(_: &mut impl Host) {}
/// (0x80028c30)
pub fn terrain(w: &mut impl Host) -> u32 { w.r32(TERRAIN) }
/// What an object of a type carries when it is destroyed. (0x80028c40)
pub fn carried(w: &mut impl Host, id: u32) -> i32 {
    let t = w.r32(CARRIED);
    if t == 0 { return -1; }
    for k in 0..w.i32(t).max(0) as u32 { if w.r32(t + 4 + k * 8) == id { return w.i32(t + 8 + k * 8); } }
    0
}
/// Whether a counter has reached zero; 0xffffff80 if there is none. (0x80028ca8)
pub fn counter_done(w: &mut impl Host, k: u32) -> u32 {
    let t = w.r32(COUNTERS + 4);
    if t == 0 || w.r32(COUNTERS) <= k & 0xff { return 0xffff_ff80; }
    (w.r8(t.wrapping_add((k as i8 as i32 * 4) as u32)) == 0) as u32
}
/// Whether every mission of the campaign is done. (0x80028cf4)
pub fn all_done(w: &mut impl Host) -> bool { (0..20).all(|k| { let r = counter_done(w, k) & 0xff; r == 0x80 || r & 1 != 0 }) }
fn usable(w: &mut impl Host, o: u32, awake: u32) -> bool { if o == 0 { return false; } let f = w.r32(o + FLAGS); f & 0x14_0000 == 0 && (f & 0x20_0000 != 0 || awake == 0) }
/// Call a function for each object of a group. (0x80029328)
pub fn each_in_group(w: &mut impl Host, f: u32, awake: u32, group: u32) {
    let mut p = w.r32(PLACED + 4);
    let mut k = 0;
    while k < w.r32(PLACED) {
        if w.u8(p + 0x1f) == group & 0xff || group & 0xff == 0x7f {
            let id = action::placed_id(w, p);
            let o = list::by_id(w, id);
            if usable(w, o, awake) { w.call(f, &[o]); }
        }
        k += 1;
        p += 0x24;
    }
}
/// Call a function for each member of a named group. (0x800295c8)
pub fn each_named(w: &mut impl Host, f: u32, awake: u32, number: u32) {
    let g = action::named_group(w, number);
    if g == 0 { return; }
    let first = w.u16(g);
    let mut k = 0;
    while k < w.u8(g + 2) {
        let (o, v) = action::member(w, first + k);
        if usable(w, o, awake) { w.call(f, &[o, v]); }
        k += 1;
    }
}
/// (0x80029bf8)
pub fn leave_junction(w: &mut impl Host, o: u32) -> i32 {
    let v = w.r32(o + 0x60);
    if v == 0 || v == 0xf000_0000 { return -1; }
    w.call(0x8002_9b90, &[o, v]);
    0
}
/// Areas and zones are not checked until read. (0x8004d184)
pub fn no_areas(w: &mut impl Host) { w.w32(0x8007_e49c, 0); w.w32(0x8007_e4a0, 0); }
/// Switch a table's entries on; its flags are at the offset given.
fn arm(w: &mut impl Host, at: u32, flags: u32) -> u32 {
    let n = w.r32(at);
    let t = w.r32(at + 4);
    for k in 0..n { let a = t + k * 16 + flags; let v = w.r8(a); w.w8(a, v | 0x10); }
    n
}
/// (0x8004d194)
pub fn start_zones(w: &mut impl Host) {
    w.w32(0x8007_e49c, 1);
    let zones = arm(w, ZONES, 12);
    let areas = arm(w, AREAS, 13);
    w.w32(0x8007_e488, 0);
    w.w32(0x8007_e48c, zones.wrapping_sub(1));
    w.w32(0x8007_e484, areas / 5 + 1);
    area_round(w, areas);
}
fn area_round(w: &mut impl Host, areas: u32) { w.w32(0x8007_e494, 0); w.w32(0x8007_e498, areas.wrapping_sub(1)); w.w32(0x8007_e490, areas / 5 + 1); }
/// (0x8004d284)
pub fn start_areas(w: &mut impl Host) { w.w32(0x8007_e4a0, 1); let n = arm(w, AREAS, 13); area_round(w, n); }

/// Load a resource file. (0x80036ce4)
pub fn load_resources(w: &mut impl Host, name: u32, place: u32) -> u32 {
    let s = w.push(8);
    w.w32(s, 0);
    let disc = w.r32(DISC);
    w.call(LOAD, &[name, disc, s, s + 4, place]);
    let r = w.r32(s);
    w.pop(8);
    r
}
/// (0x80036d1c)
pub fn free_resources(w: &mut impl Host, p: u32) { let f = w.r32(FREE); w.call(f, &[p]); }
/// Entry of a resource by tag and number, counted from 1; entries of a tag are in order. (0x80036d44)
pub fn find_resource(w: &mut impl Host, file: u32, tag: u32, number: u32) -> u32 {
    let d = file.wrapping_add(w.r32(file + 16));
    let n = w.r32(d + 8);
    for k in 0..n {
        if w.r32(d + 16 + k * 32) != tag { continue; }
        let j = k.wrapping_add(number).wrapping_sub(1);
        let p = (d + 16).wrapping_add(j.wrapping_mul(32));
        return if j < n && w.r32(p) == tag && w.r32(p + 4) == number { p } else { 0 };
    }
    0
}
/// (0x80036ddc)
pub fn resource_data(w: &mut impl Host, file: u32, tag: u32, number: u32, out: u32) -> u32 {
    let e = find_resource(w, file, tag, number);
    if e == 0 { w.w32(out, 0); return 0; }
    file.wrapping_add(w.r32(e + 8))
}
/// (0x80036e30)
pub fn resource_word(w: &mut impl Host, file: u32, tag: u32, number: u32, out: u32) -> u32 {
    let e = find_resource(w, file, tag, number);
    if e == 0 { w.w32(out, 0); return 0; }
    w.r32(e + 0x1c)
}
/// Compare names; capitals do not matter. (0x80036c84)
pub fn compare_names(w: &mut impl Host, mut a: u32, mut b: u32) -> i32 {
    loop {
        let (x, y) = (w.r8(a), w.r8(b));
        a += 1; b += 1;
        if x == 0 || y == 0 || x | 0x20 != y | 0x20 { return (x | 0x20).cmp(&(y | 0x20)) as i32; }
    }
}
/// (0x80036c68)
pub fn compare_names_too(w: &mut impl Host, a: u32, b: u32) -> i32 { compare_names(w, a, b) }
/// (0x80036e70)
pub fn find_named(w: &mut impl Host, file: u32, name: u32) -> u32 {
    if file == 0 { return 0; }
    let d = file.wrapping_add(w.r32(file + 16));
    for k in 0..w.i32(d + 8).max(0) as u32 {
        let e = d + 16 + k * 32;
        if w.r8(e + 0x12) | 0x20 == w.r8(name) | 0x20 && compare_names(w, e + 0x13, name + 1) == 0 { return e; }
    }
    0
}
/// (0x80036f28)
pub fn named_resource(w: &mut impl Host, file: u32, name: u32, size: u32) -> u32 {
    let e = find_named(w, file, name);
    if e == 0 { w.w32(size, 0); return 0; }
    let n = w.r32(e + 12);
    w.w32(size, n);
    file.wrapping_add(w.r32(e + 8))
}
/// Put the level's textures into texture memory, first the even numbered palettes. (0x80044de4)
pub fn place_textures(w: &mut impl Host, list: u32, data: u32) {
    for round in 0..2 {
        w.call(if round == 0 { 0x8003_5390 } else { 0x8003_536c }, &[]);
        for k in 0..w.u16(list + 10) {
            let e = list + w.u16(list + 12 + k * 2) * 4;
            let palette = w.i16(e + 8);
            if palette == 0 || palette == 0x7fff || (round == 0 && palette & 1 != 0) { continue; }
            let d = data + w.u16(data + 12 + k * 2) * 4;
            let (x, y) = (w.i16(e + 4), w.i16(e + 6));
            let t = w.call(0x8003_5954, &[d, palette as u32, x as u32, y as u32, (round == 0) as u32]);
            if t == 0 { continue; }
            w.call(0x8003_6204, &[t]);
            let (a, b) = (w.r16(t + 16), w.r16(t + 8));
            w.w16(e, a);
            w.w16(e + 2, b);
        }
    }
    w.call(0x8003_536c, &[]);
}
/// (0x80035390)
pub fn low_textures(w: &mut impl Host) { let v = w.r32(0x8007_e338); if v != 0 { w.w32(0x8007_e330, v); } }
/// (0x8003536c)
pub fn high_textures(w: &mut impl Host) { let v = w.r32(0x8007_e33c); if v != 0 { w.w32(0x8007_e330, v); let n = w.r32(0x8007_e340); w.w32(0x8007_e610, n); } }
/// Turn the offsets of a mesh into addresses. (0x800125c8)
pub fn prepare_mesh(w: &mut impl Host, m: u32) {
    let v = w.r32(m + 8);
    if v & 0x8000_0000 != 0 { return; }
    let long = v == 0x1100_0006;
    let mut part = m + if long { 0x20 } else { 0x1c };
    for a in [12, 16, 20, 24] { if a < 24 || long { w.add(m + a, m as i32); } }
    let groups = w.r32(m + 12);
    let head = w.r32(m + 16);
    w.w32(m + 8, v | 0x8000_0000);
    w.w32(head + 0x1c, head + 0x30);
    w.w32(head + 0x20, head + 0x40);
    for k in 0..w.i32(groups + 8).max(0) as u32 {
        let g = groups + k * 16;
        w.w32(g + 0x14, part);
        let n = w.i32(part + 4);
        let t = w.i32(part + 8);
        w.set(g + 0x18, t / n / 10);
        part = part.wrapping_add((n * 4) as u32 + 16);
    }
}
/// Class of objects by tag. (0x80031e30)
pub fn class(w: &mut impl Host, tag: u32) -> u32 {
    let mut a = 0x8007_54f0;
    loop { let p = w.r32(a); if p == 0 || w.r32(p) == tag { return p; } a += 4; }
}
/// The light's colour in 256 steps, and the mission's edges and sky. (0x80098204)
pub fn light_ramp(w: &mut impl Host, l: u32) {
    let c = [w.u8(l + 9) + 1, w.u8(l + 10) + 1, w.u8(l + 11) + 1];
    for k in 0..256 { w.w32(0x8009_c398 + k * 4, k * c[0] >> 8 | k * c[1] & 0xffff_ff00 | k * c[2] >> 8 << 16); }
    let m = w.r32(SETTINGS);
    let k = (w.i8(m + 1) * 4) as u32;
    for (from, to, up) in [(0x8009_c2c8u32, 0x8009_c2f0, 0), (0x8009_c2dc, 0x8009_c394, 13), (0x8009_c2a0, 0x8009_c2f4, 0), (0x8009_c2b4, 0x8009_c2f8, 0)] {
        let v = w.r32(from.wrapping_add(k));
        w.w32(to, v << up);
    }
}
/// (0x80014fa0)
pub fn set_light(w: &mut impl Host, l: u32) { w.call(0x8001_4cb4, &[l]); }
