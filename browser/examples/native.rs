//! What the same functions say without WebAssembly, for tests/browser/compare.mjs. Reads one JSON per line, either
//! `{"scripts": [{"name", "place", "text"}]}` or `{"text"}`, and answers each with a line. On standard error it says how
//! many milliseconds each took.

use std::io::{BufRead, Write};
use std::time::Instant;

use browser_checker::{check_game, check_script};
use sharp_luau::json::Json;

fn main() {
    // As the program does it: deeply nested code needs a deep stack.
    let work = std::thread::Builder::new().stack_size(64 << 20).spawn(|| {
        let mut out = std::io::stdout().lock();
        for line in std::io::stdin().lock().lines() {
            let line = Json::parse(&line.expect("input")).expect("JSON");
            let (answer, took) = match line.get("scripts").and_then(Json::list) {
                Some(scripts) => {
                    let all = |key| scripts.iter().map(|script| text(script, key)).collect::<Vec<_>>();
                    let (names, places, texts) = (all("name"), all("place"), all("text"));
                    let started = Instant::now();
                    (check_game(names, places, texts), started.elapsed())
                }
                None => {
                    let source = text(&line, "text");
                    let started = Instant::now();
                    (check_script(&source), started.elapsed())
                }
            };
            writeln!(out, "{answer}").expect("output");
            eprintln!("{:.1}", took.as_secs_f64() * 1000.0);
        }
    });
    work.expect("a thread").join().expect("no mistake in the checks");
}

fn text(from: &Json, key: &str) -> String {
    from.get(key).and_then(Json::text).unwrap_or_else(|| panic!("no {key}")).to_owned()
}
