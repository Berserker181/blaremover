//! What conditions tell, and what follows from it along the paths. Each kind of condition has a pair: one script in
//! which it makes something certain, and one that differs a little, in which nothing is.

use sharp_luau::ast::{Expr, ExprKind, StatKind};
use sharp_luau::diag::Severity;
use sharp_luau::lint::check;
use sharp_luau::parser::parse;
use sharp_luau::told::{answers, tells, Fact};

/// "x is a number" and so on, for `if <cond> then end`.
fn told(cond: &str, answer: bool) -> Vec<String> {
    let source = format!("local x, y, list, limit = f() if {cond} then end");
    let parsed = parse(source.as_bytes());
    assert!(parsed.errors.is_empty(), "{cond}");
    let StatKind::If { arms, .. } = &parsed.ast.main.body.stats[1].kind else { panic!("{cond}") };
    let text = |expr: &Expr| source[expr.span.start as usize..expr.span.end as usize].to_owned();
    let mut found = Vec::new();
    tells(&arms[0].0, answer, &mut |subject, fact| {
        let is = |yes| if yes { "is" } else { "isn't" };
        let fact = match fact {
            Fact::True(yes) => format!("{} true", is(yes)),
            Fact::There(yes) => format!("{} there", is(yes)),
            Fact::Type(name, yes) => format!("{} a {name}", is(yes)),
            Fact::IsA(class) => format!("is one of {class}"),
            Fact::Equal(other, yes) => format!("{} {}", is(yes), text(other)),
            Fact::Below { limit, or_equal, or_nan } => {
                format!("<{} {}{}", if or_equal { "=" } else { "" }, text(limit), if or_nan { " or nan" } else { "" })
            }
            Fact::Above { limit, or_equal, or_nan } => {
                format!(">{} {}{}", if or_equal { "=" } else { "" }, text(limit), if or_nan { " or nan" } else { "" })
            }
            Fact::Member(list, yes) | Fact::Listed(list, yes) => format!("{} in {}", is(yes), text(list)),
        };
        found.push(format!("{} {fact}", text(subject)));
    });
    found
}

#[test]
fn a_condition_tells_the_same_everywhere() {
    let cases: &[(&str, &[&str], &[&str])] = &[
        ("x", &["x is true"], &["x isn't true"]),
        ("not x", &["x isn't true"], &["x is true"]),
        ("(not not x)", &["x is true"], &["x isn't true"]),
        ("x.a", &["x.a is true"], &["x.a isn't true"]),
        ("x == nil", &["x isn't there"], &["x is there"]),
        ("nil ~= x", &["x is there"], &["x isn't there"]),
        ("typeof(x) == 'number'", &["x is a number"], &["x isn't a number"]),
        ("'string' ~= type(x)", &["x isn't a string"], &["x is a string"]),
        ("x:IsA('Model')", &["x is one of Model"], &[]),
        ("not x:IsA('Model')", &[], &["x is one of Model"]),
        ("x:IsA(y)", &[], &[]),
        ("x.IsA('Model')", &[], &[]),
        ("x == 5", &["x is 5"], &["x isn't 5"]),
        ("'a' == x", &["x is 'a'"], &["x isn't 'a'"]),
        ("x == y", &["x is y", "y is x"], &["x isn't y", "y isn't x"]),
        ("x < 5", &["x < 5"], &["x >= 5 or nan"]),
        ("x >= 5", &["x >= 5"], &["x < 5 or nan"]),
        ("5 < x", &["x > 5"], &["x <= 5 or nan"]),
        ("x > limit", &["x > limit", "limit < x"], &["x <= limit or nan", "limit >= x or nan"]),
        ("list[x]", &["list[x] is true", "x is in list"], &["list[x] isn't true", "x isn't in list"]),
        ("list[x] == nil", &["list[x] isn't there", "x isn't in list"], &["list[x] is there", "x is in list"]),
        ("table.find(list, x)", &["x is in list"], &["x isn't in list"]),
        ("table.find(list, x) ~= nil", &["x is in list"], &["x isn't in list"]),
        ("nil == table.find(list, x)", &["x isn't in list"], &["x is in list"]),
        ("f(x) == nil", &[], &[]),
        ("x and y", &["x is true", "y is true"], &[]),
        ("x or y", &[], &["x isn't true", "y isn't true"]),
        ("x > 1 and x < 9", &["x > 1", "x < 9"], &[]),
        ("not (x and y)", &[], &["x is true", "y is true"]),
        ("local z = x", &["x is true"], &["x isn't true"]),
        // Nothing that is known here.
        ("f(x)", &[], &[]),
        ("typeof(x) == y", &[], &[]),
        ("table.find(x)", &[], &[]),
        ("true", &[], &[]),
    ];
    for (cond, yes, no) in cases {
        assert_eq!(told(cond, true), *yes, "yes to {cond}");
        assert_eq!(told(cond, false), *no, "no to {cond}");
    }
}

#[test]
fn a_call_says_yes_or_no() {
    let cases = [
        ("f(x)", Some(true), Some(false)),
        ("not (f(x))", Some(false), Some(true)),
        ("f(x) == true", Some(true), None),
        ("f(x) ~= true", None, Some(true)),
        ("false == f(x)", Some(false), None),
        ("x:f() ~= nil", Some(true), Some(false)),
        ("f(x) == 5", None, None),
        ("x == true", None, None),
    ];
    for (cond, yes, no) in cases {
        let parsed = parse(format!("local x if {cond} then end").as_bytes());
        let StatKind::If { arms, .. } = &parsed.ast.main.body.stats[1].kind else { panic!("{cond}") };
        assert_eq!(answers(&arms[0].0, true).map(|(_, yes)| yes), yes, "yes to {cond}");
        assert_eq!(answers(&arms[0].0, false).map(|(_, yes)| yes), no, "no to {cond}");
    }
}

/// Lines with an error, which are those that certainly fail.
fn fails(source: &str) -> Vec<usize> {
    let found = check(source.as_bytes());
    let errors = found.iter().filter(|one| one.severity == Severity::Error);
    errors.map(|one| source[..one.span.start as usize].matches('\n').count() + 1).collect()
}

/// Two scripts for each condition. In the first one a line certainly fails, and in the second one it may work.
#[test]
fn what_is_told_holds_on_the_paths() {
    let pairs: &[(&str, &str, usize, &str)] = &[
        ("if x == nil then", "return function(x)\nif x == nil then\nprint(x.a)\nend\nend", 3,
            "return function(x)\nif x ~= nil then\nprint(x.a)\nend\nend"),
        ("if x then", "return function(x)\nlocal y\nif x then\nelse\ny = nil\nprint(y.a)\nend\nend", 6,
            "return function(x)\nlocal y\nif x then\ny = x\nend\nprint(y.a)\nend"),
        ("if not x then return end", "return function(a)\nlocal x\nif a then x = a end\nif x then return end\nif x == nil then print(x.a) end\nend", 5,
            "return function(a)\nlocal x\nif a then x = a end\nif not x then return end\nprint(x.a)\nend"),
        ("typeof(x) == 'number'", "return function(x)\nif typeof(x) ~= 'nil' then return end\nprint(x.a)\nend", 3,
            "return function(x)\nif typeof(x) ~= 'number' then return end\nprint(x + 1)\nend"),
        ("assert(x)", "return function(x)\nassert(x == nil)\nprint(x.a)\nend", 3,
            "return function(a)\nlocal x\nif a then x = a end\nassert(x)\nprint(x.a)\nend"),
        ("x and y", "return function(a)\nlocal x\nlocal y = a and x.b\nprint(y)\nend", 3,
            "return function(a)\nlocal x\nlocal y = x and x.b\nif a then x = a end\nprint(y, x)\nend"),
        ("x or y", "return function(x)\nif x ~= nil or x.a then return end\nend", 2,
            "return function(x)\nif x == nil or x.a then return end\nend"),
        ("local ok = x ~= nil", "return function(x)\nlocal ok = x ~= nil\nif not ok then print(x.a) end\nend", 3,
            "return function(x)\nlocal ok = x ~= nil\nif ok then print(x.a) end\nend"),
    ];
    for (name, bad, line, good) in pairs {
        assert_eq!(fails(bad), [*line], "{name}:\n{bad}");
        assert_eq!(fails(good), [], "{name}:\n{good}");
    }
}

#[test]
fn nil_is_only_certain_if_every_path_leaves_it() {
    // Each line with "FAILS" certainly fails if a run comes to it, and no other line does.
    let scripts = [
        "local x\nprint(x.a) -- FAILS\nx = {}\nprint(x.a)",
        "local x = f()\nx = nil\nx.y = 5 -- FAILS",
        "local go\ngo() -- FAILS\nfunction go() end\ngo()",
        "local x\nfor i = 1, 3 do\n\tif i > 1 then print(x.a) end\n\tx = f()\nend",
        "local x\nfor i = 1, 3 do\n\tprint(x.a) -- FAILS\n\tx = nil\nend",
        "local x\nwhile f() do\n\tx = f()\n\tif x == 2 then break end\nend\nprint(x.a)",
        "local x\nrepeat\n\tx = f()\nuntil x\nprint(x.a)",
        // Somebody else may have changed it in the meantime.
        "local x\nf(function() x = {} end)\nprint(x.a)",
        "local x\nlocal function show() print(x.a) end\nx = {}\nshow()",
        "local x = {}\nf(function()\n\tx = nil\n\tprint(x.a)\nend)",
        "local x\nif f() then x = {} elseif f() then x = f() else error('no') end\nprint(x.a)",
        // A number has no fields either, whichever of the two it is.
        "local x\nif f() then x = 1 elseif f() then x = 2 else error('no') end\nprint(x.a) -- FAILS",
        "local x\nif f() then x = nil elseif f() then x = nil else return end\nprint(x.a) -- FAILS",
        "local a, b = 1\nb = b\nprint(b.c) -- FAILS",
        "local a, b = nil, {}\na, b = b, a\nprint(a.c)\nprint(b.c) -- FAILS",
        "local x\nlocal y = if x then x.a else 1\nx = 2\nprint(x, y)",
        "local x\npcall(function() x = {} end)\nprint(x.a)",
        // It never runs, so it never fails.
        "local x\nif x then print(x.a) end\nx = 1\nprint(x)",
        "local x\ndo return end\nprint(x.a)\nx = 1",
    ];
    for source in scripts {
        let wanted: Vec<usize> =
            source.lines().enumerate().filter(|(_, line)| line.contains("FAILS")).map(|(at, _)| at + 1).collect();
        let source = format!("local f = ...\n{source}");
        let found: Vec<usize> = fails(&source).iter().map(|line| line - 1).collect();
        assert_eq!(found, wanted, "{source}");
    }
}

#[test]
fn a_subject_is_a_part_of_the_condition() {
    let parsed = parse(b"local x = f() if x and x.y then end");
    let StatKind::If { arms, .. } = &parsed.ast.main.body.stats[1].kind else { panic!() };
    let mut count = 0;
    tells(&arms[0].0, true, &mut |subject, _| {
        count += 1;
        assert!(matches!(subject.kind, ExprKind::Local(_) | ExprKind::Field(..)));
    });
    assert_eq!(count, 2);
}
