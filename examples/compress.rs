// SPDX-License-Identifier: GPL-3.0-or-later
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.

//! The plugin's compressing on a folder, without a plugin host, for the tests:
//!
//!     compress <card root> plan|keep|replace [--stop-after N] [--card-bytes N] [--max-file N] [--fail-after N]
//!              [--corrupt N] [--rot N]
//!
//! Prints what the plugin would print, then "changes N". A run stopped by --stop-after exits with code 99.

use plugin::compress::{self, Card, Originals, TestSettings};
use plugin::menu;

fn main() {
    let mut args = std::env::args().skip(1);
    let sd = args.next().expect("usage: compress <card root> plan|keep|replace [options]");
    let mode = args.next().expect("usage: compress <card root> plan|keep|replace [options]");
    let mut test = TestSettings::default();
    while let Some(a) = args.next() {
        let n = args.next().and_then(|v| v.parse::<u64>().ok()).expect("an option takes a number");
        match a.as_str() {
            "--stop-after" => test.stop_after = Some(n),
            "--card-bytes" => test.card_bytes = Some(n),
            "--max-file" => test.max_file = Some(n),
            "--fail-after" => test.fail_after = Some(n),
            "--corrupt" => test.corrupt = Some(n),
            "--rot" => test.rot = Some(n),
            _ => panic!("unknown option {a}"),
        }
    }
    let card = Card::new(std::path::Path::new(&sd), test);
    let mut say = |l: &str| println!("{l}");
    let originals = match mode.as_str() {
        "keep" => Some(Originals::Keep),
        "replace" => Some(Originals::Replace),
        "plan" => None,
        _ => panic!("unknown mode {mode}"),
    };
    if originals.is_some() {
        compress::resume(&card, &mut say);
    }
    let plan = compress::plan(&card);
    for l in menu::found_lines(&plan) {
        println!("{l}");
    }
    match originals {
        Some(o) => {
            let t = compress::run(&card, &plan, o, &mut say);
            println!("{}", menu::totals_line(&t));
        }
        None => {
            for j in &plan.jobs {
                println!("job\t{}\t{}\t{}\t{}\t{}", j.name, j.rel, j.raw, j.orig_bytes, j.exists);
            }
            for l in menu::choices(&plan) {
                println!("choice\t{l}");
            }
        }
    }
    println!("changes {}", card.changes());
}
