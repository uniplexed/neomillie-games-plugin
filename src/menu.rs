// SPDX-License-Identifier: GPL-3.0-or-later
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.

//! The words of "Compress games to .mlz": what was found, the question about the originals, and what an answer asks for.
//! The wasm glue in lib.rs only passes them to the host.

use crate::compress::{estimate, size, Originals, Plan, Totals, RESERVE};

pub const COMPRESS: &str = "Compress games to .mlz";
/// The name of the second question, about the originals.
pub const ORIGINALS_MENU: &str = "compress";
pub const KEEP_PREFIX: &str = "Compress and keep the originals";
pub const REPLACE_PREFIX: &str = "Compress and replace the originals";
pub const OLD_CORE: &str = "To compress games to .mlz, update NeoMillie to 0.6.2 or later: the core on the card does not read it.";
const SHOWN: usize = 5;

/// What the second answer asks for; None leaves the card alone.
pub fn originals_of(name: &str, value: &str) -> Option<Originals> {
    match name {
        ORIGINALS_MENU if value.starts_with(KEEP_PREFIX) => Some(Originals::Keep),
        ORIGINALS_MENU if value.starts_with(REPLACE_PREFIX) => Some(Originals::Replace),
        _ => None,
    }
}

fn games(n: usize) -> String {
    format!("{n} game{}", if n == 1 { "" } else { "s" })
}

/// What the plan found, for the lines before the question.
pub fn found_lines(plan: &Plan) -> Vec<String> {
    let new: Vec<_> = plan.jobs.iter().filter(|j| !j.exists).collect();
    let mut v = vec![];
    if !new.is_empty() {
        let raw: u64 = new.iter().map(|j| j.raw).sum();
        let after: u64 = new.iter().map(|j| estimate(j.raw)).sum();
        v.push(format!("{} can be compressed: {} now, about {} after.", games(new.len()), size(raw), size(after)));
    }
    let there = plan.jobs.len() - new.len();
    if there > 0 {
        v.push(format!("{} already {} an .mlz.", games(there), if there == 1 { "has" } else { "have" }));
    }
    if !plan.cannot.is_empty() {
        let mut list: Vec<String> = plan.cannot.iter().take(SHOWN).map(|(s, why)| format!("{s} ({why})")).collect();
        if plan.cannot.len() > SHOWN {
            list.push(format!("and {} more", plan.cannot.len() - SHOWN));
        }
        v.push(format!("{} cannot: {}", plan.cannot.len(), list.join(", ")));
    }
    for (s, why) in &plan.left {
        v.push(format!("left as it is: {s} ({why})"));
    }
    if !plan.jobs.is_empty() {
        v.push("The compressed games go to the game list as .mlz files. They keep their memory cards.".into());
    }
    v
}

/// The choices of the question about the originals, with what they need and what they free.
pub fn choices(plan: &Plan) -> Vec<String> {
    let after = |j: &crate::compress::Job| if j.exists { 0 } else { estimate(j.raw) };
    // while a game is written it claims its full size, more than it ends up taking
    let spare = plan.jobs.iter().filter(|j| !j.exists).map(|j| j.raw - estimate(j.raw)).max().unwrap_or(0);
    let keep: u64 = plan.jobs.iter().map(after).sum::<u64>() + spare;
    // a game that Replace leaves where it is frees nothing
    let going = || plan.jobs.iter().filter(|j| j.keep.is_none());
    let (out, orig): (u64, u64) = (going().map(after).sum(), going().map(|j| j.orig_bytes).sum());
    let change = if orig >= out { format!("frees about {}", size(orig - out)) } else { format!("needs about {} more", size(out - orig)) };
    vec![
        format!("{KEEP_PREFIX} (needs about {} free)", size(keep + RESERVE)),
        format!("{REPLACE_PREFIX} (one game at a time, {change})"),
        crate::EXIT.to_string(),
    ]
}

pub fn totals_line(t: &Totals) -> String {
    format!(
        "{} compressed, {} skipped, {} problem{}; {} written for {} of game files",
        games(t.compressed),
        t.skipped,
        t.problems,
        if t.problems == 1 { "" } else { "s" },
        size(t.bytes_out),
        size(t.bytes_in)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_exact_question_acts() {
        assert_eq!(originals_of("compress", "Compress and keep the originals (x)"), Some(Originals::Keep));
        assert_eq!(originals_of("compress", "Compress and replace the originals (x)"), Some(Originals::Replace));
        for (n, v) in [("menu", KEEP_PREFIX), ("compress", "Exit"), ("compress", ""), ("compress", "compress and keep the originals"), ("", REPLACE_PREFIX)] {
            assert_eq!(originals_of(n, v), None, "{n} {v}");
        }
    }
}
