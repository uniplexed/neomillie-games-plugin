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

use std::collections::HashSet;
use std::fs;
use std::io::{self, Read};
use std::path::Path;

// pupdate's WASI runtime panics when it converts a file time before 1970, and the Pocket leaves the last-access time
// of the files it writes (memory cards, their folders) at 0, which reads as 1601. So this code never asks for a file's
// metadata: no exists, is_file, is_dir, create_dir_all or fs::read (which stats for a size hint). It lists folders
// instead, and readdir entries carry no times. Names compare case-insensitively, as on the Pocket's exFAT card.

const CORE: &str = "uniplexed.NeoMillie";
const HIDDEN: &str = "uniplexed-NeoMillie-hidden";
const ALT: &str = "_alternatives"; // 0.6.1 subfolder for clone sets, now merged into the main list

/// (name, is folder) of every entry in dir; none when dir does not exist.
fn list(dir: &Path) -> io::Result<Vec<(String, bool)>> {
    let rd = match fs::read_dir(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        r => r?,
    };
    let mut v = vec![];
    for e in rd {
        let e = e?;
        v.push((e.file_name().to_string_lossy().into_owned(), e.file_type()?.is_dir()));
    }
    v.sort();
    Ok(v)
}

/// Lower-case names of the entries in dir.
fn names(dir: &Path) -> io::Result<HashSet<String>> {
    Ok(list(dir)?.into_iter().map(|(n, _)| n.to_lowercase()).collect())
}

/// Names of the .json files in dir, leaving out dot files such as macOS's ._ companions.
fn jsons(dir: &Path) -> io::Result<Vec<String>> {
    let is_json = |n: &str| !n.starts_with('.') && n.to_lowercase().ends_with(".json");
    Ok(list(dir)?.into_iter().filter(|(n, d)| !d && is_json(n)).map(|(n, _)| n).collect())
}

/// Whether every file the instance JSON loads is in its folder; None when the JSON cannot be read as an instance, so
/// the caller leaves it where it is.
fn has_files(sd: &Path, json: &Path) -> io::Result<Option<bool>> {
    let mut buf = vec![];
    fs::File::open(json)?.take(1 << 20).read_to_end(&mut buf)?; // Take reads without a metadata size hint
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&buf) else { return Ok(None) };
    let inst = &v["instance"];
    let (Some(path), Some(slots)) = (inst["data_path"].as_str(), inst["data_slots"].as_array()) else { return Ok(None) };
    let have = names(&sd.join("Assets/ng/common").join(path))?;
    Ok(Some(slots.iter().all(|s| s["filename"].as_str().is_some_and(|f| have.contains(&f.to_lowercase())))))
}

fn remove_if_empty(d: &Path) -> io::Result<()> {
    match fs::read_dir(d) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        r => {
            if r?.next().is_none() {
                fs::remove_dir(d)?;
            }
            Ok(())
        }
    }
}

/// Moves the JSONs that 0.6.1 put in base/_alternatives/ up to base, dropping those already there.
fn flatten(base: &Path) -> io::Result<()> {
    let top = names(base)?;
    for n in jsons(&base.join(ALT))? {
        if top.contains(&n.to_lowercase()) {
            fs::remove_file(base.join(ALT).join(&n))?;
        } else {
            fs::rename(base.join(ALT).join(&n), base.join(&n))?;
        }
    }
    remove_if_empty(&base.join(ALT))
}

/// What a run found, for its last line.
#[derive(Debug, Default, PartialEq)]
pub struct Summary {
    pub shown: usize,
    pub hidden: usize,
    pub other: usize,
    pub problems: usize,
}

/// The last line a run prints.
pub fn summary_line(_show_all: bool, s: &Summary) -> String {
    format!("{} games in the list, {} hidden in {HIDDEN}", s.shown, s.hidden)
}

pub const HIDE: &str = "Hide games that are not on the card";
pub const SHOW_ALL: &str = "Show every game";
pub const EXIT: &str = "Exit";

/// What an answer from the host asks for: Some(show_all) to run, None to leave the card alone.
pub fn action(name: &str, value: &str) -> Option<bool> {
    (name == "menu" && value != EXIT).then_some(value == SHOW_ALL)
}

/// Moves each JSON to where it belongs and says what it did through out, one line per call. Every move is one rename,
/// so a plugin stopped half way leaves each JSON whole, in one folder or the other.
pub fn sync(sd: &Path, show_all: bool, _out: &mut dyn FnMut(&str)) -> io::Result<Summary> {
    let shown = sd.join("Assets/ng").join(CORE);
    let hidden = sd.join(HIDDEN);
    if !names(&sd.join("Assets/ng"))?.contains(&CORE.to_lowercase()) {
        return Err(io::Error::new(io::ErrorKind::NotFound, format!("{} not found on the card", shown.display())));
    }
    flatten(&shown)?;
    flatten(&hidden)?;
    let saves = sd.join("Saves/ng").join(CORE);
    let top = names(&saves)?;
    for (n, is_dir) in list(&saves.join(ALT))? {
        if !is_dir && !top.contains(&n.to_lowercase()) {
            fs::rename(saves.join(ALT).join(&n), saves.join(&n))?; // the Pocket keeps a memory card beside its JSON
        }
    }
    remove_if_empty(&saves.join(ALT))?;
    let in_list = names(&shown)?;
    for n in jsons(&hidden)? {
        if in_list.contains(&n.to_lowercase()) {
            fs::remove_file(hidden.join(&n))?; // a new version of the core brought it back: keep the new copy
        } else if show_all || has_files(sd, &hidden.join(&n))? == Some(true) {
            fs::rename(hidden.join(&n), shown.join(&n))?;
        }
    }
    if !show_all {
        for n in jsons(&shown)? {
            if has_files(sd, &shown.join(&n))? == Some(false) {
                match fs::create_dir(&hidden) {
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                    r => r?,
                }
                fs::rename(shown.join(&n), hidden.join(&n))?;
            }
        }
    }
    remove_if_empty(&hidden)?;
    Ok(Summary { shown: jsons(&shown)?.len(), hidden: jsons(&hidden)?.len(), ..Default::default() })
}

#[cfg(target_arch = "wasm32")]
mod plugin {
    use super::*;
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

    #[plugin_fn]
    pub fn start() -> FnResult<PluginMessage> {
        Ok(PluginMessage::Choice {
            name: "menu".into(),
            query: "NeoMillie game list".into(),
            choices: vec![HIDE.into(), SHOW_ALL.into(), EXIT.into()],
        })
    }

    #[plugin_fn]
    pub fn handle_response(input: HostMessage) -> FnResult<PluginMessage> {
        if let HostMessage::Answer { name, value } = input {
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
        assert_eq!(jsons(&hidden).unwrap(), ["Game B.json", "Game C.json"]);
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
        assert_eq!(counts(&t, false), (3, 2)); // A, Broken, Other shown; B, Upper hidden
        for n in ["._Game B.json", "Broken.json", "Other.json", "Game A.json"] {
            assert!(shown.join(n).exists(), "{n}");
        }
        assert_eq!(counts(&t, true), (5, 0));
        fs::remove_dir_all(&t).unwrap();
    }
}
