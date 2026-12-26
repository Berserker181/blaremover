//! For each kind of fact, a game in which one change makes another script ask again for that reason and no other. So each
//! of them has to be noted: with one left out, a finding here comes or goes too late.

use super::super::whole::*;
use super::*;
use crate::game::check;
use crate::json::Json;

/// What the last change was.
#[derive(Default)]
pub struct Last {
    cells: Set<Cell>,
    /// The scripts that didn't change and have to be checked again, with the kinds of facts that this is for.
    why: Vec<(usize, Kinds)>,
}

impl Index<'_> {
    pub fn note(&mut self, cells: &Set<Cell>) {
        let why = |entry: &Entry| {
            let same = kinds(entry.asked.iter().filter(|cell| cells.contains(cell)));
            (!entry.is_due && same != 0).then_some((entry.item.number, same))
        };
        self.last = Last { cells: cells.clone(), why: self.entries.iter().filter_map(why).collect() };
    }
}

/// In the order of their bits.
const NAMES: [&str; 30] = [
    "NAMED",
    "FUNCTION",
    "FUNCTIONS",
    "WHOLE",
    "ANY_CASE",
    "CHILDREN",
    "HEAD",
    "SIBLING",
    "INSIDE",
    "READERS",
    "LISTENERS",
    "REGISTRAR",
    "REQUIRED",
    "BEFORE",
    "DISPATCH",
    "REDUCERS",
    "NUMBER",
    "CLOSES",
    "PROTECTED",
    "GIVES",
    "PATCHED",
    "HEARD",
    "MENTIONED",
    "TEXT",
    "HANDED",
    "LOADS",
    "DOES",
    "SAFE",
    "KNOT",
    "METHODS",
];

fn names(kinds: Kinds) -> String {
    let all = NAMES.iter().enumerate().filter(|(bit, _)| kinds >> bit & 1 == 1).map(|(_, name)| *name);
    all.collect::<Vec<_>>().join(" ")
}

/// The games of the cases below, in the same order. In each of them, something happens to the second script: the part
/// `from` of its text becomes `to`, or its name changes. Or a value object with the name `number` holds an asset number.
/// The random sequences in `tests/sequences.rs` use them too.
const GAMES: &str = include_str!("../../../tests/sequences/links.json");

struct Case {
    kind: Kinds,
    /// The rule that finds something in the first script, either before or after the change.
    rule: &'static str,
    /// Which scripts are checked again because of others, and for which kinds of facts.
    why: &'static [(usize, Kinds)],
    /// Whether the steps before the checks have to run again.
    is_connected: bool,
}

const CASES: &[Case] = &[
    Case { kind: NAMED, rule: "unfiltered-text", why: &[(1, NAMED)], is_connected: true },
    Case { kind: FUNCTION, rule: "unfiltered-text", why: &[(1, FUNCTION)], is_connected: true },
    Case { kind: FUNCTIONS, rule: "unfiltered-text", why: &[(1, FUNCTIONS)], is_connected: true },
    // What the function says yes to, and which text it gives back.
    Case { kind: FUNCTION, rule: "unfiltered-text", why: &[(1, FUNCTION)], is_connected: true },
    Case { kind: FUNCTION, rule: "unfiltered-text", why: &[(1, FUNCTION)], is_connected: true },
    Case { kind: WHOLE, rule: "unfiltered-text", why: &[(1, WHOLE)], is_connected: true },
    Case { kind: ANY_CASE, rule: "unfiltered-text", why: &[(1, ANY_CASE)], is_connected: true },
    Case { kind: CHILDREN, rule: "unfiltered-text", why: &[(1, CHILDREN)], is_connected: true },
    Case { kind: HEAD, rule: "no-minute-limit", why: &[(1, HEAD)], is_connected: true },
    Case { kind: SIBLING, rule: "unfiltered-text", why: &[(1, SIBLING)], is_connected: true },
    Case { kind: SIBLING, rule: "unfiltered-text", why: &[(1, SIBLING)], is_connected: true },
    Case { kind: INSIDE, rule: "client-amount", why: &[(1, INSIDE)], is_connected: false },
    Case { kind: INSIDE, rule: "client-amount", why: &[(1, INSIDE)], is_connected: true },
    Case { kind: READERS, rule: "unfiltered-text", why: &[(1, READERS)], is_connected: false },
    Case { kind: LISTENERS, rule: "unfiltered-text", why: &[(1, LISTENERS)], is_connected: true },
    Case { kind: REGISTRAR, rule: "unfiltered-text", why: &[(1, FUNCTION | REGISTRAR)], is_connected: true },
    Case { kind: REQUIRED, rule: "client-kick", why: &[(1, REQUIRED)], is_connected: true },
    Case { kind: BEFORE, rule: "no-minute-limit", why: &[(1, BEFORE), (3, BEFORE)], is_connected: true },
    Case {
        kind: DISPATCH,
        rule: "client-kick",
        why: &[(1, DISPATCH), (7, DISPATCH), (8, DISPATCH), (9, DISPATCH), (10, DISPATCH), (11, DISPATCH)],
        is_connected: true,
    },
    Case { kind: REDUCERS, rule: "unfiltered-text", why: &[(1, REDUCERS)], is_connected: true },
    Case { kind: NUMBER, rule: "hidden-code", why: &[(1, NUMBER)], is_connected: false },
    Case {
        kind: CLOSES,
        rule: "no-shutdown-save",
        why: &[(1, CLOSES), (7, CLOSES), (8, CLOSES), (9, CLOSES), (10, CLOSES), (11, CLOSES)],
        is_connected: true,
    },
    Case { kind: PROTECTED, rule: "unprotected-save", why: &[(1, PROTECTED)], is_connected: true },
    Case { kind: GIVES, rule: "missing-function", why: &[(1, GIVES)], is_connected: true },
    Case { kind: PATCHED, rule: "missing-function", why: &[(1, PATCHED)], is_connected: true },
    Case { kind: HEARD, rule: "unheard-remote", why: &[(1, HEARD)], is_connected: false },
    Case { kind: MENTIONED, rule: "unheard-remote", why: &[(1, MENTIONED)], is_connected: false },
    Case { kind: TEXT, rule: "unfiltered-text", why: &[(1, TEXT)], is_connected: false },
    Case { kind: SAFE, rule: "unprotected-save", why: &[(1, SAFE), (3, FUNCTION)], is_connected: true },
    Case { kind: KNOT, rule: "load-loop", why: &[(1, KNOT), (3, KNOT)], is_connected: true },
    Case { kind: METHODS, rule: "wrong-call", why: &[(1, METHODS)], is_connected: true },
    Case { kind: HANDED, rule: "unprotected-save", why: &[(1, SAFE), (3, FUNCTION)], is_connected: true },
    Case { kind: LOADS, rule: "load-loop", why: &[(1, KNOT), (3, KNOT)], is_connected: true },
    Case { kind: DOES, rule: "no-minute-limit", why: &[(1, FUNCTION), (3, FUNCTION)], is_connected: true },
];

fn item(number: usize, name: &str, source: &str) -> Item {
    Item { number, name: name.into(), path: name.into(), source: source.into(), runs: Runs::default() }
}

/// The rules of the findings, with the places they show.
fn told(findings: &[Finding], number: impl Fn(usize) -> usize) -> Vec<String> {
    let place = |place: &crate::game::Place| format!("{}:{}", number(place.script), place.line);
    let tell = |found: &Finding| {
        let way: Vec<String> = found.path.iter().map(place).collect();
        format!("{} {} {way:?} {}", found.rule.name, place(&found.place), found.todo)
    };
    findings.iter().map(tell).collect()
}

fn script(item: &Item) -> Script<'_> {
    Script { name: Some(&item.name), path: Some(&item.path), source: &item.source, runs: item.runs }
}

/// Checks what is there now, and compares it with a complete check.
fn check_both(index: &mut Index, items: &[Item], numbers: &[&str], what: &str) -> Answer {
    let names = numbers.iter().map(|name| (*name).to_owned()).collect();
    let answer = index.check(items.to_vec(), names, &Arc::default()).expect("nobody stops it");
    let scripts: Vec<Script> = items.iter().map(script).collect();
    let fresh = check(&scripts, numbers);
    assert_eq!(told(&answer.findings, |number| number), told(&fresh, |at| items[at].number), "{what}");
    answer
}

#[test]
fn a_change_of_one_kind_of_fact_does_again_what_reads_it() {
    let mut alone = 0;
    let games = Json::parse(GAMES).expect("JSON");
    for (case, game) in CASES.iter().zip(games.list().expect("games")) {
        let what = names(case.kind);
        let text = |name| game.get(name).and_then(Json::text);
        assert_eq!(text("kind"), Some(what.as_str()));
        let texts = Texts::new(100);
        let mut index = Index::new(&texts);
        let script = |(script, number): (&Json, usize)| {
            let pair: Vec<&str> = script.list().expect("a script").iter().filter_map(Json::text).collect();
            item(number, pair[0], pair[1])
        };
        let scripts = game.get("scripts").and_then(Json::list).expect("scripts");
        let mut items: Vec<Item> = scripts.iter().zip(1..).map(script).collect();
        // With so few scripts most changes would lead to a complete check.
        items.extend((7..12).map(|number| item(number, &format!("Extra{number}"), "return 1")));
        let before = check_both(&mut index, &items, &[], &what);
        let numbers: Vec<&str> = text("number").into_iter().collect();
        if let (Some(from), Some(to)) = (text("from"), text("to")) {
            let changed = items[1].source.replacen(from, to, 1);
            assert_ne!(changed, *items[1].source, "{what}: nothing to replace");
            items[1].source = changed.into();
        }
        if let Some(name) = text("name") {
            items[1].name = name.into();
        }
        let after = check_both(&mut index, &items, &numbers, &what);
        let found = |answer: &Answer| -> Vec<Finding> {
            let first = |found: &&Finding| found.place.script == 1 && found.rule.name == case.rule;
            answer.findings.iter().filter(first).cloned().collect()
        };
        let [before, after_it] = [found(&before), found(&after)].map(|all| told(&all, |number| number));
        assert_ne!(before, after_it, "{what}: {} is the same as before", case.rule);

        let show = |why: &[(usize, Kinds)]| -> Vec<String> {
            why.iter().map(|(number, kinds)| format!("{number}: {}", names(*kinds))).collect()
        };
        assert_eq!(show(&index.last.why), show(case.why), "{what}: who is checked again, and why");
        let is_different = kinds(&index.last.cells) & case.kind != 0;
        assert!(is_different || case.kind == DOES, "{what} is no different");
        let counts = after.counts;
        assert_eq!((counts.is_complete, counts.is_connected), (false, case.is_connected), "{what}");
        assert_eq!(counts.invalidated, case.why.len(), "{what}");
        assert_eq!(counts.parsed, usize::from(numbers.is_empty()) + case.why.len(), "{what}");
        if case.why.contains(&(1, case.kind)) {
            alone |= case.kind;
        }
    }
    // Loads and what a function does are never noted. Whoever depends on them asks for what the steps before make of them.
    // Whoever calls something that could be a registrar also asks for the function itself, in `check_raw_saves`.
    let missing = CHECK.reads() & !(LOADS | DOES | REGISTRAR) & !alone;
    assert_eq!(names(missing), "", "no game in which this is the only reason");
    let all = CASES.iter().fold(0, |all, case| all | case.kind);
    assert_eq!(all.count_ones(), 30, "every kind has a game");
}

/// What a script gets from a module isn't a fact with a kind. It has games of its own at the end of the same list.
#[test]
fn a_change_of_what_a_module_gives_does_again_what_reads_it() {
    let games = Json::parse(GAMES).expect("JSON");
    let games: Vec<&Json> = games.list().expect("games").iter().collect();
    let first = games.iter().position(|game| game.get("kind").and_then(Json::text) == Some("a constant of a module"));
    for game in &games[first.expect("it is there")..] {
        let text = |name| game.get(name).and_then(Json::text);
        let what = text("kind").expect("a kind");
        let texts = Texts::new(100);
        let mut index = Index::new(&texts);
        let script = |(script, number): (&Json, usize)| {
            let pair: Vec<&str> = script.list().expect("a script").iter().filter_map(Json::text).collect();
            Item { path: format!("Game.{}", pair[0]).into(), ..item(number, pair[0], pair[1]) }
        };
        let scripts = game.get("scripts").and_then(Json::list).expect("scripts");
        let mut items: Vec<Item> = scripts.iter().zip(1..).map(script).collect();
        items.extend((7..12).map(|number| item(number, &format!("Extra{number}"), "return 1")));
        let before = check_both(&mut index, &items, &[], what);
        assert!(before.counts.linked > 0, "{what}: nothing came from a module");
        let old = items[1].clone();
        if let (Some(from), Some(to)) = (text("from"), text("to")) {
            let changed = items[1].source.replacen(from, to, 1);
            assert_ne!(changed, *items[1].source, "{what}: nothing to replace");
            items[1].source = changed.into();
        }
        if let Some(name) = text("name") {
            items[1].name = name.into();
            items[1].path = format!("Game.{name}").into();
        }
        let after = check_both(&mut index, &items, &[], what);
        let of_first = |answer: &Answer| {
            let all: Vec<_> = answer.findings.iter().filter(|found| found.place.script == 1).cloned().collect();
            told(&all, |number| number)
        };
        if what != "a switch in a module" {
            assert_ne!(of_first(&before), of_first(&after), "{what}");
        }
        // Nobody else has to be looked at for it.
        assert!(!after.counts.is_complete && after.counts.linked <= 2, "{what}: {:?}", after.counts);
        // The same text again does nothing.
        let same = check_both(&mut index, &items, &[], what);
        assert_eq!((same.counts.checked, same.counts.linked), (0, 0), "{what}");
        items[1] = old;
        let again = check_both(&mut index, &items, &[], what);
        assert_eq!(of_first(&before), of_first(&again), "{what}");
    }
}
