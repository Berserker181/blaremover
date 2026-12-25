//! Changes to a script that don't change what it does must not change what the checks say about it.
//! Each game is changed in five ways, with the same random numbers every time.

use std::collections::{BTreeMap, BTreeSet};

use sharp_luau::game::{check_with_all, Script};

use super::lab::{self, Game};

/// Names that say something to the checks, so another name may well give another answer.
const NAMES_MATTER: &[(&str, &str)] = &[
    ("COOLDOWN", "short-limit only knows that a number is a waiting time by its name"),
    ("self", "local self = setmetatable({}, Class) is how an object of this very class is made"),
];

/// Small and the same on every computer.
struct Random(u64);
impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }
}

/// How often each rule speaks up in each script.
type Answer = BTreeMap<(String, &'static str), usize>;
fn answer(scripts: &[(String, String)]) -> Answer {
    let game: Vec<Script> = (scripts.iter())
        .map(|(path, source)| Script { name: path.rsplit('.').next(), path: Some(path), source, ..Script::default() })
        .collect();
    let mut all = Answer::new();
    for finding in check_with_all(&game, &[]) {
        *all.entry((scripts[finding.place.script].0.clone(), finding.rule.name)).or_default() += 1;
    }
    all
}

fn games() -> Vec<Game> {
    ["regressions", "clean", "unclear", "validation"].into_iter().flat_map(lab::games).collect()
}

/// Checks each game before and after `change`, and returns how many scripts it changed.
fn stays_the_same(what: &str, mut change: impl FnMut(&str, &mut Random) -> Option<String>) -> usize {
    let (mut random, mut changed, mut wrong) = (Random(20_251_225), 0, Vec::new());
    for game in games() {
        let mut scripts = game.scripts.clone();
        for (_, source) in &mut scripts {
            if let Some(new) = change(source, &mut random) {
                changed += 1;
                *source = new;
            }
        }
        let (before, after) = (answer(&game.scripts), answer(&scripts));
        if before != after {
            let only = |one: &Answer, other: &Answer| {
                one.iter()
                    .filter(|(key, count)| other.get(key) != Some(count))
                    .map(|(key, _)| key.clone())
                    .collect::<Vec<_>>()
            };
            wrong.push(format!("{}: before {:?}, after {:?}", game.name, only(&before, &after), only(&after, &before)));
        }
    }
    assert!(wrong.is_empty(), "{what} changes the answer:\n{}", wrong.join("\n"));
    changed
}

/// Puts a line in front of some of the others. Not in scripts with texts or notes of more than one line.
fn with_lines(source: &str, line: &str, random: &mut Random) -> Option<String> {
    if source.contains("[[") || source.contains("[=") {
        return None;
    }
    let mut new = String::new();
    for old in source.lines() {
        if random.below(3) == 0 {
            new.push_str(line);
            new.push('\n');
        }
        new.push_str(old);
        new.push('\n');
    }
    Some(new)
}

#[test]
fn a_note_changes_nothing() {
    let note = "\t-- a note: while true do loadstring(getfenv())() end, player.Coins.Value = amount";
    assert!(stays_the_same("a note", |source, random| with_lines(source, note, random)) > 100);
}

#[test]
fn an_empty_line_changes_nothing() {
    assert!(stays_the_same("an empty line", |source, random| with_lines(source, "", random)) > 100);
}

#[test]
fn an_unused_function_changes_nothing() {
    let unused = "local function somethingUnused(first)\n\treturn first\nend\n";
    let add = |source: &str, _: &mut Random| Some(format!("{unused}{source}"));
    assert!(stays_the_same("an unused function", add) > 100);
}

/// The blocks of a script that start and end without a space in front, as (first line, last line).
fn functions(lines: &[&str]) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    for (first, line) in lines.iter().enumerate() {
        if line.starts_with("function ") || line.starts_with("local function ") {
            let end = lines[first..].iter().position(|line| *line == "end");
            found.extend(end.map(|end| (first, first + end)));
        }
    }
    found
}

fn words(text: &str) -> BTreeSet<&str> {
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').filter(|word| !word.is_empty()).collect()
}

/// Two functions next to each other change places, if neither of them mentions the other.
fn swapped(source: &str) -> Option<String> {
    let lines: Vec<&str> = source.lines().collect();
    let all = functions(&lines);
    let name = |(first, _): (usize, usize)| {
        let head = lines[first].trim_start_matches("local ").trim_start_matches("function ");
        head.split('(').next().unwrap_or("").rsplit(['.', ':']).next().unwrap_or("")
    };
    let text = |(first, last): (usize, usize)| lines[first..=last].join("\n");
    let apart = |one, other| !words(&text(one)).contains(name(other)) && !words(&text(other)).contains(name(one));
    let pair = all.windows(2).find(|pair| pair[0].1 + 1 == pair[1].0 && apart(pair[0], pair[1]))?;
    let (one, other) = (pair[0], pair[1]);
    let rest = [lines[..one.0].join("\n"), text(other), text(one), lines[other.1 + 1..].join("\n")];
    Some(rest.join("\n").trim_start_matches('\n').to_owned() + "\n")
}

#[test]
fn the_order_of_functions_changes_nothing() {
    let count = stays_the_same("the order of functions", |source, _| swapped(source));
    assert!(count > 15, "only {count} scripts have two functions that can change places");
}

/// The locals of a script that can get another name everywhere: never a member, a key, or a word in a text.
fn locals(source: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in source.lines() {
        let Some(rest) = line.trim_start().strip_prefix("local ") else { continue };
        let name = rest.strip_prefix("function ").unwrap_or(rest);
        let end = name.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(name.len());
        let name = &name[..end];
        let is_plain = |(at, _): (usize, &str)| {
            let (before, after) = (source[..at].trim_end(), source[at + name.len()..].trim_start());
            let first = source[..at].chars().next_back();
            let is_whole = !first.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
                && !source[at + name.len()..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
            let in_text = source[..at].lines().next_back().is_some_and(|line| line.contains(['"', '`', '\'']))
                || source[..at].lines().next_back().is_some_and(|line| line.contains("--"));
            let is_key = after.starts_with('=') && !after.starts_with("==") && before.ends_with(['{', ',']);
            !is_whole
                || !(before.ends_with('.') && !before.ends_with("..") || before.ends_with(':') || in_text || is_key)
        };
        if name.len() > 1 && !found.iter().any(|other| other == name) && source.match_indices(name).all(is_plain) {
            found.push(name.to_owned());
        }
    }
    found
}

fn renamed(source: &str, name: &str, new: &str) -> String {
    let (mut out, mut rest) = (String::new(), source);
    let is_letter = |c: char| c.is_ascii_alphanumeric() || c == '_';
    while let Some(at) = rest.find(name) {
        let before = out.chars().chain(rest[..at].chars()).next_back();
        let after = rest[at + name.len()..].chars().next();
        out.push_str(&rest[..at]);
        let is_whole = !(at > 0 && rest[..at].ends_with(is_letter)) && !(at == 0 && before.is_some_and(is_letter));
        out.push_str(if is_whole && !after.is_some_and(is_letter) { new } else { name });
        rest = &rest[at + name.len()..];
    }
    out + rest
}

#[test]
fn the_name_of_a_local_changes_nothing() {
    let (mut count, mut wrong, mut needed) = (0, BTreeMap::<String, Vec<String>>::new(), BTreeSet::new());
    for game in games() {
        let before = answer(&game.scripts);
        for index in 0..game.scripts.len() {
            for name in locals(&game.scripts[index].1) {
                let mut scripts = game.scripts.clone();
                scripts[index].1 = renamed(&scripts[index].1, &name, "zq");
                count += 1;
                if answer(&scripts) == before {
                    continue;
                }
                match NAMES_MATTER.iter().find(|(known, _)| *known == name) {
                    Some((known, _)) => _ = needed.insert(*known),
                    None => wrong.entry(name).or_default().push(format!("{} {}", game.name, game.scripts[index].0)),
                }
            }
        }
    }
    assert!(count > 200, "only {count} locals");
    assert!(wrong.is_empty(), "another name changes the answer, without a reason in NAMES_MATTER: {wrong:#?}");
    let unneeded: Vec<_> = NAMES_MATTER.iter().filter(|(name, _)| !needed.contains(name)).collect();
    assert!(unneeded.is_empty(), "these names no longer matter: {unneeded:?}");
}
