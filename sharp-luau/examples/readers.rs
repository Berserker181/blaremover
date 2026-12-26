//! Reads scripts with our parser and with Ulua's, for `tests/ulua/compare.mjs`. Only with the feature `ulua`.
//! Gets the paths of scripts as lines, and prints three lines for each: "path TAB reader TAB line TAB message".
//! The readers are `ours`, `ulua` and `both`, which is what the check says with the option. The line is 0 if the
//! script is fine for that reader, and -1 if it can't say anything.
//! With a number it says how long each parser needs for all of them, that many times.

use std::hint::black_box;
use std::io::{BufWriter, Read, Write};
use std::time::Instant;

use sharp_luau::diag::LineMap;
use sharp_luau::ulua::{ask, Answer};
use sharp_luau::{lint, parser};

/// As much as each thread has that checks a game (`STACK` in src/game).
const STACK: usize = 64 << 20;

fn main() {
    let rounds = std::env::args().nth(1).map(|rounds| rounds.parse::<usize>().expect("a number"));
    let mut list = String::new();
    std::io::stdin().read_to_string(&mut list).expect("a list");
    let scripts: Vec<(&str, Vec<u8>)> =
        list.lines().map(|path| (path, std::fs::read(path).expect("a script"))).collect();
    let work = move || rounds.map_or_else(|| tell(&scripts), |rounds| measure(&scripts, rounds));
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().stack_size(STACK).spawn_scoped(scope, work);
        thread.expect("a thread").join().expect("no panic");
    });
}

fn tell(scripts: &[(&str, Vec<u8>)]) {
    let mut out = BufWriter::new(std::io::stdout().lock());
    for (path, source) in scripts {
        let lines = LineMap::new(source);
        let mut say = |reader: &str, line: i64, message: &str| {
            writeln!(out, "{path}\t{reader}\t{line}\t{}", message.replace(['\n', '\t', '\r'], " ")).expect("writes");
        };
        let errors = parser::parse(source).errors;
        match errors.first() {
            Some(error) => say("ours", lines.line(error.span.start).into(), &error.message),
            None => say("ours", 0, ""),
        }
        match ask(source) {
            Answer::Readable => say("ulua", 0, ""),
            Answer::Mistake { line, message } => say("ulua", line.into(), &message),
            Answer::Unknown => say("ulua", -1, ""),
        }
        // The whole check takes long, and asks for a second opinion only about these.
        let found = if errors.is_empty() { Vec::new() } else { lint::check_errors(source) };
        match found.first() {
            Some(error) => say("both", lines.line(error.span.start).into(), &error.message),
            None => say("both", 0, ""),
        }
    }
}

fn measure(scripts: &[(&str, Vec<u8>)], rounds: usize) {
    for _ in 0..rounds {
        let started = Instant::now();
        let broken = scripts.iter().filter(|(_, source)| !black_box(parser::parse(source)).errors.is_empty()).count();
        println!("ours\t{:.1}\t{broken}", started.elapsed().as_secs_f64() * 1000.0);
        let started = Instant::now();
        let broken = scripts.iter().filter(|(_, source)| ask(source) != Answer::Readable).count();
        println!("ulua\t{:.1}\t{broken}", started.elapsed().as_secs_f64() * 1000.0);
    }
}
