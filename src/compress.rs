// SPDX-License-Identifier: GPL-3.0-or-later
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// The idea of writing a file as NAME.part, claiming its space first, syncing it and reading it back before it is
// renamed, and of finishing a run that was cut from a journal, is adapted from tools/pocket-plugin of
// openfpga-PlayStation by GuardianSoul, which is under the MIT licence; the code is that of neomillie-cd-plugin.

//! Compressing the cartridge games to .mlz. Every change to the card goes through `Card`, which counts the changes so
//! that a test can stop the run after the nth one, as if the host had been closed or the card pulled, and can give the
//! card a size limit. On it, `plan`, `run` and `resume` are the work: what is on the card, one game at a time, and the
//! finishing of a run that was cut.
//!
//! One game, step by step:
//!
//!  1. NAME.mlz.part in Assets/ng/uniplexed.NeoMillie, claiming its largest size plus RESERVE, written one region at a
//!     time from the game's files, cut to its length, synced and read back against a hash kept while writing;
//!  2. the .part decoded and compared with the game's files;
//!  3. Keep: the .part is renamed to NAME.mlz, and that is all;
//!  4. Replace: the journal NAME.job is written (as NAME.job.part, then renamed): from here the new file is whole and
//!     verified; the .part is renamed, the game's JSON moves to the hidden folder, the originals are deleted, and the
//!     journal is removed.
//!
//! A cut before the journal leaves .part files that nothing owns, and the next run removes them. A cut after it leaves
//! the journal, and the next run finishes the game; every step of it can be done again.

use crate::fsx;
use crate::mlz::{self, pad, read_full, Settings, C, HEADER, M, P, S, V1, V2};
use crate::settings::{self, Facts};
use crate::source::{self, Game, KNOWN};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub const LIST: &str = "Assets/ng/uniplexed.NeoMillie";
pub const COMMON: &str = "Assets/ng/common";
pub const HIDDEN: &str = "uniplexed-NeoMillie-hidden";
pub const CORE_JSON: &str = "Cores/uniplexed.NeoMillie/core.json";
/// What a new file claims besides its own size: FAT and exFAT have no sparse files, and a full card corrupts easily.
pub const RESERVE: u64 = 256 << 20;
/// The first core that reads .mlz.
pub const MLZ_CORE: (u32, u32, u32) = (0, 6, 2);
const IO_BUFFER: usize = 1 << 20;
const MAX_JSON: u64 = 1 << 20;

// ---------------------------------------------------------------------------------------------------------------
// The test settings, and the counting of changes

/// What the tests set to cut a run, fill the card or break a write. The hosts never set any of it.
#[derive(Clone, Default, Debug)]
pub struct TestSettings {
    /// Stop after the nth change to the card.
    pub stop_after: Option<u64>,
    /// The card holds this many bytes: a claim that would not fit fails.
    pub card_bytes: Option<u64>,
    /// The file system takes no file over this size (FAT32 takes none over 4 GB).
    pub max_file: Option<u64>,
    /// A new file that has taken this many bytes fails the next write, as a card that runs out in the middle would.
    pub fail_after: Option<u64>,
    /// Flips one byte of the new file at this offset after it is written and before it is read back.
    pub corrupt: Option<u64>,
    /// Flips one byte of the new file at this offset after it has been read back, so that only the comparison with the
    /// game's files can see it.
    pub rot: Option<u64>,
}

/// Changes made so far by this process, or by this instance of the plugin: the host calls start and handle_response
/// on one instance, and a stop after the nth change counts across both.
static CHANGES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The stop of a test: as if the host were closed. Native builds exit; the plugin in WebAssembly traps.
fn stop() -> ! {
    if cfg!(target_arch = "wasm32") {
        panic!("stopped after the requested change (test)");
    }
    let _ = io::stdout().flush();
    std::process::exit(99)
}

#[derive(Debug)]
pub enum Fail {
    /// The claim failed, or the card filled up: nothing is left behind.
    NoRoom(String),
    Bad(String),
}

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Fail::NoRoom(s) | Fail::Bad(s) => f.write_str(s),
        }
    }
}

impl From<io::Error> for Fail {
    fn from(e: io::Error) -> Self {
        if e.kind() == io::ErrorKind::StorageFull {
            Fail::NoRoom(format!("not enough free space ({e})"))
        } else {
            Fail::Bad(e.to_string())
        }
    }
}

impl From<String> for Fail {
    fn from(e: String) -> Self {
        Fail::Bad(e)
    }
}

pub fn mb(bytes: u64) -> u64 {
    bytes.div_ceil(1 << 20)
}

/// A size for the lines: 4.1 GB, 310 MB.
pub fn size(bytes: u64) -> String {
    if bytes >= 1 << 30 { format!("{:.1} GB", bytes as f64 / (1u64 << 30) as f64) } else { format!("{} MB", mb(bytes)) }
}

// ---------------------------------------------------------------------------------------------------------------
// The hash kept while writing and compared on the way back. It does not depend on how the bytes were cut into writes.

struct Hasher {
    h: u64,
    buf: [u8; 8],
    n: usize,
    len: u64,
}

impl Hasher {
    fn new() -> Self {
        Hasher { h: 0xcbf2_9ce4_8422_2325, buf: [0; 8], n: 0, len: 0 }
    }

    fn word(&mut self, w: u64) {
        self.h = (self.h ^ w).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.h ^= self.h >> 29;
    }

    fn update(&mut self, mut data: &[u8]) {
        self.len += data.len() as u64;
        if self.n > 0 {
            let k = (8 - self.n).min(data.len());
            self.buf[self.n..self.n + k].copy_from_slice(&data[..k]);
            self.n += k;
            data = &data[k..];
            if self.n < 8 {
                return;
            }
            let w = u64::from_le_bytes(self.buf);
            self.word(w);
            self.n = 0;
        }
        let mut words = data.chunks_exact(8);
        for c in &mut words {
            self.word(u64::from_le_bytes(c.try_into().unwrap()));
        }
        let rest = words.remainder();
        self.buf[..rest.len()].copy_from_slice(rest);
        self.n = rest.len();
    }

    fn finish(mut self) -> u64 {
        let mut tail = [0u8; 8];
        tail[..self.n].copy_from_slice(&self.buf[..self.n]);
        self.word(u64::from_le_bytes(tail));
        let len = self.len;
        self.word(len);
        self.h
    }
}

/// The file being written: it hashes what is appended in order, keeps the first `head` bytes apart (the header is
/// written last, so it cannot be hashed on the way) and fails the way a full card would, for the tests.
pub struct PartWriter {
    out: BufWriter<fs::File>,
    head_len: usize,
    head: Vec<u8>,
    pos: u64,
    end: u64,
    hasher: Hasher,
    written: u64,
    fail_after: Option<u64>,
}

impl Write for PartWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if let Some(limit) = self.fail_after {
            if self.written + buf.len() as u64 > limit {
                return Err(io::Error::new(io::ErrorKind::StorageFull, "the card is full (test)"));
            }
        }
        self.out.write_all(buf)?;
        let mut rest = buf;
        if (self.pos as usize) < self.head_len {
            let k = rest.len().min(self.head_len - self.pos as usize);
            let at = self.pos as usize;
            if self.head.len() < at + k {
                self.head.resize(at + k, 0);
            }
            self.head[at..at + k].copy_from_slice(&rest[..k]);
            self.pos += k as u64;
            rest = &rest[k..];
        }
        if !rest.is_empty() {
            if self.pos != self.end.max(self.head_len as u64) {
                return Err(io::Error::other("a write that is not an append (internal)"));
            }
            self.hasher.update(rest);
            self.pos += rest.len() as u64;
        }
        self.end = self.end.max(self.pos);
        self.written += buf.len() as u64;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

impl Seek for PartWriter {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let SeekFrom::Start(p) = to else { return Err(io::Error::other("only seeks from the start (internal)")) };
        self.pos = self.out.seek(SeekFrom::Start(p))?;
        Ok(self.pos)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Card

/// The SD card: a root folder, and every change made below it.
#[derive(Clone)]
pub struct Card {
    root: PathBuf,
    test: Rc<TestSettings>,
}

impl Card {
    pub fn new(root: &Path, test: TestSettings) -> Card {
        Card { root: root.to_path_buf(), test: Rc::new(test) }
    }

    pub fn changes(&self) -> u64 {
        CHANGES.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn tick(&self) {
        let n = CHANGES.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        if self.test.stop_after == Some(n) {
            stop();
        }
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        if rel.is_empty() { self.root.clone() } else { self.root.join(rel) }
    }

    pub fn list(&self, rel: &str) -> Vec<(String, bool)> {
        fsx::list(&self.path(rel)).unwrap_or_default()
    }

    pub fn is_file(&self, rel: &str) -> bool {
        fsx::is_file(&self.path(rel))
    }

    pub fn is_dir(&self, rel: &str) -> bool {
        fsx::is_dir(&self.path(rel))
    }

    pub fn len(&self, rel: &str) -> io::Result<u64> {
        fsx::len(&self.path(rel))
    }

    pub fn read(&self, rel: &str, limit: u64) -> io::Result<Vec<u8>> {
        fsx::read_limited(fs::File::open(self.path(rel))?, limit)
    }

    pub fn create_dir(&self, rel: &str) -> io::Result<()> {
        fsx::create_dir(&self.path(rel))?;
        self.tick();
        Ok(())
    }

    pub fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        fs::rename(self.path(from), self.path(to))?;
        self.tick();
        Ok(())
    }

    pub fn remove_file(&self, rel: &str) -> io::Result<()> {
        fs::remove_file(self.path(rel))?;
        self.tick();
        Ok(())
    }

    pub fn remove_dir(&self, rel: &str) -> io::Result<()> {
        fs::remove_dir(self.path(rel))?;
        self.tick();
        Ok(())
    }

    /// The flip of TestSettings::rot.
    fn rot(&self, rel: &str) -> io::Result<()> {
        if let Some(at) = self.test.rot {
            let mut file = fs::OpenOptions::new().read(true).write(true).open(self.path(rel))?;
            let mut b = [0u8];
            file.seek(SeekFrom::Start(at))?;
            if file.read(&mut b)? == 1 {
                file.seek(SeekFrom::Start(at))?;
                file.write_all(&[b[0] ^ 0xFF])?;
            }
        }
        Ok(())
    }

    /// Bytes the files of the card hold, for the size limit of the tests.
    fn used(&self) -> u64 {
        fn walk(card: &Card, rel: &str) -> u64 {
            card.list(rel).iter().map(|(n, d)| if *d { walk(card, &join(rel, n)) } else { card.len(&join(rel, n)).unwrap_or(0) }).sum()
        }
        walk(self, "")
    }

    /// Writes NAME.part: claims bytes (plus RESERVE when reserve is set), runs write, cuts the file to its length,
    /// syncs it and reads it back against the hash. head is how many bytes at its start write may patch afterwards.
    /// Returns the length. The file is left as NAME.part for the caller to rename; on a failure it is removed.
    pub fn write_part(&self, rel: &str, bytes: u64, reserve: bool, head: usize, write: &mut dyn FnMut(&mut PartWriter) -> Result<(), Fail>) -> Result<u64, Fail> {
        let part = format!("{rel}.part");
        let claim = bytes + if reserve { RESERVE } else { 0 };
        let s = &*self.test;
        if s.max_file.is_some_and(|m| claim > m) {
            return Err(Fail::NoRoom(format!("not enough free space (a file of {} MB does not fit)", mb(claim))));
        }
        if s.card_bytes.is_some_and(|c| self.used() + claim > c) {
            return Err(Fail::NoRoom(format!("not enough free space (needs {} MB plus {} MB to spare)", mb(bytes), mb(RESERVE))));
        }
        let file = fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(self.path(&part))?;
        self.tick();
        let result = (|| -> Result<u64, Fail> {
            file.set_len(claim).map_err(|e| Fail::NoRoom(format!("not enough free space ({e})")))?;
            let mut w = PartWriter {
                out: BufWriter::with_capacity(IO_BUFFER, file),
                head_len: head,
                head: vec![],
                pos: 0,
                end: 0,
                hasher: Hasher::new(),
                written: 0,
                fail_after: s.fail_after,
            };
            write(&mut w)?;
            w.out.flush()?;
            let (end, head_bytes, hash) = (w.end, std::mem::take(&mut w.head), std::mem::replace(&mut w.hasher, Hasher::new()).finish());
            let mut file = w.out.into_inner().map_err(|e| Fail::Bad(e.to_string()))?;
            file.set_len(end)?;
            if let (Some(at), true) = (s.corrupt, reserve) {
                if at < end {
                    let mut b = [0u8];
                    file.seek(SeekFrom::Start(at))?;
                    file.read_exact(&mut b)?;
                    file.seek(SeekFrom::Start(at))?;
                    file.write_all(&[b[0] ^ 0xFF])?;
                }
            }
            file.sync_all()?;
            file.seek(SeekFrom::Start(0))?;
            let mut got = vec![0u8; head_bytes.len()];
            file.read_exact(&mut got)?;
            let mut check = Hasher::new();
            let mut buf = vec![0u8; IO_BUFFER];
            loop {
                let n = file.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                check.update(&buf[..n]);
            }
            if got != head_bytes || check.finish() != hash {
                return Err(Fail::Bad(format!("{rel}: read back differently from what was written")));
            }
            Ok(end)
        })();
        match result {
            Ok(n) => {
                self.tick();
                Ok(n)
            }
            Err(e) => {
                if fs::remove_file(self.path(&part)).is_ok() {
                    self.tick();
                }
                Err(e)
            }
        }
    }

    /// A small file: NAME.part written and renamed. A claim of its own length only.
    pub fn write_small(&self, rel: &str, bytes: &[u8]) -> Result<(), Fail> {
        self.write_part(rel, bytes.len() as u64, false, 0, &mut |w| Ok(w.write_all(bytes)?))?;
        self.rename(&format!("{rel}.part"), rel)?;
        Ok(())
    }
}

pub fn join(a: &str, b: &str) -> String {
    match (a.is_empty(), b.is_empty()) {
        (true, _) => b.to_string(),
        (_, true) => a.to_string(),
        _ => format!("{a}/{b}"),
    }
}

fn stem_of(file: &str) -> &str {
    match file.rfind('.') {
        Some(i) if i > 0 => &file[..i],
        _ => file,
    }
}

fn has_ext(file: &str, ext: &str) -> bool {
    let tail = format!(".{ext}");
    file.len() > tail.len() && file.is_char_boundary(file.len() - tail.len()) && file[file.len() - tail.len()..].eq_ignore_ascii_case(&tail)
}

/// The version in the core's core.json (core.metadata.version), as three numbers.
pub fn core_version(card: &Card) -> Option<(u32, u32, u32)> {
    let text = card.read(CORE_JSON, MAX_JSON).ok()?;
    let v: serde_json::Value = serde_json::from_slice(text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&text)).ok()?;
    parse_version(v.pointer("/core/metadata/version")?.as_str()?)
}

fn parse_version(ver: &str) -> Option<(u32, u32, u32)> {
    let mut n = ver.trim().trim_start_matches('v').split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).map(|s| s.parse::<u32>().unwrap_or(0));
    Some((n.next()?, n.next().unwrap_or(0), n.next().unwrap_or(0)))
}

// ---------------------------------------------------------------------------------------------------------------
// The plan: what is on the card

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Originals {
    Keep,
    Replace,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Folder,
    Zip,
    Neo,
}

/// A game to compress.
#[derive(Clone, Debug)]
pub struct Job {
    pub kind: Kind,
    /// The folder, zip or .neo, below the card's root.
    pub rel: String,
    /// The set's name, for the settings.
    pub set: String,
    /// The name of the new file, without .mlz: the game's JSON name, so that its memory card stays the same one.
    pub name: String,
    /// The JSON file of that name, in the list or in the hidden folder.
    pub json: Option<String>,
    /// Why Replace leaves the originals and the JSON where they are, when it has to.
    pub keep: Option<String>,
    /// The files that go in Replace, below the card's root, and the folder that goes with them when it is empty.
    pub originals: Vec<String>,
    pub folder: Option<String>,
    /// Bytes of the regions, and of the files that go.
    pub raw: u64,
    pub orig_bytes: u64,
    /// The new file is there already.
    pub exists: bool,
}

#[derive(Default, Debug)]
pub struct Plan {
    pub jobs: Vec<Job>,
    /// Games that cannot be compressed, and games left for another reason, each with its reason.
    pub cannot: Vec<(String, String)>,
    pub left: Vec<(String, String)>,
}

/// What a compressed game is expected to take: a fixed ratio, shown as "about".
pub fn estimate(raw: u64) -> u64 {
    raw / 12 * 5
}

/// The folder a JSON names, when it is one name directly below common (lower case).
fn folder_of(data_path: &str) -> Option<String> {
    if data_path.starts_with('/') || data_path.contains('\\') || data_path.split('/').any(|c| c == "..") {
        return None;
    }
    let mut parts = data_path.split('/').filter(|c| !c.is_empty() && *c != ".");
    let one = parts.next()?;
    parts.next().is_none().then(|| one.to_lowercase())
}

/// A JSON and the files it loads, none when it is not an entry that Hide would judge.
type Named = (String, Vec<String>);

/// {folder (lower case): the JSON files that name it}, the list's first: a game's name is its JSON's.
fn json_names(card: &Card, list: &[(String, bool)], hidden: &[(String, bool)]) -> BTreeMap<String, Vec<Named>> {
    let mut found: BTreeMap<String, Vec<(bool, Named)>> = BTreeMap::new();
    let mut seen = vec![];
    for (hid, dir, entries) in [(false, LIST, list), (true, HIDDEN, hidden)] {
        let mut names: Vec<&String> = entries.iter().filter(|(n, d)| !d && !n.starts_with('.') && has_ext(n, "json")).map(|(n, _)| n).collect();
        names.sort_by_key(|n| n.to_lowercase());
        for n in names {
            if seen.contains(&n.to_lowercase()) {
                continue;
            }
            seen.push(n.to_lowercase());
            let Ok(buf) = card.read(&join(dir, n), MAX_JSON + 1) else { continue };
            let Ok(v) = serde_json::from_slice::<serde_json::Value>(&buf) else { continue };
            if let Some(key) = v["instance"]["data_path"].as_str().and_then(folder_of) {
                let slots = v["instance"]["data_slots"].as_array();
                let files = slots.and_then(|s| s.iter().map(|x| x["filename"].as_str().map(String::from)).collect()).unwrap_or_default();
                found.entry(key).or_default().push((hid, (n.clone(), files)));
            }
        }
    }
    found
        .into_iter()
        .map(|(k, mut v)| {
            v.sort_by_key(|(h, n)| (*h, n.0.to_lowercase()));
            (k, v.into_iter().map(|(_, n)| n).collect())
        })
        .collect()
}

/// Why the originals of a folder or a zip stay in Replace: what is there is not only, or not all of, this one game.
/// `files` are the folder's files or the zip's entries, without their folders.
fn keep_reason(kind: Kind, names: &[Named], files: &[&str]) -> Option<String> {
    if let Some((other, _)) = names.get(1) {
        return Some(format!("{other} names the same files too"));
    }
    // Hide's rule: a game is incomplete when a file its JSON loads is not there
    if let Some((json, loads)) = names.first() {
        if let Some(missing) = loads.iter().find(|l| !files.iter().any(|f| f.to_lowercase() == l.to_lowercase())) {
            return Some(format!("{json} loads {missing}, which is not there"));
        }
    }
    // a zip goes whole, so it must hold nothing but the game
    let other = files.iter().find(|f| !is_known(f)).filter(|_| kind == Kind::Zip)?;
    Some(format!("the zip holds more than the game's files ({other})"))
}

fn is_known(file: &str) -> bool {
    KNOWN.contains(&file.to_lowercase().as_str())
}

/// The search: the folders and zips of Assets/ng/common and the .neo files of the game list are looked at, and every
/// game is classified.
pub fn plan(card: &Card) -> Plan {
    let mut plan = Plan::default();
    let (list, hidden) = (card.list(LIST), card.list(HIDDEN));
    let jsons = json_names(card, &list, &hidden);
    let mut common = card.list(COMMON);
    common.sort_by_key(|(n, _)| n.to_lowercase());
    let mut found: Vec<Job> = vec![];
    // what a game found in common or in the list becomes: a job, or a line that says why not
    let mut add = |plan: &mut Plan, kind: Kind, rel: String, shown: String, set: String, game: Result<Game, String>, files: &[&str], originals: Vec<String>, folder: Option<String>| {
        let game = match game {
            Ok(g) => g,
            Err(why) => return plan.cannot.push((shown, why)),
        };
        let names = (kind != Kind::Neo).then(|| jsons.get(&set.to_lowercase())).flatten();
        let json = names.and_then(|v| v.first().map(|n| n.0.clone()));
        let from_json = json.as_deref().map(|j| stem_of(j).to_string()).filter(|n| !n.is_empty());
        // a .neo is listed by its file's name, and its memory card is named after that
        let own = (kind == Kind::Neo).then(|| set.clone()).or(from_json);
        let name = match own.map_or_else(|| settings::default_name(&set), Ok) {
            Ok(n) => n,
            Err(why) => return plan.cannot.push((shown, why)),
        };
        let orig_bytes = originals.iter().map(|f| card.len(f).unwrap_or(0)).sum();
        let keep = keep_reason(kind, names.map_or(&[][..], |v| &v[..]), files);
        found.push(Job { kind, rel, set, name, json, keep, originals, folder, raw: game.total(), orig_bytes, exists: false });
    };
    for (name, is_dir) in &common {
        if name.starts_with('.') {
            continue;
        }
        let rel = join(COMMON, name);
        if *is_dir {
            let files = card.list(&rel);
            if !files.iter().any(|(f, d)| !d && is_known(f)) {
                continue;
            }
            let game = source::folder_game(&card.path(&rel), name, &files);
            let originals = files.iter().filter(|(f, d)| !d && is_known(f)).map(|(f, _)| join(&rel, f)).collect();
            let inside: Vec<&str> = files.iter().filter(|(_, d)| !d).map(|(f, _)| f.as_str()).collect();
            add(&mut plan, Kind::Folder, rel.clone(), name.clone(), name.clone(), game, &inside, originals, Some(rel));
        } else if has_ext(name, "zip") {
            let path = card.path(&rel);
            let set = stem_of(name).to_string();
            match source::zip_entries(&path) {
                Err(why) => plan.cannot.push((name.clone(), why)),
                Ok(entries) => {
                    if entries.iter().any(|(e, _)| is_known(e.rsplit('/').next().unwrap_or(e))) {
                        let game = source::zip_game(&path, &set, &entries);
                        let inside: Vec<&str> = entries.iter().map(|(e, _)| e.rsplit('/').next().unwrap_or(e)).collect();
                        add(&mut plan, Kind::Zip, rel.clone(), name.clone(), set, game, &inside, vec![rel], None);
                    }
                }
            }
        }
    }
    let mut neos: Vec<&String> = list.iter().filter(|(n, d)| !d && !n.starts_with('.') && has_ext(n, "neo")).map(|(n, _)| n).collect();
    neos.sort_by_key(|n| n.to_lowercase());
    for n in neos {
        let rel = join(LIST, n);
        let set = stem_of(n).to_string();
        let game = source::neo_game(&card.path(&rel), &set);
        add(&mut plan, Kind::Neo, rel.clone(), n.clone(), set, game, &[], vec![rel], None);
    }
    // Two games with one name: the first is done, the second is named. A new file that is there already.
    let mut seen: Vec<(String, String)> = vec![];
    found.sort_by_key(|j| (j.name.to_lowercase(), j.rel.to_lowercase()));
    for mut job in found {
        let key = job.name.to_lowercase();
        if let Some((_, first)) = seen.iter().find(|(k, _)| *k == key) {
            plan.left.push((job.rel.clone(), format!("same name as {first}")));
            continue;
        }
        seen.push((key.clone(), job.rel.clone()));
        match list.iter().find(|(n, _)| n.to_lowercase() == format!("{key}.mlz")) {
            Some((n, true)) => {
                plan.left.push((job.rel.clone(), format!("{n} is a folder, so the new file cannot have its name")));
                continue;
            }
            Some(_) => job.exists = true,
            None => {}
        }
        plan.jobs.push(job);
    }
    plan
}

// ---------------------------------------------------------------------------------------------------------------
// Writing and checking one .mlz

pub trait Report {
    fn line(&mut self, text: &str);
}

impl<F: FnMut(&str)> Report for F {
    fn line(&mut self, text: &str) {
        self(text)
    }
}

/// The game of a job, read from the card now.
fn load(card: &Card, job: &Job) -> Result<Game, String> {
    let path = card.path(&job.rel);
    match job.kind {
        Kind::Folder => source::folder_game(&path, &job.set, &card.list(&job.rel)),
        Kind::Zip => {
            let entries = source::zip_entries(&path)?;
            source::zip_game(&path, &job.set, &entries)
        }
        Kind::Neo => source::neo_game(&path, &job.set),
    }
}

fn settings_of(game: &Game) -> Result<Settings, String> {
    let p_head = game.p_head().map_err(|e| e.to_string())?;
    settings::settings_for(&Facts { have: game.have.as_ref(), set: &game.set, ngh: game.ngh, name: &game.name, p_head: &p_head, p: game.len(P), s: game.len(S), v1: game.len(V1), v2: game.len(V2) })
}

/// The title in the header: the .neo's own, else the new file's name.
fn title_of(game: &Game, name: &str) -> Vec<u8> {
    let own: Vec<u8> = game.name.iter().take_while(|b| **b != 0).take(32).map(|b| if *b < 0x80 { *b } else { b'?' }).collect();
    if own.is_empty() { mlz::ascii_title(name) } else { own }
}

/// The largest the new file can be: the header and every region raw.
fn largest(sizes: &[u32; 6]) -> u64 {
    HEADER as u64 + sizes.iter().map(|n| *n as u64 + pad(*n as u64)).sum::<u64>()
}

fn raw_region(w: &mut PartWriter, src: &mut dyn Read, n: u64) -> Result<(), Fail> {
    let mut buf = vec![0u8; IO_BUFFER];
    let mut left = n;
    while left > 0 {
        let want = left.min(IO_BUFFER as u64) as usize;
        let k = read_full(src, &mut buf[..want])?;
        if k == 0 {
            return Err(Fail::Bad("a file is shorter than it was a moment ago".into()));
        }
        w.write_all(&buf[..k])?;
        left -= k as u64;
    }
    w.write_all(&vec![0u8; pad(n) as usize])?;
    Ok(())
}

/// Step 1 of a game: NAME.mlz.part written and read back. Returns its length and the settings it carries.
fn write_game(card: &Card, out: &str, game: &Game, name: &str) -> Result<(u64, Settings), Fail> {
    let sizes = game.sizes()?;
    let settings = settings_of(game)?;
    let title = title_of(game, name);
    let len = card.write_part(out, largest(&sizes), true, HEADER, &mut |w| {
        let mut stored = sizes;
        w.write_all(&vec![0u8; HEADER])?;
        for r in [P, S, M, V1, C] {
            let n = game.len(r);
            if r == V1 {
                let nv = n + game.len(V2);
                if nv == 0 {
                    continue;
                }
                match mlz::encode(&mut *game.open_v()?, nv)? {
                    Some(s) => {
                        w.write_all(&s)?;
                        w.write_all(&vec![0u8; pad(s.len() as u64) as usize])?;
                        (stored[V1], stored[V2]) = (s.len() as u32, 0);
                    }
                    None => {
                        raw_region(w, &mut *game.open(V1)?, n)?;
                        raw_region(w, &mut *game.open(V2)?, game.len(V2))?;
                    }
                }
            } else if n > 0 {
                if r == S || r == M {
                    raw_region(w, &mut *game.open(r)?, n)?;
                } else {
                    match mlz::encode(&mut *game.open(r)?, n)? {
                        Some(s) => {
                            w.write_all(&s)?;
                            w.write_all(&vec![0u8; pad(s.len() as u64) as usize])?;
                            stored[r] = s.len() as u32;
                        }
                        None => raw_region(w, &mut *game.open(r)?, n)?,
                    }
                }
            }
        }
        let head = mlz::header(&sizes, &stored, game.ngh, &title, &settings)?;
        w.seek(SeekFrom::Start(0))?;
        w.write_all(&head)?;
        Ok(())
    })?;
    Ok((len, settings))
}

/// Compares two streams byte by byte; Err says where they differ.
fn same(what: &str, file: &mut dyn Read, src: &mut dyn Read, n: u64) -> Result<(), String> {
    let (mut a, mut b) = (vec![0u8; IO_BUFFER], vec![0u8; IO_BUFFER]);
    let mut at = 0u64;
    while at < n {
        let k = (n - at).min(IO_BUFFER as u64) as usize;
        let x = read_full(file, &mut a[..k]).map_err(|e| format!("{what}: {e}"))?;
        let y = read_full(src, &mut b[..k]).map_err(|e| format!("{what}: its source cannot be read again: {e}"))?;
        if x < k {
            return Err(format!("{what}: ends before its data"));
        }
        if y < k {
            return Err(format!("{what}: the source is shorter than it was"));
        }
        if let Some(i) = (0..k).find(|i| a[*i] != b[*i]) {
            return Err(format!("{what}: differs from the source at byte {}", at + i as u64));
        }
        at += k as u64;
    }
    Ok(())
}

fn io_text(e: io::Error) -> String {
    e.to_string()
}

/// Reads an .mlz as the core would, region by region, and compares what it holds with the game's files. `must` are
/// the settings it has to carry, when they matter.
pub fn verify(card: &Card, rel: &str, game: &Game, must: Option<&Settings>) -> Result<(), String> {
    let path = card.path(rel);
    let mut f = fs::File::open(&path).map_err(io_text)?;
    let len = f.seek(SeekFrom::End(0)).map_err(io_text)?;
    f.seek(SeekFrom::Start(0)).map_err(io_text)?;
    let mut head = vec![0u8; HEADER];
    if read_full(&mut f, &mut head).map_err(io_text)? < HEADER || head[..4] != *b"MLZC" {
        return Err("not an .mlz".into());
    }
    let sizes = game.sizes()?;
    if (0..6).any(|i| u32::from_le_bytes(head[4 + 4 * i..8 + 4 * i].try_into().unwrap()) != sizes[i]) {
        return Err("its regions are not the sizes of the game's files".into());
    }
    let (stored, settings) = mlz::read_block(&head)?.ok_or("no settings block")?;
    if must.is_some_and(|m| settings != *m) {
        return Err("its settings are not the ones the game has".into());
    }
    let raw_v = stored[V1] == sizes[V1] && stored[V2] == sizes[V2];
    if !raw_v && stored[V2] != 0 {
        return Err("the stream of V1 and V2 has a stored size for V2".into());
    }
    if HEADER as u64 + stored.iter().map(|n| *n as u64 + pad(*n as u64)).sum::<u64>() != len {
        return Err("its size does not match its header".into());
    }
    let mut at = HEADER as u64;
    for r in 0..6 {
        let (n, region) = (stored[r] as u64, format!("region {}", mlz::REGION_NAMES[r]));
        let mut part = fs::File::open(&path).map_err(io_text)?;
        part.seek(SeekFrom::Start(at)).map_err(io_text)?;
        let mut data = part.take(n);
        if stored[r] == sizes[r] && (r != V1 && r != V2 || raw_v) {
            same(&region, &mut data, &mut *game.open(r).map_err(io_text)?, n)?;
        } else if r == S || r == M {
            return Err("S and M are raw".into());
        } else if r == V2 {
            continue;
        } else if r == V1 {
            let both = sizes[V1] as u64 + sizes[V2] as u64;
            same(&region, &mut mlz::decoder(&mut data, both).map_err(io_text)?, &mut *game.open_v().map_err(io_text)?, both)?;
        } else if sizes[r] == 0 {
            return Err("a stream for an empty region".into());
        } else {
            same(&region, &mut mlz::decoder(&mut data, sizes[r] as u64).map_err(io_text)?, &mut *game.open(r).map_err(io_text)?, sizes[r] as u64)?;
        }
        let mut z = fs::File::open(&path).map_err(io_text)?;
        z.seek(SeekFrom::Start(at + n)).map_err(io_text)?;
        let mut zeros = vec![0u8; pad(n) as usize];
        if read_full(&mut z, &mut zeros).map_err(io_text)? < zeros.len() || zeros.iter().any(|b| *b != 0) {
            return Err(format!("{region}: its padding is not zeros"));
        }
        at += n + pad(n);
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// The journal

/// What a game whose new file is whole and verified needs to be finished. It is written as NAME.job.part and renamed,
/// so it is whole or absent.
#[derive(Clone, Debug, PartialEq)]
struct Journal {
    name: String,
    /// The JSON to hide, "" when there is none; the files to delete, and the folder that goes when it is empty.
    json: String,
    originals: Vec<String>,
    folder: String,
}

impl Journal {
    fn to_text(&self) -> String {
        serde_json::json!({"v": 1, "name": self.name, "json": self.json, "originals": self.originals, "folder": self.folder}).to_string()
    }

    fn parse(bytes: &[u8]) -> Option<Journal> {
        let v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
        let text = |k: &str| v.get(k)?.as_str().map(String::from);
        if v.get("v")?.as_u64()? != 1 {
            return None;
        }
        let originals = v.get("originals")?.as_array()?.iter().map(|x| x.as_str().map(String::from)).collect::<Option<Vec<_>>>()?;
        let (name, json, folder) = (text("name")?, text("json")?, text("folder")?);
        if name.is_empty() || name.contains(['/', '\\']) || json.contains(['/', '\\']) {
            return None;
        }
        // a journal only ever names files below common or the game list, and a folder of one of them
        let inside = |p: &String| p.starts_with(&format!("{COMMON}/")) || p.starts_with(&format!("{LIST}/"));
        if !originals.iter().all(inside) || !(folder.is_empty() || inside(&folder)) || originals.iter().chain([&folder]).any(|p| p.split('/').any(|c| c == "..")) {
            return None;
        }
        Some(Journal { name, json, originals, folder })
    }

    fn data(&self) -> String {
        join(LIST, &format!("{}.mlz", self.name))
    }

    fn file(&self) -> String {
        join(LIST, &format!("{}.job", self.name))
    }
}

/// Step 4, and what finishing it again does: the verified .part gets its name, the JSON moves to the hidden folder,
/// the originals go, the journal goes. A thing that is not there any more is already done.
fn finish(card: &Card, j: &Journal) -> Result<(), Fail> {
    let (data, part) = (j.data(), format!("{}.part", j.data()));
    if card.is_file(&part) {
        card.rename(&part, &data)?;
    }
    if !card.is_file(&data) {
        return Err(Fail::Bad(format!("{}: the journal is there but the new file is not: left alone", j.name)));
    }
    if !j.json.is_empty() && card.is_file(&join(LIST, &j.json)) {
        if !card.is_dir(HIDDEN) {
            card.create_dir(HIDDEN)?;
        }
        if card.is_file(&join(HIDDEN, &j.json)) {
            card.remove_file(&join(HIDDEN, &j.json))?;
        }
        card.rename(&join(LIST, &j.json), &join(HIDDEN, &j.json))?;
    }
    for f in &j.originals {
        if card.is_file(f) {
            card.remove_file(f)?;
        }
    }
    if !j.folder.is_empty() && card.is_dir(&j.folder) && card.list(&j.folder).is_empty() {
        card.remove_dir(&j.folder)?;
    }
    card.remove_file(&j.file())?;
    Ok(())
}

/// Finishes the games a stopped run left: a journal on the card is finished, then the .part files nothing owns are
/// removed.
pub fn resume(card: &Card, report: &mut dyn Report) {
    let mut keep: Vec<String> = vec![];
    let mut entries = card.list(LIST);
    entries.sort();
    for (n, d) in &entries {
        if *d || n.starts_with('.') || !has_ext(n, "job") {
            continue;
        }
        let Some(j) = card.read(&join(LIST, n), MAX_JSON).ok().and_then(|b| Journal::parse(&b)) else {
            report.line(&format!("Problem: {n}: a journal that cannot be read; its files are left alone"));
            keep.push(stem_of(n).to_lowercase());
            continue;
        };
        match finish(card, &j) {
            Ok(()) => report.line(&format!("Finished {} that an earlier run left part-way", j.name)),
            Err(e) => {
                report.line(&format!("Problem: {e}"));
                keep.push(j.name.to_lowercase());
            }
        }
    }
    let mut stray = 0;
    for (n, d) in card.list(LIST) {
        let low = n.to_lowercase();
        let owner = low.strip_suffix(".mlz.part").or_else(|| low.strip_suffix(".job.part"));
        if !d && owner.is_some_and(|o| !keep.iter().any(|k| k == o)) && card.remove_file(&join(LIST, &n)).is_ok() {
            stray += 1;
        }
    }
    if stray > 0 {
        report.line(&format!("Removed {stray} unfinished file(s) from an earlier run that was stopped part-way."));
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Run

#[derive(Default, Debug)]
pub struct Totals {
    pub compressed: usize,
    pub skipped: usize,
    pub problems: usize,
    /// Bytes of the new files, and of the originals they came from.
    pub bytes_out: u64,
    pub bytes_in: u64,
}

enum Outcome {
    Done(u64),
    Skipped(String),
    Problem(String),
}

fn remove_part(card: &Card, out: &str) {
    let part = format!("{out}.part");
    if card.is_file(&part) {
        let _ = card.remove_file(&part);
    }
}

fn run_job(card: &Card, job: &Job, originals: Originals) -> Outcome {
    let out = join(LIST, &format!("{}.mlz", job.name));
    let mode = if job.keep.is_some() { Originals::Keep } else { originals };
    let game = match load(card, job) {
        Ok(g) => g,
        Err(e) => return Outcome::Problem(e),
    };
    let json = if mode == Originals::Replace { job.json.clone().unwrap_or_default() } else { String::new() };
    let journal = Journal { name: job.name.clone(), json, originals: job.originals.clone(), folder: job.folder.clone().unwrap_or_default() };
    let commit = |len: u64| -> Outcome {
        if let Err(e) = card.write_small(&journal.file(), journal.to_text().as_bytes()) {
            remove_part(card, &out);
            return Outcome::Problem(e.to_string());
        }
        match finish(card, &journal) {
            Ok(()) => Outcome::Done(len),
            Err(e) => Outcome::Problem(format!("{e}; the next run finishes it")),
        }
    };
    if job.exists {
        if mode == Originals::Keep {
            return Outcome::Skipped(format!("{}.mlz is already there", job.name));
        }
        remove_part(card, &out); // a .part a journal could not account for must not replace the file that is checked
        // Replace: the file that is there has to be this game before the originals go
        // with the settings this plugin would write: a file without them is not one to delete the originals for
        let must = match settings_of(&game) {
            Ok(s) => s,
            Err(why) => return Outcome::Problem(why),
        };
        return match verify(card, &out, &game, Some(&must)) {
            Ok(()) => commit(card.len(&out).unwrap_or(0)),
            Err(why) => Outcome::Problem(format!("{}.mlz is there but is not this game ({why}): the originals stay", job.name)),
        };
    }
    let (len, settings) = match write_game(card, &out, &game, &job.name) {
        Ok(x) => x,
        Err(Fail::Bad(e)) => {
            remove_part(card, &out);
            return Outcome::Problem(e);
        }
        Err(Fail::NoRoom(why)) => {
            remove_part(card, &out);
            return Outcome::Skipped(format!("{why}{}", if mode == Originals::Replace { ": nothing was deleted" } else { "" }));
        }
    };
    if let Err(e) = card.rot(&format!("{out}.part")) {
        return Outcome::Problem(e.to_string());
    }
    if let Err(why) = verify(card, &format!("{out}.part"), &game, Some(&settings)) {
        remove_part(card, &out);
        return Outcome::Problem(format!("{}.mlz does not read back as the game: {why}", job.name));
    }
    if mode == Originals::Keep {
        return match card.rename(&format!("{out}.part"), &out) {
            Ok(()) => Outcome::Done(len),
            Err(e) => {
                remove_part(card, &out);
                Outcome::Problem(e.to_string())
            }
        };
    }
    commit(len)
}

/// Compresses the games of the plan, one at a time.
pub fn run(card: &Card, plan: &Plan, originals: Originals, report: &mut dyn Report) -> Totals {
    let mut t = Totals::default();
    for job in &plan.jobs {
        report.line(&format!("{}: {} to compress", job.name, size(job.raw)));
        match run_job(card, job, originals) {
            Outcome::Done(bytes) => {
                t.compressed += 1;
                t.bytes_out += bytes;
                t.bytes_in += job.raw;
                report.line(&format!("  done: {}, from {}", size(bytes), size(job.raw)));
            }
            Outcome::Skipped(why) => {
                t.skipped += 1;
                report.line(&format!("  skipped: {why}"));
            }
            Outcome::Problem(why) => {
                t.problems += 1;
                report.line(&format!("  problem: {why}"));
            }
        }
        if let (Some(why), Originals::Replace) = (&job.keep, originals) {
            report.line(&format!("  {why}: the originals and the JSON stay"));
        }
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_does_not_depend_on_how_the_bytes_were_cut() {
        let data: Vec<u8> = (0..1000u32).map(|i| (i * 7 + i / 13) as u8).collect();
        let whole = {
            let mut h = Hasher::new();
            h.update(&data);
            h.finish()
        };
        for cut in [1usize, 3, 7, 8, 9, 64, 999] {
            let mut h = Hasher::new();
            for c in data.chunks(cut) {
                h.update(c);
            }
            assert_eq!(h.finish(), whole, "cut {cut}");
        }
        let mut other = data.clone();
        other[500] ^= 1;
        let mut h = Hasher::new();
        h.update(&other);
        assert_ne!(h.finish(), whole);
    }

    #[test]
    fn a_journal_reads_back_and_a_damaged_one_does_not() {
        let j = Journal {
            name: "Game A".into(),
            json: "Game A.json".into(),
            originals: vec![format!("{COMMON}/a/prom"), format!("{COMMON}/a/crom0")],
            folder: format!("{COMMON}/a"),
        };
        assert_eq!(Journal::parse(j.to_text().as_bytes()), Some(j.clone()));
        let text = j.to_text();
        for cut in [0, 1, text.len() / 2, text.len() - 1] {
            assert_eq!(Journal::parse(&text.as_bytes()[..cut]), None, "cut {cut}");
        }
        assert_eq!(Journal::parse(br#"{"v":2}"#), None);
        assert_eq!(Journal::parse(text.replace("Game A\"", "../x\"").as_bytes()), None);
        assert_eq!(Journal::parse(text.replace("Assets/ng/common/a/prom", "Saves/x").as_bytes()), None);
        assert_eq!(Journal::parse(text.replace("common/a/prom", "common/../../x").as_bytes()), None);
    }

    #[test]
    fn data_paths_sizes_and_versions() {
        assert_eq!(folder_of("KOF99"), Some("kof99".into()));
        assert_eq!(folder_of("./a/"), Some("a".into()));
        for bad in ["", "a/b", "../a", "/a", "a\\b", ".."] {
            assert_eq!(folder_of(bad), None, "{bad:?}");
        }
        assert_eq!(size(310 << 20), "310 MB");
        assert_eq!(size(3 << 29), "1.5 GB");
        assert_eq!(parse_version("v0.6.2"), Some((0, 6, 2)));
        assert_eq!(parse_version("0.7"), Some((0, 7, 0)));
        assert_eq!(parse_version("x"), None);
    }
}
