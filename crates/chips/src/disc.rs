//! Disc images: raw sectors of 2352 bytes.
use std::{fs::File, io, os::windows::fs::FileExt, path::Path};
pub const SEC: usize = 2352;
pub struct Disc { data: File, audio: Option<File>, pub data_len: u32, pub audio_start: u32, pub end: u32 }
impl Default for Disc { fn default() -> Self { Disc { data: File::open("NUL").expect("NUL device"), audio: None, data_len: 0, audio_start: 0, end: 0 } } }
impl Disc {
    /// `audio` includes its 2-second pregap, as the cue sheet says.
    pub fn open(data: &Path, audio: Option<&Path>) -> io::Result<Disc> {
        let d = File::open(data)?; let n = (d.metadata()?.len() / SEC as u64) as u32;
        let a = audio.map(File::open).transpose()?;
        let an = match &a { Some(f) => (f.metadata()?.len() / SEC as u64) as u32, None => 0 };
        Ok(Disc { data: d, audio: a, data_len: n, audio_start: n + if an > 0 { 150 } else { 0 }, end: n + an })
    }
    pub fn sector(&self, lba: u32) -> [u8; SEC] {
        let mut b = [0; SEC];
        let r = if lba < self.data_len { self.data.seek_read(&mut b, lba as u64 * SEC as u64) }
            else if let Some(a) = &self.audio { a.seek_read(&mut b, (lba - self.data_len) as u64 * SEC as u64) } else { Ok(0) };
        let _ = r;
        b
    }
}
