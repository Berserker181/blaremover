//! The checks for a browser. Only what goes in and comes out is here; every check is the one of `sharp-luau`.

use std::cell::RefCell;
use std::panic::set_hook;

use sharp_luau::diag::{LineMap, Severity};
use sharp_luau::game::{check, Finding, Place, Script};
use sharp_luau::json::{map, Json};
use sharp_luau::lint;
use wasm_bindgen::prelude::wasm_bindgen;

thread_local! {
    static BROKEN: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Runs once, when the program starts.
#[wasm_bindgen(start)]
pub fn start() {
    // Nothing can be caught here, and without this the browser only says "unreachable".
    set_hook(Box::new(|mistake| BROKEN.set(mistake.to_string())));
}

/// The mistake in this program that ended the last check, if there was one.
#[wasm_bindgen]
pub fn what_broke() -> String {
    BROKEN.take()
}

/// Checks a game, and gives everything that is known about each finding as JSON. The three lists belong together: the
/// name of each script, its full place in the game, and its text.
#[wasm_bindgen]
pub fn check_game(names: Vec<String>, places: Vec<String>, sources: Vec<String>) -> String {
    let scripts: Vec<Script> = names
        .iter()
        .zip(&places)
        .zip(&sources)
        .map(|((name, place), source)| Script { name: Some(name), path: Some(place), source, ..Script::default() })
        .collect();
    Json::List(check(&scripts, &[]).iter().map(finding).collect()).to_string()
}

/// What `sharp-luau check` says about one script, with all hints.
#[wasm_bindgen]
pub fn check_script(source: &str) -> String {
    let lines = LineMap::new(source.as_bytes());
    let hint = |hint: &sharp_luau::diag::Diagnostic| {
        let place = |at: u32| {
            let (line, column) = lines.position(at);
            Json::List(vec![Json::Number(line.into()), Json::Number(column.into())])
        };
        map([
            ("rule", hint.rule.into()),
            ("severity", if hint.severity == Severity::Error { "error" } else { "warning" }.into()),
            ("from", place(hint.span.start)),
            ("to", place(hint.span.end)),
            ("message", hint.message.as_str().into()),
        ])
    };
    Json::List(lint::check(source.as_bytes()).iter().map(hint).collect()).to_string()
}

fn finding(finding: &Finding) -> Json {
    let text = |text: &Option<String>| text.as_deref().unwrap_or("").into();
    let place = |place: &Place| {
        map([
            ("script", place.script.into()),
            ("line", Json::Number(place.line.into())),
            ("code", place.code.as_str().into()),
            ("says", text(&place.says)),
        ])
    };
    let edit = |edit: &sharp_luau::game::Edit| {
        map([
            ("start", edit.start.into()),
            ("end", edit.end.into()),
            ("line", Json::Number(edit.line.into())),
            ("old", edit.old.as_str().into()),
            ("text", edit.text.as_str().into()),
        ])
    };
    map([
        ("rule", finding.rule.name.into()),
        ("label", finding.rule.label.name().into()),
        ("title", finding.rule.title.into()),
        ("why", finding.why.as_str().into()),
        ("todo", finding.todo.as_str().into()),
        ("note", text(&finding.note)),
        ("place", place(&finding.place)),
        ("path", Json::List(finding.path.iter().map(place).collect())),
        ("edits", Json::List(finding.edits.iter().map(edit).collect())),
    ])
}
