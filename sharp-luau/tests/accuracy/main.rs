//! How often the checks are right on labelled examples (`tests/accuracy/examples.json`).
//!
//! These examples were written while looking at the checks, so the numbers say nothing about games that nobody has
//! seen. They show when a change makes the checks better or worse.
//!
//! An example has the rules that should speak up in `want`. Where the checks don't do that yet, `now` has what they
//! say instead. A difference from `now` fails, also a good one, so that the file always tells the truth.

mod lab;
mod pairs;
mod saved;
mod unchanged;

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
        let game: Vec<Script> = sources
            .iter()
            .map(|(name, source)| Script { name: Some(name), path: Some(name), source, ..Script::default() })
            .collect();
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

const HEAD: &str = "What the checks say about the labelled games. Tabs between the fields.
The holdout games are not in here on purpose: see README.md.";

/// Counts every set of labelled games, and compares each finding and each difference with the saved ones.
#[test]
fn labelled_games() {
    let (mut picture, mut gaps) = (Vec::new(), Vec::new());
    for set in ["regressions", "clean", "unclear", "validation", "holdout"] {
        let mut scores = lab::Scores::new();
        let (mut games, mut uncovered) = (0, 0);
        for game in lab::games(set) {
            let found = lab::find(&game);
            let (of_game, differences) = lab::judge(&game, &found);
            for (rule, score) in of_game {
                scores.entry(rule).or_default().add(&score);
            }
            games += 1;
            uncovered += game.uncovered.len();
            if set == "holdout" {
                continue; // Whoever sees the cases starts to write checks for them.
            }
            for finding in &found {
                let place = format!("{}:{}", game.scripts[finding.place.script].0, finding.place.line);
                picture.push(format!("{}\t{}\t{place}\t{}", game.name, finding.rule.name, finding.place.code));
            }
            for lab::Difference { game, place, rule, missed } in differences {
                gaps.push(format!("{game}\t{rule}\t{place}\t{}", if missed { "missed" } else { "false alarm" }));
            }
        }
        println!("ACCURACY\tset\t{set}\t{games}\t{uncovered}");
        if set == "holdout" {
            // Only the totals: a rule with a mistake would say where to look.
            let mut total = lab::Score::default();
            scores.values().for_each(|score| total.add(score));
            scores = lab::Scores::from([("every rule".to_owned(), total)]);
        }
        for (rule, score) in &scores {
            let numbers = [
                score.right,
                score.false_alarms,
                score.missed,
                score.missed_probable,
                score.left_alone,
                score.unclear,
                score.unclear_shown,
                score.families.len(),
            ];
            println!("ACCURACY\tgames\t{set}\t{rule}\t{}", numbers.map(|number| number.to_string()).join("\t"));
        }
    }
    for rule in rules::RULES {
        let promise = rule.sure.promise().map_or(String::new(), |share| share.to_string());
        println!("ACCURACY\tpromise\t{}\t{}\t{promise}\t{}\t{}", rule.name, rule.sure.name(), rule.since, rule.on);
    }
    saved::compare("picture.tsv", HEAD, &picture);
    saved::compare("gaps.tsv", "Where the checks and the labels differ. Each line is work that is left.", &gaps);
}

/// What the regression games are about stays solved, and good games stay quiet.
#[test]
fn solved_problems_stay_solved() {
    for set in ["regressions", "clean"] {
        for game in lab::games(set) {
            let (_, differences) = lab::judge(&game, &lab::find(&game));
            assert!(differences.is_empty(), "{differences:#?}");
        }
    }
}
