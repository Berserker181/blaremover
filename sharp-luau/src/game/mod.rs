//! Checks the scripts of a whole Roblox game: rule breaking, hacks, hidden code and bugs.
//!
//! First every script is learned, then each one is checked with what is known about all of them, because a
//! problem often starts in one script and ends in another. Both steps use every core of the computer.

mod bugs;
mod checker;
mod checks;
mod facts;
mod follow;
mod hidden;
mod known;
mod learn;
mod links;
mod parse;
pub mod rules;
mod token;
mod trace;
mod util;

use std::num::NonZero;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

pub use checker::Edit;
use checker::Problem;
use facts::{File, Game, OWN};
use parse::Parsed;
use rules::{rule, Rule};

use crate::diag::{LineMap, Severity};
use crate::lint;

#[derive(Clone, Copy, Debug)]
pub struct Script<'a> {
    /// The script's own name, which other scripts use to require it.
    pub name: Option<&'a str>,
    /// Its full place in the game.
    pub path: Option<&'a str>,
    pub source: &'a str,
}

/// A place that a problem goes through.
#[derive(Clone, PartialEq, Debug)]
pub struct Place {
    /// Which of the scripts it is.
    pub script: usize,
    pub line: u32,
    /// The line of code itself, shortened.
    pub code: String,
}

#[derive(Clone)]
pub struct Finding {
    pub rule: &'static Rule,
    pub why: String,
    pub todo: String,
    pub place: Place,
    /// What exactly is wrong on this line, when the rule covers many mistakes.
    pub note: Option<String>,
    /// The way the problem travels, when it goes through more than one place.
    pub path: Vec<Place>,
    /// Only there when `fix` can solve it.
    pub edits: Vec<Edit>,
}

/// Runs `work` on every item, on all cores, and gives the results in the same order.
fn on_all_cores<T: Send, R: Send>(items: Vec<T>, work: impl Fn(T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(1, NonZero::get).min(items.len());
    if threads <= 1 {
        return items.into_iter().map(work).collect();
    }
    let slots: Vec<Mutex<(Option<T>, Option<R>)>> =
        items.into_iter().map(|item| Mutex::new((Some(item), None))).collect();
    let next = AtomicUsize::new(0);
    let run = || {
        while let Some(slot) = slots.get(next.fetch_add(1, Ordering::Relaxed)) {
            // Nobody else uses this slot, so the lock is never contended.
            let mut slot = slot.lock().expect("no other thread uses this slot");
            slot.1 = slot.0.take().map(&work);
        }
    };
    std::thread::scope(|scope| {
        for _ in 1..threads {
            // Deeply nested code needs a deep stack.
            let thread = std::thread::Builder::new().stack_size(STACK);
            // With fewer threads the rest of them do the work.
            let _ = thread.spawn_scoped(scope, run);
        }
        run();
    });
    let result = |slot: Mutex<(Option<T>, Option<R>)>| slot.into_inner().expect("no thread stopped").1;
    slots.into_iter().map(|slot| result(slot).expect("every item was done")).collect()
}
/// Enough for the most deeply nested code that the parsers accept.
pub(crate) const STACK: usize = 64 << 20;

/// The text on a line, without the space around it and not too long.
fn code_at(source: &str, line: u32) -> String {
    let text = source.split('\n').nth(line.saturating_sub(1) as usize).unwrap_or("");
    let text = text.trim_matches(|c: char| c.is_ascii_whitespace() || c == '\u{b}');
    if text.len() <= 90 {
        return text.to_owned();
    }
    // Don't cut a letter such as "é" in half.
    let last = (0..=90).rev().find(|at| text.is_char_boundary(*at)).unwrap_or(0);
    format!("{}...", &text[..last])
}

fn finding(scripts: &[Script], script: usize, problem: Problem) -> Finding {
    let place = |script: usize, line: u32| Place { script, line, code: code_at(scripts[script].source, line) };
    let rule = rule(problem.rule);
    let name = |script: usize| scripts[script].path.or(scripts[script].name);
    let mut path: Vec<Place> = Vec::new();
    for step in &problem.trail {
        let from = if step.file == OWN { script } else { step.file as usize };
        // The same line twice says nothing new.
        if path.last().is_none_or(|before| before.line != step.line || name(before.script) != name(from)) {
            path.push(place(from, step.line));
        }
    }
    Finding {
        rule,
        why: problem.why.unwrap_or_else(|| rule.why.into()),
        todo: problem.todo.unwrap_or_else(|| rule.todo.into()),
        place: place(script, problem.line),
        note: None,
        path: if path.len() > 1 { path } else { Vec::new() },
        edits: problem.edits,
    }
}

type Read<'a> = (Parsed<'a>, File<'a>);

fn read<'a>(script: &Script<'a>, index: usize) -> Read<'a> {
    Parsed::new(script.source, script.name, index)
}

/// Learns every script. `numbers` are the names of value objects that hold an asset number.
fn learn<'a>(scripts: &[Script<'a>], numbers: &[&'a str]) -> (Vec<Read<'a>>, Game<'a>) {
    let all = on_all_cores(scripts.iter().enumerate().collect(), |(index, script)| {
        let (parsed, file) = read(script, index);
        let learned = learn::learn(&parsed, file.clone());
        ((parsed, file), learned)
    });
    let (reads, learned): (Vec<_>, Vec<_>) = all.into_iter().unzip();
    (reads, Game::new(learned, numbers.iter().copied().collect()))
}

/// The mistakes that stop a script, unless `known` already has something about that line.
fn errors(scripts: &[Script], index: usize, known: &[Finding]) -> Vec<Finding> {
    let source = scripts[index].source;
    let lines = LineMap::new(source.as_bytes());
    let mut found: Vec<Finding> = Vec::new();
    for error in lint::check(source.as_bytes()) {
        let line = lines.line(error.span.start);
        if error.severity != Severity::Error || known.iter().chain(&found).any(|other| other.place.line == line) {
            continue;
        }
        let unreadable = error.rule == "Syntax";
        let rule = if unreadable { "broken-script" } else { "failing-line" };
        let problem = Problem::new(rule, line);
        found.push(Finding { note: Some(error.message), ..finding(scripts, index, problem) });
        if unreadable {
            break; // One mistake often causes more of these further down.
        }
    }
    found
}

/// Checks a whole game. The findings are in the order of the scripts.
pub fn check(scripts: &[Script], numbers: &[&str]) -> Vec<Finding> {
    let (reads, game) = learn(scripts, numbers);
    let checked = on_all_cores(reads.into_iter().enumerate().collect(), |(index, (parsed, file))| {
        let problems = checker::check(&parsed, file, Some(&game));
        let mut found: Vec<_> = problems.into_iter().map(|problem| finding(scripts, index, problem)).collect();
        found.extend(errors(scripts, index, &found));
        found
    });
    checked.into_iter().flatten().collect()
}

/// Applies the fix of a finding. Returns the fixed script, or nothing if the fix didn't work.
pub fn fix(scripts: &[Script], numbers: &[&str], finding: &Finding) -> Option<String> {
    let index = finding.place.script;
    let source = scripts.get(index)?.source;
    let mut edits: Vec<&Edit> = finding.edits.iter().collect();
    edits.sort_by_key(|edit| std::cmp::Reverse(edit.start));
    let mut fixed = source.to_owned();
    for edit in &edits {
        if source.get(edit.start..edit.end)? != edit.old {
            return None; // The script changed since the check.
        }
        fixed.replace_range(edit.start..edit.end, &edit.text);
    }
    if edits.is_empty() {
        return None;
    }
    // Check the result: the problem must be gone, and nothing new may appear.
    let (_, game) = learn(scripts, numbers);
    let count = |source: &str| {
        let (parsed, file) = Parsed::new(source, scripts[index].name, index);
        let problems = checker::check(&parsed, file, Some(&game));
        (problems.iter().filter(|problem| problem.rule == finding.rule.name).count(), problems.len())
    };
    let (before, after) = (count(source), count(&fixed));
    (after.0 < before.0 && after.1 < before.1).then_some(fixed)
}

/// What a fix would change, in words.
pub fn preview(finding: &Finding) -> String {
    let parts = finding.edits.iter().map(|edit| {
        let text = edit.text.trim();
        if edit.old.is_empty() {
            format!("Line {}: add this\n{text}", edit.line)
        } else {
            format!("Line {}: change this\n{}\nto this\n{text}", edit.line, edit.old)
        }
    });
    parts.collect::<Vec<_>>().join("\n\n")
}
