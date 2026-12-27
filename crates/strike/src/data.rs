//! The game's data files: tagged chunks (.BIN .MFD .IDF .TEX .MGP .TGP .PFN .AF?) and .RES archives.
//!
//! A tagged file is a run of chunks: a four-letter tag stored backwards, a 32-bit size that
//! includes this 8-byte header, then the contents.
use crate::text::{Font, GLYPH_SIZE};

#[derive(Clone, Copy, Debug)]
pub struct Chunk<'a> { pub tag: [u8; 4], pub at: usize, pub body: &'a [u8] }

pub fn u16_at(b: &[u8], o: usize) -> Option<u16> { Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?)) }
pub fn u32_at(b: &[u8], o: usize) -> Option<u32> { Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?)) }

/// Split a file into chunks. Fails if a size does not fit, naming the offset.
pub fn chunks(b: &[u8]) -> Result<Vec<Chunk<'_>>, String> {
    let (mut o, mut v) = (0, vec![]);
    while o < b.len() {
        if b[o..].iter().all(|x| *x == 0) { break; } // padding at the end
        let n = u32_at(b, o + 4).ok_or(format!("chunk header cut off at {o:#x}"))? as usize;
        let mut tag: [u8; 4] = b[o..o + 4].try_into().unwrap();
        tag.reverse();
        if n < 8 || o + n > b.len() { return Err(format!("bad size {n:#x} for {:?} at {o:#x}", String::from_utf8_lossy(&tag))); }
        v.push(Chunk { tag, at: o, body: &b[o + 8..o + n] });
        o += n;
    }
    Ok(v)
}
/// One entry of a `.RES` archive.
#[derive(Clone, Debug)]
pub struct Entry<'a> { pub kind: [u8; 4], pub id: u32, pub flags: u16, pub name: String, pub body: &'a [u8] }
/// List a `.RES` archive: an `RSRC` header pointing at a table of 32-byte entries,
/// `NTBL` when the entries have names and `RTBL` when they do not.
pub fn archive(b: &[u8]) -> Result<Vec<Entry<'_>>, String> {
    if b.get(..4) != Some(b"CRSR") { return Err("not a resource archive".into()); }
    let t = u32_at(b, 0x10).ok_or("short header")? as usize;
    if !matches!(b.get(t..t + 4), Some(b"LBTR" | b"LBTN")) { return Err(format!("no table at {t:#x}")); }
    let n = u32_at(b, t + 8).ok_or("short table")? as usize;
    (0..n).map(|k| {
        let e = b.get(t + 16 + k * 32..t + 48 + k * 32).ok_or("table cut off")?;
        let mut kind: [u8; 4] = e[..4].try_into().unwrap();
        kind.reverse();
        let (o, len) = (u32_at(e, 8).unwrap() as usize, u32_at(e, 12).unwrap() as usize);
        let name = e[18..].iter().take_while(|c| **c != 0).map(|c| *c as char).collect();
        let body = b.get(o..o + len).ok_or(format!("entry {k} at {o:#x}+{len:#x} is outside the file"))?;
        Ok(Entry { kind, id: u32_at(e, 4).unwrap(), flags: u16_at(e, 16).unwrap(), name, body })
    }).collect()
}
/// Strings of an `IDat` text file, in order.
pub fn strings(body: &[u8]) -> Vec<&[u8]> { body.split(|c| *c == 0).collect() }
/// Read a `.PFN` font.
pub fn font(file: &[u8]) -> Result<Font, String> {
    let c = chunks(file)?;
    if !c.first().is_some_and(|c| &c.tag == b"PTNF") { return Err("not a font".into()); }
    // Offsets in the header count from the start of the file. (0x800519e8)
    let n = u16_at(file, 10).ok_or("short font")? as usize;
    let t = u32_at(file, 0x14).ok_or("short font")? as usize;
    let g = file.get(t..t + n * GLYPH_SIZE).ok_or("font table cut off")?;
    Ok(Font::parse(g, n))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::BTreeMap, fs, path::PathBuf};
    fn dir() -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../extracted/DATA") }
    /// Needs the player's own extracted disc; run with `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn every_tagged_file_parses() {
        let mut seen: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
        let (mut n, mut bad) = (0, vec![]);
        for f in fs::read_dir(dir()).unwrap().flatten() {
            let p = f.path();
            let e = p.extension().unwrap_or_default().to_string_lossy().to_string();
            if !(["BIN", "MFD", "IDF", "TEX", "MGP", "TGP", "PFN"].contains(&e.as_str()) || e.starts_with("AF")) { continue; }
            let b = fs::read(&p).unwrap();
            n += 1;
            match chunks(&b) {
                Ok(c) => for c in c { *seen.entry(e.clone()).or_default().entry(String::from_utf8_lossy(&c.tag).into()).or_default() += 1; },
                Err(x) => bad.push(format!("{}: {x}", p.file_name().unwrap().to_string_lossy())),
            }
        }
        println!("{n} files"); for (e, t) in seen { println!("{e}: {t:?}"); } for b in &bad { println!("BAD {b}"); }
        assert!(n > 50 && bad.is_empty());
    }
    #[test]
    #[ignore]
    fn every_archive_lists() {
        let mut n = 0;
        for f in fs::read_dir(dir()).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "RES")) {
            let b = fs::read(f.path()).unwrap();
            let v = archive(&b).unwrap_or_else(|e| panic!("{:?}: {e}", f.file_name()));
            println!("{:?} {} bytes: {:?}", f.file_name(), b.len(), v.iter().map(|e| format!("{}#{} {} {}", String::from_utf8_lossy(&e.kind), e.id, e.name, e.body.len())).collect::<Vec<_>>());
            n += 1;
        }
        assert_eq!(n, 10);
    }
    #[test]
    #[ignore]
    fn fonts_are_sorted() {
        for f in ["OCRB7.PFN", "OCRB10.PFN"] {
            let t = font(&fs::read(dir().join(f)).unwrap()).unwrap();
            println!("{f}: {} glyphs, first {:?}", t.glyphs.len(), t.glyphs[0]);
            assert!(t.glyphs.windows(2).all(|w| w[0].code < w[1].code));
            assert_eq!(t.glyphs[t.find(b'A' as u32).unwrap()].code, b'A' as u16);
        }
    }
}
