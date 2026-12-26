//! The paths through each function: every way that a run can take, and nothing else.

#[path = "support/paths.rs"]
mod support;

use sharp_luau::parser::parse;
use sharp_luau::paths::Paths;

/// Every way through the script itself: the calls in the order in which they happen, and each question with its answer.
/// "." is a normal end, "!" an error, and "~" the way back to
/// the beginning of a loop.
fn ways(source: &str) -> String {
    let parsed = parse(source.as_bytes());
    assert!(parsed.errors.is_empty(), "{source}: {:?}", parsed.errors);
    support::all_ways(source, &Paths::new(&parsed.ast), 0).join(" | ")
}

#[test]
fn each_kind_of_code_has_its_ways() {
    for (source, wanted) in [
        ("a() b()", "a b ."),
        ("a() if x then b() end c()", "a x+ b c . | a x- c ."),
        ("if x then a() elseif y then b() else c() end d()", "x+ a d . | x- y+ b d . | x- y- c d ."),
        ("if x then a() return end b()", "x+ a . | x- b ."),
        ("if x then return a() else return b() end c()", "x+ a . | x- b ."),
        ("if not x then return end a()", "x+ a . | x- ."),
        ("if x and y then a() end b()", "x+ y+ a b . | x+ y- b . | x- b ."),
        ("if x or y then a() end b()", "x+ a b . | x- y+ a b . | x- y- b ."),
        ("if not (x or not y) then a() end", "x+ . | x- y+ a . | x- y- ."),
        ("while x do a() end b()", "x+ a ~ | x- b ."),
        ("while x do a() if y then break end c() end b()", "x+ a y+ b . | x+ a y- c ~ | x- b ."),
        ("while x do if y then continue end a() end b()", "x+ y+ ~ | x+ y- a ~ | x- b ."),
        ("while true do a() if x then break end end b()", "a x+ b . | a x- ~"),
        ("while true do a() if x then return end end b()", "a x+ . | a x- ~"),
        ("repeat a() until x b()", "a x+ b . | a x- ~"),
        ("repeat a() if y then continue end c() until x b()", "a y+ x+ b . | a y+ x- ~ | a y- c x+ b . | a y- c x- ~"),
        ("for i = 1, x do a() end b()", "a ~ | b ."),
        ("for _, v in x do a() break end b()", "a b . | b ."),
        ("do a() end b()", "a b ."),
        ("if false then a() end b()", "b ."),
        ("if true then a() else c() end b()", "a b ."),
        ("a() error('x') b()", "a !"),
        ("assert(x) a()", "x+ a . | x- !"),
        ("assert(x and y, 'no') a()", "x+ y+ a . | x+ y- ! | x- !"),
        ("local v = x and a() b()", "x+ a b . | x- b ."),
        ("local v = x or a() b()", "x+ b . | x- a b ."),
        ("local v = if x then a() else c() b()", "x+ a b . | x- c b ."),
        ("if local v = x then a() end b()", "x+ a b . | x- b ."),
        ("local function f() a() end b()", "b ."),
        ("local error = print error('x') a()", "error a ."),
    ] {
        assert_eq!(ways(source), wanted, "{source}");
    }
}

/// A script with a mistake is looked at too. "break" outside a loop leads nowhere, so a run goes on after it.
#[test]
fn leaving_no_loop_changes_nothing() {
    for source in ["a() break b()", "a() continue b()", "while x do local function f() a() break b() end end"] {
        let parsed = parse(source.as_bytes());
        assert!(!parsed.errors.is_empty(), "{source}");
        let paths = Paths::new(&parsed.ast);
        assert_eq!(support::paths_hold(source.len(), &paths), Ok(()), "{source}");
        assert!(paths.is_reached(source.find("b()").expect("a call") as u32), "{source}");
    }
}

/// A function inside another one has ways of its own.
#[test]
fn each_function_has_its_own_ways() {
    let source = "a() local function f(p) if p then return b() end c() end d()";
    let parsed = parse(source.as_bytes());
    let paths = Paths::new(&parsed.ast);
    assert_eq!(support::all_ways(source, &paths, 0), ["a d ."]);
    assert_eq!(support::all_ways(source, &paths, 1), ["p+ b .", "p- c ."]);
}

/// What can't be reached is known, and what can is too.
#[test]
fn a_place_is_reached_or_not() {
    for (source, wanted) in [
        ("return HERE()", true),
        ("do return end HERE()", false),
        ("if x then return else error('') end HERE()", false),
        ("if x then return end HERE()", true),
        ("while true do a() end HERE()", false),
        ("while true do while true do break end end HERE()", false),
        ("while true do break end HERE()", true),
        ("repeat a() until false HERE()", false),
        ("repeat if x then break end until false HERE()", true),
        ("if false then HERE() end", false),
        ("if nil then else HERE() end", true),
        ("if true or x then else HERE() end", false),
        ("local v = false and HERE()", false),
        ("return function() HERE() end", true),
        ("return do_it(function() return end, HERE())", true),
    ] {
        let parsed = parse(source.as_bytes());
        assert!(parsed.errors.is_empty(), "{source}");
        let at = source.find("HERE").expect("HERE") as u32;
        assert_eq!(Paths::new(&parsed.ast).is_reached(at), wanted, "{source}");
    }
}

/// Which ways are there has to hold for every script that the tests have. See `support/paths.rs`.
#[test]
fn a_wrong_graph_is_noticed() {
    let source = "while x do if y then break end a() end return b()";
    type Breaks = fn(&mut Paths);
    let broken: [(&str, Breaks); 5] = [
        ("a way less", |paths| {
            paths.ways.remove(0);
        }),
        ("a way to nowhere", |paths| paths.ways[1].to = 900),
        ("no end", |paths| paths.ways.retain(|way| way.to < sharp_luau::paths::FAILS)),
        ("places in no order", |paths| paths.spots[1].at = 40),
        ("a question that nobody asks", |paths| paths.tests.truncate(1)),
    ];
    let parsed = parse(source.as_bytes());
    for (what, breaks) in broken {
        let mut paths = Paths::new(&parsed.ast);
        assert_eq!(support::paths_hold(source.len(), &paths), Ok(()));
        breaks(&mut paths);
        assert!(support::paths_hold(source.len(), &paths).is_err(), "{what} wasn't noticed");
    }
}
