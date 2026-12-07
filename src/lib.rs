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
//! uniplexed-NeoMillie-hidden/ at the card's root, and moves back the ones whose files are now there. It is a port of
//! the core's uniplexed-NeoMillie-games.py and shares its hidden folder, so either can undo the other.

use std::fs;
use std::io;
use std::path::Path;

const CORE: &str = "uniplexed.NeoMillie";
const HIDDEN: &str = "uniplexed-NeoMillie-hidden";

/// True when every file the instance JSON loads is in its folder.
fn has_files(sd: &Path, json: &Path) -> io::Result<bool> {
    let v: serde_json::Value = serde_json::from_slice(&fs::read(json)?)?;
    let inst = &v["instance"];
    let folder = sd.join("Assets/ng/common").join(inst["data_path"].as_str().unwrap_or(""));
    let slots = inst["data_slots"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    Ok(slots.iter().all(|s| s["filename"].as_str().is_some_and(|f| folder.join(f).is_file())))
}

fn jsons(dir: &Path) -> io::Result<Vec<std::path::PathBuf>> {
    if !dir.is_dir() {
        return Ok(vec![]);
    }
    let mut v: Vec<_> = fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    v.sort();
    Ok(v)
}

/// (shown, hidden) game counts after moving each JSON to where it belongs. Every move is one rename, so a plugin
/// stopped half way leaves each JSON whole, in one folder or the other.
pub fn sync(sd: &Path, show_all: bool) -> io::Result<(usize, usize)> {
    let shown = sd.join("Assets/ng").join(CORE);
    let hidden = sd.join(HIDDEN);
    if !shown.is_dir() {
        return Err(io::Error::new(io::ErrorKind::NotFound, format!("{} not found on the card", shown.display())));
    }
    for j in jsons(&hidden)? {
        let dest = shown.join(j.file_name().unwrap());
        if dest.exists() {
            fs::remove_file(&j)?; // a new version of the core brought it back: keep the new copy
        } else if show_all || has_files(sd, &j)? {
            fs::rename(&j, dest)?;
        }
    }
    if !show_all {
        for j in jsons(&shown)? {
            if !has_files(sd, &j)? {
                fs::create_dir_all(&hidden)?;
                fs::rename(&j, hidden.join(j.file_name().unwrap()))?;
            }
        }
    }
    let n_hidden = jsons(&hidden)?.len();
    if hidden.is_dir() && fs::read_dir(&hidden)?.next().is_none() {
        fs::remove_dir(&hidden)?;
    }
    Ok((jsons(&shown)?.len(), n_hidden))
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

    fn game(sd: &Path, title: &str, folder: &str, files: &[&str]) {
        let slots: Vec<_> = files.iter().enumerate().map(|(i, f)| serde_json::json!({"id": i, "filename": f})).collect();
        let inst = serde_json::json!({"instance": {"data_path": folder, "data_slots": slots}});
        fs::write(sd.join("Assets/ng").join(CORE).join(format!("{title}.json")), inst.to_string()).unwrap();
    }

    // Same cases as sd_games.py's selftest.
    #[test]
    fn sync_moves_games() {
        let t = std::env::temp_dir().join(format!("neomillie-plugin-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        let common = t.join("Assets/ng/common/a");
        fs::create_dir_all(t.join("Assets/ng").join(CORE)).unwrap();
        fs::create_dir_all(&common).unwrap();
        for f in ["prom", "srom"] {
            fs::write(common.join(f), b"x").unwrap();
        }
        game(&t, "Game A", "a", &["prom", "srom"]);
        game(&t, "Game B", "b", &["prom"]);
        game(&t, "Game C", "a", &["prom", "prom1"]); // folder there, one file missing
        assert_eq!(sync(&t, false).unwrap(), (1, 2));
        let names: Vec<_> = jsons(&t.join(HIDDEN)).unwrap().iter().map(|p| p.file_name().unwrap().to_owned()).collect();
        assert_eq!(names, ["Game B.json", "Game C.json"]);
        assert_eq!(sync(&t, false).unwrap(), (1, 2)); // nothing to do the second time
        fs::write(common.join("prom1"), b"x").unwrap();
        assert_eq!(sync(&t, false).unwrap(), (2, 1)); // a game added to the card comes back
        game(&t, "Game B", "b", &["prom"]); // a new zip unzipped over the card
        assert_eq!(sync(&t, false).unwrap(), (2, 1));
        assert!(t.join(HIDDEN).join("Game B.json").exists());
        assert_eq!(sync(&t, true).unwrap(), (3, 0));
        assert!(!t.join(HIDDEN).exists());
        fs::remove_dir_all(&t).unwrap();
    }
}
