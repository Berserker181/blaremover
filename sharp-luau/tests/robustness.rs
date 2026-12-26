//! Damages scripts at random and runs what is left of them. Nothing may
//! panic, hang or go over the memory limit, whatever the script says.
//! `ROUNDS` sets the number of variants, `SEED` the first of them, and
//! `SCRIPTS` a folder with other scripts to start from.
//!
//! What fails is saved in the folder `FAILURES` (or in Cargo's folder for tests), with the number of its round. The
//! rounds that run at the moment are there too, so that one that takes the whole program down can be found.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use sharp_luau::game::{self, Script};
use sharp_luau::lint;
use sharp_luau::vm::{Limits, Vm};

#[path = "support/tree.rs"]
mod support;

/// A small generator, so that failures can be repeated.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit.max(1) as u64) as usize
    }
}

const PIECES: &[&str] = &[
    "end",
    "do",
    "then",
    "if",
    "else",
    "local",
    "function",
    "return",
    "(",
    ")",
    "{",
    "}",
    "[",
    "]",
    ",",
    ";",
    ":",
    ".",
    "..",
    "...",
    "=",
    "==",
    "+",
    "-",
    "*",
    "/",
    "//",
    "%",
    "^",
    "#",
    "not",
    "and",
    "or",
    "nil",
    "true",
    "0",
    "-1",
    "1e308",
    "0/0",
    "2^53",
    "\"\"",
    "\"%\"",
    "`{1}`",
    "x",
    "print",
    "string.rep('x', 1e9)",
    "coroutine.yield()",
    "setmetatable({}, {__index = function(t, k) return t[k] end})",
    "error()",
    "pcall(error)",
    "table.create(1e9)",
];

fn damage(source: &[u8], random: &mut Random) -> Vec<u8> {
    let mut lines: Vec<Vec<u8>> = source.split(|b| *b == b'\n').map(<[u8]>::to_vec).collect();
    for _ in 0..1 + random.below(4) {
        let line = random.below(lines.len());
        match random.below(6) {
            0 => drop(lines.remove(line)),
            1 => {
                let copy = lines[random.below(lines.len())].clone();
                lines.insert(line, copy);
            }
            2 => {
                let other = random.below(lines.len());
                lines.swap(line, other);
            }
            3 if !lines[line].is_empty() => {
                let at = random.below(lines[line].len());
                lines[line][at] = random.below(256) as u8;
            }
            _ => {
                let mut words: Vec<&[u8]> = lines[line].split(|b| *b == b' ').collect();
                let at = random.below(words.len());
                let piece = PIECES[random.below(PIECES.len())].as_bytes();
                if random.below(2) == 0 {
                    words[at] = piece;
                } else {
                    words.insert(at, piece);
                }
                lines[line] = words.join(&b' ');
            }
        }
        if lines.is_empty() {
            break;
        }
    }
    lines.join(&b'\n')
}

fn run(source: &[u8]) {
    if let Err(wrong) = support::holds_together(source) {
        panic!("the tree doesn't hold together: {wrong}");
    }
    lint::check(source);
    let text = String::from_utf8_lossy(source);
    let half = text.floor_char_boundary(text.len() / 2);
    game::check(
        &[
            Script { name: Some("Damaged"), path: Some("Damaged"), source: &text, ..Script::default() },
            Script { name: Some("Half"), path: Some("Half"), source: &text[half..], ..Script::default() },
        ],
        &[],
    );
    let mut vm = Vm::with_limits(Limits { steps: 200_000, memory: 32 << 20, stress: false });
    vm.set_output(std::io::sink());
    if let Ok(function) = vm.load(source, "damaged") {
        if let Err(error) = vm.call(function, &[]) {
            let _ = vm.to_bytes(error.value);
        }
        vm.collect();
    }
}

#[test]
fn damaged_scripts_do_no_harm() {
    let number = |name: &str| std::env::var(name).ok().and_then(|value| value.parse::<u64>().ok());
    let rounds = number("ROUNDS").unwrap_or(2000);
    let first = number("SEED").unwrap_or(1);
    let folder = std::env::var_os("SCRIPTS").map_or("tests/scripts".into(), PathBuf::from);
    let mut paths: Vec<PathBuf> =
        std::fs::read_dir(folder).expect("a folder").map(|e| e.expect("an entry").path()).collect();
    paths.retain(|path| path.extension().is_some_and(|e| e == "luau"));
    paths.sort();
    let scripts: Vec<Vec<u8>> = paths.iter().map(|path| std::fs::read(path).expect("a script")).collect();
    assert!(!scripts.is_empty());
    let failures = std::env::var_os("FAILURES").map_or(env!("CARGO_TARGET_TMPDIR").into(), PathBuf::from);
    std::fs::create_dir_all(&failures).expect("a folder for the failures");
    let failed = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map_or(2, usize::from) as u64;
    std::thread::scope(|scope| {
        for thread in 0..threads {
            let (scripts, failures, failed) = (&scripts, &failures, &failed);
            let work = move || {
                let running = failures.join(format!("running-{thread}.txt"));
                for round in (first..first + rounds).filter(|round| round % threads == thread) {
                    std::fs::write(&running, round.to_string()).expect("writes");
                    let mut random = Random(round.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
                    let source = damage(&scripts[random.below(scripts.len())], &mut random);
                    let started = Instant::now();
                    let result = std::panic::catch_unwind(|| run(&source));
                    if result.is_err() || started.elapsed() > SLOW {
                        let file = failures.join(format!("round-{round}.luau"));
                        std::fs::write(&file, &source).expect("writes");
                        let why = if result.is_err() { "a panic" } else { "too slow" };
                        failed.lock().expect("a lock").push(format!("round {round}: {why}, see {}", file.display()));
                    }
                }
                // With fewer rounds than threads, some have nothing to do.
                if running.exists() {
                    std::fs::remove_file(&running).expect("removes");
                }
            };
            std::thread::Builder::new().stack_size(1 << 28).spawn_scoped(scope, work).expect("a thread");
        }
    });
    let failed = failed.into_inner().expect("a lock");
    println!("{} of {rounds} damaged scripts did no harm, from round {first}", rounds - failed.len() as u64);
    assert!(failed.is_empty(), "repeat one with SEED=its number ROUNDS=1:\n{}", failed.join("\n"));
}

/// Far more than any of these scripts needs, also on a busy computer.
const SLOW: Duration = Duration::from_secs(20);

/// The parser gives up on the innermost piece, and has to get past it.
#[test]
fn deep_nesting_ends() {
    for piece in ["do ", "while a do ", "repeat ", "if a then ", "f(function() ", "x = function() ", "(", "{", "not "] {
        assert!(!sharp_luau::lint::check(piece.repeat(5000).as_bytes()).is_empty(), "{piece}");
    }
    for piece in ["{", "(", "Box<", "() -> ", "typeof(", "{ a: ", "number | ("] {
        let source = format!("local x: {}", piece.repeat(5000));
        assert!(!sharp_luau::lint::check(source.as_bytes()).is_empty(), "{piece}");
    }
}
