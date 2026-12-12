// SPDX-License-Identifier: GPL-3.0-or-later
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.

//! The .mlz file of the NeoMillie core, as NeoMillie's tools/cartconv writes it (formats.py): a 4096-byte header, a
//! block of settings at 512, and the six regions P, S, M, V1, V2 and C, each padded with zeros to 512 bytes. P, V (V1
//! and V2 as one stream) and C are raw LZMA1 streams (lc = lp = pb = 0, a 4 KB dictionary) when the stream is smaller
//! than the region, raw bytes when it is not. S and M are always raw. C is in the Darksoft byte order.
//!
//! The streams are not the Python's, which liblzma makes; they decode to the same bytes. The tests decode them with
//! the Python and compare.

use lzma_rust2::{EncodeMode, LzmaOptions, LzmaReader, LzmaWriter, MfType};
use std::collections::BTreeMap;
use std::io::{self, Read, Write};

pub const HEADER: usize = 4096;
pub const BLOCK: usize = 512;
const MAX_PAIRS: usize = 60;
const REG_MIN: u32 = 0x300;
const REG_MAX: u32 = 0x5FF;
const END: u32 = 0xFFFF_FFFF;
const DICT: u32 = 4096;
/// The regions in file order.
pub const P: usize = 0;
pub const S: usize = 1;
pub const M: usize = 2;
pub const V1: usize = 3;
pub const V2: usize = 4;
pub const C: usize = 5;

pub const REGION_NAMES: [&str; 6] = ["P", "S", "M", "V1", "V2", "C"];

pub type Settings = BTreeMap<u32, u32>;

/// Zeros that follow n bytes to end a block of 512.
pub fn pad(n: u64) -> u64 {
    (BLOCK as u64 - n % BLOCK as u64) % BLOCK as u64
}

/// The name in the header: printable ASCII, a '?' for any other character, at most 32 bytes.
pub fn ascii_title(name: &str) -> Vec<u8> {
    name.chars().take(32).map(|c| if c.is_ascii() { c as u8 } else { b'?' }).collect()
}

/// The header of an .mlz: sizes of the regions, sizes as stored, the NGH number, the title and the settings.
pub fn header(sizes: &[u32; 6], stored: &[u32; 6], ngh: u32, title: &[u8], settings: &Settings) -> Result<Vec<u8>, String> {
    let mut head = vec![0u8; HEADER];
    head[0..4].copy_from_slice(b"MLZC");
    for (i, n) in sizes.iter().enumerate() {
        head[4 + 4 * i..8 + 4 * i].copy_from_slice(&n.to_le_bytes());
    }
    head[40..44].copy_from_slice(&ngh.to_le_bytes());
    let t = &title[..title.len().min(32)];
    head[44..44 + t.len()].copy_from_slice(t);
    if settings.len() > MAX_PAIRS {
        return Err("more than 60 settings".into());
    }
    if let Some(r) = settings.keys().find(|r| !(REG_MIN..=REG_MAX).contains(r)) {
        return Err(format!("register {r:#x} is not one a file may write"));
    }
    head[BLOCK..BLOCK + 4].copy_from_slice(b"MLZ\x01");
    for (i, n) in stored.iter().enumerate() {
        head[BLOCK + 8 + 4 * i..BLOCK + 12 + 4 * i].copy_from_slice(&n.to_le_bytes());
    }
    let words: Vec<u32> = settings.iter().flat_map(|(a, b)| [*a, *b]).chain([END, 0]).collect();
    for (i, w) in words.iter().enumerate() {
        head[BLOCK + 32 + 4 * i..BLOCK + 36 + 4 * i].copy_from_slice(&w.to_le_bytes());
    }
    Ok(head)
}

fn word(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

/// The stored sizes and the settings of the block at 512, None when there is none.
pub fn read_block(head: &[u8]) -> Result<Option<([u32; 6], Settings)>, String> {
    if head.len() < HEADER || &head[BLOCK..BLOCK + 4] != b"MLZ\x01" {
        return Ok(None);
    }
    let stored: [u32; 6] = std::array::from_fn(|i| word(head, BLOCK + 8 + 4 * i));
    let mut settings = Settings::new();
    for i in 0..60 {
        let (reg, value) = (word(head, BLOCK + 32 + 8 * i), word(head, BLOCK + 36 + 8 * i));
        if reg == END {
            return Ok(Some((stored, settings)));
        }
        if !(REG_MIN..=REG_MAX).contains(&reg) {
            return Err("a setting outside the registers a file may write".into());
        }
        settings.insert(reg, value);
    }
    Err("the settings are not ended".into())
}

fn options() -> LzmaOptions {
    LzmaOptions::new(DICT, 0, 0, 0, EncodeMode::Normal, 273, MfType::Bt4, 48)
}

/// A sink that refuses more than limit bytes: a stream that is not smaller than its region is not wanted.
struct Limited {
    buf: Vec<u8>,
    limit: usize,
}

const BIGGER: &str = "the stream is not smaller than the data";

impl Write for Limited {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if self.buf.len() + data.len() > self.limit {
            return Err(io::Error::other(BIGGER));
        }
        self.buf.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Reads until buf is full or the source ends; returns how many bytes it got.
pub fn read_full<R: Read + ?Sized>(r: &mut R, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

/// The raw LZMA1 stream of everything src gives, or None when it would be at least `raw` bytes.
pub fn encode(src: &mut dyn Read, raw: u64) -> io::Result<Option<Vec<u8>>> {
    // the whole limit at once: a Vec that doubles its way there takes half as much again for data that does not compress
    let limit = (raw as usize).saturating_sub(1);
    let sink = Limited { buf: Vec::with_capacity(limit), limit };
    let mut w = LzmaWriter::new_no_header(sink, &options(), false).map_err(|e| io::Error::other(format!("lzma: {e}")))?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = read_full(src, &mut buf)?;
        if n == 0 {
            break;
        }
        match w.write_all(&buf[..n]) {
            Ok(()) => {}
            Err(e) if e.to_string() == BIGGER => return Ok(None),
            Err(e) => return Err(e),
        }
    }
    match w.finish() {
        Ok(sink) => Ok(Some(sink.buf)),
        Err(e) if e.to_string() == BIGGER => Ok(None),
        Err(e) => Err(e),
    }
}

/// A reader of the bytes a stream holds, n of them.
pub fn decoder<R: Read>(stream: R, n: u64) -> io::Result<LzmaReader<R>> {
    LzmaReader::new(stream, n, 0, 0, 0, DICT, None).map_err(|e| io::Error::other(format!("not an LZMA stream: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stream_decodes_to_its_data_and_a_big_one_is_refused() {
        let data: Vec<u8> = (0..200_000u32).map(|i| (i / 7 % 13) as u8).collect();
        let s = encode(&mut &data[..], data.len() as u64).unwrap().unwrap();
        assert!(s.len() < data.len() / 4);
        let mut back = vec![];
        decoder(&s[..], data.len() as u64).unwrap().read_to_end(&mut back).unwrap();
        assert_eq!(back, data);
        let mut x = 0x9E3779B9u32;
        let noise: Vec<u8> = (0..50_000).map(|_| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; (x >> 24) as u8 }).collect();
        assert!(encode(&mut &noise[..], noise.len() as u64).unwrap().is_none());
    }

    #[test]
    fn the_header_has_its_block_and_reads_back() {
        let mut s = Settings::new();
        s.insert(0x408, 1);
        s.insert(0x400, 5);
        let h = header(&[1, 2, 3, 4, 5, 6], &[1, 2, 3, 0, 0, 6], 0x1234, b"name", &s).unwrap();
        assert_eq!((&h[..4], word(&h, 40), &h[44..48], h[48]), (&b"MLZC"[..], 0x1234, &b"name"[..], 0));
        assert_eq!(read_block(&h).unwrap(), Some(([1, 2, 3, 0, 0, 6], s)));
        assert!(header(&[0; 6], &[0; 6], 0, b"", &Settings::from([(0x2FF, 1)])).is_err());
        assert_eq!(pad(0) + pad(1) + pad(512) + pad(513), 0 + 511 + 0 + 511);
        assert_eq!(ascii_title("Pok\u{e9}mon"), b"Pok?mon");
    }
}
