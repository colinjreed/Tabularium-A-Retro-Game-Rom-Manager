//! A disc's track layout from its `.cue` or `.gdi`, worked out the way
//! chdman does it, so the CHDs made here hold exactly what chdman's would.
//!
//! Ported from MAME's `src/lib/util/cdrom.cpp` (`parse_cue`, `parse_gdi`)
//! and the frame reader in `src/tools/chdman.cpp`. MAME's code is
//! Copyright Aaron Giles and R. Belmont under the BSD-3-Clause licence;
//! its notice is in `LICENSE-mame.txt` next to this file.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Bytes in a CHD CD frame: a raw 2352-byte sector plus 96 of subcode.
pub const FRAME_SIZE: usize = 2352 + 96;
/// Tracks are padded to a multiple of this many frames.
const TRACK_PADDING: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrackType {
    #[default]
    Mode1,
    Mode1Raw,
    Mode2,
    Mode2Form1,
    Mode2Form2,
    Mode2FormMix,
    Mode2Raw,
    Audio,
}

impl TrackType {
    /// The type and bytes per sector from a cue's track type.
    pub(crate) fn parse(s: &str) -> Option<(TrackType, u32)> {
        Some(match s {
            "MODE1" | "MODE1/2048" => (TrackType::Mode1, 2048),
            "MODE1_RAW" | "MODE1/2352" => (TrackType::Mode1Raw, 2352),
            "MODE2" | "MODE2/2336" => (TrackType::Mode2, 2336),
            "MODE2_FORM1" | "MODE2/2048" => (TrackType::Mode2Form1, 2048),
            "MODE2_FORM2" | "MODE2/2324" => (TrackType::Mode2Form2, 2324),
            "MODE2_FORM_MIX" => (TrackType::Mode2FormMix, 2336),
            "MODE2_RAW" | "MODE2/2352" | "CDI/2352" => (TrackType::Mode2Raw, 2352),
            "AUDIO" => (TrackType::Audio, 2352),
            _ => return None,
        })
    }

    /// The name chdman writes in the track metadata.
    pub fn name(self) -> &'static str {
        match self {
            TrackType::Mode1 => "MODE1",
            TrackType::Mode1Raw => "MODE1_RAW",
            TrackType::Mode2 => "MODE2",
            TrackType::Mode2Form1 => "MODE2_FORM1",
            TrackType::Mode2Form2 => "MODE2_FORM2",
            TrackType::Mode2FormMix => "MODE2_FORM_MIX",
            TrackType::Mode2Raw => "MODE2_RAW",
            TrackType::Audio => "AUDIO",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Track {
    pub kind: TrackType,
    pub datasize: u32,
    /// "RW" or "RW_RAW" subcode stored with each sector, or none.
    pub subtype: Option<&'static str>,
    pub subsize: u32,
    pub frames: u32,
    /// Zero frames at the end (gaps between a GD-ROM's areas).
    pub padframes: u32,
    /// Frames at the end that are read from the next track's file.
    pub splitframes: u32,
    /// Zero frames added to reach a multiple of 4.
    pub extraframes: u32,
    pub pregap: u32,
    /// The pregap's type, when it holds data from the file (INDEX 00).
    pub pgtype: Option<TrackType>,
    pub pgdatasize: u32,
    pub postgap: u32,
    /// GD-ROM: in the high-density area.
    high_density: bool,
    physframeofs: u32,
    pub file: PathBuf,
    pub offset: u64,
    pub swap: bool,
    idx0: i64,
    idx1: i64,
}

impl Track {
    fn bytes_per_frame(&self) -> u64 {
        (self.datasize + self.subsize) as u64
    }
}

#[derive(Debug, Clone, Default)]
pub struct Toc {
    pub tracks: Vec<Track>,
    /// A Dreamcast GD-ROM (from a .gdi or a Redump multi-area cue).
    pub gdrom: bool,
}

pub type TocResult<T> = std::result::Result<T, String>;

/// Split a line into tokens; quotes group words, like chdman's tokenizer.
/// The words of a .cue or .gdi line, with quoted names kept whole (as
/// MAME reads them). Shared by every sheet reader in the app so they agree.
pub(crate) fn tokens(line: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let (mut dq, mut sq, mut any) = (false, false, false);
    for c in line.chars() {
        if !sq && c == '"' {
            dq = !dq;
            any = true;
        } else if !dq && c == '\'' {
            sq = !sq;
            any = true;
        } else if !sq && !dq && c.is_whitespace() {
            if any || !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
                any = false;
            }
        } else {
            cur.push(c);
            any = true;
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The file a cue sheet's `FILE` line names. A name with spaces but no
/// quotes ("FILE My Game.bin BINARY") is taken whole, as most emulators do.
pub(crate) fn cue_file_name(line: &str) -> Option<String> {
    let tok = tokens(line);
    if !tok.first()?.eq_ignore_ascii_case("FILE") {
        return None;
    }
    let name = match tok.len() {
        0 | 1 => return None,
        2 | 3 => tok[1].clone(),
        n => tok[1..n - 1].join(" "),
    };
    (!name.is_empty()).then_some(name)
}

/// "mm:ss:ff" (or a plain frame count) to frames.
fn msf(s: &str) -> i64 {
    let parts: Vec<i64> = s
        .split(':')
        .map(|p| p.trim().parse().unwrap_or(0))
        .collect();
    match parts.as_slice() {
        [f] => *f,
        [m, s, f] => (m * 60 + s) * 75 + f,
        [m, s] => (m * 60 + s) * 75,
        _ => 0,
    }
}

fn file_size(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

/// Read a disc's layout from its .cue or .gdi.
pub fn parse(path: &Path) -> TocResult<Toc> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let text = std::fs::read(path).map_err(|e| format!("can't read {}: {e}", path.display()))?;
    let text = String::from_utf8_lossy(&text);
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut toc = match ext.as_str() {
        "gdi" => parse_gdi(&text, dir)?,
        "cue" => parse_cue(&text, dir)?,
        _ => return Err(format!(".{ext} files can't be made into a CHD")),
    };
    // Pad each track to a 4-frame boundary.
    for t in &mut toc.tracks {
        let padded = t.frames.div_ceil(TRACK_PADDING) * TRACK_PADDING;
        t.extraframes = padded - t.frames;
    }
    if toc.tracks.is_empty() {
        return Err("the sheet lists no tracks".into());
    }
    Ok(toc)
}

fn parse_cue(text: &str, dir: &Path) -> TocResult<Toc> {
    let gdrom = text
        .lines()
        .any(|l| l.trim_start().starts_with("REM SINGLE-DENSITY AREA"))
        && text
            .lines()
            .any(|l| l.trim_start().starts_with("REM HIGH-DENSITY AREA"));
    let mut toc = Toc {
        gdrom,
        ..Default::default()
    };
    let mut tracks: Vec<Track> = vec![];
    let mut lastfile = PathBuf::new();
    let mut next_swap = false;
    let mut high = false;
    for line in text.lines() {
        let tok = tokens(line);
        let Some(cmd) = tok.first() else { continue };
        match cmd.as_str() {
            "REM" => {
                let rest = line.trim_start()[3..].trim_start();
                if rest.starts_with("SESSION") {
                    let n: i64 = tok.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
                    if n >= 2 {
                        return Err("multi-session discs aren't supported yet".into());
                    }
                } else if gdrom && rest.starts_with("SINGLE-DENSITY AREA") {
                    high = false;
                } else if gdrom && rest.starts_with("HIGH-DENSITY AREA") {
                    high = true;
                }
            }
            "FILE" => {
                let name = tok.get(1).ok_or("a FILE line has no file name")?;
                lastfile = dir.join(name);
                match tok.get(2).map(String::as_str) {
                    Some("BINARY") => next_swap = false,
                    Some("MOTOROLA") => next_swap = true,
                    Some("WAVE") => {
                        return Err("discs with .wav tracks aren't supported yet".into())
                    }
                    other => {
                        return Err(format!("unknown file type {}", other.unwrap_or("(none)")))
                    }
                }
            }
            "TRACK" => {
                let kind_s = tok.get(2).ok_or("a TRACK line has no type")?;
                let (kind, datasize) = TrackType::parse(kind_s)
                    .ok_or_else(|| format!("unknown track type {kind_s}"))?;
                let mut t = Track {
                    kind,
                    datasize,
                    file: lastfile.clone(),
                    swap: next_swap,
                    high_density: gdrom && high,
                    idx0: -1,
                    idx1: -1,
                    ..Default::default()
                };
                match tok.get(3).map(String::as_str) {
                    Some("RW") => {
                        t.subtype = Some("RW");
                        t.subsize = 96;
                    }
                    Some("RW_RAW") => {
                        t.subtype = Some("RW_RAW");
                        t.subsize = 96;
                    }
                    _ => {}
                }
                tracks.push(t);
            }
            "INDEX" => {
                let t = tracks.last_mut().ok_or("INDEX before any TRACK")?;
                let idx: i64 = tok.get(1).and_then(|s| s.parse().ok()).unwrap_or(-1);
                let frames = msf(tok.get(2).map(String::as_str).unwrap_or("0"));
                match idx {
                    0 => t.idx0 = frames,
                    1 => {
                        t.idx1 = frames;
                        if t.pregap == 0 && t.idx0 != -1 {
                            t.pregap = (frames - t.idx0) as u32;
                            t.pgtype = Some(t.kind);
                            t.pgdatasize = t.datasize;
                        } else if t.idx0 == -1 {
                            t.idx0 = frames;
                        }
                    }
                    2..=99 => {}
                    _ => return Err(format!("invalid index {idx}")),
                }
            }
            "PREGAP" => {
                let t = tracks.last_mut().ok_or("PREGAP before any TRACK")?;
                t.pregap = msf(tok.get(1).map(String::as_str).unwrap_or("0")) as u32;
            }
            "POSTGAP" => {
                let t = tracks.last_mut().ok_or("POSTGAP before any TRACK")?;
                t.postgap = msf(tok.get(1).map(String::as_str).unwrap_or("0")) as u32;
            }
            _ => {}
        }
    }

    // Track lengths and where each starts in its file.
    let n = tracks.len();
    for i in 0..n {
        if tracks[i].idx1 == -1 {
            return Err(format!("track {} has no INDEX 01", i + 1));
        }
        if tracks[i].kind == TrackType::Audio {
            tracks[i].swap = true;
        }
        let same_as_prev = i > 0 && tracks[i].file == tracks[i - 1].file;
        let same_as_next = i + 1 < n && tracks[i].file == tracks[i + 1].file;
        if i + 1 >= n && i > 0 && same_as_prev {
            let len = file_size(&tracks[i].file);
            if len == 0 {
                return Err(format!("{} is missing", tracks[i].file.display()));
            }
            let prev = &tracks[i - 1];
            let offset = prev.offset + prev.frames as u64 * prev.bytes_per_frame();
            tracks[i].offset = offset;
            tracks[i].frames = (len.saturating_sub(offset) / tracks[i].bytes_per_frame()) as u32;
        } else if same_as_next {
            let frames = tracks[i + 1].idx0 - tracks[i].idx0;
            if frames <= 0 {
                return Err(format!("can't tell how long track {} is", i + 1));
            }
            tracks[i].frames = frames as u32;
            if i > 0 {
                let prev = &tracks[i - 1];
                tracks[i].offset = prev.offset + prev.frames as u64 * prev.bytes_per_frame();
            }
        } else {
            let len = file_size(&tracks[i].file);
            if len == 0 {
                return Err(format!("{} is missing", tracks[i].file.display()));
            }
            tracks[i].frames = (len / tracks[i].bytes_per_frame()) as u32;
            tracks[i].offset = 0;
        }
    }

    if gdrom {
        // Move Redump's pregaps onto the end of the track before, as in the
        // older TOSEC layout, then place the high-density area at 45000.
        for i in 1..n {
            let pg = tracks[i].pregap;
            let off = pg as u64 * tracks[i].bytes_per_frame();
            tracks[i - 1].frames += pg;
            tracks[i - 1].splitframes += pg;
            tracks[i].offset += off;
            tracks[i].frames -= pg;
            tracks[i].idx1 -= pg as i64;
            tracks[i].pregap = 0;
            tracks[i].pgtype = None;
            // chdman resets the type but not the data size.
        }
        for i in 1..n {
            if tracks[i].high_density && !tracks[i - 1].high_density {
                tracks[i].physframeofs = 45000;
                let dif = 45000i64 - (tracks[i - 1].frames + tracks[i - 1].physframeofs) as i64;
                tracks[i - 1].frames = (tracks[i - 1].frames as i64 + dif) as u32;
                tracks[i - 1].padframes = dif as u32;
            } else {
                tracks[i].physframeofs = tracks[i - 1].physframeofs + tracks[i - 1].frames;
            }
        }
    }
    toc.tracks = tracks;
    Ok(toc)
}

fn parse_gdi(text: &str, dir: &Path) -> TocResult<Toc> {
    let mut lines = text.lines();
    let count: usize = lines
        .next()
        .and_then(|l| tokens(l).first().and_then(|t| t.parse().ok()))
        .filter(|n| *n > 0 && *n <= 99)
        .ok_or("the .gdi has no track count")?;
    let mut tracks: Vec<Option<Track>> = vec![None; count];
    for line in lines {
        let tok = tokens(line);
        if tok.is_empty() || tok[0].is_empty() {
            continue;
        }
        if tok.len() != 6 {
            return Err(format!("a .gdi line should have 6 parts: {line}"));
        }
        let num: usize = tok[0]
            .parse()
            .map_err(|_| format!("bad track number {}", tok[0]))?;
        if num == 0 || num > count {
            return Err(format!("track {num} is out of range"));
        }
        let phys: u32 = tok[1].parse().unwrap_or(0);
        let ty: u32 = tok[2].parse().unwrap_or(99);
        let size: u32 = tok[3].parse().unwrap_or(0);
        let (kind, datasize, swap) = match (ty, size) {
            (4, 2352) => (TrackType::Mode1Raw, 2352, false),
            (4, 2048) => (TrackType::Mode1, 2048, false),
            (0, _) => (TrackType::Audio, 2352, true),
            _ => return Err(format!("unknown track type {ty} / size {size}")),
        };
        let file = dir.join(&tok[4]);
        // A missing track would otherwise read as 0 bytes and be written as
        // blank padding, making a CHD that checks out but can't be played.
        let len = file_size(&file);
        if len == 0 {
            return Err(format!("{} is missing", file.display()));
        }
        let frames = (len / size.max(1) as u64) as u32;
        tracks[num - 1] = Some(Track {
            kind,
            datasize,
            frames,
            physframeofs: phys,
            file,
            swap,
            idx0: -1,
            idx1: -1,
            ..Default::default()
        });
    }
    let mut out: Vec<Track> = vec![];
    for (i, t) in tracks.into_iter().enumerate() {
        let t = t.ok_or_else(|| format!("the .gdi is missing track {}", i + 1))?;
        if let Some(prev) = out.last_mut() {
            let dif = t.physframeofs as i64 - (prev.frames + prev.physframeofs) as i64;
            prev.frames = (prev.frames as i64 + dif) as u32;
            prev.padframes = dif as u32;
        }
        out.push(t);
    }
    // Strictly chdman applies the padding as each line is read, which is
    // the same unless lines are out of order.
    Ok(Toc {
        tracks: out,
        gdrom: true,
    })
}

impl Toc {
    /// Frames in the CHD, padding included.
    pub fn total_frames(&self) -> u64 {
        self.tracks
            .iter()
            .map(|t| (t.frames + t.extraframes) as u64)
            .sum()
    }

    /// The track metadata entries, as chdman writes them.
    pub fn metadata(&self) -> Vec<String> {
        self.tracks
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let sub = t.subtype.unwrap_or("NONE");
                let pg = t.pgtype.map(TrackType::name).unwrap_or("MODE1");
                if self.gdrom {
                    format!(
                        "TRACK:{} TYPE:{} SUBTYPE:{sub} FRAMES:{} PAD:{} PREGAP:{} PGTYPE:{pg} PGSUB:NONE POSTGAP:{}",
                        i + 1,
                        t.kind.name(),
                        t.frames,
                        t.padframes,
                        t.pregap,
                        t.postgap
                    )
                } else {
                    let pg = if t.pgdatasize > 0 {
                        format!("V{pg}")
                    } else {
                        pg.to_string()
                    };
                    format!(
                        "TRACK:{} TYPE:{} SUBTYPE:{sub} FRAMES:{} PREGAP:{} PGTYPE:{pg} PGSUB:NONE POSTGAP:{}",
                        i + 1,
                        t.kind.name(),
                        t.frames,
                        t.pregap,
                        t.postgap
                    )
                }
            })
            .collect()
    }

    /// Every file the disc reads from.
    pub fn files(&self) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = vec![];
        for t in &self.tracks {
            if !v.contains(&t.file) {
                v.push(t.file.clone());
            }
        }
        v
    }

    /// A reader of the disc's frames in CHD order.
    pub fn frames(&self) -> Frames<'_> {
        Frames {
            toc: self,
            track: 0,
            frame: 0,
            open: None,
        }
    }
}

/// Reads frames one at a time, as chdman's CD compressor does.
pub struct Frames<'a> {
    toc: &'a Toc,
    track: usize,
    frame: u32,
    open: Option<(PathBuf, File)>,
}

impl Frames<'_> {
    fn file(&mut self, path: &Path) -> std::io::Result<&mut File> {
        if self.open.as_ref().is_none_or(|(p, _)| p != path) {
            self.open = Some((path.to_path_buf(), File::open(path)?));
        }
        Ok(&mut self.open.as_mut().unwrap().1)
    }

    /// Fill `dest` (FRAME_SIZE bytes) with the next frame; false at the end.
    pub fn next_into(&mut self, dest: &mut [u8]) -> std::io::Result<bool> {
        dest.fill(0);
        let tracks = &self.toc.tracks;
        while self.track < tracks.len() {
            let t = &tracks[self.track];
            if self.frame >= t.frames + t.extraframes {
                self.track += 1;
                self.frame = 0;
                continue;
            }
            let f = self.frame;
            self.frame += 1;
            if f >= t.frames {
                return Ok(true); // padding to 4 frames
            }
            let bpf = t.bytes_per_frame();
            let start = t.offset;
            let end = start + bpf * t.frames as u64;
            let split_orig = end - t.splitframes as u64 * bpf;
            let pad_start = split_orig - t.padframes as u64 * bpf;
            let split = if t.splitframes == 0 {
                u64::MAX
            } else {
                split_orig
            };
            let src = start + f as u64 * bpf;
            if src >= pad_start && src < split {
                return Ok(true); // zero padding
            }
            let (path, pos) = if src >= split {
                (tracks[self.track + 1].file.clone(), src - split)
            } else {
                (t.file.clone(), src)
            };
            let swap = t.swap;
            let n = bpf as usize;
            let file = self.file(&path)?;
            file.seek(SeekFrom::Start(pos))?;
            file.read_exact(&mut dest[..n]).map_err(|e| {
                std::io::Error::new(
                    e.kind(),
                    format!("{} is shorter than its sheet says", path.display()),
                )
            })?;
            if swap {
                for pair in dest[..2352].chunks_exact_mut(2) {
                    pair.swap(0, 1);
                }
            }
            return Ok(true);
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_and_times() {
        assert_eq!(
            tokens(r#"FILE "Game (Track 1).bin" BINARY"#),
            vec!["FILE", "Game (Track 1).bin", "BINARY"]
        );
        assert_eq!(
            cue_file_name(r#"  FILE "Game (Track 1).bin" BINARY"#).as_deref(),
            Some("Game (Track 1).bin")
        );
        assert_eq!(
            cue_file_name("FILE My Game.bin BINARY").as_deref(),
            Some("My Game.bin")
        );
        assert_eq!(cue_file_name("TRACK 01 MODE1/2352"), None);
        assert_eq!(msf("00:02:00"), 150);
        assert_eq!(msf("01:00:10"), 4510);
    }
}
