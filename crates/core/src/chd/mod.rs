//! CHD: one compressed file per disc (MAME's format, used by most disc
//! emulators).
//!
//! A disc game is usually a `.cue` (or `.gdi`) plus one or more `.bin`
//! tracks. As a CHD it's a single file, often a third to a half smaller,
//! that RetroArch's PlayStation, Sega CD, Saturn, PC Engine CD, Dreamcast
//! and other disc cores, and PS2 emulators, play as is.
//!
//! CHDs are written here, without chdman: the disc layout follows chdman's
//! rules (see [`toc`]) and the compression is the same (LZMA, Deflate and
//! FLAC for CDs), so the result matches what `chdman createcd` makes. Each
//! new CHD is read back and checked before the game is switched over to
//! it; the original files go to the Trash as a separate entry, so nothing
//! is lost until the Trash is emptied.

use crate::library::{Library, Rom};
use crate::progress::Reporter;
use crate::{Error, Result};
pub mod read;
pub mod toc;

use std::fs::File;
use std::io::Read;
use std::path::Path;

/// How a system's discs are made into CHDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// CD images (`chdman createcd`).
    Cd,
    /// DVD images (`chdman createdvd`): PlayStation 2 `.iso` files.
    Dvd,
}

/// Systems whose emulators play CHDs.
pub fn supported(system: &str) -> bool {
    matches!(
        system,
        "psx"
            | "ps2"
            | "segacd"
            | "saturn"
            | "dreamcast"
            | "pcenginecd"
            | "pcfx"
            | "neogeocd"
            | "3do"
            | "cdimono1"
            | "amigacd32"
            | "cdtv"
    )
}

/// How this game's disc would be converted, or None if it can't be (not a
/// disc system, or already a CHD or another format).
pub fn kind_for(rom: &Rom) -> Option<Kind> {
    if !supported(&rom.system) {
        return None;
    }
    let ext = Path::new(&rom.path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "cue" | "gdi" => Some(Kind::Cd),
        "iso" if rom.system == "ps2" => Some(Kind::Dvd),
        _ => None,
    }
}

/// The disc games that could be converted.
pub fn candidates(lib: &Library) -> Result<Vec<Rom>> {
    Ok(lib
        .active()?
        .into_iter()
        .filter(|r| kind_for(r).is_some())
        .collect())
}

/// A CHD metadata tag given as its four letters (for the DVD tag, which
/// the chd crate has no name for).
struct Tag([u8; 4]);

impl chd::metadata::MetadataTag for Tag {
    fn metatag(&self) -> u32 {
        u32::from_be_bytes(self.0)
    }
}

/// Where a CHD's data comes from.
enum Source<'a> {
    Cd(toc::Frames<'a>),
    Dvd(std::io::BufReader<File>),
}

impl Source<'_> {
    /// Fill `buf` with the next unit; false at the end.
    fn next(&mut self, buf: &mut [u8]) -> std::io::Result<bool> {
        match self {
            Source::Cd(f) => f.next_into(buf),
            Source::Dvd(r) => match r.read_exact(buf) {
                Ok(()) => Ok(true),
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => Ok(false),
                Err(e) => Err(e),
            },
        }
    }
}

/// Hunks compressed at a time, spread over the processor's cores.
const BATCH: usize = 256;

/// Write a CHD of the disc at `src` to `out`, the way `chdman createcd` /
/// `createdvd` would. Returns a checksum of the data written, for the
/// check afterwards.
fn write_chd(src: &Path, kind: Kind, out: &Path, what: &str, rep: &dyn Reporter) -> Result<u32> {
    use chd::write::{ChdWriteOptions, ChdWriter};
    use rayon::prelude::*;
    use std::io::Write;

    let fail = |e: chd::Error| Error::Other(format!("couldn't write the CHD: {e}"));
    let toc = match kind {
        Kind::Cd => Some(toc::parse(src).map_err(Error::Other)?),
        Kind::Dvd => None,
    };
    let (opts, total_units, unit, mut source) = match &toc {
        Some(toc) => (
            ChdWriteOptions::cd(),
            toc.total_frames(),
            toc::FRAME_SIZE,
            Source::Cd(toc.frames()),
        ),
        None => {
            let len = std::fs::metadata(src)?.len();
            if len % 2048 != 0 {
                return Err(Error::Other(
                    "the .iso isn't a whole number of 2048-byte sectors".into(),
                ));
            }
            (
                ChdWriteOptions::dvd(),
                len / 2048,
                2048,
                Source::Dvd(std::io::BufReader::new(File::open(src)?)),
            )
        }
    };
    let (hunk_bytes, _) = opts.sizes();
    let per_hunk = hunk_bytes as usize / unit;
    let mut w = ChdWriter::new(File::create(out)?, opts).map_err(fail)?;
    match &toc {
        Some(toc) => {
            let tag = if toc.gdrom {
                chd::metadata::KnownMetadata::GdRomTrack
            } else {
                chd::metadata::KnownMetadata::CdRomTrack2
            };
            for (i, m) in toc.metadata().into_iter().enumerate() {
                let c = std::ffi::CString::new(m).unwrap_or_default();
                w.set_metadata(tag, i as u32, c.as_c_str(), true)
                    .map_err(fail)?;
            }
        }
        None => {
            w.set_metadata(Tag(*b"DVD "), 0, c"", true).map_err(fail)?;
        }
    }

    let mut crc = crc32fast::Hasher::new();
    let mut done: u64 = 0;
    let mut hunks: Vec<Vec<u8>> = vec![vec![0u8; hunk_bytes as usize]; BATCH];
    let mut unit_buf = vec![0u8; unit];
    loop {
        if rep.cancelled() {
            return Err(Error::Other("stopped".into()));
        }
        // Fill whole hunks; a last part-filled one is written as a stream.
        let mut full = 0;
        let mut tail: Vec<u8> = vec![];
        'fill: for h in hunks.iter_mut() {
            for u in 0..per_hunk {
                if !source.next(&mut unit_buf)? {
                    tail.extend_from_slice(&h[..u * unit]);
                    break 'fill;
                }
                h[u * unit..(u + 1) * unit].copy_from_slice(&unit_buf);
            }
            full += 1;
        }
        let batch = &hunks[..full];
        let compressed: Vec<_> = batch
            .par_iter()
            .map_init(
                || w.compressor(),
                |c, h| match c {
                    Ok(c) => c.compress(h),
                    Err(_) => Err(chd::Error::InvalidState),
                },
            )
            .collect::<std::result::Result<_, _>>()
            .map_err(fail)?;
        for (h, c) in batch.iter().zip(compressed) {
            crc.update(h);
            w.write_compressed_hunk(c).map_err(fail)?;
        }
        done += (full * per_hunk) as u64;
        rep.progress((done * 1000 / total_units.max(1)) as usize, 1000, what);
        if !tail.is_empty() {
            crc.update(&tail);
            w.write_all(&tail)?;
        }
        if full < BATCH {
            break;
        }
    }
    w.finish().map_err(fail)?;
    Ok(crc.finalize())
}

/// Write a CHD of a disc and check it reads back (without touching the
/// library).
pub fn write_file(src: &Path, kind: Kind, out: &Path, rep: &dyn Reporter) -> Result<()> {
    let crc = write_chd(src, kind, out, "Compressing", rep)?;
    verify(out, crc, "Checking", rep)
}

/// Read a CHD back and check its data has the checksum it was written with.
fn verify(path: &Path, expected: u32, what: &str, rep: &dyn Reporter) -> Result<()> {
    let bad = |e: chd::Error| Error::Other(format!("the new CHD didn't read back: {e}"));
    let mut c = chd::Chd::open(std::io::BufReader::new(File::open(path)?), None).map_err(bad)?;
    let count = c.header().hunk_count();
    let logical = c.header().logical_bytes();
    let hunk_size = c.header().hunk_size() as u64;
    let mut buf = c.get_hunksized_buffer();
    let mut cmp = vec![];
    let mut crc = crc32fast::Hasher::new();
    for i in 0..count {
        if rep.cancelled() {
            return Err(Error::Other("stopped".into()));
        }
        c.hunk(i)
            .and_then(|mut h| h.read_hunk_in(&mut cmp, &mut buf))
            .map_err(bad)?;
        let start = i as u64 * hunk_size;
        let n = (logical.saturating_sub(start)).min(hunk_size) as usize;
        crc.update(&buf[..n]);
        if i % 256 == 0 {
            rep.progress((i as u64 * 1000 / count.max(1) as u64) as usize, 1000, what);
        }
    }
    if crc.finalize() != expected {
        return Err(Error::Other(
            "the new CHD doesn't hold the same data; the original was kept".into(),
        ));
    }
    Ok(())
}

/// What one conversion did.
#[derive(Debug, Clone, PartialEq)]
pub struct Converted {
    pub before: u64,
    pub after: u64,
    /// The trashed entry holding the original files.
    pub trashed_id: i64,
}

/// Make a game's disc into a CHD next to it, check it, and switch the game
/// over. The original files go to the Trash.
pub fn convert(lib: &Library, rom: &Rom, rep: &dyn Reporter) -> Result<Converted> {
    let kind = kind_for(rom)
        .ok_or_else(|| Error::Other(format!("{} can't be made into a CHD", rom.file_name())))?;
    let src = lib.abspath(&rom.path);
    if !src.is_file() {
        return Err(Error::Other(format!("{} is missing", rom.file_name())));
    }
    let out = src.with_extension("chd");
    if out.exists() {
        return Err(Error::Other(format!(
            "{} already exists",
            out.file_name().unwrap_or_default().to_string_lossy()
        )));
    }
    // Made under a temporary name, so a stopped or failed run never leaves
    // a half-written CHD that looks finished.
    let tmp = src.with_extension("partial.chd");
    let _ = std::fs::remove_file(&tmp);
    let name = rom.display_name().to_string();
    let made = write_chd(&src, kind, &tmp, &format!("Compressing {name}"), rep)
        .and_then(|crc| verify(&tmp, crc, &format!("Checking {name}"), rep));
    if let Err(e) = made {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, &out)?;
    let after = std::fs::metadata(&out)?.len();
    match lib.switch_to_file(rom, &out, "converted to CHD") {
        Ok(trashed_id) => Ok(Converted {
            before: rom.total_size,
            after,
            trashed_id,
        }),
        Err(e) => {
            let _ = std::fs::remove_file(&out);
            Err(e)
        }
    }
}

/// What converting several games did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConvertReport {
    pub converted: usize,
    pub before: u64,
    pub after: u64,
    pub failed: Vec<(String, String)>,
    pub cancelled: bool,
}

impl ConvertReport {
    pub fn saved(&self) -> u64 {
        self.before.saturating_sub(self.after)
    }

    pub fn summary(&self) -> String {
        let mut s = format!(
            "Converted {} to CHD, saving {}",
            crate::count(self.converted, "game", "games"),
            crate::human_size(self.saved())
        );
        if self.converted > 0 {
            s += ". The original files are in the Trash until you empty it";
        }
        if !self.failed.is_empty() {
            s += &format!(
                ". {} couldn't be converted ({}: {})",
                self.failed.len(),
                self.failed[0].0,
                self.failed[0].1
            );
        }
        if self.cancelled {
            s += " (stopped early)";
        }
        s
    }
}

/// Convert these games one after another.
pub fn convert_all(lib: &Library, roms: &[Rom], rep: &dyn Reporter) -> Result<ConvertReport> {
    let mut r = ConvertReport::default();
    for (i, rom) in roms.iter().enumerate() {
        if rep.cancelled() {
            r.cancelled = true;
            break;
        }
        rep.log(format!("({}/{}) {}", i + 1, roms.len(), rom.display_name()));
        match convert(lib, rom, rep) {
            Ok(c) => {
                r.converted += 1;
                r.before += c.before;
                r.after += c.after;
            }
            Err(e) if rep.cancelled() => {
                let _ = e;
                r.cancelled = true;
                break;
            }
            Err(e) => {
                rep.log(format!("{}: {e}", rom.display_name()));
                r.failed
                    .push((rom.display_name().to_string(), e.to_string()));
            }
        }
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_disc_images_of_disc_systems() {
        let rom = |system: &str, path: &str| Rom {
            system: system.into(),
            path: path.into(),
            ..Default::default()
        };
        assert_eq!(kind_for(&rom("psx", "roms/psx/A.cue")), Some(Kind::Cd));
        assert_eq!(
            kind_for(&rom("dreamcast", "roms/dreamcast/A.gdi")),
            Some(Kind::Cd)
        );
        assert_eq!(kind_for(&rom("ps2", "roms/ps2/A.iso")), Some(Kind::Dvd));
        assert_eq!(kind_for(&rom("psx", "roms/psx/A.chd")), None);
        assert_eq!(kind_for(&rom("psp", "roms/psp/A.iso")), None);
        assert_eq!(kind_for(&rom("gamecube", "roms/gamecube/A.iso")), None);
        assert_eq!(kind_for(&rom("psx", "roms/psx/A.iso")), None);
    }
}
