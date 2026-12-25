//! Long random sequences of what can happen while somebody works in Studio. After each part of one, the program that
//! only looks at what changed has to say exactly the same as a program that was just started: the same findings in the
//! same order, with their places, words, ways, fixes and versions.
//!
//! `SEQUENCES` is how many to play, `SEED` the number of the first one. One that goes wrong is made as short as
//! possible, and saved in the folder `FAILURES` (or in Cargo's folder for tests). `REPLAY` plays such a file again. Once the
//! mistake is corrected, the file goes to `tests/sequences/found/`, where it is played each time.

#[allow(dead_code)]
#[path = "accuracy/lab.rs"]
mod lab;
#[path = "sequences/play.rs"]
mod play;
#[path = "sequences/shrink.rs"]
mod shrink;
#[path = "sequences/world.rs"]
mod world;

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use play::{play, Seen, Sequence};
use sharp_luau::json::Json;
use world::{links, Kind, Op, Start, KINDS};

/// A small generator, so that a sequence can be repeated by its number.
struct Random(u64);
impl Random {
    fn new(seed: usize) -> Self {
        Self((seed as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as u32
    }
    fn below(&mut self, limit: usize) -> usize {
        self.next() as usize % limit.max(1)
    }
}

fn number(name: &str, usual: usize) -> usize {
    std::env::var(name).ok().map_or(usual, |value| value.parse().expect("a number"))
}

/// The labelled games and examples. Not the holdout, which has to stay unseen.
fn games() -> Vec<Vec<Start>> {
    let sets = ["regressions", "clean", "unclear", "validation"];
    let labelled = sets.iter().flat_map(|set| lab::games(set)).map(|game| {
        let scripts = game.scripts.into_iter().zip(game.classes);
        scripts.map(|((path, source), class)| (path, class, source)).collect()
    });
    let mut all: Vec<Vec<Start>> = labelled.collect();
    let file = Json::parse(include_str!("../../tests/accuracy/examples.json")).expect("JSON");
    for case in file.get("examples").and_then(Json::list).expect("examples") {
        let text = |value: &Json| value.text().expect("text").to_owned();
        let script = |script: &Json| {
            let pair = script.list().expect("a script");
            let source = text(&pair[1]);
            let gives = source.lines().last().is_some_and(|line| line.starts_with("return"));
            (text(&pair[0]), if gives { "ModuleScript" } else { "Script" }.to_owned(), source)
        };
        all.push(case.get("scripts").and_then(Json::list).expect("scripts").iter().map(script).collect());
    }
    all
}

fn make(seed: usize, games: &[Vec<Start>]) -> Sequence {
    let mut random = Random::new(seed);
    // Two windows often have games with the same scripts, so that they would be easy to mix up.
    let count = [1, 1, 1, 2, 2, 3][random.below(6)];
    let same = random.below(games.len());
    // In every second sequence, the scripts depend on each other in all the ways that there are.
    let is_linked = seed % 2 == 1;
    let windows = (0..count).map(|_| {
        let mut scripts = Vec::new();
        // Small games most of the time, because a mistake shows best where scripts depend on each other.
        for part in 0..1 + random.below(3) {
            if is_linked {
                scripts.extend(links()[random.below(links().len())].scripts.iter().cloned());
                continue;
            }
            let game = if part == 0 && random.below(2) == 0 { same } else { random.below(games.len()) };
            scripts.extend(games[game].iter().take(40).cloned());
        }
        // Without these, a change of two scripts would often lead to a complete check.
        let extra = |number: usize| {
            (
                "ReplicatedStorage.Extra".to_owned() + &number.to_string(),
                "ModuleScript".to_owned(),
                format!("return {number}"),
            )
        };
        scripts.extend((scripts.len()..8).map(extra));
        scripts
    });
    let windows: Vec<_> = windows.collect();
    let mut ops = Vec::new();
    for _ in 0..12 + random.below(24) {
        let window = random.below(count);
        // A look at the result about every third time.
        let kind = if random.below(3) == 0 { Kind::Check } else { KINDS[random.below(KINDS.len())] };
        // Some sequences are only made of changes that don't matter. Each finding keeps its key in them.
        let kind = match kind {
            Kind::Check => kind,
            _ if seed.is_multiple_of(10) => [Kind::EmptyLine, Kind::Comment, Kind::Spaces][random.below(3)],
            _ if is_linked && random.below(2) == 0 => Kind::Link,
            _ => kind,
        };
        ops.push(Op { window, kind, numbers: [random.next(), random.next(), random.next()] });
    }
    Sequence { windows, ops }
}

fn failures() -> PathBuf {
    let usual = env!("CARGO_TARGET_TMPDIR").into();
    std::env::var("FAILURES").unwrap_or(usual).into()
}

#[test]
fn a_check_in_part_says_the_same_as_a_complete_one() {
    let (count, first) = (number("SEQUENCES", 200), number("SEED", 1));
    let games = games();
    let (next, seen) = (AtomicUsize::new(first), Mutex::new(Seen::default()));
    let wrong: Mutex<Vec<String>> = Mutex::default();
    let is_enough = || wrong.lock().expect("no panic").len() >= 5;
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(1, usize::from) {
            scope.spawn(|| loop {
                let seed = next.fetch_add(1, Ordering::Relaxed);
                if seed >= first + count || is_enough() {
                    break;
                }
                let sequence = make(seed, &games);
                match play(&sequence) {
                    Ok(some) => seen.lock().expect("no panic").add(some),
                    Err(why) => {
                        let (short, now) = shrink::shrink(&sequence, Duration::from_secs(30));
                        let file = failures().join(format!("sequence-{seed}.json"));
                        std::fs::create_dir_all(failures()).expect("a folder for failures");
                        std::fs::write(&file, shrink::write(&short, &now)).expect("the file can be written");
                        let steps = short.ops.len();
                        let text =
                            format!("Sequence {seed}: {why}\nIn {steps} steps: {now}\nSaved: {}", file.display());
                        wrong.lock().expect("no panic").push(text);
                    }
                }
            });
        }
    });
    let wrong = wrong.into_inner().expect("no panic");
    assert!(wrong.is_empty(), "{} sequences went wrong\n\n{}", wrong.len(), wrong.join("\n\n"));
    let seen = seen.into_inner().expect("no panic");
    println!("{count} of {count} sequences gave the same as a complete check, from number {first}: {seen:?}");
    if count >= 100 {
        // Otherwise it would prove little.
        assert!(seen.in_part * 2 > seen.comparisons, "most checks were complete: {seen:?}");
        assert!(seen.reused * 2 > seen.scripts, "most scripts were checked again: {seen:?}");
        assert!(seen.findings > count && seen.fixes > 0 && seen.kept_keys > count, "too little to compare: {seen:?}");
    }
}

/// What went wrong before, and must not again.
#[test]
fn sequences_that_went_wrong_before() {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/sequences/found");
    let mut files: Vec<PathBuf> = match std::env::var("REPLAY") {
        Ok(file) => vec![file.into()],
        Err(_) => std::fs::read_dir(folder).expect("the folder").map(|file| file.expect("a file").path()).collect(),
    };
    files.sort();
    assert!(!files.is_empty());
    for file in files {
        let text = std::fs::read_to_string(&file).expect("a file");
        let (about, sequence) = shrink::read(&text).unwrap_or_else(|| panic!("{} isn't a sequence", file.display()));
        if let Err(why) = play(&sequence) {
            panic!("{} ({about}): {why}", file.display());
        }
    }
}

#[test]
fn a_saved_sequence_stays_the_same() {
    let games = games();
    for seed in 0..50 {
        let sequence = make(seed, &games);
        let (_, read) = shrink::read(&shrink::write(&sequence, "a \"note\"")).expect("it can be read");
        assert_eq!((read.windows, read.ops), (sequence.windows, sequence.ops));
    }
}
