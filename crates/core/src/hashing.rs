//! Content hashing for duplicate detection, ScreenScraper lookups and BIOS checks.

use md5::{Digest, Md5};
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

const CHUNK: usize = 1 << 20;

/// CRC32 (hex) and size of the *game data*.
///
/// For a zip holding a single file this is the inner file's CRC, read from
/// the zip directory without decompressing, so "Tetris.zip" and "Tetris.gb"
/// are recognised as the same game.
pub fn content_crc(path: &Path) -> io::Result<(String, u64)> {
    if path.is_dir() {
        return dir_crc(path);
    }
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
    {
        if let Ok(f) = File::open(path) {
            if let Ok(mut z) = zip::ZipArchive::new(f) {
                let files: Vec<usize> = (0..z.len())
                    .filter(|&i| z.by_index_raw(i).map(|f| !f.is_dir()).unwrap_or(false))
                    .collect();
                if files.len() == 1 {
                    if let Ok(f) = z.by_index_raw(files[0]) {
                        return Ok((format!("{:08x}", f.crc32()), f.size()));
                    }
                }
            }
        }
    }
    let mut f = File::open(path)?;
    let mut h = crc32fast::Hasher::new();
    let mut buf = vec![0u8; CHUNK];
    let mut size = 0u64;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        size += n as u64;
    }
    Ok((format!("{:08x}", h.finalize()), size))
}

/// Sheet files whose real data lives in the track files they list.
fn is_sheet(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "cue" | "gdi" | "ccd"))
}

/// CRC32 (hex) and size of a whole game: for a disc made of a sheet (.cue,
/// .gdi, .ccd) plus track files, the tracks' data in the order given,
/// ignoring every file name, so the same disc is recognised however its
/// files are named. Anything else is [`content_crc`] of the main file.
pub fn set_crc(main: &Path, companions: &[PathBuf]) -> io::Result<(String, u64)> {
    if companions.is_empty() || !is_sheet(main) {
        return content_crc(main);
    }
    let mut h = crc32fast::Hasher::new();
    let mut buf = vec![0u8; CHUNK];
    let mut size = 0u64;
    for p in companions {
        let mut f = File::open(p)?;
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
            size += n as u64;
        }
    }
    Ok((format!("{:08x}", h.finalize()), size))
}

pub fn md5_file(path: &Path) -> io::Result<String> {
    let mut f = File::open(path)?;
    let mut h = Md5::new();
    let mut buf = vec![0u8; CHUNK];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

pub fn md5_bytes(data: &[u8]) -> String {
    hex(&Md5::digest(data))
}

/// CRC of a game folder: every file's relative path and contents, in order.
fn dir_crc(dir: &Path) -> io::Result<(String, u64)> {
    let mut files: Vec<_> = walkdir::WalkDir::new(dir)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .map(|e| e.into_path())
        .collect();
    files.sort();
    let mut h = crc32fast::Hasher::new();
    let mut size = 0;
    let mut buf = vec![0u8; CHUNK];
    for p in files {
        let rel = p
            .strip_prefix(dir)
            .unwrap_or(&p)
            .to_string_lossy()
            .replace('\\', "/");
        h.update(rel.to_lowercase().as_bytes());
        let mut f = File::open(&p)?;
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
            size += n as u64;
        }
    }
    Ok((format!("{:08x}", h.finalize()), size))
}

/// Lower-case hex, as BIOS lists write MD5 checksums.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn md5_matches_the_standard() {
        assert_eq!(super::md5_bytes(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(
            super::md5_bytes(b"The quick brown fox jumps over the lazy dog"),
            "9e107d9d372bb6826bd81d3542a419d6"
        );
    }
}
