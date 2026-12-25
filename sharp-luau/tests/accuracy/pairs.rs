//! Every rule has an example that it must find, and one with the right check that it must leave alone. The files in
//! `tests/accuracy/rules/` have them, and `tests/plugin-tests.luau` those of the rules about things that are no scripts.

use sharp_luau::game::{check_with_all, rules::RULES, Script};

/// One piece of a rule's file: "found", "quiet" with the kind of check that is there, or "still" with a check of the
/// wrong kind, which must not make the rule quiet.
struct Part {
    is_found: bool,
    kind: Option<String>,
    scripts: Vec<(String, String)>,
}

fn parts(text: &str, rule: &str) -> Vec<Part> {
    let mut all: Vec<Part> = Vec::new();
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("--@@@ ") {
            all.last_mut().expect("a part before it").scripts.push((name.to_owned(), String::new()));
        } else if let Some(head) = line.strip_prefix("--@@ ") {
            let (what, kind) = head.split_once(": ").map_or((head, None), |(what, kind)| (what, Some(kind.to_owned())));
            assert!(matches!((what, &kind), ("found", None) | ("quiet" | "still", Some(_))), "{rule}: {line}");
            let main = ("ServerScriptService.Main".to_owned(), String::new());
            all.push(Part { is_found: what != "quiet", kind, scripts: vec![main] });
        } else {
            let (_, source) = all.last_mut().and_then(|part| part.scripts.last_mut()).expect("a part before the code");
            source.push_str(line);
            source.push('\n');
        }
    }
    all
}

/// What is wrong with the file of a rule. Prints the kinds of checks that it knows.
fn problems(rule: &str, text: &str) -> Vec<String> {
    let (mut wrong, mut knows, mut not_enough) = (Vec::new(), Vec::new(), Vec::new());
    let parts = parts(text, rule);
    for part in &parts {
        let scripts: Vec<Script> = (part.scripts.iter())
            .map(|(path, source)| Script {
                name: path.rsplit('.').next(),
                path: Some(path),
                source,
                ..Script::default()
            })
            .collect();
        let found = check_with_all(&scripts, &[]);
        let speaks = found.iter().any(|finding| finding.rule.name == rule);
        let kind = part.kind.as_deref().unwrap_or("no check");
        if speaks != part.is_found {
            wrong.push(format!("{rule}, {kind}: it {}", if speaks { "speaks up" } else { "stays quiet" }));
        }
        // Another rule about the same mistake is fine, but good code has to be good for all of them.
        if let (false, Some(other)) = (part.is_found, found.first()) {
            wrong.push(format!("{rule}, {kind}: {} on line {}", other.rule.name, other.place.line));
        }
        match &part.kind {
            Some(kind) if part.is_found => not_enough.push(kind.as_str()),
            Some(kind) => knows.push(kind.as_str()),
            None => {}
        }
    }
    if !parts.iter().any(|part| part.kind.is_none()) || knows.is_empty() {
        wrong.push(format!("{rule}: it needs a part that is found and one that is quiet"));
    }
    println!("ACCURACY\tchecks\t{rule}\t{}\t{}", knows.join(", "), not_enough.join(", "));
    wrong
}

#[test]
fn every_rule_has_a_pair() {
    let folder = super::lab::folder().join("rules");
    let plugin_tests = include_str!("../../../tests/plugin-tests.luau");
    let mut wrong = Vec::new();
    for rule in RULES {
        match std::fs::read_to_string(folder.join(format!("{}.luau", rule.name))) {
            Ok(text) => wrong.extend(problems(rule.name, &text)),
            Err(_) if plugin_tests.contains(&format!("\"{}\"", rule.name)) => {}
            Err(_) => wrong.push(format!("{} has no example: add tests/accuracy/rules/{0}.luau", rule.name)),
        }
        if rule.since.is_empty() {
            wrong.push(format!("{}: since which version?", rule.name));
        }
    }
    for file in std::fs::read_dir(&folder).expect("the folder with the rules") {
        let name = file.expect("a file").file_name().into_string().expect("a plain name");
        if !RULES.iter().any(|rule| Some(rule.name) == name.strip_suffix(".luau")) {
            wrong.push(format!("{name} is about a rule that doesn't exist"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_rule_without_its_pair_is_noticed() {
    let code = "while true do end\n";
    let quiet = "while true do task.wait() end\n";
    let count = |text: String| problems("freezing-loop", &text).len();
    assert_eq!(count(format!("--@@ found\n{code}--@@ quiet: wait\n{quiet}")), 0);
    assert_eq!(count(format!("--@@ found\n{code}")), 1, "no quiet one");
    assert_eq!(count(format!("--@@ found\n{quiet}--@@ quiet: wait\n{quiet}")), 1, "not found");
    assert_eq!(count(format!("--@@ found\n{code}--@@ quiet: wait\n{code}")), 2, "not quiet");
}
