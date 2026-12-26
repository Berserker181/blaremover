//! Our hints next to what official Luau says about the same small scripts: `tests/types/compare.mjs` wrote that down.
//! Ours is no complete type checker. So this holds that it claims nothing that official Luau doesn't, apart from what
//! is explained here, and shows what it leaves out.

use std::collections::{BTreeMap, BTreeSet};

use sharp_luau::diag::LineMap;
use sharp_luau::lint::check;

const CASES: &str = include_str!("../../tests/types/cases.luau");
const OFFICIAL: &str = include_str!("../../tests/types/official.txt");

/// Only ours, and right: official Luau says nothing about it, or says it in another line.
const ONLY_OURS: &[(&str, u32)] = &[
    // No value is in that field. For Luau, "{ [string]: number }" always has one.
    ("a table by names", 4),
    // Where the wrong value from the call below is used.
    ("a function that gets a wrong value", 2),
    ("a function that gets too few values", 2),
    ("a function that isn't one", 2),
    // Allowed, but the value is lost.
    ("a function that gets too many values", 4),
    // Official Luau says it in the last line of the function.
    ("a function that gives back nothing at the end", 1),
];

/// What official Luau finds and ours doesn't look for.
const LEFT_OUT: &[&str] = &[
    // A value that its type allows to be nil, used without a question.
    "an optional value that may be missing",
    "nil in a calculation",
    // Fields and types that don't exist, without a name nearly like it.
    "a field that isn't there",
    "a table without a field",
    "a type that doesn't exist",
    // What a function gives back if nobody wrote it down, and how many values that are.
    "a union after a question",
    "too few of several values",
    // Reading a field of a text gives nil, and only the next step fails.
    "what a loop gives",
    // The rest.
    "any number of values with a wrong one",
    "none of a few texts",
    "a cast that can't be",
    "a value of an unknown type",
];

#[test]
fn claims_no_more_than_official_luau() {
    let official: BTreeMap<&str, &str> =
        OFFICIAL.lines().filter(|line| !line.starts_with('#')).filter_map(|line| line.split_once('\t')).collect();
    let (mut only_ours, mut left_out, mut cases) = (BTreeSet::new(), BTreeSet::new(), 0);
    for case in CASES.split("--- ").skip(1) {
        let (name, code) = case.split_once('\n').expect("a name and a script");
        let theirs: BTreeSet<u32> = official[name].split(',').filter_map(|line| line.parse().ok()).collect();
        let lines = LineMap::new(code.as_bytes());
        let ours: BTreeSet<u32> = check(code.as_bytes()).iter().map(|one| lines.line(one.span.start)).collect();
        only_ours.extend(ours.difference(&theirs).map(|line| (name, *line)));
        if ours.is_empty() && !theirs.is_empty() {
            left_out.insert(name);
        }
        cases += 1;
    }
    assert_eq!(cases, official.len(), "tests/types/compare.mjs --save writes them down again");
    assert_eq!(only_ours, ONLY_OURS.iter().copied().collect());
    assert_eq!(left_out, LEFT_OUT.iter().copied().collect());
}
