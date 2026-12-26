//! Checks whole projects from a folder, for `tests/accuracy/projects.mjs`.
//! With `--timings` it says on standard error where the time went.
//! With `--by-words` two variables with the same name are one to see what the difference is.
//! With `--reasons` it says on standard error how many calls, modules and values could be followed, and why not more.
//! With `--loops` it says on standard error how many loops of each kind there are, and prints them instead of the findings.
//! With `--all` it also uses the rules that are still being tried out.
//! With `--interpreter off|fast|balanced|deep` the interpreter helps that much.
//! Reads lines of "project TAB full name of the script TAB file", and prints each finding as a line of JSON. After another TAB
//! there can be the place of the script in the game, if that isn't its name.

use std::collections::BTreeMap;
use std::io::{BufWriter, Read, Write};
use std::sync::Arc;

use sharp_luau::budget::{self, Budget};
use sharp_luau::game::reasons::{loops, reasons, Reasons};
use sharp_luau::game::{check, check_by_words, check_with_all, timings, Place, Script};
use sharp_luau::json::Json;
use sharp_luau::loops::Kind;
use sharp_luau::room::Mode;

fn main() {
    let measures = std::env::args().any(|arg| arg == "--timings");
    if measures {
        timings::turn_on();
    }
    let by_words = std::env::args().any(|arg| arg == "--by-words");
    let counts = std::env::args().any(|arg| arg == "--reasons");
    let kinds = std::env::args().any(|arg| arg == "--loops");
    let all = std::env::args().any(|arg| arg == "--all");
    let mode = std::env::args().skip_while(|arg| arg != "--interpreter").nth(1);
    let mode = mode.map_or(Mode::default(), |name| Mode::named(&name).expect("off, fast, balanced or deep"));
    let mut counted = BTreeMap::new();
    let mut list = String::new();
    std::io::stdin().read_to_string(&mut list).expect("a list");
    let mut projects: BTreeMap<&str, Vec<(&str, String, &str)>> = BTreeMap::new();
    for line in list.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        let [project, name, file, ref place @ ..] = parts[..] else { panic!("not a line of the list: {line:?}") };
        let place = place.first().filter(|place| !place.is_empty()).unwrap_or(&name);
        let source = std::fs::read(file).unwrap_or_else(|error| panic!("{file}: {error}"));
        projects.entry(project).or_default().push((name, String::from_utf8_lossy(&source).into_owned(), *place));
    }
    let mut out = BufWriter::new(std::io::stdout().lock());
    let mut all_reasons = Reasons::default();
    for (project, files) in &projects {
        let scripts: Vec<Script> = files
            .iter()
            .map(|(name, source, place)| Script {
                name: name.rsplit('.').next(),
                path: Some(place),
                source,
                ..Script::default()
            })
            .collect();
        if kinds {
            for (script, line, kind) in loops(&scripts) {
                *counted.entry(kind).or_insert(0) += 1;
                writeln!(out, "{project}\t{}:{line}\t{}", files[script].0, kind.words()).expect("output");
            }
            continue;
        }
        let work = || match (by_words, all) {
            (true, _) => check_by_words(&scripts, &[]),
            (_, true) => check_with_all(&scripts, &[]),
            _ => check(&scripts, &[]),
        };
        let found = budget::within(&Arc::new(Budget::with_mode(mode)), work).expect("nobody stops it");
        if measures {
            eprintln!("{project}, {} scripts\n{}", scripts.len(), timings::take());
        }
        if counts {
            let of_project = reasons(&scripts, &Arc::default());
            eprintln!("{project}, {} scripts\n{of_project}\n", scripts.len());
            all_reasons.join(&of_project);
        }
        for finding in found {
            let text = |text: &str| Json::from(text);
            let name = |place: &Place| files[place.script].0;
            let step = |place: &Place| {
                let says = place.says.as_ref().map(|says| format!(" ({says})")).unwrap_or_default();
                text(&format!("{}:{} {}{says}", name(place), place.line, place.code))
            };
            let fields = [
                ("project", text(project)),
                ("rule", text(finding.rule.name)),
                ("script", text(name(&finding.place))),
                ("line", Json::Number(finding.place.line.into())),
                ("code", text(&finding.place.code)),
                ("note", text(finding.note.as_deref().unwrap_or(""))),
                ("why", text(&finding.why)),
                ("todo", text(&finding.todo)),
                ("route", Json::List(finding.path.iter().map(step).collect())),
                ("edits", Json::List(finding.edits.iter().map(|edit| text(&edit.text)).collect())),
            ];
            let line = Json::Map(fields.map(|(name, value)| (name.to_owned(), value)).into());
            writeln!(out, "{line}").expect("output");
        }
    }
    for kind in Kind::ALL.iter().filter(|_| kinds) {
        eprintln!("{:26}{:>7}", kind.words(), counted.get(kind).unwrap_or(&0));
    }
    if counts {
        eprintln!("all projects\n{all_reasons}");
    }
}
