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
//! the single list, dropping a JSON already there and leaving a card whose name is taken. It is a port of the core's uniplexed-NeoMillie-games.py and
//! shares its hidden folder, so either can undo the other.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const CORE: &str = "uniplexed.NeoMillie";
const HIDDEN: &str = "uniplexed-NeoMillie-hidden";
const ALT: &str = "_alternatives"; // 0.6.1 subfolder for clone sets, now merged into the main list

/// True when every file the instance JSON loads is in its folder.
fn has_files(sd: &Path, json: &Path) -> io::Result<bool> {
    let v: serde_json::Value = serde_json::from_slice(&fs::read(json)?)?;
    let inst = &v["instance"];
    let folder = sd.join("Assets/ng/common").join(inst["data_path"].as_str().unwrap_or(""));
    let slots = inst["data_slots"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    Ok(slots.iter().all(|s| s["filename"].as_str().is_some_and(|f| folder.join(f).is_file())))
}

/// Every .json under dir, subfolders included, sorted.
fn jsons(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut v = vec![];
    if dir.is_dir() {
        for e in fs::read_dir(dir)? {
            let p = e?.path();
            if p.is_dir() {
                v.extend(jsons(&p)?);
            } else if p.extension().is_some_and(|x| x == "json") {
                v.push(p);
            }
        }
    }
    v.sort();
    Ok(v)
}

/// Moves the JSONs that 0.6.1 put in base/_alternatives/ up to base, dropping those already there.
fn flatten(base: &Path) -> io::Result<()> {
    for j in jsons(&base.join(ALT))? {
        let top = base.join(j.file_name().unwrap());
        if top.exists() {
            fs::remove_file(&j)?;
        } else {
            fs::rename(&j, top)?;
        }
    }
    remove_if_empty(&base.join(ALT))
}

fn remove_if_empty(d: &Path) -> io::Result<()> {
    if d.is_dir() && fs::read_dir(d)?.next().is_none() {
        fs::remove_dir(d)?;
    }
    Ok(())
}

/// (shown, hidden) game counts after moving each JSON to where it belongs. Every move is one rename, so a plugin
/// stopped half way leaves each JSON whole, in one folder or the other.
pub fn sync(sd: &Path, show_all: bool) -> io::Result<(usize, usize)> {
    let shown = sd.join("Assets/ng").join(CORE);
    let hidden = sd.join(HIDDEN);
    if !shown.is_dir() {
        return Err(io::Error::new(io::ErrorKind::NotFound, format!("{} not found on the card", shown.display())));
    }
    flatten(&shown)?;
    flatten(&hidden)?;
    let saves = sd.join("Saves/ng").join(CORE);
    if saves.join(ALT).is_dir() {
        for e in fs::read_dir(saves.join(ALT))? {
            let card = e?.path();
            let top = saves.join(card.file_name().unwrap());
            if card.is_file() && !top.exists() {
                fs::rename(&card, top)?; // the Pocket keeps a game's memory card beside its JSON, now at the top
            }
        }
        remove_if_empty(&saves.join(ALT))?;
    }
    for j in jsons(&hidden)? {
        let dest = shown.join(j.strip_prefix(&hidden).unwrap());
        if dest.exists() {
            fs::remove_file(&j)?; // a new version of the core brought it back: keep the new copy
        } else if show_all || has_files(sd, &j)? {
            fs::create_dir_all(dest.parent().unwrap())?;
            fs::rename(&j, dest)?;
        }
    }
    if !show_all {
        for j in jsons(&shown)? {
            if !has_files(sd, &j)? {
                let dest = hidden.join(j.strip_prefix(&shown).unwrap());
                fs::create_dir_all(dest.parent().unwrap())?;
                fs::rename(&j, dest)?;
            }
        }
    }
    remove_if_empty(&hidden)?;
    Ok((jsons(&shown)?.len(), jsons(&hidden)?.len()))
}

#[cfg(target_arch = "wasm32")]
mod plugin {
    use super::*;
    use extism_pdk::*;
    use serde::{Deserialize, Serialize};

    const HIDE: &str = "Hide games that are not on the card";
    const SHOW_ALL: &str = "Show every game";
    const EXIT: &str = "Exit";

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
            if name == "menu" && value != EXIT {
                println("Checking the games on the card...");
                match sync(Path::new("pocket"), value == SHOW_ALL) {
                    Ok((shown, hidden)) => println(&format!("{shown} games in the list, {hidden} hidden in {HIDDEN}")),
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
        assert_eq!(sync(&t, false).unwrap(), (1, 2));
        let names: Vec<_> = jsons(&hidden).unwrap().iter().map(|p| p.file_name().unwrap().to_owned()).collect();
        assert_eq!(names, ["Game B.json", "Game C.json"]);
        assert_eq!(sync(&t, false).unwrap(), (1, 2)); // nothing to do the second time
        fs::write(common.join("a/prom1"), b"x").unwrap();
        assert_eq!(sync(&t, false).unwrap(), (2, 1)); // a game added to the card comes back
        game(&t, "Game B", "b", &["prom"], ""); // a new zip unzipped over the card
        assert_eq!(sync(&t, false).unwrap(), (2, 1));
        assert!(hidden.join("Game B.json").exists());
        assert_eq!(sync(&t, true).unwrap(), (3, 0));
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
        assert_eq!(sync(&t, false).unwrap(), (3, 2)); // A, C, E shown; B and D hidden
        assert!(!shown.join(ALT).exists() && !hidden.join(ALT).exists());
        assert!(hidden.join("Game D.json").exists() && hidden.join("Game B.json").exists());
        assert_eq!(fs::read(saves.join("Game E.sav")).unwrap(), b"card");
        assert_eq!(fs::read(saves.join("Game D.sav")).unwrap(), b"top");
        assert_eq!(fs::read(saves.join(ALT).join("Game D.sav")).unwrap(), b"alt");
        fs::create_dir_all(common.join("d")).unwrap();
        fs::write(common.join("d/prom"), b"x").unwrap();
        assert_eq!(sync(&t, false).unwrap(), (4, 1));
        fs::remove_dir_all(&t).unwrap();
    }
}
