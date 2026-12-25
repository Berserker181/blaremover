//! Why a call, a module or a value can't be followed. Nothing may end without an answer: what isn't followed has one of
//! the reasons of the list, and the program can count them for a whole game.

#[path = "support/scripts.rs"]
mod support;

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use sharp_luau::ast::ExprKind;
use sharp_luau::budget::Budget;
use sharp_luau::game::reasons::{reasons, Reasons, Tally};
use sharp_luau::game::Script;
use sharp_luau::parser::parse;
use sharp_luau::picture::Why;

fn count<'a>(scripts: &[(&'a str, &'a str)], budget: Budget) -> Reasons {
    let script = |(name, source): &(&'a str, &'a str)| Script {
        name: Some(name),
        path: Some(name),
        source,
        ..Script::default()
    };
    reasons(&scripts.iter().map(script).collect::<Vec<_>>(), &Arc::new(budget))
}

/// "2 followed, 1 built in, 1 parameter", without what is 0.
fn told(tally: &Tally) -> String {
    let mut all = vec![(tally.followed, "followed"), (tally.built_in, "built in")];
    all.extend(Why::ALL.iter().map(|why| (tally.lost(*why), why.words())));
    all.retain(|(count, _)| *count > 0);
    all.iter().map(|(count, what)| format!("{count} {what}")).collect::<Vec<_>>().join(", ")
}
fn calls(source: &str) -> String {
    told(
        &count(
            &[("Main", source), ("Pets", "local Pets = {}\nfunction Pets.add() end\nreturn Pets")],
            Budget::default(),
        )
        .calls,
    )
}

#[test]
fn a_call_says_why_it_cannot_be_followed() {
    let cases = [
        ("local function a() end a()", "1 followed"),
        ("(function() end)()", "1 followed"),
        ("print(1) task.wait() workspace.Part:Destroy() game:GetService('Players'):GetPlayers()", "5 built in"),
        ("local list = game:GetService('Players') list:GetPlayers(); ('a'):rep(2)", "3 built in"),
        ("local function a(b) b() end", "1 parameter"),
        ("local function a(b) b.c.d() end", "1 parameter"),
        ("local function a(b) b:c() end", "1 parameter"),
        ("local function a(b) local c = b c() end", "1 parameter"),
        ("local function a(b) local b = print b() end", "1 built in"),
        ("local function a(...) local b = ... b() end", "1 parameter"),
        ("start()", "1 global"),
        ("Remotes.start()", "1 global"),
        ("local a = 1 a = print a()", "1 several candidates"),
        ("local a = if _VERSION then print else warn a()", "1 several candidates"),
        ("local a a = print a()", "1 built in"),
        ("local a = {} a[_VERSION]()", "1 code made while running"),
        ("local a = tostring(1) a()", "1 built in, 1 code made while running"),
        ("local a = setmetatable({}, {}) a:go()", "1 built in, 1 method"),
        ("loadstring('')()", "1 built in, 1 code made while running"),
        ("local m = require(script.Pets) m.add()", "1 followed, 1 built in"),
        ("local m = require(script.Pets) m.gone()", "1 built in, 1 code made while running"),
        ("local m = require(script.Nowhere) m.add()", "1 built in, 1 module not found"),
        ("local add = require(script.Nowhere).add add()", "1 built in, 1 module not found"),
    ];
    let wrong: Vec<String> = cases
        .iter()
        .map(|(source, wanted)| (source, wanted, calls(source)))
        .filter(|(_, wanted, found)| *wanted != found)
        .map(|(source, wanted, found)| format!("{source}\n  wanted: {wanted}\n  found:  {found}"))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn many_methods_with_one_name_are_several_candidates() {
    let class = |name| format!("local {name} = {{}}\nfunction {name}:swim() end\nreturn {name}");
    let (cat, dog) = (class("Cat"), class("Dog"));
    let main = "local it = setmetatable({}, {}) it:swim()";
    let found = count(&[("Main", main), ("Cat", &cat), ("Dog", &dog)], Budget::default());
    assert_eq!(told(&found.calls), "1 built in, 1 several candidates");
}

#[test]
fn a_module_says_why_it_cannot_be_followed() {
    let main = "require(script.Pets) require('./Pets') require(script.Nowhere) require(1234567) require(script.Twice)
        for _, each in script:GetChildren() do require(each) end
        local function load(what) require(what) end
        require(script[_VERSION])";
    let found =
        count(&[("Main", main), ("Pets", "return 1"), ("Twice", "return 1"), ("Twice", "return 2")], Budget::default());
    let wanted = "2 followed, 1 parameter, 1 several candidates, 2 module not found, 2 code made while running";
    assert_eq!(told(&found.modules), wanted);
}

#[test]
fn a_value_says_why_it_is_not_known() {
    let source = "local a, b, c = 1, {}, print
        local function d(e) e = 5 return e end
        local f = d(1)
        local g = a
        local h = missing
        for i = 1, 2 do local j = i end";
    let found = count(&[("Main", source)], Budget::default());
    // a, b, d and g; c; h; e; f, i and j.
    let wanted = "4 followed, 1 built in, 1 global, 1 several candidates, 3 code made while running";
    assert_eq!(told(&found.values), wanted);
}

#[test]
fn what_costs_too_much_says_so() {
    let long = format!("local a = script a{}", ":b()".repeat(400));
    let found = calls(&long);
    assert!(found.contains("budget used up"), "{found}");
    assert!(found.contains("built in"), "{found}");
    let mut over = Budget::default();
    over.until = Some(Instant::now());
    let none = count(&[("Main", "print(1) print(2)")], over);
    assert_eq!(told(&none.calls), "2 budget used up");
}

/// Every call of every script of the tests is in the count, once.
#[test]
fn nothing_ends_without_an_answer() {
    let mut scripts = 0;
    let mut one = |path: &Path, source: &[u8]| {
        let Ok(source) = std::str::from_utf8(source) else { return };
        let tree = parse(source.as_bytes());
        if !tree.errors.is_empty() {
            return;
        }
        let mut wanted = 0;
        tree.ast.main.body.each_expr(&mut |expr| wanted += usize::from(matches!(expr.kind, ExprKind::Call(_))));
        let script = Script { name: Some("Main"), path: Some("Main"), source, ..Script::default() };
        let found = reasons(&[script], &Arc::default());
        assert_eq!((found.calls.all(), found.left_out), (wanted, 0), "{}", path.display());
        assert_eq!(found.values.all(), tree.ast.locals.len(), "{}", path.display());
        scripts += 1;
    };
    for folder in ["tests", "../tests", "../src"] {
        support::each_script(folder.as_ref(), &mut one);
    }
    assert!(scripts > 60, "only {scripts} scripts");
}

#[test]
fn a_script_with_a_mistake_is_left_out() {
    let found = count(&[("Main", "local = 5 print(1)")], Budget::default());
    assert_eq!((found.calls.all(), found.left_out), (0, 1));
}
