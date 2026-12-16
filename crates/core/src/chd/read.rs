//! Reading a disc's data back out of a CHD, as if it were a plain image:
//! the first track's sectors one after another (without the subcode CHDs
//! keep with each CD sector), or a DVD's bytes as they are.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use super::toc::{TrackType, FRAME_SIZE};

/// What's at the start of a CHD's disc.
pub struct FirstTrack {
    /// The track's sectors, `sector_size` bytes each.
    pub data: Stream,
    /// Bytes per sector: 2352 for raw sectors, 2048 for cooked ones, ...
    pub sector_size: u32,
    /// Sectors of pregap stored before the track's own first sector.
    pub pregap: u32,
}

/// A CHD's disc data as a seekable stream.
pub struct Stream {
    chd: chd::Chd<BufReader<File>>,
    hunk: Vec<u8>,
    cmp: Vec<u8>,
    cached: Option<u32>,
    hunk_size: u64,
    /// For a CD: bytes of each 2448-byte frame that are sector data.
    sector: Option<u64>,
    len: u64,
    pos: u64,
}

fn other(e: impl std::fmt::Display) -> io::Error {
    io::Error::other(e.to_string())
}

/// Open a CHD and find its first track. GD-ROMs aren't read.
pub fn first_track(path: &Path) -> io::Result<FirstTrack> {
    let mut chd = chd::Chd::open(BufReader::new(File::open(path)?), None).map_err(other)?;
    let meta: Vec<chd::metadata::Metadata> = chd.metadata_refs().try_into().map_err(other)?;
    let tag = |t: &[u8; 4]| u32::from_be_bytes(*t);
    // Track metadata is text: "TRACK:1 TYPE:MODE2_RAW ... PREGAP:150 PGTYPE:VMODE2_RAW ...".
    let track1 = meta.iter().find_map(|m| {
        if m.metatag == tag(b"CHGD") {
            return Some(Err(other("GD-ROM discs can't be read")));
        }
        if m.metatag != tag(b"CHT2") && m.metatag != tag(b"CHTR") {
            return None;
        }
        let text = String::from_utf8_lossy(&m.value);
        let text = text.trim_end_matches('\0');
        let field = |k: &str| {
            text.split_whitespace()
                .find_map(|f| f.strip_prefix(k)?.strip_prefix(':'))
                .unwrap_or("")
                .to_string()
        };
        (field("TRACK") == "1").then(|| Ok((field("TYPE"), field("PREGAP"), field("PGTYPE"))))
    });
    let hunk_size = chd.header().hunk_size() as u64;
    let logical = chd.header().logical_bytes();
    let mut s = Stream {
        hunk: chd.get_hunksized_buffer(),
        chd,
        cmp: vec![],
        cached: None,
        hunk_size,
        sector: None,
        len: logical,
        pos: 0,
    };
    match track1 {
        // A DVD: 2048-byte sectors, nothing else.
        None => Ok(FirstTrack {
            data: s,
            sector_size: 2048,
            pregap: 0,
        }),
        Some(Err(e)) => Err(e),
        Some(Ok((kind, pregap, pgtype))) => {
            let (_, size) = TrackType::parse(&kind)
                .ok_or_else(|| other(format!("unknown track type {kind}")))?;
            s.sector = Some(size as u64);
            s.len = logical / FRAME_SIZE as u64 * size as u64;
            // The pregap is only in the CHD when its type is marked "V".
            let pregap = if pgtype.starts_with('V') {
                pregap.parse().unwrap_or(0)
            } else {
                0
            };
            Ok(FirstTrack {
                data: s,
                sector_size: size,
                pregap,
            })
        }
    }
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.len || buf.is_empty() {
            return Ok(0);
        }
        let (at, room) = match self.sector {
            Some(size) => {
                let off = self.pos % size;
                (self.pos / size * FRAME_SIZE as u64 + off, size - off)
            }
            None => (self.pos, self.len - self.pos),
        };
        let hunk = (at / self.hunk_size) as u32;
        let off = (at % self.hunk_size) as usize;
        if self.cached != Some(hunk) {
            self.cached = None;
            self.chd
                .hunk(hunk)
                .and_then(|mut h| h.read_hunk_in(&mut self.cmp, &mut self.hunk))
                .map_err(other)?;
            self.cached = Some(hunk);
        }
        let n = (buf.len() as u64)
            .min(room)
            .min(self.len - self.pos)
            .min((self.hunk.len() - off) as u64) as usize;
        buf[..n].copy_from_slice(&self.hunk[off..off + n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for Stream {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let p = match to {
            SeekFrom::Start(p) => p as i128,
            SeekFrom::End(d) => self.len as i128 + d as i128,
            SeekFrom::Current(d) => self.pos as i128 + d as i128,
        };
        if p < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "seek before start",
            ));
        }
        self.pos = p as u64;
        Ok(self.pos)
    }
}
