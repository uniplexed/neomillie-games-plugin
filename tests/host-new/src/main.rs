// SPDX-License-Identifier: GPL-3.0-or-later
//! Test host for Pocket plugins, set up as the hosts do it (pocket-plugin's demo_host): WASI on, the card preopened as
//! "pocket", a host folder as "host", host functions print_msg and open_url. host-new pins the extism release Pocket
//! Sync 7.2.1 uses, host-old the one in pupdate 5.10.2's Extism.runtime.all; both build this file.
//!
//!   host <plugin.wasm> <card> [--ro] [--host-dir D] [--timeout-ms N] [--cancel-ms N] [--send JSON]...
//!
//! Calls start, then handle_response with each --send in turn (default: the answer "Hide games that are not on the
//! card"), and stops at the first Exit. Lines: "<< message" for what the plugin returns, "!! error" for a failed
//! call, "## handle_response N ms" for the time each answer took, without the module's compilation.

use extism::*;
use std::io::Write;
use std::time::Duration;

host_fn!(print_msg(message: String) {
    print!("{message}");
    let _ = std::io::stdout().flush();
    Ok(())
});

host_fn!(open_url(url: String) {
    println!("open_url {url}");
    Ok(())
});

fn main() {
    let mut args = std::env::args().skip(1);
    let wasm = args.next().expect("usage: host <plugin.wasm> <card> [options]");
    let card = args.next().expect("usage: host <plugin.wasm> <card> [options]");
    let (mut ro, mut host_dir, mut timeout, mut cancel, mut sends) = (false, None, None, None, vec![]);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--ro" => ro = true,
            "--host-dir" => host_dir = args.next(),
            "--timeout-ms" => timeout = args.next().map(|v| v.parse::<u64>().unwrap()),
            "--cancel-ms" => cancel = args.next().map(|v| v.parse::<u64>().unwrap()),
            "--send" => sends.push(args.next().unwrap()),
            _ => panic!("unknown option {a}"),
        }
    }
    if sends.is_empty() {
        sends.push(r#"{"Answer":{"name":"menu","value":"Hide games that are not on the card"}}"#.to_string());
    }
    let mut manifest = Manifest::new([Wasm::file(&wasm)])
        .with_allowed_path(if ro { format!("ro:{card}") } else { card.clone() }, "pocket")
        .with_config_key("locale", "en");
    if let Some(h) = host_dir {
        manifest = manifest.with_allowed_path(h, "host");
    }
    if let Some(t) = timeout {
        manifest = manifest.with_timeout(Duration::from_millis(t));
    }
    let mut plugin = PluginBuilder::new(manifest)
        .with_wasi(true)
        .with_function("print_msg", [PTR], [PTR], UserData::new(()), print_msg)
        .with_function("open_url", [PTR], [PTR], UserData::new(()), open_url)
        .build()
        .expect("plugin builds");
    if let Some(ms) = cancel {
        let handle = plugin.cancel_handle();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(ms));
            let _ = handle.cancel();
        });
    }
    let mut reply = match plugin.call::<&str, String>("start", "") {
        Ok(r) => r,
        Err(e) => {
            println!("!! start: {e:?}");
            std::process::exit(2);
        }
    };
    println!("<< {reply}");
    for s in sends {
        if reply.trim() == "\"Exit\"" {
            break;
        }
        let t0 = std::time::Instant::now();
        let r = plugin.call::<&str, String>("handle_response", &s);
        println!("## handle_response {} ms", t0.elapsed().as_millis());
        reply = match r {
            Ok(r) => r,
            Err(e) => {
                println!("!! handle_response: {e:?}");
                std::process::exit(2);
            }
        };
        println!("<< {reply}");
    }
}
