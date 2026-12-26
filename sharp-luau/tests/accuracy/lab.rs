//! Reads the labelled games in `tests/accuracy/` and compares the labels with what the checks say.
//! `tests/accuracy/README.md` explains the files.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

use sharp_luau::budget::{self, Budget};
use sharp_luau::game::side::Runs;
use sharp_luau::game::{check_with_all, rules, Finding, Script};
use sharp_luau::room::Mode;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Truth {
    /// It is wrong, whatever the rest of the game does.
    Confirmed,
    /// Very likely wrong, but it depends on something that isn't in the scripts.
    Probable,
    /// Careful people would disagree. Speaking up and staying quiet are both right.
    Unclear,
    /// It looks like a problem and is none.
    Fine,
}

pub struct Label {
    pub rule: String,
    pub truth: Truth,
    /// Labels with the same group are one problem, which can be shown at more than one place or by more than one rule.
    pub group: Option<String>,
    pub script: usize,
    pub line: u32,
}

pub struct Game {
    /// Such as "validation/beginner-simulator".
    pub name: String,
    pub family: String,
    /// The full name and the source of each script. The labels are gone from the source.
    pub scripts: Vec<(String, String)>,
    /// The class of each script.
    pub classes: Vec<String>,
    pub labels: Vec<Label>,
    /// Problems that no rule is about.
    pub uncovered: Vec<String>,
}

pub fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/accuracy")
}

const CLASSES: [&str; 3] = ["Script", "LocalScript", "ModuleScript"];

/// Reads a game. Every mistake in the file gives an error, so that no label is lost quietly.
pub fn parse(name: &str, text: &str) -> Result<Game, String> {
    let mut game = Game {
        name: name.into(),
        family: String::new(),
        scripts: vec![],
        classes: vec![],
        labels: vec![],
        uncovered: vec![],
    };
    let mut about = false;
    let mut line_in_script = 0;
    for (index, line) in text.lines().enumerate() {
        let wrong = |what: &str| Err(format!("{name}, line {}: {what}", index + 1));
        if let Some(header) = line.strip_prefix("--@@ ") {
            let Some((path, class)) = header.strip_suffix(')').and_then(|header| header.rsplit_once(" (")) else {
                return wrong("a script starts with --@@ Its.Full.Name (Class)");
            };
            if !CLASSES.contains(&class) {
                return wrong("a class that has no source");
            }
            game.scripts.push((path.into(), String::new()));
            game.classes.push(class.into());
            line_in_script = 0;
            continue;
        }
        if let Some(header) = line.strip_prefix("--@ ") {
            match header.split_once(": ") {
                Some(("family", family)) => game.family = family.into(),
                Some(("about", _)) => about = true,
                _ => return wrong("only family and about are known"),
            }
            continue;
        }
        let script = game.scripts.len().wrapping_sub(1);
        let Some((_, source)) = game.scripts.last_mut() else { return wrong("code before the first script") };
        line_in_script += 1;
        let (code, labels) = match line.split_once("--! ") {
            Some((code, labels)) => (code.strip_suffix(' ').unwrap_or(code), labels),
            None => (line, ""),
        };
        source.push_str(code);
        source.push('\n');
        // A note after "|" ends with the label or with the line.
        for label in labels.split("; ").filter(|label| !label.is_empty()) {
            let label = label.split(" | ").next().unwrap_or(label);
            let Some((what, truth)) = label.split_once(": ") else { return wrong("a label is rule: truth") };
            if what == "uncovered" {
                game.uncovered.push(truth.into());
                continue;
            }
            let truth = match truth {
                "confirmed" => Truth::Confirmed,
                "probable" => Truth::Probable,
                "unclear" => Truth::Unclear,
                "fine" => Truth::Fine,
                _ => return wrong(&format!("{truth:?} is not confirmed, probable, unclear or fine")),
            };
            let (rule, group) = match what.split_once(" #") {
                Some((rule, group)) => (rule, Some(group.to_owned())),
                None => (what, None),
            };
            if !rules::RULES.iter().any(|known| known.name == rule) {
                return wrong(&format!("there is no rule {rule:?}"));
            }
            game.labels.push(Label { rule: rule.into(), truth, group, script, line: line_in_script });
        }
    }
    if game.family.is_empty() || !about || game.scripts.is_empty() {
        return Err(format!("{name}: a game needs a family, what it is about, and a script"));
    }
    Ok(game)
}

/// All games of one folder, by name.
pub fn games(set: &str) -> Vec<Game> {
    let folder = folder().join(set);
    let mut files: Vec<PathBuf> = std::fs::read_dir(&folder)
        .unwrap_or_else(|error| panic!("{}: {error}", folder.display()))
        .map(|entry| entry.expect("a file").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "luau"))
        .collect();
    files.sort();
    let read = |path: &PathBuf| {
        let name = format!("{set}/{}", path.file_stem().expect("a name").to_string_lossy());
        let text = std::fs::read_to_string(path).expect("text");
        parse(&name, &text).unwrap_or_else(|problem| panic!("{problem}"))
    };
    files.iter().map(read).collect()
}

#[derive(Default, Clone, PartialEq, Debug)]
pub struct Score {
    pub right: usize,
    pub false_alarms: usize,
    pub missed: usize,
    /// Of the missed ones, those that are only probable.
    pub missed_probable: usize,
    /// Things that look like a problem, and where the checks stayed quiet.
    pub left_alone: usize,
    /// Unclear places, and how many of them were shown.
    pub unclear: usize,
    pub unclear_shown: usize,
    pub families: BTreeSet<String>,
}

impl Score {
    pub fn add(&mut self, other: &Self) {
        self.right += other.right;
        self.false_alarms += other.false_alarms;
        self.missed += other.missed;
        self.missed_probable += other.missed_probable;
        self.left_alone += other.left_alone;
        self.unclear += other.unclear;
        self.unclear_shown += other.unclear_shown;
        self.families.extend(other.families.iter().cloned());
    }
}

pub type Scores = BTreeMap<String, Score>;

/// One place where the checks and the labels differ.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Difference {
    pub game: String,
    /// "Its.Full.Name:12"
    pub place: String,
    pub rule: String,
    pub missed: bool,
}

pub fn find(game: &Game) -> Vec<Finding> {
    let scripts: Vec<Script> = game
        .scripts
        .iter()
        .zip(&game.classes)
        .map(|((path, source), class)| {
            let runs = Runs::new(class, None, None, path.split('.').next());
            Script { name: path.rsplit('.').next(), path: Some(path), source, runs }
        })
        .collect();
    // Without it the saved lists have to be right, with it one can see what each setting finds.
    let mode = std::env::var("INTERPRETER").map_or(Mode::default(), |name| Mode::named(&name).expect("a setting"));
    budget::within(&Arc::new(Budget::with_mode(mode)), || check_with_all(&scripts, &[])).expect("nobody stops it")
}

/// Compares the findings of a game with its labels.
///
/// A finding belongs to a label of the same rule on its own line, or on a line that its route goes through. Several
/// findings of one problem count once.
pub fn judge(game: &Game, findings: &[Finding]) -> (Scores, Vec<Difference>) {
    let mut scores = Scores::new();
    let mut differences = BTreeSet::new();
    let place = |script: usize, line: u32| format!("{}:{line}", game.scripts[script].0);
    // Labels with the same group are one problem, even if they name different rules. The others are one each.
    let problem = |index: usize| game.labels[index].group.clone().unwrap_or_else(|| format!("label {index}"));
    // The problems that were shown, and by which rules.
    let mut shown: BTreeSet<(String, &str)> = BTreeSet::new();
    for finding in findings {
        let rule = finding.rule.name;
        let at = |label: &Label, script: usize, line: u32| {
            label.rule == rule && (label.script, label.line) == (script, line)
        };
        let own = |label: &Label| at(label, finding.place.script, finding.place.line);
        let on_route = |label: &Label| finding.path.iter().any(|step| at(label, step.script, step.line));
        let mut known = false;
        for (index, label) in game.labels.iter().enumerate() {
            if label.truth != Truth::Fine && (own(label) || on_route(label)) {
                known = true;
                shown.insert((problem(index), rule));
            }
        }
        if !known {
            differences.insert(Difference {
                game: game.name.clone(),
                place: place(finding.place.script, finding.place.line),
                rule: rule.into(),
                missed: false,
            });
        }
    }
    let mut problems: BTreeMap<String, (Truth, String, &str)> = BTreeMap::new();
    for (index, label) in game.labels.iter().enumerate() {
        let entry = problems
            .entry(problem(index))
            .or_insert_with(|| (label.truth, place(label.script, label.line), &label.rule));
        entry.0 = entry.0.min(label.truth);
    }
    for (key, (truth, here, first_rule)) in problems {
        let shown_by: Vec<&str> = shown.iter().filter(|(problem, _)| *problem == key).map(|(_, rule)| *rule).collect();
        // Nobody showed it: that counts for the rule that was named first.
        let rules = if shown_by.is_empty() { vec![first_rule] } else { shown_by.clone() };
        for rule in rules {
            let score = scores.entry(rule.to_owned()).or_default();
            score.families.insert(game.family.clone());
            let was_shown = !shown_by.is_empty();
            match truth {
                Truth::Confirmed | Truth::Probable if was_shown => score.right += 1,
                Truth::Confirmed | Truth::Probable => {
                    score.missed += 1;
                    score.missed_probable += usize::from(truth == Truth::Probable);
                    let (game, place, rule) = (game.name.clone(), here.clone(), rule.to_owned());
                    differences.insert(Difference { game, place, rule, missed: true });
                }
                Truth::Unclear => {
                    score.unclear += 1;
                    score.unclear_shown += usize::from(was_shown);
                }
                Truth::Fine => {
                    let (game, place, rule) = (game.name.clone(), here.clone(), rule.to_owned());
                    let wrong = Difference { game, place, rule, missed: false };
                    score.left_alone += usize::from(!differences.contains(&wrong));
                }
            }
        }
    }
    for difference in differences.iter().filter(|difference| !difference.missed) {
        let score = scores.entry(difference.rule.clone()).or_default();
        score.false_alarms += 1;
        score.families.insert(game.family.clone());
    }
    (scores, differences.into_iter().collect())
}

/// Between which shares the truth lies with 95% certainty, after `right` of `all` (Wilson).
pub fn interval(right: usize, all: usize) -> (f64, f64) {
    if all == 0 {
        return (0.0, 1.0);
    }
    let (n, share, z) = (all as f64, right as f64 / all as f64, 1.959_964_f64);
    let middle = share + z * z / (2.0 * n);
    let spread = z * (share * (1.0 - share) / n + z * z / (4.0 * n * n)).sqrt();
    let whole = 1.0 + z * z / n;
    (((middle - spread) / whole).max(0.0), ((middle + spread) / whole).min(1.0))
}
