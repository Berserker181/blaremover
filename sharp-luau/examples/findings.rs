//! Checks whole projects from a folder, for `tests/accuracy/projects.mjs`.
//! With `--timings` it says on standard error where the time went.
//! With `--by-words` two variables with the same name are one to see what the difference is.
//! Reads lines of "project TAB full name of the script TAB file", and prints each finding as a line of JSON.

use std::collections::BTreeMap;
use std::io::{BufWriter, Read, Write};

use sharp_luau::game::{check, check_by_words, timings, Place, Script};
use sharp_luau::json::Json;

fn main() {
    let measures = std::env::args().any(|arg| arg == "--timings");
    if measures {
        timings::turn_on();
    }
    let by_words = std::env::args().any(|arg| arg == "--by-words");
    let mut list = String::new();
    std::io::stdin().read_to_string(&mut list).expect("a list");
    let mut projects: BTreeMap<&str, Vec<(&str, String)>> = BTreeMap::new();
    for line in list.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        let [project, name, file] = parts[..] else { panic!("not a line of the list: {line:?}") };
        let source = std::fs::read(file).unwrap_or_else(|error| panic!("{file}: {error}"));
        projects.entry(project).or_default().push((name, String::from_utf8_lossy(&source).into_owned()));
    }
    let mut out = BufWriter::new(std::io::stdout().lock());
    for (project, files) in &projects {
        let scripts: Vec<Script> = files
            .iter()
            .map(|(name, source)| Script {
                name: name.rsplit('.').next(),
                path: Some(name),
                source,
                ..Script::default()
            })
            .collect();
        let found = if by_words { check_by_words(&scripts, &[]) } else { check(&scripts, &[]) };
        if measures {
            eprintln!("{project}, {} scripts\n{}", scripts.len(), timings::take());
        }
        for finding in found {
            let text = |text: &str| Json::from(text);
            let name = |place: &Place| files[place.script].0;
            let step = |place: &Place| text(&format!("{}:{} {}", name(place), place.line, place.code));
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
}
