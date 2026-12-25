//! How often the checks are right on labelled examples (`tests/accuracy/examples.json`).
//!
//! These examples were written while looking at the checks, so the numbers say nothing about games that nobody has
//! seen. They show when a change makes the checks better or worse.
//!
//! An example has the rules that should speak up in `want`. Where the checks don't do that yet, `now` has what they
//! say instead. A difference from `now` fails, also a good one, so that the file always tells the truth.

mod lab;

use std::collections::{BTreeMap, BTreeSet};

use sharp_luau::game::{check, rules, Script};
use sharp_luau::json::Json;

#[derive(Default)]
struct Score {
    right: usize,
    false_alarms: usize,
    missed: usize,
}

fn texts(value: &Json) -> BTreeSet<&str> {
    value.list().expect("a list").iter().map(|text| text.text().expect("text")).collect()
}

/// Prints lines that start with `ACCURACY`, with tabs between the fields. tests/run.mjs reads them.
#[test]
fn labelled_examples() {
    let file = Json::parse(include_str!("../../../tests/accuracy/examples.json")).expect("JSON");
    let mut scores: BTreeMap<&str, Score> = BTreeMap::new();
    let mut wrong = Vec::new();
    let (mut as_wanted, mut gaps, mut uncovered) = (0, 0, 0);
    let cases = file.get("examples").and_then(Json::list).expect("examples");
    for case in cases {
        let name = case.get("name").and_then(Json::text).expect("a name");
        let sources: Vec<(&str, &str)> = case
            .get("scripts")
            .and_then(Json::list)
            .expect("scripts")
            .iter()
            .map(|script| {
                let pair = script.list().expect("a name and a source");
                (pair[0].text().expect("a name"), pair[1].text().expect("a source"))
            })
            .collect();
        let game: Vec<Script> =
            sources.iter().map(|(name, source)| Script { name: Some(name), path: Some(name), source }).collect();
        let found = check(&game, &[]);
        let found: BTreeSet<&str> = found.iter().map(|finding| finding.rule.name).collect();
        let wanted = texts(case.get("want").expect("want"));
        let now = case.get("now").map_or_else(|| wanted.clone(), texts);
        if found != now {
            wrong.push(format!("{name}: expected {now:?}, got {found:?}"));
        }
        if let Some(what) = case.get("uncovered").and_then(Json::text) {
            uncovered += 1;
            println!("ACCURACY\tno rule yet\t{name}\t{what}");
            continue;
        }
        for rule in &wanted {
            assert!(rules::RULES.iter().any(|known| known.name == *rule), "{name}: there is no rule {rule}");
        }
        for rule in wanted.union(&found) {
            let score = scores.entry(rule).or_default();
            match (wanted.contains(rule), found.contains(rule)) {
                (true, true) => score.right += 1,
                (false, _) => score.false_alarms += 1,
                (true, false) => score.missed += 1,
            }
        }
        if found == wanted {
            as_wanted += 1;
        } else {
            gaps += 1;
            println!("ACCURACY\tknown gap\t{name}\twanted {wanted:?}, got {found:?}");
        }
    }
    for (rule, Score { right, false_alarms, missed }) in &scores {
        println!("ACCURACY\trule\t{rule}\t{right}\t{false_alarms}\t{missed}");
    }
    for rule in rules::RULES.iter().filter(|rule| !scores.contains_key(rule.name)) {
        println!("ACCURACY\tno example\t{}", rule.name);
    }
    println!("ACCURACY\ttotal\t{}\t{as_wanted}\t{gaps}\t{uncovered}", cases.len());
    assert!(wrong.is_empty(), "change `now` in tests/accuracy/examples.json if this is right:\n{}", wrong.join("\n"));
}

#[test]
fn shares_have_an_interval() {
    let percent = |(low, high): (f64, f64)| ((low * 100.0).round(), (high * 100.0).round());
    assert_eq!(percent(lab::interval(5, 5)), (57.0, 100.0));
    assert_eq!(percent(lab::interval(0, 0)), (0.0, 100.0));
    assert_eq!(percent(lab::interval(30, 30)), (89.0, 100.0));
}

#[test]
fn tmp_dump() {
    let set = std::env::var("SET").unwrap();
    let mut all = lab::Scores::new();
    for game in lab::games(&set) {
        let (scores, differences) = lab::judge(&game, &lab::find(&game));
        for (rule, score) in scores {
            all.entry(rule).or_default().add(&score);
        }
        if set != "holdout" {
            for d in differences {
                println!("{} {} {} {}", if d.missed { "MISS " } else { "FALSE" }, d.game, d.place, d.rule);
            }
        }
    }
    let mut sum = lab::Score::default();
    for (rule, s) in &all {
        sum.add(s);
        println!(
            "{rule:20} right {} false {} missed {} alone {} unclear {}/{}",
            s.right, s.false_alarms, s.missed, s.left_alone, s.unclear_shown, s.unclear
        );
    }
    println!(
        "TOTAL right {} false {} missed {} (probable {}) alone {} unclear {}/{}",
        sum.right, sum.false_alarms, sum.missed, sum.missed_probable, sum.left_alone, sum.unclear_shown, sum.unclear
    );
}
