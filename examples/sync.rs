// SPDX-License-Identifier: GPL-3.0-or-later
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.

//! The plugin's work on a folder, without a plugin host, for the tests:
//!
//!     cargo run --release --example sync -- <card root> [--all]
//!
//! Prints what the plugin would print. Exits 1 when the run ends with an error. With the environment variable
//! NEOMILLIE_STOP_AFTER=N the process exits with code 99 right after its Nth change to the card (a rename, a removal,
//! a folder made), as if the host had been closed there; "changes N" on the last line is how many a run made.

fn main() {
    let mut args = std::env::args().skip(1);
    let sd = args.next().expect("usage: sync <card root> [--all]");
    let show_all = args.next().as_deref() == Some("--all");
    use std::sync::atomic::Ordering::Relaxed;
    if let Ok(n) = std::env::var("NEOMILLIE_STOP_AFTER") {
        plugin::STOP_AFTER.store(n.parse().expect("NEOMILLIE_STOP_AFTER is a number"), Relaxed);
    }
    println!("Checking the games on the card...");
    match plugin::sync(std::path::Path::new(&sd), show_all, &mut |l| println!("{l}")) {
        Ok(s) => println!("{}\nchanges {}", plugin::summary_line(show_all, &s), plugin::CHANGES.load(Relaxed)),
        Err(e) => {
            println!("Error: {e}");
            std::process::exit(1);
        }
    }
}
