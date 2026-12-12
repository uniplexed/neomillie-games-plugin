// SPDX-License-Identifier: GPL-3.0-or-later
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.

//! A game to compress, as the six regions of an .mlz that its files hold: a Darksoft folder, a Darksoft .zip, or a
//! .neo. Nothing is read until a region is opened, and a region is read as a stream, so a game never has to be in
//! memory whole. The files are only read, and no call here asks for a file's times (see fsx.rs).

use crate::fsx;
use crate::mlz::{self, read_full, Settings, C, HEADER, M, P, S, V1, V2};
use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// What makes a folder or a zip a game, and what the other files of a set are called.
pub const NEEDED: [&str; 2] = ["prom", "crom0"];
pub const KNOWN: [&str; 6] = ["prom", "prom1", "srom", "m1rom", "vroma0", "crom0"];

#[derive(Clone, Debug)]
pub struct ZipEntry {
    pub method: u16,
    pub crc: u32,
    pub csize: u64,
    pub size: u64,
    pub local: u64,
}

#[derive(Clone, Debug)]
pub enum Piece {
    Raw { path: PathBuf, off: u64, len: u64 },
    Zip { path: PathBuf, entry: ZipEntry },
}

impl Piece {
    pub fn len(&self) -> u64 {
        match self {
            Piece::Raw { len, .. } => *len,
            Piece::Zip { entry, .. } => entry.size,
        }
    }

    fn open(&self) -> io::Result<Box<dyn Read>> {
        match self {
            Piece::Raw { path, off, len } => {
                let mut f = fs::File::open(path)?;
                f.seek(SeekFrom::Start(*off))?;
                Ok(Box::new(f.take(*len)))
            }
            Piece::Zip { path, entry } => {
                let mut f = fs::File::open(path)?;
                f.seek(SeekFrom::Start(entry.local))?;
                let mut h = [0u8; 30];
                f.read_exact(&mut h)?;
                if h[..4] != *b"PK\x03\x04" {
                    return Err(io::Error::other("a zip entry has no local header"));
                }
                let skip = u16::from_le_bytes([h[26], h[27]]) as u64 + u16::from_le_bytes([h[28], h[29]]) as u64;
                f.seek(SeekFrom::Current(skip as i64))?;
                let body = f.take(entry.csize);
                let inner: Box<dyn Read> = match entry.method {
                    0 => Box::new(body),
                    _ => Box::new(flate2::read::DeflateDecoder::new(body)),
                };
                Ok(Box::new(Checked { inner, crc: flate2::Crc::new(), want: entry.crc, size: entry.size, seen: 0 }))
            }
        }
    }
}

/// A zip entry's bytes, failing with the last of them when their count or their CRC-32 is not the zip's.
struct Checked {
    inner: Box<dyn Read>,
    crc: flate2::Crc,
    want: u32,
    size: u64,
    seen: u64,
}

impl Read for Checked {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.crc.update(&buf[..n]);
        self.seen += n as u64;
        // the CRC is checked with the last byte, not only at the end: a reader that takes exactly the size never gets there
        if self.seen > self.size || (self.seen == self.size && self.crc.sum() != self.want) || (n == 0 && !buf.is_empty() && self.seen != self.size) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "a zip entry does not match its size or its CRC-32"));
        }
        Ok(n)
    }
}

/// The pieces of one region, read one after the other.
struct Chain {
    pieces: Vec<Piece>,
    at: usize,
    cur: Option<Box<dyn Read>>,
}

impl Read for Chain {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            if self.cur.is_none() {
                let Some(p) = self.pieces.get(self.at) else { return Ok(0) };
                self.cur = Some(p.open()?);
                self.at += 1;
            }
            let n = self.cur.as_mut().unwrap().read(buf)?;
            if n > 0 || buf.is_empty() {
                return Ok(n);
            }
            self.cur = None;
        }
    }
}

/// The C region of a .neo is stored with bytes 1 and 2 of every four exchanged; the Darksoft order is the other.
struct SwapC {
    inner: Box<dyn Read>,
    buf: Vec<u8>,
    at: usize,
}

impl Read for SwapC {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.at == self.buf.len() {
            self.buf.resize(1 << 16, 0);
            let n = read_full(&mut self.inner, &mut self.buf)?;
            self.buf.truncate(n);
            for q in self.buf.chunks_exact_mut(4) {
                q.swap(1, 2);
            }
            self.at = 0;
        }
        let k = out.len().min(self.buf.len() - self.at);
        out[..k].copy_from_slice(&self.buf[self.at..self.at + k]);
        self.at += k;
        Ok(k)
    }
}

#[derive(Clone, Debug)]
pub struct Game {
    /// The set's name for the game list's settings: the folder's, or the file's without its extension.
    pub set: String,
    pub regions: [Vec<Piece>; 6],
    pub swap_c: bool,
    /// A .neo's own settings, NGH number and the 33 bytes of its name.
    pub have: Option<Settings>,
    pub ngh: u32,
    pub name: Vec<u8>,
}

impl Game {
    pub fn len(&self, region: usize) -> u64 {
        self.regions[region].iter().map(Piece::len).sum()
    }

    pub fn sizes(&self) -> Result<[u32; 6], String> {
        let mut out = [0u32; 6];
        for (i, o) in out.iter_mut().enumerate() {
            *o = u32::try_from(self.len(i)).map_err(|_| "a region is 4 GB or more".to_string())?;
        }
        Ok(out)
    }

    pub fn total(&self) -> u64 {
        (0..6).map(|i| self.len(i)).sum()
    }

    /// A region as a stream, in the order the .mlz holds it.
    pub fn open(&self, region: usize) -> io::Result<Box<dyn Read>> {
        let chain = Box::new(Chain { pieces: self.regions[region].clone(), at: 0, cur: None });
        Ok(if region == C && self.swap_c { Box::new(SwapC { inner: chain, buf: vec![], at: 0 }) } else { chain })
    }

    /// V1 and V2 as one stream: the one an .mlz compresses.
    pub fn open_v(&self) -> io::Result<Box<dyn Read>> {
        let pieces = self.regions[V1].iter().chain(&self.regions[V2]).cloned().collect();
        Ok(Box::new(Chain { pieces, at: 0, cur: None }))
    }

    /// The first bytes of P, for the NGH number.
    pub fn p_head(&self) -> io::Result<Vec<u8>> {
        let mut v = vec![0u8; 0x10A];
        let n = read_full(&mut *self.open(P)?, &mut v)?;
        v.truncate(n);
        Ok(v)
    }
}

fn empty() -> [Vec<Piece>; 6] {
    Default::default()
}

/// The game in a folder: files by their names in any case; Err names what is missing or wrong.
pub fn folder_game(dir: &Path, set: &str, files: &[(String, bool)]) -> Result<Game, String> {
    let mut regions = empty();
    let find = |n: &str| files.iter().find(|(f, d)| !d && f.to_lowercase() == n);
    for n in NEEDED {
        if find(n).is_none() {
            return Err(format!("no {n}"));
        }
    }
    for (n, region) in [("prom", P), ("prom1", P), ("srom", S), ("m1rom", M), ("vroma0", V1), ("crom0", C)] {
        if let Some((f, _)) = find(n) {
            let path = dir.join(f);
            let len = fsx::len(&path).map_err(|e| format!("{f}: {e}"))?;
            regions[region].push(Piece::Raw { path, off: 0, len });
        }
    }
    finish(Game { set: set.into(), regions, swap_c: false, have: None, ngh: 0, name: vec![] })
}

fn finish(g: Game) -> Result<Game, String> {
    if g.total() == 0 {
        return Err("no game files".into());
    }
    g.sizes()?;
    Ok(g)
}

/// The entries of a zip, from its central directory. Zip64, encryption and methods but stored and deflate are refused.
pub fn zip_entries(path: &Path) -> Result<Vec<(String, ZipEntry)>, String> {
    let bad = |e: io::Error| format!("not a zip it can read: {e}");
    let mut f = fs::File::open(path).map_err(bad)?;
    let len = f.seek(SeekFrom::End(0)).map_err(bad)?;
    let tail = len.min(65557);
    f.seek(SeekFrom::Start(len - tail)).map_err(bad)?;
    let mut buf = vec![0u8; tail as usize];
    read_full(&mut f, &mut buf).map_err(bad)?;
    let u16at = |b: &[u8], i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let u32at = |b: &[u8], i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let end = (0..buf.len().saturating_sub(21))
        .rev()
        .find(|&i| buf[i..i + 4] == *b"PK\x05\x06" && i + 22 + u16at(&buf, i + 20) as usize == buf.len())
        .ok_or("not a zip it can read: no end record")?;
    let (count, size, off) = (u16at(&buf, end + 10) as usize, u32at(&buf, end + 12), u32at(&buf, end + 16));
    if count == 0xFFFF || size == u32::MAX || off == u32::MAX {
        return Err("zip64 is not supported".into());
    }
    if size > 1 << 24 {
        return Err("its directory is too large".into());
    }
    f.seek(SeekFrom::Start(off as u64)).map_err(bad)?;
    let mut dir = vec![0u8; size as usize];
    if read_full(&mut f, &mut dir).map_err(bad)? != dir.len() {
        return Err("not a zip it can read: its directory is cut short".into());
    }
    let (mut out, mut at) = (vec![], 0usize);
    for _ in 0..count {
        if at + 46 > dir.len() || dir[at..at + 4] != *b"PK\x01\x02" {
            return Err("not a zip it can read: a bad directory entry".into());
        }
        let d = &dir[at..];
        let (flags, method) = (u16at(d, 8), u16at(d, 10));
        let (crc, csize, usize_) = (u32at(d, 16), u32at(d, 20), u32at(d, 24));
        let (n, e, c) = (u16at(d, 28) as usize, u16at(d, 30) as usize, u16at(d, 32) as usize);
        let local = u32at(d, 42);
        if at + 46 + n + e + c > dir.len() {
            return Err("not a zip it can read: a bad directory entry".into());
        }
        let name = String::from_utf8_lossy(&d[46..46 + n]).into_owned();
        at += 46 + n + e + c;
        if name.ends_with('/') {
            continue;
        }
        if csize == u32::MAX || usize_ == u32::MAX || local == u32::MAX {
            return Err("zip64 is not supported".into());
        }
        out.push((name, ZipEntry { method, crc, csize: csize as u64, size: usize_ as u64, local: local as u64 }, flags));
    }
    out.into_iter()
        .map(|(name, e, flags)| {
            if flags & 1 != 0 {
                Err(format!("{name} is encrypted"))
            } else if e.method != 0 && e.method != 8 {
                Err(format!("{name} is stored with a method this plugin does not read"))
            } else {
                Ok((name, e))
            }
        })
        .collect()
}

/// The game in a zip: the files are found by their names without their folders, in any case.
pub fn zip_game(path: &Path, set: &str, entries: &[(String, ZipEntry)]) -> Result<Game, String> {
    let base = |n: &str| n.rsplit('/').next().unwrap_or(n).to_lowercase();
    let mut regions = empty();
    for n in NEEDED {
        if !entries.iter().any(|(e, _)| base(e) == n) {
            return Err(format!("no {n}"));
        }
    }
    for (n, region) in [("prom", P), ("prom1", P), ("srom", S), ("m1rom", M), ("vroma0", V1), ("crom0", C)] {
        let mut hits = entries.iter().filter(|(e, _)| base(e) == n);
        if let Some((_, entry)) = hits.next() {
            if hits.next().is_some() {
                return Err(format!("{n} is in the zip twice"));
            }
            // an empty region is never read, so what the directory says of an empty entry is checked here
            if entry.size == 0 && entry.crc != 0 {
                return Err(format!("{n} does not match its size or its CRC-32"));
            }
            regions[region].push(Piece::Zip { path: path.to_path_buf(), entry: entry.clone() });
        }
    }
    finish(Game { set: set.into(), regions, swap_c: false, have: None, ngh: 0, name: vec![] })
}

/// The game in a .neo.
pub fn neo_game(path: &Path, set: &str) -> Result<Game, String> {
    let bad = |e: io::Error| e.to_string();
    let len = fsx::len(path).map_err(bad)?;
    let mut f = fs::File::open(path).map_err(bad)?;
    let mut head = vec![0u8; HEADER];
    if read_full(&mut f, &mut head).map_err(bad)? < HEADER || head[..3] != *b"NEO" {
        return Err("not a .neo".into());
    }
    let sizes: [u32; 6] = std::array::from_fn(|i| u32::from_le_bytes(head[4 + 4 * i..8 + 4 * i].try_into().unwrap()));
    if len != HEADER as u64 + sizes.iter().map(|n| *n as u64).sum::<u64>() {
        return Err("its size does not match its header".into());
    }
    let have = match mlz::read_block(&head)? {
        Some((stored, s)) if stored == sizes => Some(s),
        Some(_) => return Err("the block's stored sizes are not the sizes".into()),
        None => None,
    };
    if sizes[C] % 4 != 0 {
        return Err("its C region is not a multiple of 4 bytes".into());
    }
    let mut regions = empty();
    let mut off = HEADER as u64;
    for (r, n) in sizes.iter().enumerate() {
        if *n > 0 {
            regions[r].push(Piece::Raw { path: path.to_path_buf(), off, len: *n as u64 });
        }
        off += *n as u64;
    }
    let ngh = u32::from_le_bytes(head[40..44].try_into().unwrap());
    finish(Game { set: set.into(), regions, swap_c: true, have, ngh, name: head[44..77].to_vec() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wrong_crc_fails_the_read_that_takes_the_last_byte() {
        let mut ok = flate2::Crc::new();
        ok.update(b"abcd");
        let checked = |want| Checked { inner: Box::new(&b"abcd"[..]), crc: flate2::Crc::new(), want, size: 4, seen: 0 };
        let mut buf = [0u8; 4];
        assert!(checked(ok.sum()).read_exact(&mut buf).is_ok());
        assert!(checked(ok.sum() ^ 1).read_exact(&mut buf).is_err());
    }
}
