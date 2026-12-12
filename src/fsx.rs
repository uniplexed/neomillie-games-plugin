// SPDX-License-Identifier: GPL-3.0-or-later
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.

//! Reads of the file system that never ask for a file's metadata. pupdate's WebAssembly runtime panics when it converts
//! a file time before 1970, and the Pocket leaves some times of the files it writes at 0, which reads as 1601. So
//! nothing here (and nothing else in this crate) calls exists, is_file, is_dir, metadata or fs::read: a folder is
//! listed (a directory entry carries its type, not its times) and a file's length is found by seeking to its end.
//! tests/wasm_imports.py fails if the module imports a call that returns file times.

use std::fs;
use std::io::{self, Seek, SeekFrom};
use std::path::Path;

/// A folder's entries as (name, is a folder). Names that are not UTF-8 are converted with replacement characters.
#[cfg(not(target_arch = "wasm32"))]
pub fn list(dir: &Path) -> io::Result<Vec<(String, bool)>> {
    let mut v = vec![];
    for e in fs::read_dir(dir)? {
        let e = e?;
        v.push((e.file_name().to_string_lossy().into_owned(), e.file_type()?.is_dir()));
    }
    Ok(v)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn create_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir(dir)
}

/// std's read_dir and create_dir go through wasi-libc, which asks for file times (readdir and mkdir both call stat),
/// so on wasm these two are WASI calls made here.
#[cfg(target_arch = "wasm32")]
pub use wasm::{create_dir, list};

#[cfg(target_arch = "wasm32")]
mod wasm {
    use std::io;
    use std::path::Path;

    fn os(e: wasi::Errno) -> io::Error {
        io::Error::from_raw_os_error(e.raw() as i32)
    }

    /// The folders the host shares, by the name it gives them.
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

    /// The shared folder nearest to path, and the rest of the path from it.
    fn from_open(path: &Path) -> io::Result<(u32, String)> {
        let path = path.to_string_lossy().replace('\\', "/");
        shared()
            .into_iter()
            .filter_map(|(dir, fd)| match path.strip_prefix(dir.as_str())? {
                "" => Some((dir.len(), fd, ".".to_string())),
                rest => Some((dir.len(), fd, rest.strip_prefix('/')?.to_string())),
            })
            .max()
            .map(|(_, fd, rest)| (fd, rest))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "not in a folder the host shares"))
    }

    /// A folder's listing in one fd_readdir call, with a buffer that grows until the listing fits.
    pub fn list(dir: &Path) -> io::Result<Vec<(String, bool)>> {
        let (base, rel) = from_open(dir)?;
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
        let _ = unsafe { wasi::fd_close(fd) };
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

    pub fn create_dir(dir: &Path) -> io::Result<()> {
        let (base, rel) = from_open(dir)?;
        unsafe { wasi::path_create_directory(base, &rel) }.map_err(os)
    }
}

/// A file as a reader that only reads and seeks. A File put behind `dyn Read` or handed to generic code brings in
/// its read_to_end and stream_len, which ask for the file's metadata (and with it its times); this does not.
pub struct Plain(pub fs::File);

impl io::Read for Plain {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl Seek for Plain {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.0.seek(to)
    }
}

pub fn open(path: &Path) -> io::Result<Plain> {
    fs::File::open(path).map(Plain)
}

fn parent_and_name(path: &Path) -> Option<(&Path, String)> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    Some((parent, name))
}

/// Whether path is a file, found in its folder's listing under exactly that name.
pub fn is_file(path: &Path) -> bool {
    kind(path) == Some(false)
}

pub fn is_dir(path: &Path) -> bool {
    kind(path) == Some(true)
}

/// Some(is a folder) when the folder of path lists its name.
pub fn kind(path: &Path) -> Option<bool> {
    let (parent, name) = parent_and_name(path)?;
    list(parent).ok()?.into_iter().find(|(n, _)| *n == name).map(|(_, d)| d)
}

/// A file's length, from its end.
pub fn len(path: &Path) -> io::Result<u64> {
    fs::File::open(path)?.seek(SeekFrom::End(0))
}

/// Reads up to limit bytes from the current position, with plain reads: File::read_to_end and fs::read ask for the
/// file's metadata first, to size the buffer.
pub fn read_limited<R: io::Read>(mut r: R, limit: u64) -> io::Result<Vec<u8>> {
    let mut v = vec![];
    let mut buf = vec![0u8; 1 << 16];
    while (v.len() as u64) < limit {
        let want = buf.len().min((limit - v.len() as u64) as usize);
        let n = r.read(&mut buf[..want])?;
        if n == 0 {
            break;
        }
        v.extend_from_slice(&buf[..n]);
    }
    Ok(v)
}

/// A whole file, not asking for its metadata.
pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    read_limited(fs::File::open(path)?, u64::MAX)
}
