// SPDX-License-Identifier: GPL-3.0-or-later
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.

//! The settings an .mlz carries and the names a game gets, as NeoMillie's tools/cartconv works them out (__init__.py:
//! settings_for, clean_name, default_name; quirks.py). The game list is src/games.rs, generated from cartconv's table.
//!
//! The quirks are after the table `neo_quirks` in MiSTer's neogeo_loader.cpp (Main_MiSTer, GPL), with its conditions on
//! the sizes of P and S and on two bytes of the name.

use crate::games::GAMES;
use crate::mlz::Settings;

type Row = (&'static str, &'static str, &'static [(u32, u32)]);

fn row_settings(r: &Row) -> Settings {
    r.2.iter().copied().collect()
}

/// The row of a set in the game list, by its name or its title in any case.
pub fn lookup(name: &str) -> Option<&'static Row> {
    if let Some(r) = GAMES.iter().find(|r| r.0 == name) {
        return Some(r);
    }
    let low = name.to_lowercase();
    GAMES.iter().find(|r| low == r.0.to_lowercase() || low == r.1.to_lowercase())
}

/// A name for comparing: no part after ' - ' or a bracket, no case, no punctuation.
fn norm(name: &str) -> String {
    let cs: Vec<char> = name.chars().collect();
    let mut head = &cs[..];
    for i in 1..cs.len().saturating_sub(1) {
        if cs[i] == '-' && cs[i - 1].is_whitespace() && cs[i + 1].is_whitespace() {
            head = &cs[..i];
            break;
        }
    }
    let end = head.iter().position(|c| *c == '(' || *c == '[').unwrap_or(head.len());
    let s: String = head[..end].iter().collect();
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

fn similar(name: &str) -> Vec<&'static Row> {
    let n = norm(name);
    GAMES.iter().filter(|r| !n.is_empty() && (n == norm(r.0) || n == norm(r.1))).collect()
}

const P9: u64 = 9_437_184;
const P8: u64 = 8_388_608;
const P5: u64 = 5_242_880;

#[derive(Default)]
struct Q {
    rom_wait: u32,
    p_wait: u32,
    sma: u32,
    pvc: u32,
    cmc: u32,
    hw: u32,
    ms5p: u32,
    xram: u32,
}

fn registers(q: Q) -> Settings {
    let (ct0, link) = ((q.hw == 1) as u32, (q.hw == 2) as u32);
    let wait = q.rom_wait << 2 | q.p_wait;
    [(0x400, wait), (0x404, q.pvc), (0x408, q.sma), (0x40C, q.cmc), (0x410, if ct0 != 0 { ct0 } else { link * 2 }), (0x500, q.ms5p), (0x504, q.xram)]
        .into_iter()
        .filter(|(_, v)| *v != 0)
        .collect()
}

/// The registers MiSTer's table gives the game with that NGH, size of P and of S (bytes) and name (the header's 33
/// bytes): empty for a game of the table that needs none, None for an NGH that is not in it or sizes that do not fit.
fn quirks(ngh: u32, p: u64, s: u64, name: &[u8]) -> Option<Settings> {
    let q = Q::default;
    let r = registers;
    Some(match ngh {
        0x022 => Settings::new(),
        0x050 => r(Q { rom_wait: 1, ..q() }),
        0x052 | 0x047 => r(Q { hw: 1, ..q() }),
        0x006 => r(Q { hw: 2, ..q() }),
        0x263 if s == 524_288 => r(Q { cmc: 1, ..q() }),
        0x253 if name.get(27) == Some(&b'A') => r(Q { sma: 3, cmc: 1, ..q() }),
        0x253 if p == P9 => r(Q { cmc: 1, sma: 2, ..q() }),
        0x251 | 0x151 if p == P9 => r(Q { sma: 1, p_wait: 1, ..q() }),
        0x257 if p == P9 => r(Q { cmc: 2, sma: 5, p_wait: 1, ..q() }),
        0x257 => r(Q { cmc: 2, ..q() }),
        0x271 if p == P9 => r(Q { cmc: 2, pvc: 1, ..q() }),
        0x055 => r(Q { rom_wait: 1, p_wait: 1, ..q() }),
        0x266 => r(Q { cmc: 2, ..q() }),
        0x256 if p == P9 => r(Q { cmc: 1, sma: 4, ..q() }),
        0x256 if p == P5 => r(Q { cmc: 1, ..q() }),
        0x268 if p == P8 => r(Q { pvc: 1, ..q() }),
        0x268 if p == P5 => r(Q { ms5p: 1, ..q() }),
        0x269 if name.get(15) == Some(&b'S') => r(Q { pvc: 1, ..q() }),
        0x269 if p == P8 || p == P9 => r(Q { cmc: 2, pvc: 1, ..q() }),
        0x008 | 0x3E7 => r(Q { xram: 1, ..q() }),
        _ => return None,
    })
}

/// What settings_for needs to know of a game.
pub struct Facts<'a> {
    /// The settings the file carries, None without a block (a folder, a zip, a .neo without one).
    pub have: Option<&'a Settings>,
    /// The set's name: the folder's, or the .zip's or file's without its extension.
    pub set: &'a str,
    /// The NGH number of the file's header, 0 for a folder or a zip.
    pub ngh: u32,
    /// The 33 bytes of the header's name, empty for a folder or a zip.
    pub name: &'a [u8],
    /// The first 0x10A bytes of P (or all of it, when shorter), and the sizes of P, S, V1 and V2.
    pub p_head: &'a [u8],
    pub p: u64,
    pub s: u64,
    pub v1: u64,
    pub v2: u64,
}

/// The registers of a game: the file's own block; else the game list's, by the set's name, or by a name like it that
/// fits sets of one answer; else MiSTer's table by NGH; and then, when the game has a V2 region, the V2 registers from
/// the sizes of V1 and V2 where they are missing or are for another V1 (a block's own stay).
pub fn settings_for(f: &Facts) -> Result<Settings, String> {
    let mut got: Option<Settings> = f.have.cloned();
    if got.is_none() {
        if let Some(r) = lookup(f.set) {
            got = Some(row_settings(r));
        } else {
            let near = similar(f.set);
            if !near.is_empty() && near.iter().all(|n| n.2 == near[0].2) {
                got = Some(row_settings(near[0]));
            }
        }
    }
    if got.is_none() {
        let h = f.p_head;
        let ngh = if f.ngh != 0 {
            f.ngh
        } else if h.get(0x100..0x106) == Some(b"EN-OEG") && h.get(0x107) == Some(&b'O') {
            let b = h.get(0x108..0x10A).ok_or("P is too short for its NGH number")?;
            u16::from_le_bytes([b[0], b[1]]) as u32
        } else {
            0
        };
        got = quirks(ngh, f.p, f.s, f.name);
    }
    if f.v2 > 0 && f.v1 > 0 && f.v1 < 1 << 24 {
        let bits = 64 - (f.v2 - 1).leading_zeros();
        let extra = [(0x30C, 1), (0x310, f.v1 as u32), (0x314, ((1u64 << bits) - 1) as u32)];
        // a block's registers were written for this file, and the list's hold while its V1 is the list's; a list offset
        // that is not this file's V1 size is for another layout (Darksoft's), and the sizes win
        let mut all = got.unwrap_or_default();
        let theirs = f.have.is_none() && all.get(&0x310).is_some_and(|&v| v != f.v1 as u32);
        for (k, v) in extra {
            if theirs {
                all.insert(k, v);
            } else {
                all.entry(k).or_insert(v);
            }
        }
        got = Some(all);
    }
    Ok(got.unwrap_or_default())
}

const RESERVED: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];

/// What FAT and exFAT refuse becomes a space; no spaces or dots at the ends, nothing a system takes for a device.
pub fn clean_name(name: &str) -> Result<String, String> {
    let spaced: String = name.chars().map(|c| if "\\/:*?\"<>|".contains(c) || (c as u32) < 0x20 { ' ' } else { c }).collect();
    let joined = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = joined.trim_matches(|c| c == ' ' || c == '.').chars().take(200).collect();
    let out = cut.trim_end_matches([' ', '.']).to_string();
    if out.is_empty() {
        return Err(format!("{name:?}: nothing usable as a name"));
    }
    let (head, tail) = out.split_at(out.find('.').unwrap_or(out.len()));
    let h = head.trim_end().to_uppercase();
    let device = RESERVED.contains(&h.as_str()) || ["COM", "LPT"].iter().any(|p| h.strip_prefix(p).is_some_and(|d| d.len() == 1 && d != "0" && d.as_bytes()[0].is_ascii_digit()));
    Ok(if device { format!("{head}_{tail}") } else { out })
}

/// The game list's title for a known set, else the set's own name: a name for a set that has no JSON.
pub fn default_name(set: &str) -> Result<String, String> {
    clean_name(lookup(set).map_or(set, |r| r.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts<'a>(set: &'a str, p: u64, ngh: u32) -> Facts<'a> {
        Facts { have: None, set, ngh, name: b"", p_head: b"", p, s: 0, v1: 0, v2: 0 }
    }

    #[test]
    fn names_and_settings() {
        assert_eq!(settings_for(&facts("kof99", 0, 0)).unwrap(), Settings::from([(0x400, 1), (0x408, 1)]));
        assert_eq!(settings_for(&facts("KOF99", 0, 0)).unwrap(), Settings::from([(0x400, 1), (0x408, 1)]));
        assert_eq!(settings_for(&facts("nothing", P9, 0x251)).unwrap(), Settings::from([(0x400, 1), (0x408, 1)]));
        assert!(settings_for(&facts("nothing", 5, 0x251)).unwrap().is_empty());
        let mut f = facts("nothing", 0, 0);
        f.v1 = 1000;
        f.v2 = 600;
        assert_eq!(settings_for(&f).unwrap(), Settings::from([(0x30C, 1), (0x310, 1000), (0x314, 1023)]));
        // a .neo with its own V2 region, as other tools hold NAM-1975: the list's offset is for the Darksoft layout
        let mut n = facts("nam1975", 0, 0);
        n.v1 = 0x80000;
        n.v2 = 0x180000;
        assert_eq!(settings_for(&n).unwrap(), Settings::from([(0x30C, 1), (0x310, 0x80000), (0x314, 0x1FFFFF)]));
        // the rows added for other tools' .neo files, as tools/cartconv/quirks.py has them
        let named = |at: usize, c: u8| { let mut n = vec![0u8; 33]; n[at] = c; n };
        for (ngh, p, name, want) in [
            (0x151, P9, vec![], Some(vec![(0x400, 1), (0x408, 1)])),
            (0x253, P8, named(27, b'A'), Some(vec![(0x408, 3), (0x40C, 1)])),
            (0x256, P5, vec![], Some(vec![(0x40C, 1)])),
            (0x257, P9, vec![], Some(vec![(0x400, 1), (0x408, 5), (0x40C, 2)])),
            (0x257, P5, vec![], Some(vec![(0x40C, 2)])),
            (0x269, P9, vec![], Some(vec![(0x404, 1), (0x40C, 2)])),
            (0x269, P9, named(15, b'S'), Some(vec![(0x404, 1)])),
            (0x151, P5, vec![], None),
        ] {
            assert_eq!(quirks(ngh, p, 0, &name), want.map(|w| w.into_iter().collect()), "{ngh:#x} {p}");
        }
        assert_eq!(clean_name("a:b  c.").unwrap(), "a b c");
        assert_eq!(clean_name("CON.x").unwrap(), "CON_.x");
        assert_eq!(clean_name("COM0").unwrap(), "COM0");
        assert!(clean_name(" . ").is_err());
        assert_eq!(norm("Metal Slug - Super Vehicle (Hack)"), "metalslug");
    }
}
