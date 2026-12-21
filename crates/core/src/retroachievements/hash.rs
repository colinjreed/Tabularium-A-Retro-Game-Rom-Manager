//! RetroAchievements' game fingerprints ("hashes").
//!
//! RetroAchievements recognises a game by an MD5 worked out its own way for
//! each system: most cartridges are hashed whole, some without their header,
//! N64 in one byte order, DS from parts of the ROM, arcade sets by name, and
//! discs from their boot files. This is a port of the rules in rcheevos
//! (`src/hash/`), the library RetroArch itself uses, so the fingerprints
//! here match the ones a handheld works out. rcheevos is
//! Copyright (c) 2018 RetroAchievements.org under the MIT licence; its
//! notice is in `LICENSE-rcheevos.txt` next to this file and ships in the
//! downloads' `licenses` folder.
//!
//! Systems whose rules aren't ported yet (Dreamcast, PC Engine CD on .cue,
//! 3DO, GameCube, …) return [`Unsupported`](HashError::Unsupported).

use md5::{Digest, Md5};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// rcheevos never hashes more than this much of a file.
const MAX: u64 = 64 * 1024 * 1024;

/// How a system's games are fingerprinted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alg {
    /// MD5 of the file (its first 64 MB).
    Full,
    Nes,
    Snes,
    Lynx,
    Atari7800,
    Pce,
    Scv,
    Arduboy,
    N64,
    Ds,
    /// The set's file name, without extension.
    Arcade,
    Psx,
    Ps2,
    Psp,
    /// Sega CD and Saturn: the disc's first 512 bytes.
    SegaCd,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HashError {
    /// Not something these rules cover (yet).
    Unsupported(String),
    /// The file couldn't be read, or isn't what it should be.
    Bad(String),
}

impl std::fmt::Display for HashError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HashError::Unsupported(s) | HashError::Bad(s) => f.write_str(s),
        }
    }
}

impl From<io::Error> for HashError {
    fn from(e: io::Error) -> Self {
        HashError::Bad(e.to_string())
    }
}

type HResult<T> = Result<T, HashError>;

fn bad<T>(s: impl Into<String>) -> HResult<T> {
    Err(HashError::Bad(s.into()))
}

fn hex(d: Md5) -> String {
    d.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn md5_of(data: &[u8]) -> String {
    let n = data.len().min(MAX as usize);
    let mut m = Md5::new();
    m.update(&data[..n]);
    hex(m)
}

fn ext_of(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// The fingerprint rule for a system, or None when it isn't ported.
pub fn algorithm(system: &str) -> Option<Alg> {
    Some(match system {
        "nes" | "fds" => Alg::Nes,
        "snes" | "satellaview" | "sufami" => Alg::Snes,
        "atarilynx" => Alg::Lynx,
        "atari7800" => Alg::Atari7800,
        "pcengine" | "supergrafx" => Alg::Pce,
        "scv" => Alg::Scv,
        "arduboy" => Alg::Arduboy,
        "n64" => Alg::N64,
        "nds" => Alg::Ds,
        "arcade" | "mame" | "cps1" | "cps2" | "cps3" | "neogeo" => Alg::Arcade,
        "psx" => Alg::Psx,
        "ps2" => Alg::Ps2,
        "psp" => Alg::Psp,
        "segacd" | "saturn" => Alg::SegaCd,
        // Disc systems whose rules aren't ported yet, and DOS (zips).
        "dreamcast" | "3do" | "gamecube" | "wii" | "pcfx" | "atarijaguarcd" | "neogeocd"
        | "n3ds" | "ps3" | "dos" | "fmtowns" | "cdimono1" | "pcenginecd" => return None,
        _ => Alg::Full,
    })
}

/// The fingerprint of a game file (or a .cue / .m3u pointing at one).
pub fn hash_file(system: &str, path: &Path) -> HResult<String> {
    let alg = algorithm(system).ok_or_else(|| {
        HashError::Unsupported(
            "RetroAchievements checks aren't available for this system yet".into(),
        )
    })?;
    if path.is_dir() {
        return Err(HashError::Unsupported(
            "folder games can't be checked".into(),
        ));
    }
    let ext = ext_of(path);
    if alg == Alg::Arcade {
        return Ok(arcade(path));
    }
    if ext == "m3u" {
        let first = first_m3u_entry(path)?;
        // A playlist inside a playlist (or one listing itself) would go
        // round for ever.
        if ext_of(&first) == "m3u" {
            return bad("a playlist that points to another playlist can't be checked");
        }
        return hash_file(system, &first);
    }
    if ext == "chd" && !matches!(alg, Alg::Psx | Alg::Ps2 | Alg::Psp | Alg::SegaCd) {
        return Err(HashError::Unsupported(".chd files can't be checked".into()));
    }
    match alg {
        Alg::Psx => return psx(path),
        Alg::Ps2 => return ps2(path),
        Alg::Psp if ext == "pbp" => return whole(path),
        Alg::Psp => return psp(path),
        Alg::SegaCd => return sega_cd(path),
        _ => {}
    }
    if ext == "7z" {
        return Err(HashError::Unsupported(".7z files can't be checked".into()));
    }
    if ext == "zip" {
        let mut z = open_zip(path)?;
        let i = zip_pick(system, &mut z)?;
        let mut f = z.by_index(i).map_err(|e| HashError::Bad(e.to_string()))?;
        if alg == Alg::Full {
            // Hashed as it's unzipped, without holding the game in memory.
            return md5_reader(&mut f);
        }
        // The other rules need the whole game at hand. Only a couple are
        // unzipped at once, so checking a DS library on every core at once
        // doesn't fill the computer's memory.
        let _slot = ZipSlot::take();
        let name = f.name().map(|n| n.into_owned()).unwrap_or_default();
        let mut data = Vec::new();
        // DS games can be big; anything past 1 GB isn't a cartridge game.
        (&mut f).take(1 << 30).read_to_end(&mut data)?;
        return from_buffer(alg, &name, &data);
    }
    match alg {
        Alg::Full => whole(path),
        Alg::N64 => n64(&mut File::open(path)?),
        Alg::Ds => ds(&mut File::open(path)?),
        _ => {
            let mut data = Vec::new();
            File::open(path)?.take(MAX).read_to_end(&mut data)?;
            from_buffer(alg, &path.to_string_lossy(), &data)
        }
    }
}

/// Fingerprint of a game already in memory (unzipped from an archive).
fn from_buffer(alg: Alg, name: &str, data: &[u8]) -> HResult<String> {
    let skip = |n: usize| Ok(md5_of(&data[n..]));
    match alg {
        Alg::Nes
            if data.len() > 16
                && (data.starts_with(b"NES\x1a") || data.starts_with(b"FDS\x1a")) =>
        {
            skip(16)
        }
        Alg::Snes if data.len() % 0x2000 == 512 => skip(512),
        Alg::Lynx if data.len() > 64 && data.starts_with(b"LYNX\0") => skip(64),
        Alg::Atari7800 if data.len() > 128 && &data[1..10] == b"ATARI7800" => skip(128),
        Alg::Pce if data.len() & 512 != 0 => skip(512),
        Alg::Scv if data.len() > 32 && data.starts_with(b"EmuSCV") => skip(32),
        Alg::Arduboy => Ok(text(data)),
        Alg::N64 => n64(&mut io::Cursor::new(data)),
        Alg::Ds => ds(&mut io::Cursor::new(data)),
        Alg::Arcade => Ok(arcade(Path::new(name))),
        Alg::Psx | Alg::Ps2 | Alg::Psp | Alg::SegaCd => Err(HashError::Unsupported(
            "zipped discs can't be checked".into(),
        )),
        _ => Ok(md5_of(data)),
    }
}

fn open_zip(path: &Path) -> HResult<zip::ZipArchive<File>> {
    zip::ZipArchive::new(File::open(path)?)
        .map_err(|e| HashError::Bad(format!("not a readable zip: {e}")))
}

/// The ROM inside a zip: the only file, or the first one the system takes.
fn zip_pick(system: &str, z: &mut zip::ZipArchive<File>) -> HResult<usize> {
    let sys = crate::systems::get(system);
    let mut pick = None;
    let mut files = 0;
    for i in 0..z.len() {
        let Ok(f) = z.by_index_raw(i) else { continue };
        if f.is_dir() {
            continue;
        }
        files += 1;
        let name = f.name().map(|n| n.into_owned()).unwrap_or_default();
        let e = Path::new(&name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");
        if pick.is_none() && sys.is_some_and(|s| s.accepts(e)) {
            pick = Some(i);
        }
    }
    match pick {
        Some(i) => Ok(i),
        None if files == 1 => Ok((0..z.len())
            .find(|&i| z.by_index_raw(i).is_ok_and(|f| !f.is_dir()))
            .unwrap_or(0)),
        None => bad("no game file in the zip"),
    }
}

/// How many zipped games may be unzipped into memory at once.
const ZIP_SLOTS: usize = 2;

/// One of the [`ZIP_SLOTS`], held while a zipped game is in memory.
struct ZipSlot;

static ZIPS_OPEN: std::sync::Mutex<usize> = std::sync::Mutex::new(0);
static ZIP_FREED: std::sync::Condvar = std::sync::Condvar::new();

impl ZipSlot {
    fn take() -> ZipSlot {
        let mut n = ZIPS_OPEN.lock().unwrap_or_else(|e| e.into_inner());
        while *n >= ZIP_SLOTS {
            n = ZIP_FREED.wait(n).unwrap_or_else(|e| e.into_inner());
        }
        *n += 1;
        ZipSlot
    }
}

impl Drop for ZipSlot {
    fn drop(&mut self) {
        *ZIPS_OPEN.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
        ZIP_FREED.notify_one();
    }
}

fn md5_reader(r: &mut impl Read) -> HResult<String> {
    let mut m = Md5::new();
    let mut f = r.take(MAX);
    let mut buf = vec![0u8; 1 << 16];
    loop {
        match f.read(&mut buf)? {
            0 => break,
            n => m.update(&buf[..n]),
        }
    }
    Ok(hex(m))
}

fn whole(path: &Path) -> HResult<String> {
    md5_reader(&mut File::open(path)?)
}

/// Arduboy .hex: lines hashed with "\n" endings whatever the file used.
fn text(data: &[u8]) -> String {
    let mut m = Md5::new();
    let mut i = 0;
    loop {
        let start = i;
        while i < data.len() && data[i] != b'\r' && data[i] != b'\n' {
            i += 1;
        }
        m.update(&data[start..i]);
        m.update(b"\n");
        if i < data.len() && data[i] == b'\r' {
            i += 1;
        }
        if i < data.len() && data[i] == b'\n' {
            i += 1;
        }
        if i >= data.len() {
            break;
        }
    }
    hex(m)
}

/// Arcade sets are recognised by name ("sf2" for sf2.zip).
fn arcade(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = match name.rsplit_once('.') {
        Some((s, _)) => s.to_string(),
        None => name,
    };
    let mut m = Md5::new();
    m.update(stem.as_bytes());
    hex(m)
}

/// N64 in big-endian (.z64) order, whatever order the file is in.
fn n64<R: Read + Seek>(r: &mut R) -> HResult<String> {
    let mut first = [0u8; 1];
    r.seek(SeekFrom::Start(0))?;
    r.read_exact(&mut first)?;
    let swap: fn(&mut [u8]) = match first[0] {
        0x80 | 0xE8 | 0x22 => |_| {},
        0x37 => |b| b.chunks_exact_mut(2).for_each(|c| c.swap(0, 1)),
        0x40 => |b| b.chunks_exact_mut(4).for_each(|c| c.reverse()),
        _ => return bad("not a Nintendo 64 ROM"),
    };
    let size = r.seek(SeekFrom::End(0))?.min(MAX);
    r.seek(SeekFrom::Start(0))?;
    let mut m = Md5::new();
    let mut buf = vec![0u8; 65536];
    let mut left = size as usize;
    while left > 0 {
        let n = left.min(buf.len());
        r.read_exact(&mut buf[..n])?;
        swap(&mut buf[..n]);
        m.update(&buf[..n]);
        left -= n;
    }
    Ok(hex(m))
}

/// Read up to `buf.len()` bytes at `at`; short reads at the end are fine.
fn read_at<R: Read + Seek>(r: &mut R, at: u64, buf: &mut [u8]) -> io::Result<usize> {
    r.seek(SeekFrom::Start(at))?;
    let mut done = 0;
    while done < buf.len() {
        match r.read(&mut buf[done..])? {
            0 => break,
            n => done += n,
        }
    }
    Ok(done)
}

/// DS: the header, both CPUs' code and the icon block.
fn ds<R: Read + Seek>(r: &mut R) -> HResult<String> {
    let mut h = [0u8; 512];
    if read_at(r, 0, &mut h)? != 512 {
        return bad("not a DS ROM");
    }
    let mut offset = 0u64;
    if h[0..4] == [0x2E, 0, 0, 0xEA] && h[0xB0..0xB4] == [0x44, 0x46, 0x96, 0] {
        // SuperCard header: the real one follows.
        offset = 512;
        read_at(r, offset, &mut h)?;
    }
    let u32_at = |i: usize| u32::from_le_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]) as u64;
    let (arm9_addr, arm9_size) = (u32_at(0x20), u32_at(0x2C));
    let (arm7_addr, arm7_size) = (u32_at(0x30), u32_at(0x3C));
    let icon_addr = u32_at(0x68);
    if arm9_size + arm7_size > 16 * 1024 * 1024 {
        return bad("not a DS ROM");
    }
    let mut m = Md5::new();
    m.update(&h[..0x160]);
    for (addr, size) in [(arm9_addr, arm9_size), (arm7_addr, arm7_size)] {
        let mut buf = vec![0u8; size as usize];
        read_at(r, addr + offset, &mut buf)?;
        m.update(&buf);
    }
    let mut icon = vec![0u8; 0xA00];
    read_at(r, icon_addr + offset, &mut icon)?;
    m.update(&icon);
    Ok(hex(m))
}

fn first_m3u_entry(path: &Path) -> HResult<PathBuf> {
    let text = std::fs::read_to_string(path)?;
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'))
        .ok_or_else(|| HashError::Bad("empty playlist".into()))?;
    Ok(path.parent().unwrap_or(Path::new("")).join(line))
}

// ------------------------------------------------------------------ discs

trait ReadSeek: Read + Seek {}
impl<T: Read + Seek> ReadSeek for T {}

/// The first track of a disc image, read 2048 bytes of data per sector.
struct Track {
    file: Box<dyn ReadSeek>,
    sector_size: u64,
    header: u64,
    /// Where the track starts in its file.
    offset: u64,
    first_sector: i64,
    pregap: i64,
}

const SYNC: [u8; 12] = [
    0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0,
];

fn msf_sector(h: &[u8]) -> i64 {
    let bcd = |b: u8| ((b >> 4) * 10 + (b & 0x0F)) as i64;
    (bcd(h[12]) * 60 + bcd(h[13])) * 75 + bcd(h[14]) - 150
}

impl Track {
    fn open(path: &Path) -> HResult<Track> {
        if ext_of(path) == "cue" {
            return Track::open_cue(path);
        }
        if ext_of(path) == "chd" {
            let t = crate::chd::read::first_track(path)
                .map_err(|e| HashError::Bad(format!("couldn't read the CHD: {e}")))?;
            let mut track = Track::new(Box::new(t.data), 0, 0, t.pregap as i64);
            if !track.detect() {
                (track.sector_size, track.header) = match t.sector_size {
                    2048 => (2048, 0),
                    2336 => (2336, 8),
                    2352 => (2352, 24),
                    n => return bad(format!("can't read {n}-byte sectors")),
                };
            }
            return Ok(track);
        }
        if matches!(ext_of(path).as_str(), "cso" | "zso" | "pbp" | "gdi" | "cdi") {
            return Err(HashError::Unsupported(format!(
                ".{} discs can't be checked yet",
                ext_of(path)
            )));
        }
        let mut t = Track::new(Box::new(File::open(path)?), 0, 0, 0);
        if !t.detect() {
            let size = t.file.seek(SeekFrom::End(0))?;
            (t.sector_size, t.header) = if size % 2352 == 0 {
                (2352, 24)
            } else if size % 2048 == 0 {
                (2048, 0)
            } else if size % 2336 == 0 {
                (2336, 8)
            } else {
                return bad("couldn't work out the disc's sector size");
            };
        }
        Ok(t)
    }

    fn new(file: Box<dyn ReadSeek>, offset: u64, first_sector: i64, pregap: i64) -> Track {
        Track {
            file,
            sector_size: 0,
            header: 0,
            offset,
            first_sector,
            pregap,
        }
    }

    /// Find the sector layout from the sync pattern or "CD001" at sector 16.
    fn detect(&mut self) -> bool {
        let toc = 16 + self.pregap;
        let mut h = [0u8; 32];
        for size in [2352u64, 2336] {
            let at = toc as u64 * size + self.offset;
            if read_at(&mut self.file, at, &mut h).ok() == Some(32) && h[..12] == SYNC {
                self.sector_size = size;
                self.header = if &h[25..30] == b"CD001" { 24 } else { 16 };
                self.first_sector = msf_sector(&h) - toc;
                return true;
            }
        }
        let at = toc as u64 * 2048 + self.offset;
        if read_at(&mut self.file, at, &mut h).ok() == Some(32) && &h[1..6] == b"CD001" {
            self.sector_size = 2048;
            self.header = 0;
            return true;
        }
        false
    }

    /// Track 1 of a cue sheet.
    fn open_cue(path: &Path) -> HResult<Track> {
        let cue = std::fs::read_to_string(path)?;
        let mut file: Option<String> = None;
        let mut mode = String::new();
        let mut in_track1 = false;
        let mut index0: Option<i64> = None;
        for line in cue.lines() {
            let l = line.trim();
            let upper = l.to_ascii_uppercase();
            if upper.starts_with("FILE ") {
                if in_track1 {
                    break;
                }
                file = Some(crate::chd::toc::cue_file_name(l).unwrap_or_default());
            } else if upper.starts_with("TRACK ") {
                if in_track1 {
                    break;
                }
                let mut parts = l[6..].split_whitespace();
                in_track1 = parts.next().and_then(|n| n.parse::<u32>().ok()) == Some(1);
                mode = parts.next().unwrap_or("").to_ascii_uppercase();
            } else if in_track1 && upper.starts_with("INDEX ") {
                let mut parts = l[6..].split_whitespace();
                let idx: u32 = parts.next().and_then(|n| n.parse().ok()).unwrap_or(1);
                let msf: Vec<i64> = parts
                    .next()
                    .unwrap_or("0:0:0")
                    .split(':')
                    .map(|p| p.parse().unwrap_or(0))
                    .collect();
                let at = if msf.len() == 3 {
                    (msf[0] * 60 + msf[1]) * 75 + msf[2]
                } else {
                    0
                };
                let first = *index0.get_or_insert(at);
                if idx == 1 {
                    let bin = path
                        .parent()
                        .unwrap_or(Path::new(""))
                        .join(file.as_deref().unwrap_or(""));
                    if matches!(ext_of(&bin).as_str(), "cue" | "m3u") {
                        return bad("a cue sheet that points to another sheet can't be checked");
                    }
                    let f = File::open(&bin)
                        .map_err(|e| HashError::Bad(format!("{}: {e}", bin.display())))?;
                    let size = mode_size(&mode);
                    let mut t = Track::new(Box::new(f), 0, first, at - first);
                    if !t.detect() {
                        if size.0 == 0 {
                            return bad("couldn't work out the disc's sector size");
                        }
                        (t.sector_size, t.header) = size;
                    }
                    return Ok(t);
                }
            }
        }
        bad("no first track in the cue sheet")
    }

    fn first_track_sector(&self) -> i64 {
        self.first_sector + self.pregap
    }

    /// Up to `buf.len()` bytes of a sector's data (and the ones after it).
    fn read(&mut self, sector: i64, buf: &mut [u8]) -> usize {
        if sector < self.first_sector {
            return 0;
        }
        let mut at =
            (sector - self.first_sector) as u64 * self.sector_size + self.header + self.offset;
        let mut done = 0;
        let mut want = buf.len();
        while want > 2048 {
            let n = read_at(&mut self.file, at, &mut buf[done..done + 2048]).unwrap_or(0);
            done += n;
            if n < 2048 {
                return done;
            }
            at += self.sector_size;
            want -= 2048;
        }
        done + read_at(&mut self.file, at, &mut buf[done..done + want]).unwrap_or(0)
    }

    /// The sector and size of a file on the disc ("PSP_GAME\\PARAM.SFO").
    fn find_file(&mut self, path: &str) -> Option<(i64, u32)> {
        let mut pvd = [0u8; 256];
        let first = self.first_track_sector();
        if self.read(first + 16, &mut pvd) < 256 || &pvd[..6] != b"\x01CD001" {
            return None;
        }
        let block = u16::from_le_bytes([pvd[128], pvd[129]]) as u32;
        let le24 =
            |b: &[u8], i: usize| (b[i] as u32) | (b[i + 1] as u32) << 8 | (b[i + 2] as u32) << 16;
        let le32 = |b: &[u8], i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let mut sector = le24(&pvd, 156 + 2) as i64;
        let mut remaining = le32(&pvd, 156 + 10);

        let path = path.strip_prefix('\\').unwrap_or(path);
        let parts: Vec<&str> = path.split('\\').collect();
        let (dirs, name) = parts.split_at(parts.len() - 1);
        let name = name[0].as_bytes();

        // Walk one directory's records, calling `found` for each.
        let mut buf = [0u8; 2048];
        let mut walk = |t: &mut Track,
                        sector: &mut i64,
                        remaining: &mut u32,
                        is_match: &dyn Fn(&[u8], usize) -> bool|
         -> Option<(i64, u32)> {
            if t.read(*sector, &mut buf) == 0 {
                return None;
            }
            let mut p = 0usize;
            loop {
                if p >= 2048 - 34 || buf[p] == 0 {
                    if *remaining > block {
                        *remaining -= block;
                        *sector += 1;
                        if t.read(*sector, &mut buf) > 0 {
                            p = 0;
                            continue;
                        }
                    }
                    return None;
                }
                let rec = p;
                let name_len = buf[rec + 32] as usize;
                p += buf[rec] as usize;
                if p > 2048 {
                    continue;
                }
                if is_match(&buf[rec + 33..], name_len) {
                    return Some((le24(&buf, rec + 2) as i64, le32(&buf, rec + 10)));
                }
            }
        };
        for dir in dirs {
            let d = dir.as_bytes();
            let (s, _) = walk(self, &mut sector, &mut remaining, &|n, len| {
                len == d.len() && n[..len.min(n.len())].eq_ignore_ascii_case(d)
            })?;
            sector = s;
        }
        walk(self, &mut sector, &mut remaining, &|n, len| {
            let l = name.len();
            (len == l || n.get(l) == Some(&b';'))
                && n.len() >= l
                && n[..l].eq_ignore_ascii_case(name)
        })
    }

    /// Add a file's contents (from `sector`, `size` bytes) to the hash.
    fn hash_file(&mut self, m: &mut Md5, mut sector: i64, size: u32) -> HResult<()> {
        let mut buf = [0u8; 2048];
        let mut n = self.read(sector, &mut buf);
        if n < 2048 {
            return bad("couldn't read the disc");
        }
        let mut size = (size as u64).min(MAX) as usize;
        if size < n {
            n = size;
        }
        loop {
            m.update(&buf[..n]);
            if size <= n {
                break;
            }
            size -= n;
            sector += 1;
            let want = size.min(2048);
            n = self.read(sector, &mut buf[..want]);
            if n == 0 {
                break;
            }
        }
        Ok(())
    }

    /// The boot file named in SYSTEM.CNF ("BOOT = cdrom:\\SLUS_005.94;1").
    fn boot_file(&mut self, key: &str, prefix: &str) -> Option<(String, i64, u32)> {
        let (sector, _) = self.find_file("SYSTEM.CNF")?;
        let mut buf = [0u8; 2047];
        let n = self.read(sector, &mut buf);
        let text = &buf[..n];
        let text = &text[..text.iter().position(|&b| b == 0).unwrap_or(text.len())];
        for line in text.split(|&b| b == b'\n') {
            // rcheevos matches the key anywhere at the start of a line.
            let Some(rest) = line.strip_prefix(key.as_bytes()) else {
                continue;
            };
            let rest = trim_start(rest);
            let Some(rest) = rest.strip_prefix(b"=") else {
                continue;
            };
            let mut rest = trim_start(rest);
            if let Some(r) = rest.strip_prefix(prefix.as_bytes()) {
                rest = r;
            }
            while let Some(r) = rest.strip_prefix(b"\\") {
                rest = r;
            }
            let end = rest
                .iter()
                .position(|&b| b.is_ascii_whitespace() || b == b';')
                .unwrap_or(rest.len());
            let name = String::from_utf8_lossy(&rest[..end.min(63)]).into_owned();
            let (sector, size) = self.find_file(&name)?;
            return Some((name, sector, size));
        }
        None
    }
}

fn trim_start(b: &[u8]) -> &[u8] {
    let n = b.iter().take_while(|c| c.is_ascii_whitespace()).count();
    &b[n..]
}

fn mode_size(mode: &str) -> (u64, u64) {
    if mode.starts_with("MODE2/2352") {
        (2352, 24)
    } else if mode.starts_with("MODE1/2048") {
        (2048, 0)
    } else if mode.starts_with("MODE2/2336") {
        (2336, 8)
    } else if mode.starts_with("MODE1/2352") {
        (2352, 16)
    } else {
        (0, 0)
    }
}

fn psx(path: &Path) -> HResult<String> {
    let mut t = Track::open(path)?;
    let (name, sector, mut size) = match t.boot_file("BOOT", "cdrom:") {
        Some(b) => b,
        None => {
            let (s, z) = t
                .find_file("PSX.EXE")
                .ok_or_else(|| HashError::Bad("no PlayStation boot file on the disc".into()))?;
            ("PSX.EXE".to_string(), s, z)
        }
    };
    let mut head = [0u8; 32];
    if t.read(sector, &mut head) < 32 {
        return bad("couldn't read the boot file");
    }
    // rcheevos compares the first 7 bytes, "PS-X EX".
    if head.starts_with(b"PS-X EX") {
        size = u32::from_le_bytes([head[28], head[29], head[30], head[31]]).wrapping_add(2048);
    }
    let mut m = Md5::new();
    m.update(name.as_bytes());
    t.hash_file(&mut m, sector, size)?;
    Ok(hex(m))
}

fn ps2(path: &Path) -> HResult<String> {
    let mut t = Track::open(path)?;
    let (name, sector, size) = t
        .boot_file("BOOT2", "cdrom0:")
        .ok_or_else(|| HashError::Bad("no PlayStation 2 boot file on the disc".into()))?;
    let mut head = [0u8; 4];
    if t.read(sector, &mut head) < 4 {
        return bad("couldn't read the boot file");
    }
    let mut m = Md5::new();
    m.update(name.as_bytes());
    t.hash_file(&mut m, sector, size)?;
    Ok(hex(m))
}

fn psp(path: &Path) -> HResult<String> {
    let mut t = Track::open(path)?;
    let mut m = Md5::new();
    for f in ["PSP_GAME\\PARAM.SFO", "PSP_GAME\\SYSDIR\\EBOOT.BIN"] {
        let (sector, size) = t
            .find_file(f)
            .ok_or_else(|| HashError::Bad(format!("not a PSP game disc (no {f})")))?;
        t.hash_file(&mut m, sector, size)?;
    }
    Ok(hex(m))
}

fn sega_cd(path: &Path) -> HResult<String> {
    let mut t = Track::open(path)?;
    let mut buf = [0u8; 512];
    t.read(0, &mut buf);
    if &buf[..16] != b"SEGADISCSYSTEM  " && &buf[..16] != b"SEGA SEGASATURN " {
        return bad("not a Sega CD or Saturn disc");
    }
    Ok(md5_of(&buf))
}

#[cfg(test)]
mod tests {
    //! The expected fingerprints were worked out by rcheevos itself
    //! (`rc_hash_generate_from_file`) on the same generated files: run
    //! `RA_FIXTURES=/some/dir cargo test -p tabularium-core ra_fixtures` to
    //! write them out and check against it again.
    use super::*;
    use std::io::Write;

    fn bytes(n: usize, seed: u32) -> Vec<u8> {
        let mut x = seed.wrapping_mul(2654435761).wrapping_add(12345);
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                x as u8
            })
            .collect()
    }

    /// A tiny ISO 9660 image: (path, contents), with '\\' between folders.
    fn iso(files: &[(&str, Vec<u8>)], boot: Option<&[u8]>) -> Vec<u8> {
        const S: usize = 2048;
        let mut img = vec![0u8; S * 24];
        if let Some(b) = boot {
            img[..b.len()].copy_from_slice(b);
        }
        // Lay out files, grouping them by folder.
        // (folder, [(name, first sector, size)])
        type Dir = (String, Vec<(String, usize, usize)>);
        let mut dirs: Vec<Dir> = vec![(String::new(), vec![])];
        let mut next = 24;
        let mut data: Vec<(usize, &Vec<u8>)> = vec![];
        let dir_count = {
            let mut names: Vec<String> = files
                .iter()
                .filter_map(|(p, _)| p.rsplit_once('\\').map(|(d, _)| d.to_string()))
                .collect();
            names.sort();
            names.dedup();
            for n in &names {
                dirs.push((n.clone(), vec![]));
            }
            names.len()
        };
        let dir_sector = |i: usize| 20 + i; // root at 20, others after
        assert!(dir_count < 4);
        for (p, c) in files {
            let (dir, name) = p.rsplit_once('\\').unwrap_or(("", p));
            let sectors = c.len().div_ceil(S).max(1);
            dirs.iter_mut().find(|(d, _)| d == dir).unwrap().1.push((
                format!("{name};1"),
                next,
                c.len(),
            ));
            data.push((next, c));
            next += sectors;
        }
        // Sub-folders appear in their parent folder.
        for i in 1..dirs.len() {
            let full = dirs[i].0.clone();
            let (parent, name) = full.rsplit_once('\\').unwrap_or(("", &full));
            let entry = (name.to_string(), dir_sector(i), S);
            let pi = dirs.iter().position(|(d, _)| d == parent).unwrap();
            dirs[pi].1.push(entry);
        }
        img.resize(next.max(24) * S, 0);
        let record = |name: &str, sector: usize, size: usize, dir: bool| {
            let n = name.as_bytes();
            let mut len = 33 + n.len();
            len += len % 2;
            let mut r = vec![0u8; len];
            r[0] = len as u8;
            r[2..6].copy_from_slice(&(sector as u32).to_le_bytes());
            r[10..14].copy_from_slice(&(size as u32).to_le_bytes());
            r[25] = if dir { 2 } else { 0 };
            r[32] = n.len() as u8;
            r[33..33 + n.len()].copy_from_slice(n);
            r
        };
        for (i, (_, entries)) in dirs.iter().enumerate() {
            let mut at = dir_sector(i) * S;
            for rec in [
                record("\0", dir_sector(i), S, true),
                record("\x01", 20, S, true),
            ] {
                img[at..at + rec.len()].copy_from_slice(&rec);
                at += rec.len();
            }
            for (name, sector, size) in entries {
                let is_dir = !name.contains(';');
                let rec = record(name, *sector, *size, is_dir);
                img[at..at + rec.len()].copy_from_slice(&rec);
                at += rec.len();
            }
        }
        for (sector, c) in data {
            img[sector * S..sector * S + c.len()].copy_from_slice(c);
        }
        let pvd = 16 * S;
        img[pvd] = 1;
        img[pvd + 1..pvd + 6].copy_from_slice(b"CD001");
        img[pvd + 6] = 1;
        img[pvd + 128..pvd + 130].copy_from_slice(&2048u16.to_le_bytes());
        let root = record("\0", 20, S, true);
        img[pvd + 156..pvd + 156 + root.len()].copy_from_slice(&root);
        img
    }

    /// 2048-byte sectors to raw 2352-byte ones (mode 1 or mode 2 form 1).
    fn raw(img: &[u8], mode2: bool) -> Vec<u8> {
        let mut out = Vec::new();
        for (i, s) in img.chunks(2048).enumerate() {
            let mut r = vec![0u8; 2352];
            r[..12].copy_from_slice(&SYNC);
            let lba = i + 150;
            let bcd = |v: usize| ((v / 10) << 4 | (v % 10)) as u8;
            r[12] = bcd(lba / 75 / 60);
            r[13] = bcd(lba / 75 % 60);
            r[14] = bcd(lba % 75);
            r[15] = if mode2 { 2 } else { 1 };
            let at = if mode2 { 24 } else { 16 };
            r[at..at + s.len()].copy_from_slice(s);
            out.extend_from_slice(&r);
        }
        out
    }

    fn psx_exe() -> Vec<u8> {
        let mut e = bytes(2048 + 6000, 7);
        e[..8].copy_from_slice(b"PS-X EXE");
        e[28..32].copy_from_slice(&6000u32.to_le_bytes());
        e
    }

    /// Every fixture: (file name, RetroAchievements console id, contents).
    fn fixtures() -> Vec<(&'static str, u32, Vec<u8>)> {
        let mut nes = b"NES\x1a\x02\x01\0\0\0\0\0\0\0\0\0\0".to_vec();
        nes.extend(bytes(32768 + 8192, 1));
        let mut snes = vec![0u8; 512];
        snes.extend(bytes(0x2000 * 4, 2));
        let mut lynx = b"LYNX\0".to_vec();
        lynx.resize(64, 9);
        lynx.extend(bytes(65536, 3));
        let mut a78 = vec![1u8];
        a78.extend_from_slice(b"ATARI7800");
        a78.resize(128, 0);
        a78.extend(bytes(32768, 4));
        let mut pce = vec![0u8; 512];
        pce.extend(bytes(8192 * 3, 5));
        let mut z64 = bytes(1 << 20, 6);
        z64[..4].copy_from_slice(&[0x80, 0x37, 0x12, 0x40]);
        let v64: Vec<u8> = z64.chunks(2).flat_map(|c| [c[1], c[0]]).collect();
        let n64le: Vec<u8> = z64
            .chunks(4)
            .flat_map(|c| [c[3], c[2], c[1], c[0]])
            .collect();
        let mut nds = bytes(0x40000, 8);
        for (at, v) in [
            (0x20, 0x4000u32),
            (0x2C, 0x8000),
            (0x30, 0x10000),
            (0x3C, 0x6000),
            (0x68, 0x20000),
        ] {
            nds[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        let cnf = b"BOOT = cdrom:\\SLUS_000.01;1\r\nTCB = 4\r\nEVENT = 10\r\n".to_vec();
        let psx = iso(&[("SYSTEM.CNF", cnf), ("SLUS_000.01", psx_exe())], None);
        let mut elf = bytes(9000, 10);
        elf[..4].copy_from_slice(b"\x7fELF");
        let ps2 = iso(
            &[
                (
                    "SYSTEM.CNF",
                    b"BOOT2 = cdrom0:\\SLUS_200.02;1\nVER = 1.00\n".to_vec(),
                ),
                ("SLUS_200.02", elf),
            ],
            None,
        );
        let psp = iso(
            &[
                ("PSP_GAME\\PARAM.SFO", bytes(700, 11)),
                ("PSP_GAME\\SYSDIR\\EBOOT.BIN", bytes(5000, 12)),
                ("UMD_DATA.BIN", bytes(100, 13)),
            ],
            None,
        );
        let mut segacd_boot = b"SEGADISCSYSTEM  ".to_vec();
        segacd_boot.extend(bytes(600, 14));
        let segacd = iso(&[("ABS.TXT", bytes(100, 15))], Some(&segacd_boot));
        let mut saturn_boot = b"SEGA SEGASATURN ".to_vec();
        saturn_boot.extend(bytes(600, 16));
        let saturn = iso(&[("0.BIN", bytes(3000, 17))], Some(&saturn_boot));
        vec![
            ("game.nes", 7, nes),
            ("game.sfc", 3, snes),
            ("plain.sfc", 3, bytes(0x2000 * 4, 18)),
            ("game.lnx", 13, lynx),
            ("game.a78", 51, a78),
            ("game.pce", 8, pce),
            ("game.z64", 2, z64),
            ("game.v64", 2, v64),
            ("game.n64", 2, n64le),
            ("game.nds", 18, nds),
            ("game.gb", 4, bytes(32768, 19)),
            ("game.hex", 71, b":10000000AB\r\n:00000001FF\r\n".to_vec()),
            ("sf2.zip", 27, b"PK".to_vec()),
            ("psx.iso", 12, psx.clone()),
            ("psx.bin", 12, raw(&psx, true)),
            ("ps2.iso", 21, ps2),
            ("psp.iso", 41, psp),
            ("segacd.bin", 9, raw(&segacd, false)),
            ("saturn.iso", 39, saturn),
        ]
    }

    fn system_for(console: u32) -> &'static str {
        match console {
            7 => "nes",
            3 => "snes",
            13 => "atarilynx",
            51 => "atari7800",
            8 => "pcengine",
            2 => "n64",
            18 => "nds",
            4 => "gb",
            71 => "arduboy",
            27 => "arcade",
            12 => "psx",
            21 => "ps2",
            41 => "psp",
            9 => "segacd",
            39 => "saturn",
            _ => unreachable!(),
        }
    }

    fn write_all(dir: &Path) {
        for (name, _, data) in fixtures() {
            std::fs::write(dir.join(name), data).unwrap();
        }
        std::fs::write(
            dir.join("psx.cue"),
            "FILE \"psx.bin\" BINARY\r\n  TRACK 01 MODE2/2352\r\n    INDEX 01 00:00:00\r\n",
        )
        .unwrap();
        std::fs::write(dir.join("psx.m3u"), "psx.cue\n").unwrap();
    }

    /// Writes the fixtures for checking against rcheevos.
    #[test]
    fn ra_fixtures() {
        if let Some(dir) = std::env::var_os("RA_FIXTURES") {
            let dir = PathBuf::from(dir);
            std::fs::create_dir_all(&dir).unwrap();
            write_all(&dir);
            for (name, console, _) in fixtures() {
                println!("{console} {name}");
            }
        }
    }

    /// Worked out by rcheevos itself (rc_hash_generate_from_file) on these
    /// same generated files, so a change here means we no longer match
    /// what RetroArch sends to RetroAchievements.
    const EXPECTED: &[(&str, &str)] = &[
        ("game.nes", "7994bf4cea3e8dda1e37932b48f43ead"),
        ("game.sfc", "d54cfbf605e7693184de04231b23c45e"),
        ("plain.sfc", "6b0a3f26e0ba373f1a570ed9d65f8b40"),
        ("game.lnx", "335a5f9e10de4437cc98d2f2d68663a5"),
        ("game.a78", "8d8c8fd0c8a6dd34253fa18b5bb9dadf"),
        ("game.pce", "e5952523b5b837cd1c6a2e6d961db6c5"),
        ("game.z64", "9c737c7c35f1961a144976a61d36edca"),
        ("game.v64", "9c737c7c35f1961a144976a61d36edca"),
        ("game.n64", "9c737c7c35f1961a144976a61d36edca"),
        ("game.nds", "b8616f14bc6f297a75658fe81c35a78a"),
        ("game.gb", "1fb3e8cf7716c82a76fb8fcc91e28dee"),
        ("game.hex", "5d94d87672c8e494cb64e70e3e144658"),
        ("sf2.zip", "a7946d9b269b67f7a6b1148d3f5d8155"),
        ("psx.iso", "7e32d7d9257a72712ebc1de6c144dc34"),
        ("psx.bin", "7e32d7d9257a72712ebc1de6c144dc34"),
        ("psx.cue", "7e32d7d9257a72712ebc1de6c144dc34"),
        ("psx.m3u", "7e32d7d9257a72712ebc1de6c144dc34"),
        ("ps2.iso", "05b87ddc2c94a08a62b2b2df4209ed0e"),
        ("psp.iso", "1aeae741f638e3b8578cbfe37bb78be4"),
        ("segacd.bin", "6ea3878286d05ead28fcf6539ec6f83e"),
        ("saturn.iso", "25dc04eaf03df2ab2438a00f19f36c78"),
    ];

    #[test]
    fn fingerprints_match_rcheevos() {
        let t = tempfile::tempdir().unwrap();
        write_all(t.path());
        let mut got = vec![];
        for (name, console, _) in fixtures() {
            let h = hash_file(system_for(console), &t.path().join(name)).unwrap();
            got.push((name, h));
        }
        for extra in ["psx.cue", "psx.m3u"] {
            got.push((extra, hash_file("psx", &t.path().join(extra)).unwrap()));
        }
        assert_eq!(got.len(), EXPECTED.len());
        for (name, want) in EXPECTED {
            let h = &got.iter().find(|(n, _)| n == name).unwrap().1;
            assert_eq!(h, want, "{name}");
        }
    }

    #[test]
    fn zipped_games_hash_like_unzipped_ones() {
        let t = tempfile::tempdir().unwrap();
        write_all(t.path());
        let zip_path = t.path().join("zipped.zip");
        let mut z = zip::ZipWriter::new(File::create(&zip_path).unwrap());
        z.start_file("Game (USA).nes", zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(&std::fs::read(t.path().join("game.nes")).unwrap())
            .unwrap();
        z.finish().unwrap();
        assert_eq!(
            hash_file("nes", &zip_path).unwrap(),
            hash_file("nes", &t.path().join("game.nes")).unwrap()
        );
        // Whole-file systems are hashed as they're unzipped.
        let gb_zip = t.path().join("gb.zip");
        let mut z = zip::ZipWriter::new(File::create(&gb_zip).unwrap());
        z.start_file("readme.txt", zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(b"not the game").unwrap();
        z.start_file("Game (USA).gb", zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(&std::fs::read(t.path().join("game.gb")).unwrap())
            .unwrap();
        z.finish().unwrap();
        assert_eq!(
            hash_file("gb", &gb_zip).unwrap(),
            hash_file("gb", &t.path().join("game.gb")).unwrap()
        );
    }

    /// A disc made into a CHD has the same fingerprint as before.
    #[test]
    fn chd_discs_hash_like_the_originals() {
        use crate::chd::{write_file, Kind};
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        write_all(d);
        let cue = |name: &str, file: &str, mode: &str| {
            std::fs::write(
                d.join(name),
                format!("FILE \"{file}\" BINARY\n  TRACK 01 {mode}\n    INDEX 01 00:00:00\n"),
            )
            .unwrap();
        };
        cue("segacd.cue", "segacd.bin", "MODE1/2352");
        cue("saturn.cue", "saturn.iso", "MODE1/2048");
        // A pregap held in the file before the track (INDEX 00).
        let mut gap = vec![0u8; 2352 * 150];
        gap.extend(std::fs::read(d.join("psx.bin")).unwrap());
        std::fs::write(d.join("gap.bin"), gap).unwrap();
        std::fs::write(
            d.join("gap.cue"),
            "FILE \"gap.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 00 00:00:00\n    INDEX 01 00:02:00\n",
        )
        .unwrap();
        for (src, system, kind, want) in [
            ("psx.cue", "psx", Kind::Cd, "psx.bin"),
            ("gap.cue", "psx", Kind::Cd, "psx.bin"),
            ("segacd.cue", "segacd", Kind::Cd, "segacd.bin"),
            ("saturn.cue", "saturn", Kind::Cd, "saturn.iso"),
            ("ps2.iso", "ps2", Kind::Dvd, "ps2.iso"),
            ("psp.iso", "psp", Kind::Dvd, "psp.iso"),
        ] {
            let out = d.join(format!("{src}.chd"));
            write_file(&d.join(src), kind, &out, &crate::progress::Silent).unwrap();
            let want = EXPECTED.iter().find(|(n, _)| *n == want).unwrap().1;
            assert_eq!(hash_file(system, &out).unwrap(), want, "{src}");
        }
    }

    /// The boot file's own header gives the size that's hashed, not the
    /// size in the disc's file list (rcheevos does the same).
    #[test]
    fn ps1_hash_uses_the_size_in_the_boot_file() {
        let t = tempfile::tempdir().unwrap();
        let cnf = b"BOOT = cdrom:\\SLUS_000.01;1\r\n".to_vec();
        let exact = iso(
            &[("SYSTEM.CNF", cnf.clone()), ("SLUS_000.01", psx_exe())],
            None,
        );
        // The same program with padding after it in the file.
        let mut padded_exe = psx_exe();
        padded_exe.extend(bytes(5000, 99));
        let padded = iso(&[("SYSTEM.CNF", cnf), ("SLUS_000.01", padded_exe)], None);
        std::fs::write(t.path().join("exact.iso"), exact).unwrap();
        std::fs::write(t.path().join("padded.iso"), padded).unwrap();
        assert_eq!(
            hash_file("psx", &t.path().join("padded.iso")).unwrap(),
            hash_file("psx", &t.path().join("exact.iso")).unwrap()
        );
    }

    /// Playlists and sheets that point at themselves give an error instead
    /// of going round for ever.
    #[test]
    fn self_referring_playlists_stop() {
        let t = tempfile::tempdir().unwrap();
        let m3u = t.path().join("loop.m3u");
        std::fs::write(&m3u, "loop.m3u\n").unwrap();
        assert!(matches!(hash_file("psx", &m3u), Err(HashError::Bad(_))));
        let cue = t.path().join("loop.cue");
        std::fs::write(
            &cue,
            "FILE \"loop.cue\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n",
        )
        .unwrap();
        assert!(matches!(hash_file("psx", &cue), Err(HashError::Bad(_))));
    }

    #[test]
    fn unsupported_systems_say_so() {
        let t = tempfile::tempdir().unwrap();
        let f = t.path().join("x.gdi");
        std::fs::write(&f, "1").unwrap();
        assert!(matches!(
            hash_file("dreamcast", &f),
            Err(HashError::Unsupported(_))
        ));
    }
}
