//! Why a value is what it is: the places that say so, from the first one to the last one. Each script asks about the
//! last `print(x)`, and the lines after `--> ` are the answer.

use sharp_luau::ast::{Expr, ExprKind};
use sharp_luau::diag::LineMap;
use sharp_luau::lint;
use sharp_luau::parser::parse;

fn reasons(source: &str) -> Vec<String> {
    let parsed = parse(source.as_bytes());
    assert!(parsed.errors.is_empty(), "{source}: {:?}", parsed.errors);
    let mut asked: Option<&Expr> = None;
    parsed.ast.main.body.each_expr(&mut |expr| match &expr.kind {
        ExprKind::Call(call) if matches!(&call.func.kind, ExprKind::Global(name) if &**name == "print") => {
            asked = Some(&call.args[0]);
        }
        _ => {}
    });
    let lines = LineMap::new(source.as_bytes());
    let found = sharp_luau::because::because(&parsed, asked.expect("a print"));
    found.iter().map(|reason| format!("{}: {}", lines.line(reason.at), reason.says)).collect()
}

fn says(source: &str, wanted: &[&str]) {
    assert_eq!(reasons(source), wanted, "{source}");
}

#[test]
fn a_calculation_shows_its_parts() {
    says(
        "local a = 10\nlocal b = a * 2\nlocal c = b + 5\nprint(c)",
        &["1: 'a' is 10 from here on", "2: 'b' is 20 from here on", "3: 'c' is 25 from here on"],
    );
    says(
        "local a = 10\nlocal c = 1\na = 5\nlocal b = a + a\nprint(b)",
        &["3: 'a' is 5 from here on", "4: 'b' is 10 from here on"],
    );
}

#[test]
fn every_way_to_a_value_counts() {
    says("local a = 1\nif f() then\n\ta = 5\nend\nprint(a)", &["1: 'a' is 1 from here on", "3: 'a' is 5 from here on"]);
    says(
        "local n = 0\nwhile f() do\n\tprint(n)\n\tn += 1\nend",
        &["1: 'n' is 0 from here on", "4: 'n' is at least 1 from here on"],
    );
}

#[test]
fn a_check_is_a_reason() {
    says("return function(x)\n\tif x > 5 then\n\t\tprint(x)\n\tend\nend", &["2: 'x' is above 5 after this check"]);
    says("return function(x)\n\tif x then return end\n\tprint(x)\nend", &["2: 'x' is nil or false after this check"]);
    // The one on another path isn't.
    says("local a = 1\nif a == f() then g() end\nprint(a)", &["1: 'a' is 1 from here on"]);
}

#[test]
fn a_field_leads_to_its_table() {
    says("local s = { Damage = 25 }\nprint(s.Damage)", &["1: 'Damage' is 25 in this table"]);
    says("local s = { Damage = 25 }\nprint(s.Health)", &["1: This table has no 'Health'"]);
    says("local s = {}\nlocal t = s\nt.x = 5\nprint(s.x)", &["3: 'x' is set here"]);
    says(
        "local s = { Sword = { Damage = 5 } }\nlocal h = s.Sword.Price\nprint(h)",
        &["1: This table has no 'Price'", "2: 'h' is nil from here on"],
    );
}

#[test]
fn a_function_shows_what_it_returns_and_what_it_gets() {
    says(
        "local function f()\n\tg()\nend\nlocal a = f()\nprint(a)",
        &["1: 'f' returns nothing", "4: 'a' is nil from here on"],
    );
    says(
        "local function f(x)\n\tif x then return 1 end\n\treturn 2\nend\nlocal a = f(g())\nprint(a)",
        &["2: 'f' returns 1", "3: 'f' returns 2", "5: 'a' is between 1 and 2 from here on"],
    );
    says("local function f(x, y)\n\tprint(y)\nend\nf(1)", &["4: This call gives nothing for 'y'"]);
    // The calls that give a value come first.
    says(
        "local function f(x)\n\tprint(x)\nend\nf()\nf()\nf()\nf(5)",
        &["7: 'x' is 5 in this call", "4: This call gives nothing for 'x'", "5: This call gives nothing for 'x'"],
    );
    says("local function f(x)\n\tprint(x)\nend\nf(1)\nf(2)", &["4: 'x' is 1 in this call", "5: 'x' is 2 in this call"]);
}

#[test]
fn a_long_list_shows_its_start_and_its_end() {
    let mut source = String::from("local v0 = 1\n");
    (1..30).for_each(|at| source += &format!("local v{at} = v{} + 1\n", at - 1));
    source += "print(v29)";
    says(
        &source,
        &[
            "1: 'v0' is 1 from here on",
            "26: 'v25' is 26 from here on",
            "27: 'v26' is 27 from here on",
            "28: 'v27' is 28 from here on",
            "29: 'v28' is 29 from here on",
            "30: 'v29' is 30 from here on",
        ],
    );
}

#[test]
fn it_comes_to_an_end() {
    let circle = "local function f(n)\n\tprint(n)\n\tif g() then return n end\n\treturn f(n + 1)\nend\nf(0)";
    assert!(!reasons(circle).is_empty());
    let around = "local a, b = 1, 2\nwhile f() do\n\ta, b = b, a\n\tprint(a)\nend";
    assert!(!reasons(around).is_empty());
}

fn found(source: &str, rule: &str) -> (String, Vec<String>) {
    let lines = LineMap::new(source.as_bytes());
    let all = lint::check(source.as_bytes());
    let one = all.iter().find(|one| one.rule == rule).unwrap_or_else(|| panic!("no {rule} in {source}: {all:?}"));
    (
        format!("{}: {}", lines.line(one.span.start), one.message),
        one.because.iter().map(|reason| format!("{}: {}", lines.line(reason.at), reason.says)).collect(),
    )
}

#[test]
fn findings_have_their_reasons() {
    let (message, because) = found(
        "local a = 10\nlocal b = a * 2\nlocal c = b + 5\nif c > 100 then\n\tprint('big')\nend",
        "ImpossibleCondition",
    );
    assert_eq!(message, "4: 'c' is 25 here, so this can't be true, and the code below it never runs");
    assert_eq!(because, ["1: 'a' is 10 from here on", "2: 'b' is 20 from here on", "3: 'c' is 25 from here on",]);
    let (message, because) =
        found("local config = { Speed = 16 }\nlocal h = config.Health * 2\nprint(h)", "TypeMismatch");
    assert_eq!(message, "2: This is nil, and calculating with it fails");
    let luau = "2: Luau stops here: attempt to perform arithmetic (mul) on nil and number";
    assert_eq!(because, ["1: This table has no 'Health'", luau]);
    let (_, because) = found("local function f()\nend\nlocal a = f()\nprint(a.Name)", "TypeMismatch");
    assert_eq!(because, ["1: 'f' returns nothing", "3: 'a' is nil from here on"]);
}
