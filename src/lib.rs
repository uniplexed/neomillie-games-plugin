// SPDX-License-Identifier: GPL-3.0-or-later
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.

//! Pocket plugin that lists only the NeoMillie cartridge games whose files are on the SD card.
//!
//! The core's zip puts one instance JSON per supported game in Assets/ng/uniplexed.NeoMillie/, and the Pocket lists
//! them all. This moves the JSON of every game whose folder in Assets/ng/common/ lacks a file to
//! uniplexed-NeoMillie-hidden/ at the card's root, and moves back the ones whose files are now there. Version 0.6.1
//! kept clone sets, and their memory cards in Saves/ng/{core}/, in an _alternatives/ subfolder: this moves them up to
//! the single list, dropping a JSON already there and leaving a card whose name is taken. It is a port of the core's
//! uniplexed-NeoMillie-games.py and shares its hidden folder, so either can undo the other.

pub mod compress;
pub mod fsx;
pub mod games;
pub mod menu;
pub mod mlz;
pub mod settings;
pub mod source;

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

// pupdate's WASI runtime panics when it converts a file time before 1970, and the Pocket leaves the last-access time
// of the files it writes (memory cards, their folders) at 0, which reads as 1601. So this code never asks for a file's
// metadata: no exists, is_file, is_dir, create_dir_all or fs::read (which stats for a size hint). It lists folders
// instead, and readdir entries carry no times. On wasm every access to the card is a WASI call made in mod card, none
// through std::fs, and tests/wasm_imports.py fails if the module imports a call that returns file times. Names compare
// case-insensitively, as on the Pocket's exFAT card.
//
// Both hosts' runtimes answer every fd_readdir call by walking the whole folder from its start and looking up each
// entry, and std's read_dir asks in small pieces, so its cost grows with the square of the folder's size. On wasm
// card::read_names asks for a folder in one call, and sync lists each of the big folders once and follows its own
// moves in memory.

const CORE: &str = "uniplexed.NeoMillie";
const HIDDEN: &str = "uniplexed-NeoMillie-hidden";
const ALT: &str = "_alternatives"; // 0.6.1 subfolder for clone sets, now merged into the main list
const COMMON: &str = "Assets/ng/common";

pub const HIDE: &str = "Hide games that are not on the card";
pub const SHOW_ALL: &str = "Show every game";
pub const EXIT: &str = "Exit";

/// What an answer from the host asks for: Some(show_all) to run, None to leave the card alone.
pub fn action(name: &str, value: &str) -> Option<bool> {
    match (name, value) {
        ("menu", HIDE) => Some(false),
        ("menu", SHOW_ALL) => Some(true),
        _ => None,
    }
}

/// A folder's entries: lower-case name to (name, is folder).
type Dir = BTreeMap<String, (String, bool)>;

/// The reads of the card as std makes them, for the native build the tests use.
#[cfg(not(target_arch = "wasm32"))]
mod card {
    use super::*;
    use std::fs;
    use std::io::Read;

    pub fn read_names(dir: &Path, _keep: bool) -> io::Result<Vec<(String, bool)>> {
        let mut v = vec![];
        for e in fs::read_dir(dir)? {
            let e = e?;
            v.push((e.file_name().to_string_lossy().into_owned(), e.file_type()?.is_dir()));
        }
        Ok(v)
    }

    pub fn read(file: &Path) -> io::Result<Vec<u8>> {
        let mut buf = vec![];
        fs::File::open(file)?.take(MAX_JSON as u64 + 1).read_to_end(&mut buf)?;
        Ok(buf)
    }

    pub fn close_kept() {}

    pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)
    }

    pub fn remove_file(file: &Path) -> io::Result<()> {
        fs::remove_file(file)
    }

    pub fn create_dir(dir: &Path) -> io::Result<()> {
        fs::create_dir(dir)
    }

    pub fn remove_dir(dir: &Path) -> io::Result<()> {
        fs::remove_dir(dir)
    }
}

/// The reads of the card through WASI calls of our own. A folder is listed in one fd_readdir call, with a buffer that
/// grows until the listing fits. The big folders stay open, and what is in them is opened from there: the hosts walk
/// a path one name at a time, with several calls to the card for each.
#[cfg(target_arch = "wasm32")]
mod card {
    use super::*;
    use std::cell::RefCell;

    thread_local! {
        /// Open folders, by path: the ones the host shares, then the ones kept.
        static OPEN: RefCell<Vec<(String, u32)>> = RefCell::new(shared());
        static SHARED: usize = OPEN.with_borrow(|open| open.len());
    }

    /// Closes the folders kept open, at the end of a run.
    pub fn close_kept() {
        let shared = SHARED.with(|n| *n);
        OPEN.with_borrow_mut(|open| {
            for (_, fd) in open.drain(shared.min(open.len())..) {
                let _ = unsafe { wasi::fd_close(fd) };
            }
        });
    }

    fn os(e: wasi::Errno) -> io::Error {
        io::Error::from_raw_os_error(e.raw() as i32)
    }

    fn shared() -> Vec<(String, u32)> {
        let mut v = vec![];
        for fd in 3.. {
            let Ok(stat) = (unsafe { wasi::fd_prestat_get(fd) }) else { break };
            let mut name = vec![0u8; unsafe { stat.u.dir.pr_name_len }];
            if unsafe { wasi::fd_prestat_dir_name(fd, name.as_mut_ptr(), name.len()) }.is_ok() {
                v.push((String::from_utf8_lossy(&name).trim_matches(['/', '\0']).to_string(), fd));
            }
        }
        v
    }

    fn text(path: &Path) -> String {
        path.to_string_lossy().replace('\\', "/")
    }

    /// The open folder nearest to path, and the rest of the path from it.
    fn from_open(path: &str) -> io::Result<(u32, String)> {
        OPEN.with_borrow(|open| {
            open.iter()
                .filter_map(|(dir, fd)| match path.strip_prefix(dir.as_str())? {
                    "" => Some((dir.len(), *fd, ".".to_string())),
                    rest => Some((dir.len(), *fd, rest.strip_prefix('/')?.to_string())),
                })
                .max()
                .map(|(_, fd, rest)| (fd, rest))
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "not in a folder the host shares"))
        })
    }

    pub fn read_names(dir: &Path, keep: bool) -> io::Result<Vec<(String, bool)>> {
        SHARED.with(|_| ()); // counts the host's folders before one is kept
        let path = text(dir);
        let (base, rel) = from_open(&path)?;
        let follow = wasi::LOOKUPFLAGS_SYMLINK_FOLLOW;
        let rights = wasi::RIGHTS_FD_READDIR | wasi::RIGHTS_PATH_OPEN | wasi::RIGHTS_FD_READ;
        let fd = unsafe { wasi::path_open(base, follow, &rel, wasi::OFLAGS_DIRECTORY, rights, rights, 0) }.map_err(os)?;
        let mut buf = vec![0u8; 1 << 16];
        let used = loop {
            match unsafe { wasi::fd_readdir(fd, buf.as_mut_ptr(), buf.len(), 0) } {
                Ok(n) if n < buf.len() => break Ok(n),
                Ok(_) => buf.resize(buf.len() * 4, 0), // a full buffer means the listing was cut: ask again, from 0
                Err(e) => break Err(os(e)),
            }
        };
        if keep && used.is_ok() {
            OPEN.with_borrow_mut(|open| open.push((path, fd)));
        } else {
            let _ = unsafe { wasi::fd_close(fd) };
        }
        let buf = &buf[..used?];
        let (mut v, mut at) = (vec![], 0);
        // a dirent is d_next u64, d_ino u64, d_namlen u32, d_type u8 and padding to 24 bytes, then the name
        while at + 24 <= buf.len() {
            let len = u32::from_le_bytes(buf[at + 16..at + 20].try_into().unwrap()) as usize;
            if at + 24 + len > buf.len() {
                break;
            }
            let name = String::from_utf8_lossy(&buf[at + 24..at + 24 + len]).into_owned();
            if name != "." && name != ".." {
                v.push((name, buf[at + 20] == wasi::FILETYPE_DIRECTORY.raw()));
            }
            at += 24 + len;
        }
        Ok(v)
    }

    /// A file's bytes, up to one more than MAX_JSON. Not fs::read, which asks for the file's metadata.
    pub fn read(file: &Path) -> io::Result<Vec<u8>> {
        let (base, rel) = from_open(&text(file))?;
        let follow = wasi::LOOKUPFLAGS_SYMLINK_FOLLOW;
        let fd = unsafe { wasi::path_open(base, follow, &rel, 0, wasi::RIGHTS_FD_READ, 0, 0) }.map_err(os)?;
        let mut buf = vec![0u8; 1 << 14];
        let mut len = 0;
        let r = loop {
            let iov = wasi::Iovec { buf: buf[len..].as_mut_ptr(), buf_len: buf.len() - len };
            match unsafe { wasi::fd_read(fd, &[iov]) } {
                Ok(0) => break Ok(()),
                Ok(n) => {
                    len += n;
                    if len > MAX_JSON {
                        break Ok(());
                    }
                    if len == buf.len() {
                        buf.resize((buf.len() * 4).min(MAX_JSON + 1), 0);
                    }
                }
                Err(e) => break Err(os(e)),
            }
        };
        let _ = unsafe { wasi::fd_close(fd) };
        buf.truncate(len);
        r.map(|()| buf)
    }

    pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
        let ((a, from), (b, to)) = (from_open(&text(from))?, from_open(&text(to))?);
        unsafe { wasi::path_rename(a, &from, b, &to) }.map_err(os)
    }

    pub fn remove_file(file: &Path) -> io::Result<()> {
        let (base, rel) = from_open(&text(file))?;
        unsafe { wasi::path_unlink_file(base, &rel) }.map_err(os)
    }

    pub fn create_dir(dir: &Path) -> io::Result<()> {
        let (base, rel) = from_open(&text(dir))?;
        unsafe { wasi::path_create_directory(base, &rel) }.map_err(os)
    }

    /// Removes an empty folder, closing it first if it was kept open.
    pub fn remove_dir(dir: &Path) -> io::Result<()> {
        let path = text(dir);
        OPEN.with_borrow_mut(|open| {
            if let Some(i) = open.iter().position(|(d, _)| *d == path) {
                let _ = unsafe { wasi::fd_close(open.remove(i).1) };
            }
        });
        let (base, rel) = from_open(&path)?;
        unsafe { wasi::path_remove_directory(base, &rel) }.map_err(os)
    }
}

const MAX_JSON: usize = 1 << 20; // a larger JSON is not read as a game entry; an instance JSON is far smaller

/// The entries of dir; None when it does not exist.
fn list(dir: &Path) -> io::Result<Option<Dir>> {
    list_as(dir, false)
}

/// The same for one of the big folders, which stays open for what is read from it later.
fn list_kept(dir: &Path) -> io::Result<Option<Dir>> {
    list_as(dir, true)
}

fn list_as(dir: &Path, keep: bool) -> io::Result<Option<Dir>> {
    match card::read_names(dir, keep) {
        Ok(v) => Ok(Some(v.into_iter().map(|(n, d)| (n.to_lowercase(), (n, d))).collect())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Names of the .json files in dir, leaving out dot files such as macOS's ._ companions.
fn jsons(dir: &Dir) -> Vec<String> {
    let is_json = |n: &str| !n.starts_with('.') && n.to_lowercase().ends_with(".json");
    dir.values().filter(|(n, d)| !d && is_json(n)).map(|(n, _)| n.clone()).collect()
}

/// What a run found, for its last line. A Hide pass counts games; a Show pass counts JSON files, which it does not
/// read.
#[derive(Debug, Default, PartialEq)]
pub struct Summary {
    pub shown: usize,
    pub hidden: usize,
    pub other: usize,
    pub problems: usize,
}

/// The last line a run prints.
pub fn summary_line(show_all: bool, s: &Summary) -> String {
    let mut line = if show_all {
        format!("{} JSON files in the list, {} left in {HIDDEN}", s.shown, s.hidden)
    } else {
        format!("{} games in the list, {} hidden in {HIDDEN}", s.shown, s.hidden)
    };
    if s.other > 0 {
        line += &format!(", {} files that are not game entries left as they are", s.other);
    }
    if s.problems > 0 {
        line += &format!(", {} problem{}", s.problems, if s.problems == 1 { "" } else { "s" });
    }
    line
}

/// Counts the changes made to the card, so that the tests can stop a run after any of them (examples/sync.rs).
#[cfg(not(target_arch = "wasm32"))]
pub static CHANGES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
#[cfg(not(target_arch = "wasm32"))]
pub static STOP_AFTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);

enum Game {
    Complete,
    Incomplete,
    NotAnEntry,
    Problem,
}

struct Run<'a> {
    out: &'a mut dyn FnMut(&str),
    problems: usize,
    checked: usize,
    total: usize,
    common: PathBuf,
    games: Option<Option<Dir>>, // the listing of common, read when the first game needs it
}

impl Run<'_> {
    fn problem(&mut self, path: &Path, what: &str) {
        self.problems += 1;
        (self.out)(&format!("Problem: {}: {what}", path.display()));
    }

    /// One change to the card; when it fails, a line names the path and the run goes on.
    fn change(&mut self, path: &Path, what: &str, r: io::Result<()>) -> bool {
        match r {
            Ok(()) => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    use std::sync::atomic::Ordering::Relaxed;
                    if CHANGES.fetch_add(1, Relaxed) + 1 >= STOP_AFTER.load(Relaxed) {
                        std::process::exit(99);
                    }
                }
                true
            }
            Err(e) => {
                self.problem(path, &format!("{what}: {e}"));
                false
            }
        }
    }

    fn rename(&mut self, from: &Path, to: &Path) -> bool {
        self.change(from, &format!("could not be moved to {}", to.display()), card::rename(from, to))
    }

    fn remove(&mut self, file: &Path) -> bool {
        self.change(file, "could not be removed", card::remove_file(file))
    }

    /// The entries of dir, None when it is not there; a folder that cannot be listed is a problem and reads as absent.
    fn list(&mut self, dir: &Path) -> Option<Dir> {
        list(dir).unwrap_or_else(|e| {
            self.problem(dir, &format!("could not be listed: {e}"));
            None
        })
    }

    fn progress(&mut self) {
        self.checked += 1;
        if self.checked % 25 == 0 {
            (self.out)(&format!("{} of {} checked", self.checked, self.total));
        }
    }

    /// The entries of the folder data_path names under common, None when it is not there. The path is followed
    /// through the listings, one name at a time and without case, so the answer does not depend on how the host
    /// resolves paths; one that would leave common or that goes through a file is an error with its reason.
    fn game_folder(&mut self, data_path: &str) -> Result<Option<Dir>, String> {
        if data_path.starts_with('/') || data_path.contains('\\') || data_path.split('/').any(|c| c == "..") {
            return Err(format!("its data_path, {data_path:?}, is not a folder in {COMMON}"));
        }
        let common = match self.games.take() {
            Some(c) => c,
            None => list_kept(&self.common).map_err(|e| format!("{COMMON} could not be listed: {e}"))?,
        };
        let common = self.games.insert(common);
        let Some(common) = common.as_ref() else { return Ok(None) };
        let (mut dir, mut at): (Option<Dir>, _) = (None, self.common.clone());
        for c in data_path.split('/').filter(|c| !c.is_empty() && *c != ".") {
            match dir.as_ref().unwrap_or(common).get(&c.to_lowercase()) {
                None => return Ok(None),
                Some((_, false)) => return Err(format!("its data_path, {data_path:?}, names a file, not a folder")),
                Some((name, true)) => {
                    at.push(name);
                    match list(&at).map_err(|e| format!("{} could not be listed: {e}", at.display()))? {
                        None => return Ok(None),
                        d => dir = d,
                    }
                }
            }
        }
        Ok(Some(dir.unwrap_or_else(|| common.clone())))
    }

    /// Whether every file the instance JSON loads is in its folder.
    fn check(&mut self, json: &Path) -> Game {
        self.progress();
        let buf = match card::read(json) {
            Ok(buf) => buf,
            Err(e) => {
                self.problem(json, &format!("could not be read: {e}"));
                return Game::Problem;
            }
        };
        if buf.len() > MAX_JSON {
            return Game::NotAnEntry;
        }
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&buf) else { return Game::NotAnEntry };
        let inst = &v["instance"];
        let (Some(path), Some(slots)) = (inst["data_path"].as_str(), inst["data_slots"].as_array()) else {
            return Game::NotAnEntry;
        };
        let Some(files) = slots.iter().map(|s| s["filename"].as_str()).collect::<Option<Vec<_>>>() else {
            return Game::NotAnEntry;
        };
        match self.game_folder(path) {
            Err(why) => {
                self.problem(json, &why);
                Game::Problem
            }
            Ok(have) => {
                let have = have.unwrap_or_default();
                // a folder with a file's name is not that file
                if files.iter().all(|f| matches!(have.get(&f.to_lowercase()), Some((_, false)))) {
                    Game::Complete
                } else {
                    Game::Incomplete
                }
            }
        }
    }

    /// Moves the JSONs that 0.6.1 put in base/_alternatives/ up to base, dropping those already there.
    fn flatten(&mut self, base: &Path, top: &mut Dir) {
        if !matches!(top.get(ALT), Some((_, true))) {
            return;
        }
        let alt_dir = base.join(ALT);
        let Some(mut alt) = self.list(&alt_dir) else { return };
        for n in jsons(&alt) {
            let (key, from) = (n.to_lowercase(), alt_dir.join(&n));
            let done = match top.get(&key) {
                Some((_, false)) => self.remove(&from),
                Some((_, true)) => {
                    self.problem(&from, "a folder has its name in the list, so it stays");
                    false
                }
                None => self.rename(&from, &base.join(&n)) && top.insert(key.clone(), (n, false)).is_none(),
            };
            if done {
                alt.remove(&key);
            }
        }
        self.remove_if_empty(&alt_dir, &alt, top);
    }

    fn remove_if_empty(&mut self, dir: &Path, entries: &Dir, parent: &mut Dir) {
        if !entries.is_empty() {
            return;
        }
        if self.change(dir, "could not be removed", card::remove_dir(dir)) {
            parent.remove(&dir.file_name().unwrap().to_string_lossy().to_lowercase());
        }
    }
}

/// Moves each JSON to where it belongs and says what it did through out, one line per call. Every move is one rename,
/// so a plugin stopped half way leaves each JSON whole, in one folder or the other. Only a card without the core's
/// list ends the run with an error; anything else odd is a line and the run goes on.
pub fn sync(sd: &Path, show_all: bool, out: &mut dyn FnMut(&str)) -> io::Result<Summary> {
    let r = sync_card(sd, show_all, out);
    card::close_kept(); // a host may keep the plugin loaded: leave no folder of the card open
    r
}

fn sync_card(sd: &Path, show_all: bool, out: &mut dyn FnMut(&str)) -> io::Result<Summary> {
    let ng = sd.join("Assets/ng");
    let in_ng = list(&ng).ok().flatten().unwrap_or_default();
    let core = in_ng.get(&CORE.to_lowercase()).map_or(CORE, |(name, _)| name);
    let (shown, hidden) = (ng.join(core), sd.join(HIDDEN));
    let Some(mut list_now) = list_kept(&shown).ok().flatten() else {
        return Err(io::Error::new(io::ErrorKind::NotFound, format!("{} is not on the card", shown.display())));
    };
    // without a folder named common no game has its files; its listing is read when the first game needs it
    let games = if matches!(in_ng.get("common"), Some((_, true))) { None } else { Some(None) };
    let mut run = Run { out, problems: 0, checked: 0, total: 0, common: sd.join(COMMON), games };
    run.flatten(&shown, &mut list_now);
    // without a hidden folder that can be listed nothing is hidden or brought back
    let (mut hidden_now, can_hide) = match list_kept(&hidden) {
        Ok(d) => (d, true),
        Err(e) => {
            run.problem(&hidden, &format!("could not be listed: {e}"));
            (None, false)
        }
    };
    if let Some(h) = hidden_now.as_mut() {
        run.flatten(&hidden, h);
    }

    let saves = sd.join("Saves/ng").join(CORE);
    let has_saves = matches!(list(&sd.join("Saves/ng")), Ok(Some(d)) if matches!(d.get(&CORE.to_lowercase()), Some((_, true))));
    if let Some(mut top) = has_saves.then(|| run.list(&saves)).flatten() {
        if matches!(top.get(ALT), Some((_, true))) {
            let alt_dir = saves.join(ALT);
            if let Some(mut alt) = run.list(&alt_dir) {
                for (key, (n, is_dir)) in alt.clone() {
                    let from = alt_dir.join(&n);
                    if is_dir {
                    } else if top.contains_key(&key) {
                        // never overwrite or rename a memory card
                        (run.out)(&format!("Memory card left where it is, its name is taken: {}", from.display()));
                    } else if run.rename(&from, &saves.join(&n)) {
                        alt.remove(&key);
                        top.insert(key, (n, false)); // the Pocket keeps a memory card beside its JSON
                    }
                }
                run.remove_if_empty(&alt_dir, &alt, &mut top);
            }
        }
    }

    let mut s = Summary::default();
    let (in_hidden, in_list) = (hidden_now.as_ref().map(jsons).unwrap_or_default(), jsons(&list_now));
    run.total = in_hidden.len() + if show_all { 0 } else { in_list.len() };
    for n in in_hidden {
        let (key, from) = (n.to_lowercase(), hidden.join(&n));
        let h = hidden_now.as_mut().unwrap();
        match list_now.get(&key) {
            Some((_, false)) => {
                run.progress();
                if run.remove(&from) {
                    h.remove(&key); // a new version of the core brought it back: keep the new copy
                }
                continue;
            }
            Some((_, true)) => {
                run.progress();
                run.problem(&from, "a folder has its name in the list, so it stays hidden");
                continue;
            }
            None => {}
        }
        let back = if show_all {
            run.progress();
            true
        } else {
            match run.check(&from) {
                Game::Complete => true,
                Game::Incomplete => {
                    s.hidden += 1;
                    false
                }
                Game::NotAnEntry => {
                    s.other += 1;
                    false
                }
                Game::Problem => false,
            }
        };
        if back && run.rename(&from, &shown.join(&n)) {
            h.remove(&key);
            list_now.insert(key, (n, false));
            s.shown += 1;
        }
    }
    if !show_all {
        let mut can_hide = can_hide;
        for n in in_list {
            match run.check(&shown.join(&n)) {
                Game::Complete => s.shown += 1,
                Game::NotAnEntry => s.other += 1,
                Game::Problem => {}
                Game::Incomplete if !can_hide => {}
                Game::Incomplete => {
                    if hidden_now.is_none() {
                        if run.change(&hidden, "could not be created", card::create_dir(&hidden)) {
                            hidden_now = Some(Dir::new());
                        } else {
                            can_hide = false;
                            continue;
                        }
                    }
                    if run.rename(&shown.join(&n), &hidden.join(&n)) {
                        list_now.remove(&n.to_lowercase());
                        hidden_now.as_mut().unwrap().insert(n.to_lowercase(), (n, false));
                        s.hidden += 1;
                    }
                }
            }
        }
    }
    if let Some(h) = &hidden_now {
        run.remove_if_empty(&hidden, h, &mut Dir::new());
    }
    if show_all {
        s.shown = jsons(&list_now).len();
        s.hidden = hidden_now.as_ref().map(jsons).unwrap_or_default().len();
    }
    s.problems = run.problems;
    Ok(s)
}

#[cfg(target_arch = "wasm32")]
mod plugin {
    use super::*;
    use crate::compress::{self, Card, TestSettings};
    use extism_pdk::*;
    use serde::{Deserialize, Serialize};

    #[derive(Serialize, ToBytes)]
    #[encoding(Json)]
    pub enum PluginMessage {
        Choice { name: String, query: String, choices: Vec<String> },
        Exit,
    }

    #[derive(Deserialize, FromBytes)]
    #[encoding(Json)]
    pub enum HostMessage {
        Answer { name: String, value: String },
        Kill,
    }

    #[host_fn]
    unsafe extern "ExtismHost" {
        fn print_msg(message: &str) -> ();
    }

    fn println(msg: &str) {
        unsafe {
            let _ = print_msg(&format!("{msg}\n"));
        }
    }

    /// The card, with the test settings a test host gives as configuration; the real hosts give none.
    fn card() -> Card {
        let num = |k: &str| config::get(k).ok().flatten().and_then(|v| v.parse::<u64>().ok());
        let test = TestSettings { stop_after: num("test_stop_after"), card_bytes: num("test_card_bytes"), max_file: num("test_max_file"), fail_after: num("test_fail_after"), corrupt: num("test_corrupt"), rot: num("test_rot") };
        Card::new(Path::new("pocket"), test)
    }

    fn reads_mlz(card: &Card) -> bool {
        compress::core_version(card).is_some_and(|v| v >= compress::MLZ_CORE)
    }

    #[plugin_fn]
    pub fn start() -> FnResult<PluginMessage> {
        let mut choices: Vec<String> = vec![HIDE.into(), SHOW_ALL.into()];
        let card = card();
        // a game a stopped run left half done is finished first, whatever is chosen afterwards
        compress::resume(&card, &mut |l: &str| println(l));
        // a card without a core.json that says which version it is gets the menu of Hide and Show only
        match compress::core_version(&card) {
            Some(v) if v >= compress::MLZ_CORE => choices.push(menu::COMPRESS.into()),
            Some(_) => println(menu::OLD_CORE),
            None => {}
        }
        choices.push(EXIT.into());
        Ok(PluginMessage::Choice { name: "menu".into(), query: "NeoMillie game list".into(), choices })
    }

    /// "Compress games to .mlz" and the answer about the originals; None for any other answer.
    fn compressing(name: &str, value: &str) -> Option<PluginMessage> {
        let originals = menu::originals_of(name, value);
        if originals.is_none() && (name, value) != ("menu", menu::COMPRESS) {
            return None;
        }
        let card = card();
        // the answer is checked again: a host can send any value
        if !reads_mlz(&card) {
            println("The core on the card does not read .mlz: nothing was changed.");
            return Some(PluginMessage::Exit);
        }
        let mut say = |l: &str| println(l);
        println("Looking for games to compress...");
        let plan = compress::plan(&card);
        if let Some(o) = originals {
            let t = compress::run(&card, &plan, o, &mut say);
            println(&menu::totals_line(&t));
        } else {
            for l in menu::found_lines(&plan) {
                println(&l);
            }
        }
        if config::get("test_changes").ok().flatten().is_some() {
            println(&format!("changes {}", card.changes()));
        }
        if originals.is_some() {
            return Some(PluginMessage::Exit);
        }
        if plan.jobs.is_empty() {
            println("Nothing to compress.");
            return Some(PluginMessage::Exit);
        }
        Some(PluginMessage::Choice { name: menu::ORIGINALS_MENU.into(), query: "What to do with the originals".into(), choices: menu::choices(&plan) })
    }

    #[plugin_fn]
    pub fn handle_response(input: HostMessage) -> FnResult<PluginMessage> {
        if let HostMessage::Answer { name, value } = input {
            if let Some(reply) = compressing(&name, &value) {
                return Ok(reply);
            }
            if let Some(show_all) = action(&name, &value) {
                println("Checking the games on the card...");
                match sync(Path::new("pocket"), show_all, &mut |l| println(l)) {
                    Ok(s) => println(&summary_line(show_all, &s)),
                    Err(e) => println(&format!("Error: {e}")),
                }
            }
        }
        Ok(PluginMessage::Exit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn game(sd: &Path, title: &str, folder: &str, files: &[&str], sub: &str) {
        let slots: Vec<_> = files.iter().enumerate().map(|(i, f)| serde_json::json!({"id": i, "filename": f})).collect();
        let inst = serde_json::json!({"instance": {"data_path": folder, "data_slots": slots}});
        let d = sd.join("Assets/ng").join(CORE).join(sub);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join(format!("{title}.json")), inst.to_string()).unwrap();
    }

    fn run(sd: &Path, show_all: bool) -> (Summary, Vec<String>) {
        let mut lines = vec![];
        let s = sync(sd, show_all, &mut |l| lines.push(l.to_string())).unwrap();
        (s, lines)
    }

    fn counts(sd: &Path, show_all: bool) -> (usize, usize) {
        let s = run(sd, show_all).0;
        (s.shown, s.hidden)
    }

    fn card(name: &str) -> std::path::PathBuf {
        let t = std::env::temp_dir().join(format!("neomillie-plugin-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        fs::create_dir_all(t.join("Assets/ng").join(CORE)).unwrap();
        fs::create_dir_all(t.join("Assets/ng/common")).unwrap();
        t
    }

    // Same cases as sd_games.py's selftest.
    #[test]
    fn sync_moves_games() {
        let t = std::env::temp_dir().join(format!("neomillie-plugin-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        let common = t.join("Assets/ng/common");
        let (shown, hidden, saves) = (t.join("Assets/ng").join(CORE), t.join(HIDDEN), t.join("Saves/ng").join(CORE));
        fs::create_dir_all(common.join("a")).unwrap();
        for f in ["prom", "srom"] {
            fs::write(common.join("a").join(f), b"x").unwrap();
        }
        game(&t, "Game A", "a", &["prom", "srom"], "");
        game(&t, "Game B", "b", &["prom"], "");
        game(&t, "Game C", "a", &["prom", "prom1"], ""); // folder there, one file missing
        assert_eq!(counts(&t, false), (1, 2));
        assert_eq!(jsons(&list(&hidden).unwrap().unwrap()), ["Game B.json", "Game C.json"]);
        assert_eq!(counts(&t, false), (1, 2)); // nothing to do the second time
        fs::write(common.join("a/prom1"), b"x").unwrap();
        assert_eq!(counts(&t, false), (2, 1)); // a game added to the card comes back
        game(&t, "Game B", "b", &["prom"], ""); // a new zip unzipped over the card
        assert_eq!(counts(&t, false), (2, 1));
        assert!(hidden.join("Game B.json").exists());
        assert_eq!(counts(&t, true), (3, 0));
        assert!(!hidden.exists());
        // 0.6.1 layout: clones in _alternatives, one of them also at the top from a newer zip
        game(&t, "Game D", "d", &["prom"], "");
        game(&t, "Game D", "d", &["prom"], ALT);
        game(&t, "Game E", "a", &["prom"], ALT);
        fs::create_dir_all(hidden.join(ALT)).unwrap();
        fs::rename(shown.join("Game B.json"), hidden.join(ALT).join("Game B.json")).unwrap(); // hidden by 0.6.1's script
        fs::create_dir_all(saves.join(ALT)).unwrap();
        fs::write(saves.join(ALT).join("Game E.sav"), b"card").unwrap();
        fs::write(saves.join(ALT).join("Game D.sav"), b"alt").unwrap();
        fs::write(saves.join("Game D.sav"), b"top").unwrap(); // name taken: both cards stay
        assert_eq!(counts(&t, false), (3, 2)); // A, C, E shown; B and D hidden
        assert!(!shown.join(ALT).exists() && !hidden.join(ALT).exists());
        assert!(hidden.join("Game D.json").exists() && hidden.join("Game B.json").exists());
        assert_eq!(fs::read(saves.join("Game E.sav")).unwrap(), b"card");
        assert_eq!(fs::read(saves.join("Game D.sav")).unwrap(), b"top");
        assert_eq!(fs::read(saves.join(ALT).join("Game D.sav")).unwrap(), b"alt");
        fs::create_dir_all(common.join("d")).unwrap();
        fs::write(common.join("d/prom"), b"x").unwrap();
        assert_eq!(counts(&t, false), (4, 1));
        fs::remove_dir_all(&t).unwrap();
    }

    // Files another tool or OS may leave in the list: they stay where they are and do not stop the run.
    #[test]
    fn odd_files_stay() {
        let t = std::env::temp_dir().join(format!("neomillie-plugin-odd-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        let shown = t.join("Assets/ng").join(CORE);
        fs::create_dir_all(t.join("Assets/ng/common/a")).unwrap();
        fs::write(t.join("Assets/ng/common/a/PROM"), b"x").unwrap(); // case differs from the JSON, as exFAT allows
        game(&t, "Game A", "a", &["prom"], "");
        game(&t, "Game B", "b", &["prom"], "");
        fs::write(shown.join("._Game B.json"), [0u8, 5, 22, 7]).unwrap(); // macOS AppleDouble companion
        fs::write(shown.join("Broken.json"), b"{ not json").unwrap();
        fs::write(shown.join("Other.json"), br#"{"core": {}}"#).unwrap();
        fs::write(shown.join("Upper.JSON"), br#"{"instance": {"data_path": "z", "data_slots": [{"filename": "p"}]}}"#).unwrap();
        let (s, _) = run(&t, false); // A shown; B, Upper hidden; Broken, Other left in the list
        assert_eq!(s, Summary { shown: 1, hidden: 2, other: 2, problems: 0 });
        for n in ["._Game B.json", "Broken.json", "Other.json", "Game A.json"] {
            assert!(shown.join(n).exists(), "{n}");
        }
        assert_eq!(counts(&t, true), (5, 0));
        fs::remove_dir_all(&t).unwrap();
    }

    // Defect 2: a line every 25 games checked, so the host's window moves.
    #[test]
    fn progress_every_25_games() {
        let t = card("progress");
        for i in 0..60 {
            game(&t, &format!("Game {i:02}"), "none", &["prom"], "");
        }
        let (s, lines) = run(&t, false);
        assert_eq!((s.shown, s.hidden), (0, 60));
        assert!(lines.contains(&"25 of 60 checked".to_string()), "{lines:?}");
        assert!(lines.contains(&"50 of 60 checked".to_string()), "{lines:?}");
        let (_, lines) = run(&t, true);
        assert!(lines.contains(&"50 of 60 checked".to_string()), "{lines:?}");
        fs::remove_dir_all(&t).unwrap();
    }

    // Defect 3: a game whose data_path names a file stays where it is, is named with the reason, and the rest of the
    // pass is done.
    #[test]
    fn data_path_naming_a_file_does_not_stop_the_pass() {
        let t = card("pathfile");
        fs::write(t.join("Assets/ng/common/afile"), b"x").unwrap();
        game(&t, "Game A", "afile", &["prom"], "");
        game(&t, "Game B", "none", &["prom"], "");
        let (s, lines) = run(&t, false);
        assert!(t.join("Assets/ng").join(CORE).join("Game A.json").exists());
        assert!(t.join(HIDDEN).join("Game B.json").exists());
        assert_eq!(s.problems, 1);
        assert!(lines.iter().any(|l| l.contains("Game A.json") && l.contains("names a file")), "{lines:?}");
        assert!(summary_line(false, &s).ends_with(", 1 problem"), "{}", summary_line(false, &s));
        fs::remove_dir_all(&t).unwrap();
    }

    // Defect 3: a move that fails is reported with its path and the pass goes on.
    #[test]
    fn failed_move_is_reported_and_the_pass_goes_on() {
        let t = card("failedmove");
        game(&t, "Game A", "none", &["prom"], "");
        game(&t, "Game B", "none", &["prom"], "");
        fs::create_dir_all(t.join(HIDDEN).join("Game A.json")).unwrap(); // a folder holds the name: the rename fails
        let (s, lines) = run(&t, false);
        assert!(t.join("Assets/ng").join(CORE).join("Game A.json").is_file());
        assert!(t.join(HIDDEN).join("Game B.json").is_file());
        assert_eq!((s.hidden, s.problems), (1, 1));
        assert!(lines.iter().any(|l| l.starts_with("Problem: ") && l.contains("Game A.json")), "{lines:?}");
        fs::remove_dir_all(&t).unwrap();
    }

    // Defect 3: a JSON that cannot be read stays where it is, is named, and the pass goes on.
    #[cfg(windows)]
    #[test]
    fn json_that_cannot_be_read_is_reported_and_the_pass_goes_on() {
        use std::os::windows::fs::OpenOptionsExt;
        let t = card("unreadable");
        game(&t, "Game A", "none", &["prom"], "");
        game(&t, "Game B", "none", &["prom"], "");
        let a = t.join("Assets/ng").join(CORE).join("Game A.json");
        let held = fs::OpenOptions::new().read(true).share_mode(0).open(&a).unwrap(); // nobody else may open it
        let (s, lines) = run(&t, false);
        drop(held);
        assert!(a.exists() && t.join(HIDDEN).join("Game B.json").exists());
        assert_eq!((s.shown, s.hidden, s.other, s.problems), (0, 1, 0, 1));
        assert!(lines.iter().any(|l| l.contains("Game A.json") && l.contains("could not be read")), "{lines:?}");
        fs::remove_dir_all(&t).unwrap();
    }

    // Defect 4: only the two exact choices of the menu act.
    #[test]
    fn only_hide_and_show_act() {
        assert_eq!(action("menu", HIDE), Some(false));
        assert_eq!(action("menu", SHOW_ALL), Some(true));
        for (name, value) in [("menu", EXIT), ("menu", "Something"), ("menu", ""), ("menu", "hide games that are not on the card"), ("other", HIDE), ("", SHOW_ALL)] {
            assert_eq!(action(name, value), None, "{name:?} {value:?}");
        }
    }

    // Defect 5: a 0.6.1 memory card whose name is taken stays in _alternatives, and a line says so with its path.
    #[test]
    fn memory_card_whose_name_is_taken_is_reported() {
        let t = card("cardclash");
        let saves = t.join("Saves/ng").join(CORE);
        fs::create_dir_all(saves.join(ALT)).unwrap();
        fs::write(saves.join(ALT).join("Game D.sav"), b"alt").unwrap();
        fs::write(saves.join("game d.SAV"), b"top").unwrap();
        fs::write(saves.join(ALT).join("Game E.sav"), b"card").unwrap();
        let (s, lines) = run(&t, false);
        assert_eq!(fs::read(saves.join(ALT).join("Game D.sav")).unwrap(), b"alt");
        assert_eq!(fs::read(saves.join("game d.SAV")).unwrap(), b"top");
        assert_eq!(fs::read(saves.join("Game E.sav")).unwrap(), b"card");
        let about: Vec<_> = lines.iter().filter(|l| l.contains("Game D.sav")).collect();
        assert_eq!(about.len(), 1, "{lines:?}");
        assert!(about[0].contains(ALT) && about[0].contains("name is taken"), "{lines:?}");
        assert!(!lines.iter().any(|l| l.contains("Game E.sav")), "{lines:?}");
        assert_eq!(s.problems, 0);
        fs::remove_dir_all(&t).unwrap();
    }

    // Defect 6: the last line does not call odd files games.
    #[test]
    fn files_that_are_not_game_entries_are_not_counted_as_games() {
        let t = card("honest");
        let shown = t.join("Assets/ng").join(CORE);
        fs::create_dir_all(t.join("Assets/ng/common/a")).unwrap();
        fs::write(t.join("Assets/ng/common/a/prom"), b"x").unwrap();
        game(&t, "Game A", "a", &["prom"], "");
        game(&t, "Game B", "b", &["prom"], "");
        fs::write(shown.join("Broken.json"), b"{ not json").unwrap();
        fs::write(shown.join("Other.json"), br#"{"core": {}}"#).unwrap();
        let (s, _) = run(&t, false);
        assert_eq!(s, Summary { shown: 1, hidden: 1, other: 2, problems: 0 });
        assert_eq!(
            summary_line(false, &s),
            format!("1 games in the list, 1 hidden in {HIDDEN}, 2 files that are not game entries left as they are")
        );
        let (s, _) = run(&t, true);
        assert_eq!(summary_line(true, &s), format!("4 JSON files in the list, 0 left in {HIDDEN}"));
        fs::remove_dir_all(&t).unwrap();
    }
}
